use super::paths::explicit_path;
use crate::{
    snapshots::{ObjectStore, Result},
    storage::Store,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use similar::TextDiff;
use std::{
    collections::HashSet,
    ffi::CString,
    fs::{self, File},
    io::{self, Write},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::{
            ffi::OsStrExt,
            fs::{OpenOptionsExt, PermissionsExt},
        },
    },
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use ts_rs::TS;

const MAX_EDIT_BYTES: usize = 8 * 1024 * 1024;
const MAX_DIFF_BYTES: usize = 1024 * 1024;
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug)]
pub struct FileEdit {
    pub(crate) path: PathBuf,
    pub(crate) contents: Vec<u8>,
    expected: Option<FileState>,
}

impl FileEdit {
    pub fn new(path: impl AsRef<Path>, contents: impl AsRef<[u8]>) -> Self {
        Self {
            path: path.as_ref().to_path_buf(),
            contents: contents.as_ref().to_vec(),
            expected: None,
        }
    }

    pub fn with_expected_state(mut self, hash: String, mode: u32) -> Self {
        self.expected = Some(FileState {
            hash: Some(hash),
            mode: Some(mode),
        });
        self
    }
}

#[derive(Clone, Debug, Serialize, TS)]
pub struct ConfigContent {
    pub id: i32,
    pub path: String,
    pub contents: String,
    pub hash: String,
    pub mode: u32,
}

#[derive(Clone, Debug, Deserialize, TS)]
pub struct ConfigEdit {
    pub config_id: i32,
    pub contents: String,
    pub expected_hash: String,
    pub expected_mode: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct ChangePreview {
    pub id: String,
    pub files: Vec<PreviewFile>,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct PreviewFile {
    pub path: String,
    pub old_hash: Option<String>,
    pub old_mode: Option<u32>,
    pub new_hash: String,
    pub new_mode: u32,
    pub diff: Option<String>,
    pub binary: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct ApplyResult {
    pub transaction_id: String,
    pub applied: usize,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, TS)]
pub struct RecoveryReport {
    pub recovered: usize,
    pub conflicts: Vec<String>,
}

#[derive(Clone, Debug)]
struct JournalFile {
    path: PathBuf,
    old_hash: Option<String>,
    old_mode: Option<u32>,
    new_hash: String,
    new_mode: u32,
}

#[derive(Clone, Debug)]
struct FileState {
    hash: Option<String>,
    mode: Option<u32>,
}

fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn validate_contents(path: &Path, contents: &[u8]) -> Result<()> {
    if contents.len() > MAX_EDIT_BYTES {
        return Err("Изменение больше 8 МиБ".into());
    }
    let Some(extension) = path.extension().and_then(|value| value.to_str()) else {
        return Ok(());
    };
    let extension = extension.to_ascii_lowercase();
    let text = std::str::from_utf8(contents).map_err(|_| "Известный формат должен быть UTF-8")?;
    match extension.as_str() {
        "json" => {
            serde_json::from_str::<serde_json::Value>(text)
                .map_err(|error| format!("Неверный JSON: {error}"))?;
        }
        "toml" => {
            toml::from_str::<toml::Table>(text)
                .map_err(|error| format!("Неверный TOML: {error}"))?;
        }
        "ini" => validate_ini(text)?,
        _ => {}
    }
    Ok(())
}

fn validate_ini(text: &str) -> Result<()> {
    for (line_number, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') {
            if !line.ends_with(']') || line.len() == 2 {
                return Err(format!("Неверный INI в строке {}", line_number + 1).into());
            }
            continue;
        }
        let Some((key, _)) = line.split_once('=').or_else(|| line.split_once(':')) else {
            return Err(format!("Неверный INI в строке {}", line_number + 1).into());
        };
        if key.trim().is_empty() {
            return Err(format!("Неверный INI в строке {}", line_number + 1).into());
        }
    }
    Ok(())
}

fn read_state(path: &Path) -> Result<(FileState, Option<Vec<u8>>)> {
    match super::reader::read_file(path)? {
        super::reader::FileState::Missing => Ok((
            FileState {
                hash: None,
                mode: None,
            },
            None,
        )),
        super::reader::FileState::Symlink => Err(format!("Симлинк: {}", path.display()).into()),
        super::reader::FileState::File { bytes, mode } => Ok((
            FileState {
                hash: Some(hash(&bytes)),
                mode: Some(mode),
            },
            Some(bytes),
        )),
    }
}

fn same_state(
    actual: &FileState,
    expected_hash: &Option<String>,
    expected_mode: &Option<u32>,
) -> bool {
    actual.hash == *expected_hash && actual.mode == *expected_mode
}

fn format_diff(old: Option<&[u8]>, new: &[u8]) -> (Option<String>, bool) {
    let old = old.unwrap_or_default();
    let binary = [old, new]
        .into_iter()
        .any(|bytes| bytes.contains(&0) || std::str::from_utf8(bytes).is_err());
    if binary || old.len() + new.len() > MAX_DIFF_BYTES {
        return (None, binary);
    }
    let Ok(before) = std::str::from_utf8(old) else {
        return (None, true);
    };
    let Ok(after) = std::str::from_utf8(new) else {
        return (None, true);
    };
    (
        Some(
            TextDiff::configure()
                .timeout(Duration::from_millis(200))
                .diff_lines(before, after)
                .unified_diff()
                .context_radius(3)
                .header("current", "edited")
                .to_string(),
        ),
        false,
    )
}

fn transaction_id() -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!(
        "{}-{}-{}",
        now,
        std::process::id(),
        NEXT_ID.fetch_add(1, Ordering::Relaxed)
    )
}

fn parent_directory(path: &Path) -> io::Result<(File, CString)> {
    let path = explicit_path(path).map_err(io::Error::other)?;
    let mut parts = path.components().filter_map(|component| match component {
        Component::Normal(name) => Some(name.to_owned()),
        _ => None,
    });
    let target = parts
        .next_back()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "Выберите файл"))?;
    let mut directory = File::open("/")?;
    let parts: Vec<_> = parts.collect();
    for (index, name) in parts.iter().enumerate() {
        let name = CString::new(name.as_bytes())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "Некорректный путь"))?;
        // SAFETY: the parent descriptor and NUL-terminated component are valid for this call.
        let fd = unsafe {
            libc::openat(
                directory.as_raw_fd(),
                name.as_ptr(),
                (if index == parts.len() - 1 {
                    libc::O_RDONLY
                } else {
                    libc::O_PATH
                }) | libc::O_DIRECTORY
                    | libc::O_NOFOLLOW
                    | libc::O_CLOEXEC,
            )
        };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: openat returned a newly owned descriptor.
        directory = unsafe { File::from_raw_fd(fd) };
    }
    Ok((
        directory,
        CString::new(target.as_bytes())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "Некорректный путь"))?,
    ))
}

fn target_is_symlink(directory: &File, target: &CString) -> io::Result<bool> {
    let mut stat = std::mem::MaybeUninit::<libc::stat>::uninit();
    // SAFETY: fstatat initializes stat on success and never follows the target.
    let result = unsafe {
        libc::fstatat(
            directory.as_raw_fd(),
            target.as_ptr(),
            stat.as_mut_ptr(),
            libc::AT_SYMLINK_NOFOLLOW,
        )
    };
    if result < 0 {
        return if io::Error::last_os_error().kind() == io::ErrorKind::NotFound {
            Ok(false)
        } else {
            Err(io::Error::last_os_error())
        };
    }
    // SAFETY: fstatat succeeded, so stat was initialized.
    Ok(unsafe { stat.assume_init().st_mode } & libc::S_IFMT == libc::S_IFLNK)
}

fn atomic_replace(path: &Path, bytes: &[u8], mode: u32) -> io::Result<()> {
    let (directory, target) = parent_directory(path)?;
    if target_is_symlink(&directory, &target)? {
        return Err(io::Error::other("Файл стал симлинком"));
    }
    let proc_directory = format!("/proc/self/fd/{}", directory.as_raw_fd());
    let mut temp = tempfile::NamedTempFile::new_in(proc_directory)?;
    temp.write_all(bytes)?;
    temp.as_file()
        .set_permissions(fs::Permissions::from_mode(mode & 0o7777))?;
    temp.as_file().sync_all()?;
    let temporary = CString::new(
        temp.path()
            .file_name()
            .ok_or_else(|| io::Error::other("Некорректный временный файл"))?
            .as_bytes(),
    )?;
    // SAFETY: both descriptors identify directories and names are NUL-terminated.
    let result = unsafe {
        libc::renameat(
            directory.as_raw_fd(),
            temporary.as_ptr(),
            directory.as_raw_fd(),
            target.as_ptr(),
        )
    };
    if result < 0 {
        return Err(io::Error::last_os_error());
    }
    directory.sync_all()
}

fn remove_file(path: &Path) -> io::Result<()> {
    let (directory, target) = parent_directory(path)?;
    if target_is_symlink(&directory, &target)? {
        return Err(io::Error::other("Файл стал симлинком"));
    }
    // SAFETY: the parent is a verified directory and the target is not a symlink.
    let result = unsafe { libc::unlinkat(directory.as_raw_fd(), target.as_ptr(), 0) };
    if result < 0 {
        let error = io::Error::last_os_error();
        if error.kind() == io::ErrorKind::NotFound {
            return Ok(());
        }
        return Err(error);
    }
    directory.sync_all()
}

fn restore_file(objects: &ObjectStore, file: &JournalFile, expected: &FileState) -> Result<()> {
    let (actual, _) = read_state(&file.path)?;
    if !same_state(&actual, &Some(file.new_hash.clone()), &Some(file.new_mode)) {
        if same_state(&actual, &file.old_hash, &file.old_mode) {
            return Ok(());
        }
        return Err(format!(
            "Файл изменён извне во время отката: {}",
            file.path.display()
        )
        .into());
    }
    let _ = expected;
    match (&file.old_hash, file.old_mode) {
        (Some(old_hash), Some(old_mode)) => {
            atomic_replace(&file.path, &objects.read(old_hash)?, old_mode)?
        }
        (None, None) => remove_file(&file.path)?,
        _ => return Err("Повреждён журнал транзакции".into()),
    }
    Ok(())
}

impl Store {
    // A separately opened descriptor also excludes other Store instances in this process.
    fn transaction_lock(&self) -> Result<Option<File>> {
        let Some(path) = self.connection.path().filter(|path| !path.is_empty()) else {
            return Ok(None);
        };
        let lock = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .mode(0o600)
            .open(format!("{path}.transactions.lock"))?;
        // SAFETY: lock owns a valid descriptor; flock is released when it is dropped.
        if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            return Err("Применение или восстановление занято другим экземпляром".into());
        }
        Ok(Some(lock))
    }

    fn require_recovered_path(&self, path: &Path) -> Result<()> {
        let pending: bool = self.connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM config_transaction_files f JOIN config_transactions t ON t.id=f.transaction_id WHERE f.path=?1 AND t.status='applying')",
            [path.to_str().ok_or("Путь должен быть в UTF-8")?], |row| row.get(0))?;
        if pending {
            return Err(format!("Требуется восстановление: {}", path.display()).into());
        }
        Ok(())
    }

    pub fn read_config(&self, config_id: i32) -> Result<ConfigContent> {
        let path: String = self.connection.query_row(
            "SELECT path FROM registered_configs WHERE id=?1",
            [config_id],
            |row| row.get(0),
        )?;
        let (state, bytes) = read_state(Path::new(&path))?;
        let (hash, mode, bytes) = match (state, bytes) {
            (
                FileState {
                    hash: Some(hash),
                    mode: Some(mode),
                },
                Some(bytes),
            ) => (hash, mode, bytes),
            _ => return Err("Файл больше не доступен".into()),
        };
        let contents =
            String::from_utf8(bytes).map_err(|_| "Двоичные файлы нельзя редактировать")?;
        Ok(ConfigContent {
            id: config_id,
            path,
            contents,
            hash,
            mode,
        })
    }

    pub fn config_path(&self, config_id: i32) -> Result<PathBuf> {
        Ok(PathBuf::from(self.connection.query_row(
            "SELECT path FROM registered_configs WHERE id=?1",
            [config_id],
            |row| row.get::<_, String>(0),
        )?))
    }

    pub fn prepare_changes(
        &mut self,
        objects: &ObjectStore,
        edits: Vec<FileEdit>,
    ) -> Result<ChangePreview> {
        let _lock = self.transaction_lock()?;
        if edits.is_empty() {
            return Err("Нет изменений для применения".into());
        }
        let mut paths = HashSet::new();
        let mut files = Vec::with_capacity(edits.len());
        for edit in edits {
            let path = explicit_path(&edit.path)?;
            self.require_recovered_path(&path)?;
            if !paths.insert(path.clone()) {
                return Err(format!("Путь указан несколько раз: {}", path.display()).into());
            }
            validate_contents(&path, &edit.contents)?;
            let (mut old, old_bytes) = read_state(&path)?;
            if let Some(expected) = &edit.expected {
                if !same_state(&old, &expected.hash, &expected.mode) {
                    return Err(format!(
                        "Файл изменён вне менеджера: {}. Откройте его заново",
                        path.display()
                    )
                    .into());
                }
            }
            if let Some(bytes) = old_bytes.as_deref() {
                // Keep the pre-edit bytes in the object store before the journal is durable.
                old.hash = Some(objects.put(bytes)?);
            }
            let new_hash = objects.put(&edit.contents)?;
            let new_mode = old.mode.unwrap_or(0o600);
            let (diff, binary) = format_diff(old_bytes.as_deref(), &edit.contents);
            files.push((path, old, new_hash, new_mode, diff, binary));
        }
        let id = transaction_id();
        let tx = self
            .connection
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO config_transactions(id,status,created_at) VALUES (?1,'prepared',strftime('%Y-%m-%dT%H:%M:%fZ','now'))",
            [&id],
        )?;
        for (path, old, new_hash, new_mode, _, _) in &files {
            tx.execute(
                "INSERT INTO config_transaction_files(transaction_id,path,old_hash,old_mode,new_hash,new_mode) VALUES (?1,?2,?3,?4,?5,?6)",
                rusqlite::params![id, path.to_str().ok_or("Путь должен быть в UTF-8")?, old.hash, old.mode, new_hash, new_mode],
            )?;
        }
        tx.commit()?;
        Ok(ChangePreview {
            id,
            files: files
                .into_iter()
                .map(
                    |(path, old, new_hash, new_mode, diff, binary)| PreviewFile {
                        path: path.to_string_lossy().into_owned(),
                        old_hash: old.hash,
                        old_mode: old.mode,
                        new_hash,
                        new_mode,
                        diff,
                        binary,
                    },
                )
                .collect(),
        })
    }

    fn journal_files(&self, id: &str) -> Result<Vec<JournalFile>> {
        let mut statement = self.connection.prepare(
            "SELECT path,old_hash,old_mode,new_hash,new_mode FROM config_transaction_files WHERE transaction_id=?1 ORDER BY path",
        )?;
        Ok(statement
            .query_map([id], |row| {
                Ok(JournalFile {
                    path: PathBuf::from(row.get::<_, String>(0)?),
                    old_hash: row.get(1)?,
                    old_mode: row.get(2)?,
                    new_hash: row.get(3)?,
                    new_mode: row.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn apply_changes(&mut self, objects: &ObjectStore, id: &str) -> Result<ApplyResult> {
        self.apply_changes_inner(objects, id, None, None, false)
    }

    pub fn apply_changes_with_failure_after_for_test(
        &mut self,
        objects: &ObjectStore,
        id: &str,
        successful_replacements: usize,
    ) -> Result<ApplyResult> {
        self.apply_changes_inner(objects, id, Some(successful_replacements), None, false)
    }

    #[doc(hidden)]
    pub fn apply_changes_with_conflict_after_for_test(
        &mut self,
        objects: &ObjectStore,
        id: &str,
        successful_replacements: usize,
        conflict_path: &Path,
    ) -> Result<ApplyResult> {
        self.apply_changes_inner(
            objects,
            id,
            Some(successful_replacements),
            Some(conflict_path),
            false,
        )
    }

    #[cfg(all(feature = "transaction-crash-test", debug_assertions))]
    #[doc(hidden)]
    pub fn apply_changes_and_crash_after_for_test(
        &mut self,
        objects: &ObjectStore,
        id: &str,
        successful_replacements: usize,
    ) -> Result<ApplyResult> {
        self.apply_changes_inner(objects, id, Some(successful_replacements), None, true)
    }

    fn apply_changes_inner(
        &mut self,
        objects: &ObjectStore,
        id: &str,
        fail_after: Option<usize>,
        conflict_path: Option<&Path>,
        crash_after: bool,
    ) -> Result<ApplyResult> {
        #[cfg(not(all(feature = "transaction-crash-test", debug_assertions)))]
        let _ = crash_after;
        let _lock = self.transaction_lock()?;
        let status: String = self.connection.query_row(
            "SELECT status FROM config_transactions WHERE id=?1",
            [id],
            |row| row.get(0),
        )?;
        if status != "prepared" {
            return Err(format!("Транзакция недоступна: {status}").into());
        }
        let files = self.journal_files(id)?;
        if files.is_empty() {
            return Err("Пустой журнал транзакции".into());
        }
        for file in &files {
            self.require_recovered_path(&file.path)?;
            let (actual, _) = read_state(&file.path)?;
            if !same_state(&actual, &file.old_hash, &file.old_mode) {
                return Err(format!("Файл изменён вне менеджера: {}", file.path.display()).into());
            }
        }
        let claimed = self.connection.execute(
            "UPDATE config_transactions SET status='applying' WHERE id=?1 AND status='prepared'",
            [id],
        )?;
        if claimed != 1 {
            return Err("Транзакция уже занята".into());
        }
        let mut changed = Vec::new();
        let result: Result<()> = (|| {
            for (index, file) in files.iter().enumerate() {
                if fail_after.is_some_and(|limit| index >= limit) {
                    #[cfg(all(feature = "transaction-crash-test", debug_assertions))]
                    if crash_after {
                        std::process::exit(86);
                    }
                    if let Some(path) = conflict_path {
                        fs::write(path, "second=external\n")?;
                    }
                    return Err("Тестовая ошибка записи".into());
                }
                let (actual, _) = read_state(&file.path)?;
                if !same_state(&actual, &file.old_hash, &file.old_mode) {
                    return Err(
                        format!("Файл изменён вне менеджера: {}", file.path.display()).into(),
                    );
                }
                let bytes = objects.read(&file.new_hash)?;
                // Include a replacement whose rename succeeds but directory fsync fails.
                changed.push(file.clone());
                atomic_replace(&file.path, &bytes, file.new_mode)?;
            }
            Ok(())
        })();
        if let Err(error) = result {
            let mut conflicts = Vec::new();
            for file in changed.iter().rev() {
                if let Err(rollback_error) = restore_file(
                    objects,
                    file,
                    &FileState {
                        hash: None,
                        mode: None,
                    },
                ) {
                    conflicts.push(rollback_error.to_string());
                }
            }
            if !conflicts.is_empty() {
                return Err(format!("{error}; ошибки отката: {}", conflicts.join("; ")).into());
            }
            self.connection.execute(
                "UPDATE config_transactions SET status='rolled_back' WHERE id=?1",
                [id],
            )?;
            return Err(error);
        }
        self.connection.execute(
            "UPDATE config_transactions SET status='committed' WHERE id=?1",
            [id],
        )?;
        Ok(ApplyResult {
            transaction_id: id.to_owned(),
            applied: files.len(),
        })
    }

    pub fn recover_transactions(&mut self, objects: &ObjectStore) -> Result<RecoveryReport> {
        let _lock = self.transaction_lock()?;
        let mut statement = self.connection.prepare(
            "SELECT id FROM config_transactions WHERE status='applying' ORDER BY created_at",
        )?;
        let ids = statement
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(statement);
        let mut report = RecoveryReport::default();
        for id in ids {
            let files = self.journal_files(&id)?;
            let mut conflict = false;
            for file in &files {
                if let Err(error) = restore_file(
                    objects,
                    file,
                    &FileState {
                        hash: None,
                        mode: None,
                    },
                ) {
                    report.conflicts.push(error.to_string());
                    conflict = true;
                }
            }
            if !conflict {
                self.connection.execute(
                    "UPDATE config_transactions SET status='rolled_back' WHERE id=?1",
                    [&id],
                )?;
                report.recovered += 1;
            }
        }
        Ok(report)
    }
}
