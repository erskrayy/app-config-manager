use crate::catalog::{history::HistoryEvent, model::*};
use rusqlite::{Connection, TransactionBehavior, params};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
    time::Duration,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

pub struct Store {
    pub(crate) connection: Connection,
}
impl Store {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let mut connection = Connection::open(path)?;
        connection.busy_timeout(Duration::from_secs(5))?;
        connection.pragma_update(None, "foreign_keys", true)?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let version: i64 = tx.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if version > 4 {
            return Err("База создана более новой версией приложения".into());
        }
        if version < 1 {
            tx.execute_batch(include_str!("001_history.sql"))?;
        }
        if version < 2 {
            tx.execute_batch(include_str!("002_snapshots.sql"))?;
        }
        if version < 3 {
            tx.execute_batch(include_str!("003_transactions.sql"))?;
        }
        if version < 4 {
            tx.execute_batch(include_str!("004_profiles.sql"))?;
        }
        tx.commit()?;
        Ok(Self { connection })
    }

    pub fn reconcile_inventory(&mut self, report: &InventoryReport) -> Result<Vec<HistoryEvent>> {
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let now: String =
            tx.query_row("SELECT strftime('%Y-%m-%dT%H:%M:%fZ', 'now')", [], |row| {
                row.get(0)
            })?;
        let mut previous = HashMap::new();
        {
            let mut statement = tx.prepare("SELECT record, present FROM apps")?;
            let rows = statement.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, bool>(1)?))
            })?;
            for row in rows {
                let (json, present) = row?;
                let app: AppRecord = serde_json::from_str(&json)?;
                previous.insert(app.id.clone(), (app, present));
            }
        }
        let mut seen = HashSet::new();
        let mut events = vec![];
        for app in &report.apps {
            if !seen.insert(&app.id) {
                return Err("Повторяющийся ID в каталоге".into());
            }
            // Never accept an abbreviated Flatpak revision into persistent history.
            if app.source == Source::Flatpak
                && !app
                    .commit
                    .as_ref()
                    .is_some_and(|c| c.len() == 64 && c.bytes().all(|b| b.is_ascii_hexdigit()))
            {
                return Err("Для истории Flatpak нужен полный commit".into());
            }
            let old = previous.get(&app.id);
            let kind = match old {
                None => Some("first_seen"),
                Some((_, false)) => Some("reappeared"),
                Some((old, true))
                    if old.installed_version != app.installed_version
                        || old.commit != app.commit
                        || old.version_kind != app.version_kind =>
                {
                    Some("version_changed")
                }
                _ => None,
            };
            tx.execute("INSERT INTO apps(id, record, present, first_seen, last_seen) VALUES (?1, ?2, 1, ?3, ?3) ON CONFLICT(id) DO UPDATE SET record=excluded.record, present=1, last_seen=excluded.last_seen",
                params![app.id, serde_json::to_string(app)?, now])?;
            if let Some(kind) = kind {
                events.push(HistoryEvent {
                    app_id: app.id.clone(),
                    kind: kind.into(),
                    detected_at: now.clone(),
                    installed_version: app.installed_version.clone(),
                    previous_version: old.and_then(|(a, _)| a.installed_version.clone()),
                    commit: app.commit.clone(),
                    previous_commit: old.and_then(|(a, _)| a.commit.clone()),
                });
            }
        }
        for (id, (app, present)) in &previous {
            let failed = report.source_errors.iter().any(|error| match app.source {
                Source::Pacman => error.source == "pacman",
                Source::Flatpak => {
                    error.source == "flatpak" || error.source.starts_with("flatpak:")
                }
                Source::Manual => error.source == "darkshadow",
            });
            if *present
                && !seen.contains(id)
                && !failed
                && (app.source != Source::Manual || app.id == "manual:darkshadow")
            {
                tx.execute("UPDATE apps SET present=0 WHERE id=?1", [id])?;
                events.push(HistoryEvent {
                    app_id: id.clone(),
                    kind: "removed".into(),
                    detected_at: now.clone(),
                    installed_version: None,
                    previous_version: app.installed_version.clone(),
                    commit: None,
                    previous_commit: app.commit.clone(),
                });
            }
        }
        for event in &events {
            tx.execute("INSERT INTO version_events(app_id, kind, detected_at, installed_version, previous_version, commit_hash, previous_commit) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![event.app_id, event.kind, event.detected_at, event.installed_version, event.previous_version, event.commit, event.previous_commit])?;
        }
        tx.commit()?;
        Ok(events)
    }

    pub fn list_app_history(&self, app_id: &str) -> Result<Vec<HistoryEvent>> {
        let mut statement = self.connection.prepare("SELECT app_id, kind, detected_at, installed_version, previous_version, commit_hash, previous_commit FROM version_events WHERE app_id=?1 ORDER BY id DESC")?;
        let rows = statement.query_map([app_id], |row| {
            Ok(HistoryEvent {
                app_id: row.get(0)?,
                kind: row.get(1)?,
                detected_at: row.get(2)?,
                installed_version: row.get(3)?,
                previous_version: row.get(4)?,
                commit: row.get(5)?,
                previous_commit: row.get(6)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn installed_apps(&self) -> Result<Vec<AppRecord>> {
        let mut statement = self
            .connection
            .prepare("SELECT record FROM apps WHERE present=1 ORDER BY id")?;
        let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
        let mut apps: Vec<AppRecord> = vec![];
        for row in rows {
            apps.push(serde_json::from_str(&row?)?);
        }
        apps.sort_by_cached_key(|app| (app.name.to_lowercase(), app.id.clone()));
        Ok(apps)
    }
}
