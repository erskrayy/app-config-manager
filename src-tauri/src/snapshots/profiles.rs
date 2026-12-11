use crate::{
    configs::{
        reader::{FileState, read_file},
        transaction::{ChangePreview, FileEdit},
    },
    snapshots::{ObjectStore, Result},
    storage::Store,
};
use rusqlite::{TransactionBehavior, params};
use serde::Serialize;
use std::collections::HashSet;
use std::path::Path;
use ts_rs::TS;

#[derive(Clone, Debug, Serialize, TS)]
pub struct ProfileRecord {
    pub id: i32,
    pub app_id: String,
    pub name: String,
    pub snapshot_id: i32,
    pub created_at: String,
    pub file_count: i32,
}

#[derive(Clone, Debug)]
pub struct ProfileFile {
    pub path: String,
    pub object_hash: Option<String>,
    pub mode: Option<u32>,
}

fn validate_name(name: &str) -> Result<&str> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 120 {
        return Err("Название профиля должно содержать от 1 до 120 символов".into());
    }
    Ok(name)
}

fn friendly_unique(error: rusqlite::Error) -> Box<dyn std::error::Error + Send + Sync> {
    match &error {
        rusqlite::Error::SqliteFailure(code, _)
            if code.code == rusqlite::ErrorCode::ConstraintViolation =>
        {
            "Профиль с таким названием уже существует".into()
        }
        _ => error.into(),
    }
}

impl Store {
    /// Creates a profile from a snapshot. An empty `paths` list copies every
    /// file from the snapshot; a non-empty list creates a partial profile.
    pub fn create_profile(
        &mut self,
        app_id: &str,
        snapshot_id: i32,
        name: &str,
        paths: &[String],
    ) -> Result<i32> {
        let name = validate_name(name)?.to_owned();
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let snapshot_app: String = tx.query_row(
            "SELECT app_id FROM snapshots WHERE id=?1",
            [snapshot_id],
            |row| row.get(0),
        )?;
        if snapshot_app != app_id {
            return Err("Снимок относится к другой программе".into());
        }
        let mut files = {
            let mut statement =
                tx.prepare("SELECT path,object_hash,mode FROM snapshot_files WHERE snapshot_id=?1 ORDER BY path")?;
            statement
                .query_map([snapshot_id], |row| {
                    Ok(ProfileFile {
                        path: row.get(0)?,
                        object_hash: row.get(1)?,
                        mode: row.get(2)?,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?
        };
        if files.is_empty() {
            return Err("В снимке нет файлов для профиля".into());
        }
        if !paths.is_empty() {
            let available: HashSet<&str> = files.iter().map(|file| file.path.as_str()).collect();
            let mut selected = HashSet::new();
            let mut chosen = Vec::new();
            for path in paths {
                if !available.contains(path.as_str()) {
                    return Err(format!("Файл отсутствует в снимке: {path}").into());
                }
                if !selected.insert(path) {
                    return Err(format!("Путь указан несколько раз: {path}").into());
                }
                chosen.push(path.clone());
            }
            if chosen.is_empty() {
                return Err("Выберите хотя бы один файл".into());
            }
            files.retain(|file| selected.contains(&file.path));
        }
        if files.len() > 256 {
            return Err("В профиле может быть не больше 256 файлов".into());
        }
        tx.execute(
            "INSERT INTO profiles(app_id,name,snapshot_id,created_at) VALUES (?1,?2,?3,strftime('%Y-%m-%dT%H:%M:%fZ','now'))",
            params![app_id, name, snapshot_id],
        )
        .map_err(friendly_unique)?;
        let id: i32 = tx.query_row("SELECT last_insert_rowid()", [], |row| row.get(0))?;
        for file in files {
            tx.execute(
                "INSERT INTO profile_files(profile_id,path,object_hash,mode) VALUES (?1,?2,?3,?4)",
                params![id, file.path, file.object_hash, file.mode],
            )?;
        }
        tx.commit()?;
        Ok(id)
    }

    pub fn list_profiles(&self, app_id: &str) -> Result<Vec<ProfileRecord>> {
        let mut statement = self.connection.prepare(
            "SELECT p.id,p.app_id,p.name,p.snapshot_id,p.created_at,count(f.path) FROM profiles p LEFT JOIN profile_files f ON f.profile_id=p.id WHERE p.app_id=?1 GROUP BY p.id ORDER BY p.id",
        )?;
        Ok(statement
            .query_map([app_id], |row| {
                Ok(ProfileRecord {
                    id: row.get(0)?,
                    app_id: row.get(1)?,
                    name: row.get(2)?,
                    snapshot_id: row.get(3)?,
                    created_at: row.get(4)?,
                    file_count: row.get(5)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn rename_profile(&mut self, profile_id: i32, name: &str) -> Result<()> {
        let name = validate_name(name)?;
        let changed = self
            .connection
            .execute(
                "UPDATE profiles SET name=?1 WHERE id=?2",
                params![name, profile_id],
            )
            .map_err(friendly_unique)?;
        if changed == 0 {
            return Err("Профиль не найден".into());
        }
        Ok(())
    }

    pub fn profile_files(&self, profile_id: i32) -> Result<Vec<ProfileFile>> {
        let mut statement = self.connection.prepare(
            "SELECT path,object_hash,mode FROM profile_files WHERE profile_id=?1 ORDER BY path",
        )?;
        Ok(statement
            .query_map([profile_id], |row| {
                Ok(ProfileFile {
                    path: row.get(0)?,
                    object_hash: row.get(1)?,
                    mode: row.get(2)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Builds a normal transaction preview from a profile. Only files that
    /// differ from the current state are included; other files are untouched.
    pub fn preview_profile(
        &mut self,
        objects: &ObjectStore,
        profile_id: i32,
    ) -> Result<ChangePreview> {
        let exists: bool = self.connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM profiles WHERE id=?1)",
            [profile_id],
            |row| row.get(0),
        )?;
        if !exists {
            return Err("Профиль не найден".into());
        }
        let mut edits = Vec::new();
        for file in self.profile_files(profile_id)? {
            let Some(hash) = file.object_hash else {
                // A missing file in the profile is not recreated or deleted.
                continue;
            };
            let saved = objects.read(&hash)?;
            match read_file(Path::new(&file.path)) {
                Ok(FileState::File { bytes, .. }) if bytes == saved => continue,
                Ok(FileState::File { .. }) => {}
                Ok(FileState::Missing) => {}
                Ok(FileState::Symlink) => {
                    return Err(format!("Симлинк: {}. Запись запрещена", file.path).into());
                }
                Err(error) => {
                    return Err(format!("Не удалось прочитать {}: {error}", file.path).into());
                }
            }
            edits.push(FileEdit::new(&file.path, saved));
        }
        if edits.is_empty() {
            return Err("Профиль совпадает с текущими файлами".into());
        }
        self.prepare_changes(objects, edits)
    }
}
