//! The only removable paths are this closed inventory, under a machine-owned
//! directory. The service and desktop data are never children of this tree.
use super::{Install, denied, security::check_image};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read},
    os::windows::fs::OpenOptionsExt,
    path::Path,
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_FLAG_DELETE_ON_CLOSE, FILE_FLAG_OPEN_REPARSE_POINT,
};

const HOST: &str = "Vesivo.exe";
const DIRS: [&str; 4] = [
    "resources",
    "resources/cli",
    "resources/worker",
    "resources/licenses",
];
pub(super) const FILES: [&str; 9] = [
    HOST,
    "LICENSE",
    "THIRD-PARTY-NOTICES.txt",
    "resources/manifest.json",
    "resources/cli/lark-cli.exe",
    "resources/worker/vesivo-worker.exe",
    "resources/licenses/lark-cli-LICENSE",
    "resources/licenses/lucide-LICENSE",
    "Uninstall.exe",
];

pub(super) fn exists(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

fn digest(file: &Path) -> io::Result<String> {
    let file = File::open(file)?;
    let n = file.metadata()?.len();
    if n == 0 || n > 512 * 1024 * 1024 {
        return Err(denied());
    }
    let mut hash = Sha256::new();
    if io::copy(&mut file.take(n + 1), &mut hash)? != n {
        return Err(denied());
    }
    Ok(format!("{:x}", hash.finalize()))
}

// Always check directories from the top down. Never traverse an unexpected
// entry, even when finishing an interrupted uninstall.
fn inventory(root: &Path) -> io::Result<()> {
    for dir in std::iter::once("").chain(DIRS) {
        let path = if dir.is_empty() {
            root.to_owned()
        } else {
            root.join(dir)
        };
        if !exists(&path)? {
            continue;
        }
        check_image(&path, true)?;
        for item in fs::read_dir(path)? {
            let item = item?;
            let leaf = item.file_name().into_string().map_err(|_| denied())?;
            let name = if dir.is_empty() {
                leaf
            } else {
                format!("{dir}/{leaf}")
            };
            let folder = DIRS.contains(&name.as_str());
            if !folder && !FILES.contains(&name.as_str()) {
                return Err(denied());
            }
            check_image(&item.path(), folder)?;
        }
    }
    Ok(())
}

pub(super) fn staged(stage: &Path) -> io::Result<Install> {
    let root = stage.join("app");
    inventory(&root)?;
    let file = stage.join("payload.json");
    check_image(&file, false)?;
    if file.metadata()?.len() > 4096 {
        return Err(denied());
    }
    let mut record: Install = serde_json::from_slice(&fs::read(file)?)?;
    if record.label() != env!("CARGO_PKG_VERSION") || !record.hashes[FILES.len() - 1].is_empty() {
        return Err(denied());
    }
    // NSIS materializes its embedded uninstaller at installation time.
    record.hashes[FILES.len() - 1] = digest(&root.join("Uninstall.exe"))?;
    if !hashes_match(&root, &record)? {
        return Err(denied());
    }
    Ok(record)
}

// Missing or damaged known files allow repair. Untrusted ownership, links,
// unknown entries and I/O failures are not evidence of a damaged product.
pub(super) fn intact(root: &Path, installed: &Install) -> io::Result<bool> {
    inventory(root)?;
    hashes_match(root, installed)
}

fn hashes_match(root: &Path, installed: &Install) -> io::Result<bool> {
    for (name, expected) in FILES.iter().zip(&installed.hashes) {
        let path = root.join(name);
        if !exists(&path)?
            || !(1..=512 * 1024 * 1024).contains(&path.metadata()?.len())
            || &digest(&path)? != expected
        {
            return Ok(false);
        }
    }
    Ok(true)
}

// A new instance checks this protected sibling before opening storage.
// The separate administrative lock serializes concurrent installers.
pub(super) fn admission() -> io::Result<File> {
    let path = vesivo_core::platform::installation_lock()?;
    OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .share_mode(0)
        .custom_flags(FILE_FLAG_DELETE_ON_CLOSE | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
}

// A mapped executable cannot be opened for writing. Release the probe
// immediately: NTFS rejects renaming a directory while a file below it has
// open handles, including a handle opened with delete sharing.
pub(super) fn idle(root: &Path) -> io::Result<()> {
    if exists(root)? {
        inventory(root)?;
        let exe = root.join(HOST);
        if exists(&exe)? {
            drop(
                OpenOptions::new()
                    .write(true)
                    .share_mode(0)
                    .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
                    .open(exe)?,
            );
        }
    }
    Ok(())
}

// A repair may replace missing or corrupt known files. Unknown files, writable
// directories, links and reparse points stop even a repair or uninstall.
pub(super) fn remove(root: &Path) -> io::Result<()> {
    if !exists(root)? {
        return Ok(());
    }
    inventory(root)?;
    for name in FILES {
        let path = root.join(name);
        if exists(&path)? {
            fs::remove_file(path)?;
        }
    }
    for dir in DIRS.into_iter().rev() {
        let path = root.join(dir);
        if exists(&path)? {
            fs::remove_dir(path)?;
        }
    }
    fs::remove_dir(root)
}
