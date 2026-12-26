//! Local NTFS/ReFS storage. Hold non-delete-sharing ancestor handles while
//! resolving descendants. The NT attribute-only open is needed for ordinary
//! users traversing an otherwise inaccessible profile or installation parent.
use super::{FileInfo, invalid};
use std::{
    fs::{File, OpenOptions},
    io,
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
        io::{AsRawHandle, FromRawHandle},
    },
    path::{Component, Path, PathBuf, Prefix},
    ptr::null_mut,
};
use windows_sys::{
    Wdk::{
        Foundation::OBJECT_ATTRIBUTES,
        Storage::FileSystem::{
            FILE_DIRECTORY_FILE, FILE_OPEN_REPARSE_POINT, FILE_RENAME_POSIX_SEMANTICS,
            FILE_RENAME_REPLACE_IF_EXISTS, NtOpenFile,
        },
    },
    Win32::{
        Foundation::{INVALID_HANDLE_VALUE, OBJ_CASE_INSENSITIVE, UNICODE_STRING},
        Storage::FileSystem::*,
        System::IO::IO_STATUS_BLOCK,
    },
};

mod security;
pub use security::current_sid;
mod process;
pub(crate) use process::{parent_is, process_alive};

/// Channel is a build decision, never an environment variable or a CLI
/// argument. A future stable build must use its own desktop and service pair.
pub const WINDOWS_PROFILE: &str = if cfg!(debug_assertions) {
    "Vesivo-Development"
} else {
    "Vesivo-Engineering"
};

pub fn known_folder(id: &windows_sys::core::GUID) -> io::Result<PathBuf> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt};
    use windows_sys::Win32::{System::Com::CoTaskMemFree, UI::Shell::SHGetKnownFolderPath};
    let mut ptr = null_mut();
    // SAFETY: Windows returns a COM-allocated, NUL-terminated folder name
    // for the process identity. The caller cannot supply a filesystem path.
    unsafe {
        let hr = SHGetKnownFolderPath(id, 0, null_mut(), &mut ptr);
        if ptr.is_null() {
            return Err(invalid());
        }
        if hr < 0 {
            CoTaskMemFree(ptr.cast());
            return Err(invalid());
        }
        let mut size = 0;
        while *ptr.add(size) != 0 {
            size += 1;
        }
        let path = OsString::from_wide(std::slice::from_raw_parts(ptr, size));
        CoTaskMemFree(ptr.cast());
        Ok(PathBuf::from(path))
    }
}

/// Sibling of the two program trees. An installer must not hold any files
/// inside a tree it is about to rename on Windows.
pub fn installation_lock() -> io::Result<PathBuf> {
    use windows_sys::Win32::UI::Shell::FOLDERID_ProgramFiles;
    Ok(known_folder(&FOLDERID_ProgramFiles)?.join("Vesivo.Setup-lock"))
}

pub fn installation_active() -> bool {
    // The installer opens the file without sharing, with delete-on-close.
    // Only an absent marker admits a new instance.
    !matches!(installation_lock().and_then(File::open),Err(e) if e.kind()==io::ErrorKind::NotFound)
}

pub fn desktop_profile() -> io::Result<PathBuf> {
    use windows_sys::Win32::UI::Shell::FOLDERID_LocalAppData;
    Ok(known_folder(&FOLDERID_LocalAppData)?.join(WINDOWS_PROFILE))
}

/// Use the full Windows 128-bit file identity, including on ReFS.
pub type FileId = (u64, [u8; 16]);

fn local(path: &Path) -> io::Result<PathBuf> {
    if !path.is_absolute() {
        return Err(invalid());
    }
    // Normalize ordinary drive paths (including the test fixtures' "..")
    // before entering the verbatim namespace. Do not resolve any symlink.
    let path = std::path::absolute(path)?;
    let mut parts = path.components();
    let Some(Component::Prefix(prefix)) = parts.next() else {
        return Err(invalid());
    };
    let disk = match prefix.kind() {
        Prefix::Disk(c) | Prefix::VerbatimDisk(c) => c,
        _ => return Err(invalid()),
    };
    if !matches!(parts.next(), Some(Component::RootDir)) {
        return Err(invalid());
    }
    let mut result = PathBuf::from(format!(r"\\?\{}:\", disk as char));
    for part in parts {
        let Component::Normal(value) = part else {
            return Err(invalid());
        };
        let name = value.to_string_lossy();
        if name.contains([':', '\0', '/', '\\']) || name.ends_with(['.', ' ']) {
            return Err(invalid());
        }
        result.push(value);
    }
    if result.as_os_str().encode_wide().count() >= 32700 {
        return Err(invalid());
    }
    Ok(result)
}

pub(super) fn canonical_storage_path(path: &Path) -> io::Result<bool> {
    let local = local(path)?;
    let _parents = parents(&local)?;
    let _leaf = lock_ancestor(&local)?;
    Ok(local == local.canonicalize()?)
}

fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain(Some(0)).collect()
}

fn checked(file: File, directory: Option<bool>) -> io::Result<File> {
    let m = file.metadata()?;
    if m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || (!m.is_dir() && !m.is_file())
        || directory.is_some_and(|dir| dir != m.is_dir())
    {
        return Err(invalid());
    }
    if !m.is_dir() {
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
            return Err(io::Error::last_os_error());
        }
        if info.nNumberOfLinks != 1 {
            return Err(invalid());
        }
    }
    Ok(file)
}

fn lock_ancestor(path: &Path) -> io::Result<File> {
    let path = path.as_os_str().encode_wide().collect::<Vec<_>>();
    let mut buffer = r"\??\"
        .encode_utf16()
        .chain(
            path.strip_prefix(&[92, 92, 63, 92])
                .ok_or_else(invalid)?
                .iter()
                .copied(),
        )
        .collect::<Vec<_>>();
    let len = u16::try_from(buffer.len() * 2).map_err(|_| invalid())?;
    let name = UNICODE_STRING {
        Length: len,
        MaximumLength: len,
        Buffer: buffer.as_mut_ptr(),
    };
    let attrs = OBJECT_ATTRIBUTES {
        Length: size_of::<OBJECT_ATTRIBUTES>() as u32,
        ObjectName: &name,
        Attributes: OBJ_CASE_INSENSITIVE,
        ..Default::default()
    };
    let mut raw = null_mut();
    let mut status = IO_STATUS_BLOCK::default();
    let code = unsafe {
        NtOpenFile(
            &mut raw,
            FILE_READ_ATTRIBUTES,
            &attrs,
            &mut status,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            FILE_DIRECTORY_FILE | FILE_OPEN_REPARSE_POINT,
        )
    };
    if code != 0 {
        return Err(invalid());
    }
    // SAFETY: NtOpenFile transferred a newly opened handle.
    checked(unsafe { File::from_raw_handle(raw) }, Some(true))
}

fn parents(path: &Path) -> io::Result<Vec<File>> {
    let mut chain = path
        .parent()
        .ok_or_else(invalid)?
        .ancestors()
        .collect::<Vec<_>>();
    chain.reverse();
    chain.into_iter().map(lock_ancestor).collect()
}

fn open(path: &Path, kind: Option<bool>, rights: u32) -> io::Result<File> {
    let path = local(path)?;
    let _parents = parents(&path)?;
    let f = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES | READ_CONTROL | rights)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)?;
    checked(f, kind)
}

pub fn file_id(file: &File) -> io::Result<FileId> {
    let mut id = FILE_ID_INFO::default();
    if unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileIdInfo,
            (&mut id as *mut FILE_ID_INFO).cast(),
            size_of::<FILE_ID_INFO>() as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok((id.VolumeSerialNumber, id.FileId.Identifier))
}

pub(super) fn path_id(path: &Path) -> io::Result<FileId> {
    file_id(&open(path, None, 0)?)
}

pub(crate) fn owned_file(path: &Path) -> io::Result<FileInfo> {
    let file = open(path, Some(false), 0)?;
    security::check(&file, true)?;
    Ok(FileInfo {
        id: file_id(&file)?,
        len: file.metadata()?.len(),
        private: true,
    })
}

pub(super) fn check_dir(path: &Path, private: bool) -> io::Result<()> {
    security::check(&open(path, Some(true), 0)?, private)
}

pub(super) fn set_private(path: &Path, dir: bool) -> io::Result<()> {
    security::restrict(&open(path, Some(dir), WRITE_DAC)?, dir)
}

pub(super) fn create_private_dir(path: &Path) -> io::Result<()> {
    let path = local(path)?;
    let _parents = parents(&path)?;
    security::create(true, |attrs| {
        if unsafe { CreateDirectoryW(wide(&path).as_ptr(), attrs) } == 0 {
            return Err(io::Error::last_os_error());
        }
        check_dir(&path, true)
    })
}

pub(super) fn create_private_dir_all(path: &Path) -> io::Result<()> {
    let path = local(path)?;
    let mut missing = Vec::new();
    for dir in path.ancestors() {
        match std::fs::symlink_metadata(dir) {
            Ok(_) => break,
            Err(e) if e.kind() == io::ErrorKind::NotFound => missing.push(dir),
            Err(e) => return Err(e),
        }
    }
    for dir in missing.into_iter().rev() {
        match create_private_dir(dir) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => check_dir(dir, true)?,
            other => other?,
        }
    }
    check_dir(&path, true)
}

pub(crate) fn open_owner(path: &Path) -> io::Result<File> {
    open_private_file(path)
}

pub(super) fn open_private_file(path: &Path) -> io::Result<File> {
    let f = open(path, Some(false), FILE_GENERIC_READ)?;
    security::check(&f, true)?;
    Ok(f)
}

pub(super) fn create_private_file(path: &Path) -> io::Result<File> {
    let path = local(path)?;
    let _parents = parents(&path)?;
    security::create(false, |attrs| {
        let raw = unsafe {
            CreateFileW(
                wide(&path).as_ptr(),
                FILE_GENERIC_READ | FILE_GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                attrs,
                CREATE_NEW,
                FILE_FLAG_OPEN_REPARSE_POINT,
                null_mut(),
            )
        };
        if raw == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        let file = checked(unsafe { File::from_raw_handle(raw) }, Some(false))?;
        security::check(&file, true)?;
        Ok(file)
    })
}

pub(super) fn publish_new(from: &Path, to: &Path) -> io::Result<()> {
    let from = local(from)?;
    let to = local(to)?;
    let _source = parents(&from)?;
    let _target = parents(&to)?;
    let stage = open(&from, Some(false), 0)?;
    security::check(&stage, true)?;
    // No COPY_ALLOWED, no REPLACE_EXISTING. Cross-volume and pre-existing
    // targets fail without exposing a partial SQLite or lock file.
    if unsafe {
        MoveFileExW(
            wide(&from).as_ptr(),
            wide(&to).as_ptr(),
            MOVEFILE_WRITE_THROUGH,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    if file_id(&stage)? != path_id(&to)? {
        return Err(invalid());
    }
    Ok(())
}

pub(super) fn replace(from: &Path, to: &Path) -> io::Result<()> {
    let from = local(from)?;
    let to = local(to)?;
    let _source = parents(&from)?;
    let _target = parents(&to)?;
    let stage = open(&from, Some(false), DELETE | FILE_GENERIC_WRITE)?;
    security::check(&stage, true)?;
    // Keep the previous owner's file locked right through replacement.
    // POSIX rename semantics allow that handle to remain open.
    let name = to.as_os_str().encode_wide().collect::<Vec<_>>();
    let size = size_of::<FILE_RENAME_INFO>() + name.len() * 2;
    let mut storage = vec![0usize; size.div_ceil(size_of::<usize>())];
    let info = storage.as_mut_ptr().cast::<FILE_RENAME_INFO>();
    // SAFETY: the allocation is aligned and sized for the trailing UTF-16
    // name, and remains live for the synchronous kernel call.
    let ok = unsafe {
        (*info).Anonymous.Flags = FILE_RENAME_REPLACE_IF_EXISTS | FILE_RENAME_POSIX_SEMANTICS;
        (*info).FileNameLength = (name.len() * 2) as u32;
        std::ptr::copy_nonoverlapping(
            name.as_ptr(),
            std::ptr::addr_of_mut!((*info).FileName).cast(),
            name.len(),
        );
        SetFileInformationByHandle(
            stage.as_raw_handle(),
            FileRenameInfoEx,
            info.cast(),
            size as u32,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    stage.sync_all()?;
    if file_id(&stage)? != path_id(&to)? {
        return Err(invalid());
    }
    Ok(())
}

pub(super) fn sync_dir(path: &Path) -> io::Result<()> {
    // Windows does not expose a portable, unprivileged directory fsync.
    // Stages use FlushFileBuffers before publication and write-through moves
    // or a flushed rename handle. Keep directory validation fail-closed.
    check_dir(path, true)
}
