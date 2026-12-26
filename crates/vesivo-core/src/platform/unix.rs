use super::{FileInfo, invalid};
use std::{
    ffi::CString,
    fs::{self, File, Metadata, OpenOptions},
    io,
    os::unix::{
        ffi::OsStrExt,
        fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
    },
    path::Path,
};

// Preserve the existing journal and native-to-worker lock wire format.
pub type FileId = (u64, u64);

fn identity(m: &Metadata) -> FileId {
    (m.dev(), m.ino())
}

pub fn file_id(f: &File) -> io::Result<FileId> {
    Ok(identity(&f.metadata()?))
}

pub(super) fn path_id(path: &Path) -> io::Result<FileId> {
    let m = fs::symlink_metadata(path)?;
    if !m.is_dir() && !m.is_file() {
        return Err(invalid());
    }
    Ok(identity(&m))
}

fn owned(m: &Metadata) -> bool {
    m.uid() == unsafe { libc::geteuid() }
}

fn regular(m: &Metadata) -> io::Result<FileInfo> {
    if !m.is_file() || !owned(m) || m.nlink() != 1 {
        return Err(invalid());
    }
    Ok(FileInfo {
        id: identity(m),
        len: m.len(),
        private: m.mode() & 0o077 == 0,
    })
}

// Do not open/close a second descriptor just to inspect an active SQLite
// file. On Unix that can release this process's advisory locks.
pub(crate) fn owned_file(path: &Path) -> io::Result<FileInfo> {
    regular(&fs::symlink_metadata(path)?)
}

pub(super) fn check_dir(path: &Path, private: bool) -> io::Result<()> {
    let m = fs::symlink_metadata(path)?;
    if m.is_dir() && owned(&m) && (!private || m.mode() & 0o777 == 0o700) {
        Ok(())
    } else {
        Err(invalid())
    }
}

pub(super) fn create_private_dir(path: &Path) -> io::Result<()> {
    fs::DirBuilder::new().mode(0o700).create(path)
}

pub(super) fn create_private_dir_all(path: &Path) -> io::Result<()> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)?;
    check_dir(path, false)
}

pub(super) fn set_private(path: &Path, dir: bool) -> io::Result<()> {
    if dir {
        check_dir(path, false)?;
    } else {
        owned_file(path)?;
    }
    fs::set_permissions(
        path,
        fs::Permissions::from_mode(if dir { 0o700 } else { 0o600 }),
    )
}

pub(crate) fn open_owner(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
}

pub(super) fn open_private_file(path: &Path) -> io::Result<File> {
    let f = open_owner(path)?;
    let info = regular(&f.metadata()?)?;
    if !info.private || info.id != path_id(path)? {
        return Err(invalid());
    }
    Ok(f)
}

pub(super) fn create_private_file(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
}

pub(super) fn sync_dir(path: &Path) -> io::Result<()> {
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(path)?
        .sync_all()
}

pub(super) fn publish_new(from: &Path, to: &Path) -> io::Result<()> {
    let from = CString::new(from.as_os_str().as_bytes())?;
    let to = CString::new(to.as_os_str().as_bytes())?;
    // SAFETY: both paths are NUL-terminated and live until the call returns.
    #[cfg(target_vendor = "apple")]
    let result = unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_EXCL) };
    #[cfg(target_os = "linux")]
    let result = unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            from.as_ptr(),
            libc::AT_FDCWD,
            to.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

pub(super) fn replace(from: &Path, to: &Path) -> io::Result<()> {
    fs::rename(from, to)
}

pub(crate) fn process_alive(pid: i32) -> io::Result<bool> {
    if unsafe { libc::kill(pid, 0) } == 0 {
        return Ok(true);
    }
    let err = io::Error::last_os_error();
    if err.raw_os_error() == Some(libc::ESRCH) {
        Ok(false)
    } else {
        Err(err)
    }
}

pub(crate) fn parent_is(pid: i32) -> bool {
    pid > 1 && pid == unsafe { libc::getppid() }
}
