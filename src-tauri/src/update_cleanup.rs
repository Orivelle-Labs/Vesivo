//! A cleanup receipt outlives both trees and the legacy pending link. It can
//! finish a disposal, never initiate an exchange or restore a database.
use super::*;
use serde::de::DeserializeOwned;

type Node = (u64, u64);

fn node(path: &Path) -> NativeResult<Node> {
    let m = io(path.symlink_metadata())?;
    valid(m.is_dir() && io(path.canonicalize())? == path)?;
    Ok((m.dev(), m.ino()))
}

fn cached_archive(root: &Path) -> NativeResult<Option<Node>> {
    let path = root.join("update.tar.gz");
    if !exists(&path)? {
        return Ok(None);
    }
    let m = io(path.symlink_metadata())?;
    valid(m.is_file() && m.nlink() == 1 && m.uid() == unsafe { libc::geteuid() })?;
    Ok(Some((m.dev(), m.ino())))
}

pub(super) fn sync(path: &Path) -> NativeResult<()> {
    io(io(fs::File::open(path))?.sync_all())
}

pub(super) fn exists(path: &Path) -> NativeResult<bool> {
    match path.symlink_metadata() {
        Ok(m) => {
            valid(!m.file_type().is_symlink())?;
            Ok(true)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(_) => Err(error(STORAGE)),
    }
}

pub(super) fn read<T: DeserializeOwned + Serialize>(path: &Path, links: u64) -> NativeResult<T> {
    let m = io(path.symlink_metadata())?;
    valid(
        m.is_file()
            && m.nlink() == links
            && m.len() < 4096
            && m.uid() == unsafe { libc::geteuid() },
    )?;
    let bytes = io(fs::read(path))?;
    let value: T = serde_json::from_slice(&bytes).map_err(|_| error(RECOVERY))?;
    valid(serde_json::to_vec(&value).map_err(|_| error(RECOVERY))? == bytes)?;
    Ok(value)
}

pub(super) fn write(path: &Path, value: &impl Serialize) -> NativeResult<()> {
    let mut file = io(fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path))?;
    serde_json::to_writer(&mut file, value).map_err(|_| error(STORAGE))?;
    io(file.sync_all())
}

fn snapshot(name: &str) -> bool {
    let name = ["-wal", "-shm", "-journal"]
        .iter()
        .find_map(|s| name.strip_suffix(s))
        .unwrap_or(name);
    name.strip_suffix(".sqlite").is_some_and(|id| {
        matches!(id, "native" | "client")
            || id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit())
    })
}

fn check_backup(dir: &Path) -> NativeResult<Vec<PathBuf>> {
    let mut copies = Vec::new();
    for item in io(fs::read_dir(dir))? {
        let entry = io(item)?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| error(RECOVERY))?;
        let m = io(entry.metadata())?;
        valid(
            m.is_file()
                && m.uid() == unsafe { libc::geteuid() }
                && (name == PENDING || m.nlink() == 1),
        )?;
        if snapshot(&name) {
            copies.push(entry.path());
        } else {
            valid(
                matches!(name.as_str(), PENDING | "starting" | "confirmed")
                    || ["confirm-", "cleanup-"].iter().any(|prefix| {
                        name.strip_prefix(prefix)
                            .is_some_and(|id| uuid::Uuid::parse_str(id).is_ok())
                    }),
            )?;
        }
    }
    Ok(copies)
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Cleanup {
    tx: Transaction,
    applied: bool,
    root: Node,
    backup: Node,
    sibling: Node,
    archive: Option<Node>,
}

impl Activation {
    // The hard links identify the backup, including on upgrades from
    // version 1.0.0, which has no knowledge of the cleanup receipt.
    pub(super) fn check_pair(&self, applied: bool) -> NativeResult<()> {
        let tx = &self.tx;
        valid(!tx.id.is_nil() && tx.original != tx.replacement)?;
        let sibling = tx.sibling(&self.app);
        let backup = tx.backup(&self.root);
        valid(exists(&sibling)? && exists(&backup)?)?;
        private_dir(&sibling)?;
        private_dir(&backup)?;
        let pending = self.root.join(PENDING);
        valid(read::<Transaction>(&pending, 2)? == *tx)?;
        let a = io(pending.symlink_metadata())?;
        let b = io(backup.join(PENDING).symlink_metadata())?;
        valid((a.dev(), a.ino()) == (b.dev(), b.ino()))?;
        let (live, other) = tx.pair(applied);
        let device = node(&sibling)?.0;
        valid(node(&self.app)? == (device, live) && node(&sibling.join(NAME))? == (device, other))
    }

    pub(super) fn clear_legacy_snapshots(&self) -> NativeResult<()> {
        valid(!exists(&self.root.join("takeover.json"))?)?;
        let backup = self.tx.backup(&self.root);
        for path in check_backup(&backup)? {
            io(fs::remove_file(path))?;
        }
        sync(&backup)
    }

    pub(super) fn retire(&self, applied: bool) -> NativeResult<()> {
        self.prepare_cleanup(applied)?;
        resume(
            &self.root,
            &self.app,
            if applied { &self.tx.to } else { &self.tx.from },
        )
    }

    fn prepare_cleanup(&self, applied: bool) -> NativeResult<()> {
        self.check_pair(applied)?;
        valid(self.confirmed()? == applied)?;
        valid(applied || !exists(&self.root.join("takeover.json"))?)?;
        let backup = self.tx.backup(&self.root);
        let receipt = Cleanup {
            tx: self.tx.clone(),
            applied,
            root: node(&self.root)?,
            backup: node(&backup)?,
            sibling: node(&self.tx.sibling(&self.app))?,
            archive: if applied {
                cached_archive(&self.root)?
            } else {
                None
            },
        };
        let tmp = backup.join(format!("cleanup-{}", uuid::Uuid::new_v4()));
        write(&tmp, &receipt)?;
        rename_with(&tmp, &self.root.join(CLEANUP), libc::RENAME_EXCL)?;
        sync(&self.root)
    }
}

impl Transaction {
    fn pair(&self, applied: bool) -> (u64, u64) {
        if applied {
            (self.replacement, self.original)
        } else {
            (self.original, self.replacement)
        }
    }
}

pub(super) fn resume(root: &Path, app: &Path, current: &str) -> NativeResult<()> {
    let marker = root.join(CLEANUP);
    let receipt: Cleanup = read(&marker, 1)?;
    let tx = &receipt.tx;
    permitted_hop(&tx.from, &tx.to)?;
    let (live, other) = tx.pair(receipt.applied);
    valid(
        !tx.id.is_nil()
            && live != other
            && current == if receipt.applied { &tx.to } else { &tx.from }
            && node(root)? == receipt.root
            && node(app)? == (receipt.sibling.0, live),
    )?;
    let sibling = tx.sibling(app);
    let backup = tx.backup(root);
    let pending = root.join(PENDING);
    // Validate every surviving path before removing anything. A replacement,
    // symlink or foreign entry must never be swept based on the name alone.
    let has_backup = exists(&backup)?;
    let has_sibling = exists(&sibling)?;
    let has_pending = exists(&pending)?;
    valid(receipt.applied || !exists(&root.join("takeover.json"))?)?;
    if has_backup {
        private_dir(&backup)?;
        valid(node(&backup)? == receipt.backup)?;
        check_backup(&backup)?;
        if !has_pending && exists(&backup.join(PENDING))? {
            valid(read::<Transaction>(&backup.join(PENDING), 1)? == *tx)?;
        }
        let confirmed = backup.join("confirmed");
        if exists(&confirmed)? {
            valid(receipt.applied && read::<Transaction>(&confirmed, 1)? == *tx)?;
        }
    }
    if has_sibling {
        private_dir(&sibling)?;
        valid(node(&sibling)? == receipt.sibling)?;
        for entry in io(fs::read_dir(&sibling))? {
            let entry = io(entry)?;
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| error(RECOVERY))?;
            if name == NAME {
                valid(node(&entry.path())? == (receipt.sibling.0, other))?;
            } else {
                // codesign may be interrupted after extracting the leaf.
                let m = io(entry.metadata())?;
                valid(
                    m.is_file()
                        && m.nlink() == 1
                        && name
                            .strip_suffix('0')
                            .is_some_and(|id| uuid::Uuid::parse_str(id).is_ok()),
                )?;
            }
        }
    }
    if has_pending {
        let a = Activation {
            root: root.to_owned(),
            app: app.to_owned(),
            tx: tx.clone(),
        };
        a.check_pair(receipt.applied)?;
        valid(a.confirmed()? == receipt.applied)?;
        io(fs::remove_file(pending))?;
        sync(root)?;
    }
    if has_backup {
        io(fs::remove_dir_all(backup))?;
    }
    if has_sibling {
        io(fs::remove_dir_all(sibling))?;
    }
    sync(app.parent().ok_or_else(|| error(STORAGE))?)?;
    if receipt.applied && receipt.archive.is_some() && cached_archive(root)? == receipt.archive {
        io(fs::remove_file(root.join("update.tar.gz")))?;
    }
    sync(root)?;
    io(fs::remove_file(marker))?;
    sync(root)
}

#[cfg(test)]
#[path = "update_cleanup_tests.rs"]
mod tests;
