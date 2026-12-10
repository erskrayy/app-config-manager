use std::{
    ffi::CString,
    fs::File,
    io::{self, Read},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::{
            ffi::OsStrExt,
            fs::{MetadataExt, PermissionsExt},
        },
    },
    path::{Component, Path},
};

pub const MAX_FILE_BYTES: usize = 8 * 1024 * 1024;

pub enum FileState {
    Missing,
    Symlink,
    File { bytes: Vec<u8>, mode: u32 },
}

/// Walk from the root using directory descriptors. No component follows a symlink.
pub fn read_file(path: &Path) -> io::Result<FileState> {
    let path = super::paths::explicit_path(path)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
    let parts: Vec<_> = path
        .components()
        .filter_map(|c| {
            if let Component::Normal(name) = c {
                Some(name)
            } else {
                None
            }
        })
        .collect();
    if parts.is_empty() {
        return Err(io::Error::other("Выберите обычный файл"));
    }
    let mut directory = File::open("/")?;
    for (index, name) in parts.iter().enumerate() {
        let name =
            CString::new(name.as_bytes()).map_err(|_| io::Error::other("Некорректный путь"))?;
        let last = index == parts.len() - 1;
        let flags = libc::O_CLOEXEC
            | libc::O_NOFOLLOW
            | if last {
                libc::O_RDONLY | libc::O_NONBLOCK
            } else {
                libc::O_PATH | libc::O_DIRECTORY
            };
        // SAFETY: the directory fd and NUL-terminated name remain valid for this call.
        let fd = unsafe { libc::openat(directory.as_raw_fd(), name.as_ptr(), flags) };
        if fd < 0 {
            let error = io::Error::last_os_error();
            let mut stat = std::mem::MaybeUninit::<libc::stat>::uninit();
            // SAFETY: fstatat initializes stat on success; assume_init is only used then.
            let is_link = unsafe {
                libc::fstatat(
                    directory.as_raw_fd(),
                    name.as_ptr(),
                    stat.as_mut_ptr(),
                    libc::AT_SYMLINK_NOFOLLOW,
                ) == 0
                    && stat.assume_init().st_mode & libc::S_IFMT == libc::S_IFLNK
            };
            if is_link || error.raw_os_error() == Some(libc::ELOOP) {
                return Ok(FileState::Symlink);
            }
            if error.kind() == io::ErrorKind::NotFound {
                return Ok(FileState::Missing);
            }
            return Err(error);
        }
        // SAFETY: openat returned a new owned descriptor, transferred exactly once.
        let file = unsafe { File::from_raw_fd(fd) };
        if !last {
            directory = file;
            continue;
        }
        return read_open_file(file);
    }
    unreachable!()
}

pub(crate) fn read_open_file(mut file: File) -> io::Result<FileState> {
    let before = file.metadata()?;
    if !before.is_file() {
        return Err(io::Error::other("Выберите обычный файл"));
    }
    if before.len() > MAX_FILE_BYTES as u64 {
        return Err(io::Error::other("Файл больше 8 МиБ"));
    }
    let mut bytes = Vec::new();
    (&mut file)
        .take((MAX_FILE_BYTES + 1) as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_FILE_BYTES {
        return Err(io::Error::other("Файл больше 8 МиБ"));
    }
    let after = file.metadata()?;
    if before.len() != after.len()
        || before.mtime() != after.mtime()
        || before.mtime_nsec() != after.mtime_nsec()
        || before.ctime() != after.ctime()
        || before.ctime_nsec() != after.ctime_nsec()
    {
        return Err(io::Error::other(
            "Файл изменился во время чтения. Повторите действие",
        ));
    }
    Ok(FileState::File {
        bytes,
        mode: before.permissions().mode() & 0o7777,
    })
}

/// Create/open directories relative to verified parents; never follow a symlink.
pub(crate) fn open_object_directory(path: &Path) -> io::Result<File> {
    let path = super::paths::explicit_path(path).map_err(io::Error::other)?;
    if path == Path::new("/") {
        return Err(io::Error::other("Выберите каталог объектов"));
    }
    let mut directory = File::open("/")?;
    let parts: Vec<_> = path.components().collect();
    for (index, component) in parts.iter().enumerate() {
        let Component::Normal(name) = component else {
            continue;
        };
        let name = CString::new(name.as_bytes()).map_err(io::Error::other)?;
        // SAFETY: valid parent fd and NUL-terminated name. Existing paths are verified below.
        let created = unsafe { libc::mkdirat(directory.as_raw_fd(), name.as_ptr(), 0o700) };
        if created < 0 {
            let error = io::Error::last_os_error();
            if error.kind() != io::ErrorKind::AlreadyExists {
                return Err(error);
            }
        }
        // SAFETY: openat returns a new owned descriptor on success.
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
        // SAFETY: fd is owned and transferred once.
        directory = unsafe { File::from_raw_fd(fd) };
    }
    directory.set_permissions(std::fs::Permissions::from_mode(0o700))?;
    Ok(directory)
}
