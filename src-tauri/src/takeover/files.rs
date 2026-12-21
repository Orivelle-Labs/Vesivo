//! No SQLite handle is opened on a live preflight database with a WAL.
//! The main file and WAL move together to a private directory, where
//! SQLite can reconstruct its own shared-memory index without touching user data.
use super::*;
use rusqlite::OpenFlags;
use std::{
    ffi::CString,
    io::{ErrorKind, Read, Write},
    os::unix::{
        ffi::OsStrExt,
        fs::{DirBuilderExt, OpenOptionsExt},
    },
};

pub(super) fn metadata(path: &Path) -> NativeResult<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.uid() == unsafe { libc::geteuid() } && !meta.file_type().is_symlink() => {
            Ok(Some(meta))
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        _ => Err(invalid()),
    }
}

pub(super) fn directory(path: &Path, create: bool) -> NativeResult<()> {
    if create && metadata(path)?.is_none() {
        io(fs::DirBuilder::new().mode(0o700).create(path))?;
        sync(path.parent().ok_or_else(invalid)?)?;
    }
    valid(metadata(path)?.is_some_and(|m| m.is_dir()) && io(path.canonicalize())? == path)
}

pub(super) fn db_file(path: &Path) -> NativeResult<Option<fs::Metadata>> {
    let m = metadata(path)?;
    valid(m.as_ref().is_none_or(|m| m.is_file() && m.nlink() == 1))?;
    Ok(m)
}

pub(super) fn read(path: &Path, max: u64) -> NativeResult<Vec<u8>> {
    valid(db_file(path)?.is_some_and(|m| m.len() <= max))?;
    io(fs::read(path))
}

pub(super) fn sync(path: &Path) -> NativeResult<()> {
    io(io(fs::File::open(path))?.sync_all())
}

pub(super) fn create(path: &Path) -> NativeResult<fs::File> {
    io(fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(path))
}

pub(super) fn publish(path: &Path, bytes: &[u8]) -> NativeResult<()> {
    let parent = path.parent().ok_or_else(invalid)?;
    let tmp = parent.join(format!(".takeover-write-{}", Uuid::new_v4()));
    let mut file = create(&tmp)?;
    io(file.write_all(bytes))?;
    io(file.sync_all())?;
    io(fs::rename(&tmp, path))?;
    sync(parent)
}

pub(super) fn database(data: &Path, id: &str) -> NativeResult<PathBuf> {
    if matches!(id, "client" | "native") {
        return Ok(data.join(format!("{id}.sqlite")));
    }
    valid(account_id(id))?;
    Ok(data.join("accounts").join(id).join("messages.sqlite"))
}
pub(super) fn account_id(id: &str) -> bool {
    id.len() == 64
        && id
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

pub(super) fn suffix(path: &Path, extra: &str) -> PathBuf {
    let mut p = path.as_os_str().to_os_string();
    p.push(extra);
    PathBuf::from(p)
}

// F_GETLK checks other processes without taking SQLite locks or writing the
// main database. The legacy pid files guard our own worker as well.
fn unowned_file(path: &Path) -> NativeResult<()> {
    let file = io(fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path))?;
    use std::os::fd::AsRawFd;
    // SAFETY: all-zero initializes the POSIX flock fields. SEEK_SET, length
    // zero covers all byte ranges, including the WAL shared memory locks.
    let mut query: libc::flock = unsafe { std::mem::zeroed() };
    query.l_type = libc::F_WRLCK as _;
    query.l_whence = libc::SEEK_SET as _;
    if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETLK, &mut query) } < 0
        || query.l_type != libc::F_UNLCK as i16
    {
        return Err(busy());
    }
    Ok(())
}

fn copy_private(source: &Path, destination: &Path) -> NativeResult<()> {
    let info = db_file(source)?.ok_or_else(invalid)?;
    let mut src = io(fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(source))?;
    valid(io(src.metadata())?.ino() == info.ino())?;
    let mut out = create(destination)?;
    valid(io(std::io::copy(&mut src, &mut out))? == info.len())?;
    io(out.sync_all())?;
    let after = io(src.metadata())?;
    valid(
        info.len() == after.len()
            && info.mtime() == after.mtime()
            && info.mtime_nsec() == after.mtime_nsec(),
    )
}

pub(super) fn copy_database(src: &Connection, dst: &Path) -> NativeResult<()> {
    create(dst)?;
    sql(src.backup("main", dst, None))?;
    sync(dst)
}

pub(super) fn readonly(path: &Path) -> NativeResult<Connection> {
    valid(db_file(path)?.is_some_and(|m| m.len() > 0))?;
    sql(Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    ))
}

// For a closed main file with no WAL, immutable avoids creating a journal,
// -shm, or -wal. It must never be used to ignore a nonempty WAL.
fn immutable(path: &Path) -> NativeResult<Connection> {
    let mut url = url::Url::from_file_path(path).map_err(|_| invalid())?;
    url.set_query(Some("immutable=1"));
    sql(Connection::open_with_flags(
        url.as_str(),
        OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_URI
            | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    ))
}

pub(super) struct Work(pub PathBuf);
impl Work {
    pub(super) fn new(root: &Path) -> NativeResult<Self> {
        let path = root.join(format!(".takeover-check-{}", Uuid::new_v4()));
        io(fs::DirBuilder::new().mode(0o700).create(&path))?;
        let work = Self(path);
        let stamp = (
            Node::from(&io(root.metadata())?),
            Node::from(&io(work.0.metadata())?),
        );
        // Publish the stamp before creating any scratch copies. A crash
        // during the write leaves an unclaimed directory with no database.
        publish(
            &work.0.join("scratch-owner.json"),
            &serde_json::to_vec(&stamp).map_err(|_| storage())?,
        )?;
        Ok(work)
    }
    // A kill before publishing the backup can leave private copies. Remove
    // only our own UUID directories with both original inode stamps intact.
    fn reap(parent: &Path, path: &Path) -> NativeResult<()> {
        let Some(uuid) = path
            .file_name()
            .and_then(|s| s.to_str())
            .and_then(|s| s.strip_prefix(".takeover-check-"))
            .and_then(|s| Uuid::parse_str(s).ok())
        else {
            return Ok(());
        };
        valid(path == parent.join(format!(".takeover-check-{uuid}")))?;
        directory(path, false)?;
        let marker = path.join("scratch-owner.json");
        if db_file(&marker)?.is_none() {
            return Ok(());
        }
        let stamp: (Node, Node) = match serde_json::from_slice(&read(&marker, 1024)?) {
            Ok(stamp) => stamp,
            // Earlier builds could die halfway through this first write.
            // Leave a lone incomplete stamp untouched. Never infer ownership
            // of a directory containing other files from malformed metadata.
            Err(e) if e.is_eof() => {
                for child in io(fs::read_dir(path))? {
                    valid(io(child)?.path() == marker)?;
                }
                return Ok(());
            }
            Err(_) => return Err(invalid()),
        };
        valid(
            stamp
                == (
                    Node::from(&io(parent.metadata())?),
                    Node::from(&io(path.metadata())?),
                ),
        )?;
        io(fs::remove_dir_all(path))?;
        sync(parent)
    }
}
impl Drop for Work {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(super) fn check_budget(available: u64, bytes: u64, replicas: u64) -> NativeResult<()> {
    // The downloaded archive, retained application, updater backup and
    // extracted target already occupy disk at this point. Budget *additional*
    // space for WAL copies, backup, trial and SQLite commit or restore.
    if bytes
        .checked_mul(replicas)
        .and_then(|n| n.checked_add(8 * 1024 * 1024))
        .is_none_or(|needed| needed > available)
    {
        return Err(NativeError::new(
            "storage",
            "本机可用空间不足，无法安全备份并接管数据。请腾出空间后重试。",
        ));
    }
    Ok(())
}
pub(super) fn available(path: &Path) -> NativeResult<u64> {
    let c = CString::new(path.as_os_str().as_bytes()).map_err(|_| invalid())?;
    let mut stat = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: statvfs initializes the output on success and the path is a
    // live NUL-terminated string.
    if unsafe { libc::statvfs(c.as_ptr(), stat.as_mut_ptr()) } != 0 {
        return Err(storage());
    }
    let stat = unsafe { stat.assume_init() };
    Ok((stat.f_bavail as u64).saturating_mul(stat.f_frsize as u64))
}

pub(super) struct Inputs {
    pub(super) accounts: BTreeSet<String>,
    pub(super) files: BTreeMap<String, Node>,
    pub(super) traces: bool,
    pub(super) scratch: Work,
    pub(super) locks: Vec<vesivo_core::Owner>,
    size: u64,
}
impl Inputs {
    pub(super) fn inspect(data: &Path) -> NativeResult<Self> {
        directory(data, false)?;
        let owner = data.join("client.owner");
        db_file(&owner)?;
        let mut locks = vec![vesivo_core::Owner::reserve(owner).map_err(|_| busy())?];
        // A successfully reclaimed reservation can be the sole remnant of
        // a first launch interrupted before the journal was created.
        let mut traces = false;
        let mut accounts = BTreeSet::new();
        let account_dir = data.join("accounts");
        if metadata(&account_dir)?.is_some() {
            traces = true;
            directory(&account_dir, false)?;
            for item in io(fs::read_dir(&account_dir))? {
                let entry = io(item)?;
                let id = entry.file_name().into_string().map_err(|_| invalid())?;
                if id == ".DS_Store" {
                    continue;
                }
                valid(account_id(&id))?;
                directory(&entry.path(), false)?;
                let lock = entry.path().join("messages.sqlite.lock");
                let mut empty = true;
                for child in io(fs::read_dir(entry.path()))? {
                    let child = io(child)?;
                    let path = child.path();
                    if child.file_name() == ".DS_Store" || path == lock {
                        db_file(&path)?;
                        continue;
                    }
                    let name = child.file_name();
                    if let Some(id) = name.to_str().and_then(|s| s.strip_prefix(".vesivo-lock-"))
                        && Uuid::parse_str(id).is_ok_and(|u| u.to_string() == id)
                    {
                        valid(
                            db_file(&path)?
                                .is_some_and(|m| m.mode() & 0o077 == 0 && m.len() <= 4096),
                        )?;
                        continue;
                    }
                    empty = false;
                    break;
                }
                if empty {
                    // Only reclaim a verifiably stale lock. The client
                    // catalog still has to account for any missing database.
                    if db_file(&lock)?.is_some() {
                        drop(vesivo_core::Owner::reserve(lock).map_err(|_| busy())?);
                    }
                    continue;
                }
                db_file(&lock)?;
                locks.push(vesivo_core::Owner::reserve(lock).map_err(|_| busy())?);
                accounts.insert(id);
            }
        }
        // Check the same directory restrictions as external_runtime without
        // creating an identity, reading any secret or entering the shared CLI.
        for name in [
            "external",
            "external/v1",
            "external/v1/feishu",
            "external/v1/worker",
        ] {
            let path = data.join(name);
            if let Some(entry) = metadata(&path)? {
                traces = true;
                directory(&path, false)?;
                valid(entry.mode() & 0o777 == 0o700)?;
                if name.starts_with("external/v1/") {
                    crate::external_runtime::validate_tree(&path, &mut 0)?;
                }
            }
        }
        for name in ["lark-config", "codex", crate::model::api_vault::DIRECTORY] {
            traces |= metadata(&data.join(name))?.is_some();
        }
        // A killed process must never leave the native model database under
        // a directory readable by a future worker. Updates are sandbox-denied.
        let updates = data.join("updates");
        directory(&updates, true)?;
        for item in io(fs::read_dir(&updates))? {
            let entry = io(item)?;
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with("backup-")
                || name.starts_with("takeover-")
                || matches!(
                    &*name,
                    "pending.json" | "registration.json" | "takeover.json"
                )
            {
                traces = true;
            }
            Work::reap(&updates, &entry.path())?;
        }
        let mut files = BTreeMap::new();
        let mut size = 0u64;
        for id in ["native", "client"]
            .into_iter()
            .chain(accounts.iter().map(String::as_str))
        {
            let path = database(data, id)?;
            let m = db_file(&path)?;
            if let Some(meta) = &m {
                unowned_file(&path)?;
                if meta.len() == 0 {
                    // Empty files are recoverable only if this exact directory
                    // was known empty before an interrupted first launch.
                    let log = Journal::read(data)?.ok_or_else(missing)?;
                    valid(log.may_initialize(id))?;
                    for suffix_name in ["-wal", "-shm", "-journal"] {
                        valid(db_file(&suffix(&path, suffix_name))?.is_none())?;
                    }
                    traces = true;
                    continue;
                }
                size = size.saturating_add(meta.len());
                files.insert(id.to_owned(), Node::from(meta));
            } else if account_id(id) {
                return Err(missing());
            }
            for extra in ["-wal", "-shm", "-journal"] {
                let side = suffix(&path, extra);
                if let Some(meta) = db_file(&side)? {
                    if m.is_none() {
                        return Err(missing());
                    }
                    unowned_file(&side)?;
                    size = size.saturating_add(meta.len());
                }
            }
        }
        let work = Work::new(&updates)?;
        Ok(Self {
            accounts,
            files,
            traces,
            scratch: work,
            locks,
            size,
        })
    }
    pub(super) fn budget(&self) -> NativeResult<()> {
        check_budget(available(&self.scratch.0)?, self.size, 4)
    }
    pub(super) fn probe(&self, data: &Path, id: &str) -> NativeResult<Connection> {
        let src = database(data, id)?;
        let node = self.files.get(id).ok_or_else(missing)?;
        valid(&Node::from(&db_file(&src)?.ok_or_else(missing)?) == node)?;
        let wal = suffix(&src, "-wal");
        let journal = suffix(&src, "-journal");
        let has_wal = db_file(&wal)?.is_some_and(|m| m.len() > 0);
        let has_journal = db_file(&journal)?.is_some_and(|m| m.len() > 0);
        valid(!has_wal || !has_journal)?;
        if !has_wal && !has_journal {
            return immutable(&src);
        }
        let copy = self.scratch.0.join(format!("{id}.sqlite"));
        if db_file(&copy)?.is_none() {
            check_budget(available(&self.scratch.0)?, self.size, 1)?;
            copy_private(&src, &copy)?;
            if has_wal {
                let side = suffix(&copy, "-wal");
                copy_private(&wal, &side)?;
                let mut header = [0u8; 32];
                io(io(fs::File::open(&side))?.read_exact(&mut header))?;
                valid(matches!(&header[..4], [0x37, 0x7f, 0x06, 0x82 | 0x83]))?;
            } else {
                // Let SQLite recover interrupted native transactions only on
                // the copy. A live lock, conflicting WAL or bad seal blocks it.
                copy_private(&journal, &suffix(&copy, "-journal"))?;
            }
        }
        // A copy's SQLite connection may create its own shared memory or
        // checkpoint its own WAL. Neither operation can modify the source.
        sql(Connection::open_with_flags(
            copy,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        ))
    }
}
