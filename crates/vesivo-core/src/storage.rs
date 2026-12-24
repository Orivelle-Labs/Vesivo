use super::*;
use std::{
    fs,
    io::{Read, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
};

/// Compatible with the legacy O_EXCL pid/token protocol. A native
/// preflight reserves the same files through worker launch. The child
/// replaces each reservation with a live owner in one rename, so a legacy
/// executable never sees an unlocked path between the two processes.
pub struct Owner {
    path: PathBuf,
    token: String,
    node: (u64, u64),
}
fn conflict() -> Error {
    Error::new(
        "conflict",
        "数据目录正由另一个进程使用，或无法确认锁所有者。",
    )
}
fn node(m: &fs::Metadata) -> (u64, u64) {
    (m.dev(), m.ino())
}

/// Publish a fully written inode with the same exclusion guarantee as O_EXCL.
/// A hard link followed by unlink would leave two links after a crash, which
/// must be rejected by the lock validator.
pub(crate) fn publish_new(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::{ffi::CString, io, os::unix::ffi::OsStrExt};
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
impl Owner {
    pub fn acquire(path: PathBuf) -> Result<Self> {
        Self::claim(path, false)
    }
    pub fn reserve(path: PathBuf) -> Result<Self> {
        Self::claim(path, true)
    }
    fn existing(path: &Path) -> Result<(fs::File, V)> {
        let mut file = fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path)?;
        file.try_lock().map_err(|_| conflict())?;
        let meta = file.metadata()?;
        if !meta.is_file()
            || meta.uid() != unsafe { libc::geteuid() }
            || meta.nlink() != 1
            || meta.len() > 4096
            || node(&meta) != node(&fs::symlink_metadata(path)?)
        {
            return Err(conflict());
        }
        let mut raw = Vec::new();
        Read::by_ref(&mut file).take(4097).read_to_end(&mut raw)?;
        if raw.len() > 4096 {
            return Err(conflict());
        }
        Ok((file, serde_json::from_slice(&raw)?))
    }
    fn stage(destination: &Path, reserve: bool, previous: Option<&str>) -> Result<Self> {
        let path = destination.with_file_name(format!(".vesivo-lock-{}", uuid::Uuid::new_v4()));
        let mut f = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&path)?;
        let token = uuid::Uuid::new_v4().to_string();
        let node = node(&f.metadata()?);
        let mut body = json!({"pid":std::process::id(),"token":token});
        if reserve {
            body["handoff"] = json!(node)
        }
        if let Some(old) = previous {
            body["previousToken"] = json!(old)
        }
        if let Err(e) = f
            .write_all(body.to_string().as_bytes())
            .and_then(|_| f.sync_all())
        {
            if fs::symlink_metadata(&path).is_ok_and(|m| (m.dev(), m.ino()) == node) {
                let _ = fs::remove_file(&path);
            }
            return Err(e.into());
        }
        Ok(Self { path, token, node })
    }
    fn claim(path: PathBuf, reserve: bool) -> Result<Self> {
        if matches!(fs::symlink_metadata(&path), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
        {
            let mut new = Self::stage(&path, reserve, None)?;
            match publish_new(&new.path, &path) {
                Ok(()) => {
                    new.path = path;
                    return Ok(new);
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return Err(conflict()),
                Err(e) => return Err(e.into()),
            }
        }
        let (old, body) = Self::existing(&path)?;
        let pid = i32::try_from(n(&body["pid"]))
            .ok()
            .filter(|i| *i > 0)
            .ok_or_else(conflict)?;
        let token = s(&body["token"]);
        if token.is_empty() {
            return Err(conflict());
        }
        let meta = old.metadata()?;
        let transfer = !reserve
            && pid == unsafe { libc::getppid() }
            && pid > 1
            && meta.mode() & 0o077 == 0
            && body["handoff"] == json!(node(&meta))
            && uuid::Uuid::parse_str(token).is_ok();
        if !transfer
            && (unsafe { libc::kill(pid, 0) } == 0
                || std::io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH))
        {
            return Err(conflict());
        }
        let mut new = Self::stage(&path, reserve, transfer.then_some(token))?;
        // Other claimants lock the old inode too. Never replace a new
        // claimant or follow a link after a stale-owner check.
        if node(&meta) != node(&fs::symlink_metadata(&path)?)
            || meta.nlink() != old.metadata()?.nlink()
            || transfer && pid != unsafe { libc::getppid() }
        {
            return Err(conflict());
        }
        fs::rename(&new.path, &path)?;
        new.path = path;
        Ok(new)
    }
    /// Verify that all stores were adopted by the same live worker before
    /// the native shell confirms a migration or exposes business methods.
    pub fn successor(&self) -> Result<i32> {
        let (file, v) = Self::existing(&self.path)?;
        let pid = i32::try_from(n(&v["pid"]))
            .ok()
            .filter(|i| *i > 1)
            .ok_or_else(conflict)?;
        if v["previousToken"] != self.token
            || v["token"] == self.token
            || uuid::Uuid::parse_str(s(&v["token"])).is_err()
            || node(&file.metadata()?) == self.node
            || unsafe { libc::kill(pid, 0) } != 0
        {
            return Err(conflict());
        }
        Ok(pid)
    }
}
impl Drop for Owner {
    fn drop(&mut self) {
        if let Ok((file, v)) = Self::existing(&self.path)
            && v["token"] == self.token
            && file.metadata().is_ok_and(|m| node(&m) == self.node)
            && fs::symlink_metadata(&self.path).is_ok_and(|m| node(&m) == self.node)
        {
            let _ = fs::remove_file(&self.path);
        }
    }
}

#[cfg(test)]
mod owner_tests {
    use super::*;

    #[test]
    fn both_lock_names_are_published_complete_and_never_replace_a_racing_writer() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../.local/owner-tests")
            .join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(&root).unwrap();
        for name in ["client.owner", "messages.sqlite.lock"] {
            let path = root.join(name);
            let candidate = Owner::stage(&path, true, None).unwrap();
            let staging = candidate.path.clone();
            assert!(!path.exists());
            let (_, record) = Owner::existing(&staging).unwrap();
            assert_eq!(record["handoff"], json!(candidate.node));
            assert_eq!(record["token"], candidate.token);
            let winner = Owner::reserve(path.clone()).unwrap();
            assert_eq!(
                publish_new(&staging, &path).unwrap_err().kind(),
                std::io::ErrorKind::AlreadyExists
            );
            drop(candidate);
            assert!(!staging.exists());
            assert_eq!(Owner::existing(&path).unwrap().1["token"], winner.token);
            drop(winner);
            assert!(!path.exists());
            // An orphaned, incomplete private write cannot be mistaken for
            // a final lock, even when two claimants race on the next boot.
            fs::write(&staging, b"{").unwrap();
            let live = Owner::acquire(path.clone()).unwrap();
            assert!(Owner::reserve(path.clone()).is_err());
            drop(live);
            assert_eq!(fs::read(&staging).unwrap(), b"{");
        }
        fs::remove_dir_all(root).unwrap();
    }
}
impl Service {
    pub fn open(root: &Path, host: Arc<dyn Host>) -> Result<Self> {
        Self::open_at(root, root, host)
    }
    /// Native preflight alone constructs this private SQLite copy. Account
    /// journal inode checks must still use the original, locked data path.
    pub fn open_migration_trial(root: &Path, source: &Path, host: Arc<dyn Host>) -> Result<Self> {
        let scratch = root.parent().ok_or_else(|| safe_error("storage"))?;
        if scratch.parent() != Some(source.join("updates").as_path())
            || !scratch
                .file_name()
                .and_then(|s| s.to_str())
                .and_then(|s| s.strip_prefix(".takeover-check-"))
                .is_some_and(|s| uuid::Uuid::parse_str(s).is_ok_and(|id| id.to_string() == s))
            || root != scratch.join("trial")
            || root.canonicalize()? != root
            || fs::symlink_metadata(root)?.mode() & 0o077 != 0
            || fs::symlink_metadata(scratch)?.mode() & 0o077 != 0
        {
            return Err(safe_error("storage"));
        }
        Self::open_at(root, source, host)
    }
    fn open_at(root: &Path, source: &Path, host: Arc<dyn Host>) -> Result<Self> {
        if !root.is_absolute() {
            return Err(safe_error("storage"));
        }
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(root)?;
        if !fs::symlink_metadata(root)?.is_dir() {
            return Err(safe_error("storage"));
        }
        let owner = Owner::acquire(root.join("client.owner"))?;
        let path = root.join("client.sqlite");
        let db = Connection::open_with_flags(
            &path,
            rusqlite::OpenFlags::default() | rusqlite::OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        let version: i64 = db.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        if !(0..=2).contains(&version) {
            return fail("unsupported", "本机数据版本较新。");
        }
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
        db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA secure_delete=ON; PRAGMA foreign_keys=ON; PRAGMA busy_timeout=5000; BEGIN IMMEDIATE;")?;
        db.execute_batch(include_str!("client.sql"))?;
        db.execute_batch(
            "UPDATE runs SET status='interrupted',error_kind='process' WHERE status='running';
            UPDATE requests SET status='interrupted',error_kind='unknown' WHERE status='started';",
        )?;
        let mut x = Self {
            db,
            root: root.to_owned(),
            _owner: owner,
            connection: V::Null,
            ephemeral: V::Null,
            model: V::Null,
            preferences: V::Null,
            external_profile: json!({"profile":"vesivo-owned-v1","state":if host.profile_ready(){"ready"}else{"blocked"}}),
            config_instance: String::new(),
            profile_instance: String::new(),
            paused: true,
            sleeping: false,
            stopping: false,
            maintenance: false,
            epoch: 0,
            startup_handled: false,
            migrating_profile: false,
            initializing: true,
            inbox: Default::default(),
            feishu: Default::default(),
            diagnostics: Default::default(),
            agent: Default::default(),
            focus_alert: Cell::new(None),
            focus_version: RefCell::new(host.id()),
            memory_version: RefCell::new(host.id()),
            proposal_version: RefCell::new(host.id()),
            host,
        };
        x.config_instance = x.instance("configInstance")?;
        x.profile_instance = x.instance("externalProfileInstance")?;
        x.connection = x.get("connection", V::Null)?;
        x.preferences = x.get(
            "preferences",
            json!({"appearance":"system","defaultMarker":false}),
        )?;
        x.connection_init()?;
        let _ = x.restore_diagnostic();
        x.set("connection", &x.connection)?;
        x.paused = x.get("paused", json!(true))? != false;
        x.tools_init()?;
        x.agent_init()?;
        x.learning_init()?;
        x.focus_init()?;
        x.inbox_init(source)?;
        if x.migrating_profile {
            x.revoke_all(None)?;
            x.agent_clear(false)?;
            x.db.execute_batch("UPDATE permissions SET permission_json=json_set(permission_json,
            '$.selected',json('false'),'$.paused',json('true'),'$.decision','revoked','$.revision',COALESCE(json_extract(permission_json,'$.revision'),0)+1,
            '$.actions',json('{\"read_context\":false,\"search_documents\":false,\"reply\":false,\"create_tasks\":false}'));")?;
        }
        x.snapshot()?;
        x.db.execute_batch("COMMIT")?;
        x.initializing = false;
        Ok(x)
    }
    pub(crate) fn instance(&self, key: &str) -> Result<String> {
        let v = self.get(key, V::Null)?;
        if v.is_null() {
            let id = self.id();
            self.set(key, &json!(id))?;
            return Ok(id);
        }
        if s(&v).is_empty() {
            return Err(safe_error("storage"));
        }
        Ok(s(&v).to_owned())
    }
    pub(crate) fn setting(&self, table: &str, key: &str, fallback: V) -> Result<V> {
        let text: Option<String> = self
            .db
            .query_row(
                &format!("SELECT value FROM {table} WHERE key=?"),
                [key],
                |r| r.get(0),
            )
            .optional()?;
        text.as_deref().map(parse).unwrap_or(Ok(fallback))
    }
    pub(crate) fn put_setting(&self, table: &str, key: &str, v: &V) -> Result<()> {
        self.db.execute(&format!("INSERT INTO {table} VALUES (?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value"),params![key,v.to_string()])?;
        Ok(())
    }
    pub(crate) fn get(&self, key: &str, fallback: V) -> Result<V> {
        self.setting("settings", key, fallback)
    }
    pub(crate) fn set(&self, key: &str, v: &V) -> Result<()> {
        self.put_setting("settings", key, v)
    }
    pub(crate) fn aget(&self, key: &str, fallback: V) -> Result<V> {
        let mut v = self.setting("agent_settings", key, fallback)?;
        if key.starts_with("defaultPolicy:")
            && let Some(obj) = v.as_object_mut()
        {
            obj.remove("budget");
        }
        Ok(v)
    }
    pub(crate) fn aset(&self, key: &str, v: &V) -> Result<()> {
        self.put_setting("agent_settings", key, v)
    }
    pub(crate) fn active_key(&self) -> Result<String> {
        Ok(s(&self.get("activeKey", V::Null)?).to_owned())
    }
    pub(crate) fn binding(&self) -> Result<V> {
        let key = self.active_key()?;
        if key.is_empty() {
            return Ok(V::Null);
        }
        let b = parse(&self.db.query_row(
            "SELECT binding_json FROM accounts WHERE account_key=?",
            [&key],
            |r| r.get::<_, String>(0),
        )?)?;
        if binding_key(&b)? != key {
            return Err(safe_error("storage"));
        }
        Ok(b)
    }
    pub fn revision(&self) -> Result<i64> {
        self.get("revision", json!(0))?
            .as_i64()
            .filter(|n| (0..9_007_199_254_740_991).contains(n))
            .ok_or_else(|| safe_error("storage"))
    }
    pub(crate) fn bump(&self) -> Result<()> {
        self.set("revision", &json!(self.revision()? + 1))
    }
    pub(crate) fn atomic<T>(&self, f: impl FnOnce() -> Result<T>) -> Result<T> {
        self.db.execute_batch("SAVEPOINT vesivo_effect")?;
        match f() {
            Ok(v) => {
                self.db.execute_batch("RELEASE vesivo_effect")?;
                Ok(v)
            }
            Err(e) => {
                self.db
                    .execute_batch("ROLLBACK TO vesivo_effect; RELEASE vesivo_effect")?;
                Err(e)
            }
        }
    }
}
