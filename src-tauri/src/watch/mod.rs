use crate::{
    configs::reader::{FileState, read_file},
    snapshots::Result,
    storage::Store,
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use ts_rs::TS;

/// A single externally observed config change. The UI uses this to refresh
/// snapshots and diffs; it never writes a config by itself.
#[derive(Clone, Debug, Serialize, TS)]
pub struct ConfigChange {
    pub app_id: String,
    pub path: String,
    pub kind: String,
    pub message: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Observed {
    File { hash: String, mode: u32 },
    Missing,
    Symlink,
    Unreadable(String),
}

fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn observe(path: &str) -> Observed {
    match read_file(Path::new(path)) {
        Ok(FileState::File { bytes, mode }) => Observed::File {
            hash: hash(&bytes),
            mode,
        },
        Ok(FileState::Missing) => Observed::Missing,
        Ok(FileState::Symlink) => Observed::Symlink,
        Err(error) => Observed::Unreadable(error.to_string()),
    }
}

fn change_kind(previous: &Observed, current: &Observed) -> Option<(&'static str, Option<String>)> {
    match (previous, current) {
        (
            Observed::File {
                hash: before,
                mode: before_mode,
            },
            Observed::File {
                hash: after,
                mode: after_mode,
            },
        ) => {
            if before != after {
                Some(("modified", None))
            } else if before_mode != after_mode {
                Some(("permissions", None))
            } else {
                None
            }
        }
        (Observed::Missing, Observed::File { .. }) => Some(("added", None)),
        (Observed::File { .. }, Observed::Missing) => Some(("removed", None)),
        (Observed::Missing, Observed::Missing) => None,
        (_, Observed::Symlink) => Some(("symlink", Some("Файл стал симлинком".into()))),
        (_, Observed::Unreadable(message)) => Some(("unreadable", Some(message.clone()))),
        (Observed::Symlink, Observed::Missing) => Some(("removed", None)),
        (Observed::Unreadable(_), Observed::Missing) => Some(("removed", None)),
        _ => Some(("modified", None)),
    }
}

/// Tracks the last observed state of every registered config. A first pass is
/// silent (prime); later passes report only real differences. This is a full
/// reconciliation, so missed filesystem events cannot leave stale state behind.
#[derive(Default)]
pub struct StateTracker {
    states: BTreeMap<String, (String, Observed)>,
}

impl StateTracker {
    pub fn prime(&mut self, entries: &[(String, String)]) {
        self.states.clear();
        for (app_id, path) in entries {
            self.states
                .insert(path.clone(), (app_id.clone(), observe(path)));
        }
    }

    pub fn observe_all(&mut self, entries: &[(String, String)]) -> Vec<ConfigChange> {
        let present: HashSet<&str> = entries.iter().map(|(_, path)| path.as_str()).collect();
        let mut changes = Vec::new();
        for (app_id, path) in entries {
            let current = observe(path);
            match self.states.get(path) {
                Some((_, previous)) => {
                    if let Some((kind, message)) = change_kind(previous, &current) {
                        changes.push(ConfigChange {
                            app_id: app_id.clone(),
                            path: path.clone(),
                            kind: kind.into(),
                            message,
                        });
                    }
                }
                None => changes.push(ConfigChange {
                    app_id: app_id.clone(),
                    path: path.clone(),
                    kind: "added".into(),
                    message: None,
                }),
            }
            self.states.insert(path.clone(), (app_id.clone(), current));
        }
        self.states
            .retain(|path, _| present.contains(path.as_str()));
        changes
    }
}

/// Coalesces bursts of filesystem changes. A path is reported at most once per
/// quiet period, so an atomic replace or several rapid writes become a single
/// understandable change.
pub struct PendingChanges {
    entries: BTreeMap<(String, String), ConfigChange>,
    last_change: Option<Instant>,
}

impl Default for PendingChanges {
    fn default() -> Self {
        Self {
            entries: BTreeMap::new(),
            last_change: None,
        }
    }
}

impl PendingChanges {
    pub fn record(&mut self, changes: Vec<ConfigChange>, now: Instant) {
        if changes.is_empty() {
            return;
        }
        for change in changes {
            // Keep the newest kind/message but the original ordering by path.
            self.entries
                .insert((change.app_id.clone(), change.path.clone()), change);
        }
        self.last_change = Some(now);
    }

    pub fn take_ready(&mut self, now: Instant, quiet: Duration) -> Option<Vec<ConfigChange>> {
        let last = self.last_change?;
        if now.saturating_duration_since(last) < quiet {
            return None;
        }
        self.last_change = None;
        let entries = std::mem::take(&mut self.entries);
        Some(entries.into_values().collect())
    }
}

pub struct WatchHandle {
    stop: Arc<AtomicBool>,
}

impl Drop for WatchHandle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Starts a full-reconciliation watcher thread. It polls registered configs,
/// coalesces bursts for `quiet`, and emits one `configs-changed` event per batch.
#[cfg(feature = "desktop")]
pub fn start(
    app: tauri::AppHandle,
    store: Arc<std::sync::Mutex<Store>>,
    interval: Duration,
    quiet: Duration,
) -> WatchHandle {
    use tauri::Emitter;

    let stop = Arc::new(AtomicBool::new(false));
    let thread_stop = stop.clone();
    std::thread::spawn(move || {
        let mut tracker = StateTracker::default();
        let mut pending = PendingChanges::default();
        let mut primed = false;
        while !thread_stop.load(Ordering::Relaxed) {
            let entries = store
                .lock()
                .map(|store| store.registered_config_entries())
                .unwrap_or_else(|_| Ok(Vec::new()))
                .unwrap_or_default();
            let changes = if primed {
                tracker.observe_all(&entries)
            } else {
                tracker.prime(&entries);
                primed = true;
                Vec::new()
            };
            pending.record(changes, Instant::now());
            if let Some(batch) = pending.take_ready(Instant::now(), quiet) {
                let _ = app.emit("configs-changed", batch);
            }
            std::thread::sleep(interval);
        }
    });

    WatchHandle { stop }
}

impl Store {
    pub fn registered_config_entries(&self) -> Result<Vec<(String, String)>> {
        let mut statement = self
            .connection
            .prepare("SELECT app_id,path FROM registered_configs ORDER BY app_id,path")?;
        Ok(statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Compares current files with the newest snapshot of the application. Used
    /// on startup, on window focus and after a watcher gap as a full resync.
    pub fn scan_config_changes(&self, app_id: &str) -> Result<Vec<ConfigChange>> {
        let latest: Option<i32> = self
            .connection
            .query_row(
                "SELECT id FROM snapshots WHERE app_id=?1 ORDER BY id DESC LIMIT 1",
                [app_id],
                |row| row.get(0),
            )
            .ok();
        let Some(snapshot_id) = latest else {
            return Ok(Vec::new());
        };
        let saved: BTreeMap<String, (Option<String>, Option<u32>)> = self
            .snapshot_files(snapshot_id)?
            .into_iter()
            .map(|file| (file.path, (file.object_hash, file.mode)))
            .collect();
        let mut changes = Vec::new();
        for config in self.list_configs(app_id)? {
            let old_hash = saved.get(&config.path).and_then(|(hash, _)| hash.clone());
            let old_mode = saved.get(&config.path).and_then(|(_, mode)| *mode);
            let (kind, message) = match read_file(Path::new(&config.path)) {
                Ok(FileState::Missing) if old_hash.is_none() => continue,
                Ok(FileState::Missing) => ("removed", None),
                Ok(FileState::Symlink) => ("symlink", Some("Файл стал симлинком".into())),
                Ok(FileState::File { bytes, mode }) => match old_hash {
                    None => ("added", None),
                    Some(old) if old != hash(&bytes) => ("modified", None),
                    Some(_) if old_mode != Some(mode) => ("permissions", None),
                    Some(_) => continue,
                },
                Err(error) => ("unreadable", Some(error.to_string())),
            };
            changes.push(ConfigChange {
                app_id: app_id.to_owned(),
                path: config.path,
                kind: kind.into(),
                message,
            });
        }
        Ok(changes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn temp(name: &str) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!(
            "watch-{}-{}-{}",
            name,
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        root
    }

    #[test]
    fn tracker_reports_one_change_per_real_state_transition() {
        let root = temp("tracker");
        let path = root.join("Mon.qml");
        fs::write(&path, "interval: 1000\n").unwrap();
        let path = path.to_str().unwrap().to_owned();
        let entries = vec![("pacman:test".to_owned(), path.clone())];
        let mut tracker = StateTracker::default();
        tracker.prime(&entries);
        assert!(tracker.observe_all(&entries).is_empty());
        fs::write(&path, "interval: 1200\n").unwrap();
        let changes = tracker.observe_all(&entries);
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].kind, "modified");
        assert!(tracker.observe_all(&entries).is_empty());
        fs::remove_file(&path).unwrap();
        let changes = tracker.observe_all(&entries);
        assert_eq!(changes[0].kind, "removed");
        fs::write(&path, "interval: 800\n").unwrap();
        assert_eq!(tracker.observe_all(&entries)[0].kind, "added");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn burst_of_events_is_reported_once_after_the_quiet_period() {
        let now = Instant::now();
        let mut pending = PendingChanges::default();
        let change = |kind: &str| ConfigChange {
            app_id: "pacman:test".into(),
            path: "/tmp/Mon.qml".into(),
            kind: kind.into(),
            message: None,
        };
        pending.record(vec![change("modified")], now);
        pending.record(vec![change("modified")], now + Duration::from_millis(100));
        assert!(
            pending
                .take_ready(now + Duration::from_millis(200), Duration::from_millis(400))
                .is_none()
        );
        let batch = pending
            .take_ready(now + Duration::from_millis(600), Duration::from_millis(400))
            .unwrap();
        assert_eq!(batch.len(), 1);
        assert_eq!(batch[0].path, "/tmp/Mon.qml");
    }
}
