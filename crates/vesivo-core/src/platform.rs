//! Files used by the desktop, coordinator and bundled helpers. Paths crossing
//! the UI boundary must still be chosen by the host. These functions enforce
//! filesystem ownership and object identity, not authorization to choose a path.
use std::{fs::File, io, path::Path};

#[cfg(windows)]
pub mod dpapi;
#[cfg(unix)]
mod unix;
#[cfg(unix)]
use unix as native;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as native;

pub use native::{FileId, file_id};
#[cfg(windows)]
pub use native::{
    WINDOWS_PROFILE, current_sid, desktop_profile, installation_active, installation_lock,
    known_folder,
};
pub(crate) use native::{open_owner, owned_file, parent_is, process_alive};

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, "unverified local storage")
}

pub(crate) struct FileInfo {
    pub(crate) id: FileId,
    pub(crate) len: u64,
    pub(crate) private: bool,
}

pub fn path_id(path: impl AsRef<Path>) -> io::Result<FileId> {
    native::path_id(path.as_ref())
}

/// Create exactly one directory. An existing entry is a conflict.
pub fn create_private_dir(path: impl AsRef<Path>) -> io::Result<()> {
    native::create_private_dir(path.as_ref())
}

pub fn create_private_dir_all(path: impl AsRef<Path>) -> io::Result<()> {
    native::create_private_dir_all(path.as_ref())
}

pub fn check_private_dir(path: impl AsRef<Path>) -> io::Result<()> {
    native::check_dir(path.as_ref(), true)
}

pub fn check_owned_dir(path: impl AsRef<Path>) -> io::Result<()> {
    native::check_dir(path.as_ref(), false)
}

pub fn set_private_dir(path: impl AsRef<Path>) -> io::Result<()> {
    native::set_private(path.as_ref(), true)
}

pub fn set_private_file(path: impl AsRef<Path>) -> io::Result<()> {
    native::set_private(path.as_ref(), false)
}

pub fn check_private_file(path: impl AsRef<Path>) -> io::Result<()> {
    if owned_file(path.as_ref())?.private {
        Ok(())
    } else {
        Err(invalid())
    }
}

pub fn check_owned_file(path: impl AsRef<Path>) -> io::Result<()> {
    owned_file(path.as_ref()).map(|_| ())
}

/// Open for reading without following a link. Verify the actual opened object.
pub fn open_private_file(path: impl AsRef<Path>) -> io::Result<File> {
    native::open_private_file(path.as_ref())
}

/// Create a new private regular file without opening a pre-existing object.
pub fn create_private_file(path: impl AsRef<Path>) -> io::Result<File> {
    native::create_private_file(path.as_ref())
}

/// The caller flushes its staged file before publishing on the same volume.
pub fn publish_new(from: impl AsRef<Path>, to: impl AsRef<Path>) -> io::Result<()> {
    native::publish_new(from.as_ref(), to.as_ref())
}

pub fn replace(from: impl AsRef<Path>, to: impl AsRef<Path>) -> io::Result<()> {
    native::replace(from.as_ref(), to.as_ref())
}

pub fn sync_dir(path: impl AsRef<Path>) -> io::Result<()> {
    native::sync_dir(path.as_ref())
}

/// Confirm a local storage directory resolves to itself, including every ancestor.
pub fn canonical_storage_path(path: &Path) -> io::Result<bool> {
    #[cfg(unix)]
    {
        Ok(path.canonicalize()? == path)
    }
    #[cfg(windows)]
    {
        native::canonical_storage_path(path)
    }
}

#[cfg(test)]
mod tests;
