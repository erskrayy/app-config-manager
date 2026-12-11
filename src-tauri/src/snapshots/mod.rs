use crate::storage::Store;
use crate::{
    catalog::model::AppRecord,
    configs::{
        paths::explicit_path,
        reader::{FileState, open_object_directory, read_file, read_open_file},
    },
};
use rusqlite::{TransactionBehavior, params};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::path::Path;
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    os::fd::{AsRawFd, FromRawFd},
};
use ts_rs::TS;

pub mod profiles;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

#[derive(Clone, Debug, Serialize, TS)]
pub struct ConfigRecord {
    pub id: i32,
    pub app_id: String,
    pub path: String,
}
#[derive(Clone, Debug, Serialize, TS)]
pub struct SnapshotRecord {
    pub id: i32,
    pub app_id: String,
    pub label: String,
    pub created_at: String,
    pub installed_version: Option<String>,
    pub commit: Option<String>,
}
#[derive(Clone, Debug, Serialize, TS)]
pub struct SnapshotFile {
    pub path: String,
    pub object_hash: Option<String>,
    pub mode: Option<u32>,
}
#[derive(Clone, Debug, Serialize, TS)]
pub struct FileDiff {
    pub path: String,
    pub status: String,
    pub diff: Option<String>,
    pub before_mode: Option<u32>,
    pub after_mode: Option<u32>,
    pub binary: bool,
    pub message: Option<String>,
}

pub struct ObjectStore {
    directory: fs::File,
}
impl ObjectStore {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        Ok(Self {
            directory: open_object_directory(path.as_ref())?,
        })
    }
    pub fn read(&self, hash: &str) -> Result<Vec<u8>> {
        if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("Некорректный хеш объекта".into());
        }
        let name = std::ffi::CString::new(hash)?;
        // SAFETY: directory is a retained verified fd and name is a validated hash.
        let fd = unsafe {
            libc::openat(
                self.directory.as_raw_fd(),
                name.as_ptr(),
                libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK,
            )
        };
        if fd < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        // SAFETY: openat returned a fresh owned descriptor, transferred exactly once.
        match read_open_file(unsafe { fs::File::from_raw_fd(fd) })? {
            FileState::File { bytes, .. } if Self::hash(&bytes) == hash => Ok(bytes),
            _ => Err("Объект снимка отсутствует или повреждён".into()),
        }
    }
    fn hash(bytes: &[u8]) -> String {
        format!("{:x}", Sha256::digest(bytes))
    }
    pub(crate) fn put(&self, bytes: &[u8]) -> Result<String> {
        let hash = Self::hash(bytes);
        // Linux procfs resolves this retained fd, independent of later path replacements.
        let directory =
            std::path::PathBuf::from(format!("/proc/self/fd/{}", self.directory.as_raw_fd()));
        let mut temp = tempfile::NamedTempFile::new_in(&directory)?;
        temp.write_all(bytes)?;
        temp.as_file().sync_all()?;
        match temp.persist_noclobber(directory.join(&hash)) {
            Ok(_) => {
                self.directory.sync_all()?;
            }
            Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => {
                self.read(&hash)?;
            }
            Err(error) => return Err(error.error.into()),
        }
        Ok(hash)
    }
}
impl Store {
    pub fn register_config(&mut self, app_id: &str, path: impl AsRef<Path>) -> Result<i32> {
        let path = explicit_path(path.as_ref())?;
        match read_file(&path)? {
            FileState::File { .. } => (),
            FileState::Missing => return Err("Файл не найден".into()),
            FileState::Symlink => return Err("Симлинк. Укажите путь к самому файлу".into()),
        }
        let path = path.to_str().ok_or("Путь должен быть в UTF-8")?;
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let exists: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM apps WHERE id=?1)",
            [app_id],
            |r| r.get(0),
        )?;
        if !exists {
            return Err("Программа не найдена в каталоге".into());
        }
        let count: i32 = tx.query_row(
            "SELECT count(*) FROM registered_configs WHERE app_id=?1",
            [app_id],
            |r| r.get(0),
        )?;
        if count >= 256 {
            return Err("Для одной программы можно добавить до 256 файлов".into());
        }
        tx.execute("INSERT INTO registered_configs(app_id,path) VALUES (?1,?2) ON CONFLICT(app_id,path) DO NOTHING", params![app_id,path])?;
        let id = tx.query_row(
            "SELECT id FROM registered_configs WHERE app_id=?1 AND path=?2",
            params![app_id, path],
            |r| r.get(0),
        )?;
        tx.commit()?;
        Ok(id)
    }
    pub fn list_configs(&self, app_id: &str) -> Result<Vec<ConfigRecord>> {
        let mut stmt = self
            .connection
            .prepare("SELECT id,app_id,path FROM registered_configs WHERE app_id=?1 ORDER BY id")?;
        Ok(stmt
            .query_map([app_id], |r| {
                Ok(ConfigRecord {
                    id: r.get(0)?,
                    app_id: r.get(1)?,
                    path: r.get(2)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?)
    }
    pub fn create_snapshot(
        &mut self,
        objects: &ObjectStore,
        app_id: &str,
        label: &str,
    ) -> Result<i32> {
        let label = label.trim();
        if label.is_empty() || label.chars().count() > 120 {
            return Err("Название снимка должно содержать от 1 до 120 символов".into());
        }
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let app_json: String =
            tx.query_row("SELECT record FROM apps WHERE id=?1", [app_id], |r| {
                r.get(0)
            })?;
        let app: AppRecord = serde_json::from_str(&app_json)?;
        let paths = {
            let mut stmt =
                tx.prepare("SELECT path FROM registered_configs WHERE app_id=?1 ORDER BY id")?;
            stmt.query_map([app_id], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?
        };
        if paths.is_empty() {
            return Err("Сначала добавьте файл".into());
        }
        let mut files = vec![];
        let mut total = 0;
        for path in paths {
            let (object_hash, mode) = match read_file(Path::new(&path))? {
                FileState::Missing => (None, None),
                FileState::Symlink => {
                    return Err(format!("Симлинк: {path}. Снимок не создан").into());
                }
                FileState::File { bytes, mode } => {
                    total += bytes.len();
                    if total > 64 * 1024 * 1024 {
                        return Err("Снимок больше 64 МиБ".into());
                    }
                    (Some(objects.put(&bytes)?), Some(mode))
                }
            };
            files.push(SnapshotFile {
                path,
                object_hash,
                mode,
            });
        }
        tx.execute("INSERT INTO snapshots(app_id,label,created_at,installed_version,commit_hash) VALUES (?1,?2,strftime('%Y-%m-%dT%H:%M:%fZ','now'),?3,?4)", params![app_id,label,app.installed_version,app.commit])?;
        let id: i32 = tx.query_row("SELECT last_insert_rowid()", [], |r| r.get(0))?;
        for file in files {
            tx.execute("INSERT INTO snapshot_files(snapshot_id,path,object_hash,mode) VALUES (?1,?2,?3,?4)", params![id,file.path,file.object_hash,file.mode])?;
        }
        tx.commit()?;
        Ok(id)
    }
    pub fn list_snapshots(&self, app_id: &str) -> Result<Vec<SnapshotRecord>> {
        let mut stmt = self.connection.prepare("SELECT id,app_id,label,created_at,installed_version,commit_hash FROM snapshots WHERE app_id=?1 ORDER BY id DESC")?;
        Ok(stmt
            .query_map([app_id], |r| {
                Ok(SnapshotRecord {
                    id: r.get(0)?,
                    app_id: r.get(1)?,
                    label: r.get(2)?,
                    created_at: r.get(3)?,
                    installed_version: r.get(4)?,
                    commit: r.get(5)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?)
    }
    pub fn snapshot_files(&self, snapshot_id: i32) -> Result<Vec<SnapshotFile>> {
        let mut stmt = self.connection.prepare(
            "SELECT path,object_hash,mode FROM snapshot_files WHERE snapshot_id=?1 ORDER BY path",
        )?;
        Ok(stmt
            .query_map([snapshot_id], |r| {
                Ok(SnapshotFile {
                    path: r.get(0)?,
                    object_hash: r.get(1)?,
                    mode: r.get(2)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?)
    }
    pub fn diff_snapshot(&self, objects: &ObjectStore, snapshot_id: i32) -> Result<Vec<FileDiff>> {
        let app_id: String = self.connection.query_row(
            "SELECT app_id FROM snapshots WHERE id=?1",
            [snapshot_id],
            |r| r.get(0),
        )?;
        let mut files: BTreeMap<_, _> = self
            .snapshot_files(snapshot_id)?
            .into_iter()
            .map(|f| (f.path.clone(), f))
            .collect();
        for config in self.list_configs(&app_id)? {
            files.entry(config.path.clone()).or_insert(SnapshotFile {
                path: config.path,
                object_hash: None,
                mode: None,
            });
        }
        let mut total = 0;
        let mut diffs = vec![];
        for (path, saved) in files {
            let old = saved
                .object_hash
                .as_deref()
                .map(|hash| objects.read(hash))
                .transpose()?;
            let (current, mode, error_status, mut message) = match read_file(Path::new(&path)) {
                Ok(FileState::Missing) => (None, None, None, None),
                Ok(FileState::Symlink) => (
                    None,
                    None,
                    Some("symlink"),
                    Some("Симлинк. Содержимое не прочитано".into()),
                ),
                Ok(FileState::File { bytes, mode }) => (Some(bytes), Some(mode), None, None),
                Err(error) => (None, None, Some("unreadable"), Some(error.to_string())),
            };
            total += old.as_ref().map_or(0, Vec::len) + current.as_ref().map_or(0, Vec::len);
            if total > 128 * 1024 * 1024 {
                return Err("Сравнение больше 128 МиБ".into());
            }
            let status = error_status.unwrap_or_else(|| match (&old, &current) {
                (None, Some(_)) => "added",
                (Some(_), None) => "removed",
                (Some(a), Some(b)) if a != b => "modified",
                _ if saved.mode != mode => "permissions",
                _ => "unchanged",
            });
            let binary = old
                .iter()
                .chain(current.iter())
                .any(|bytes| bytes.contains(&0) || std::str::from_utf8(bytes).is_err());
            let text_size = old.as_ref().map_or(0, Vec::len) + current.as_ref().map_or(0, Vec::len);
            if text_size > 1024 * 1024 && !binary && message.is_none() {
                message = Some("Текстовый просмотр доступен для сравнения до 1 МиБ".into());
            }
            let diff = if !binary
                && text_size <= 1024 * 1024
                && matches!(status, "added" | "removed" | "modified")
            {
                let before = std::str::from_utf8(old.as_deref().unwrap_or_default())?;
                let after = std::str::from_utf8(current.as_deref().unwrap_or_default())?;
                Some(
                    similar::TextDiff::configure()
                        .timeout(std::time::Duration::from_millis(200))
                        .diff_lines(before, after)
                        .unified_diff()
                        .context_radius(3)
                        .header("snapshot", "current")
                        .to_string(),
                )
            } else {
                None
            };
            diffs.push(FileDiff {
                path,
                status: status.into(),
                diff,
                before_mode: saved.mode,
                after_mode: mode,
                binary,
                message,
            });
        }
        Ok(diffs)
    }
}
