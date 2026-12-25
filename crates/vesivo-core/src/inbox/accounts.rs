//! One client-owner writes one account at a time. Never publish an empty
//! messages.sqlite, and never replay a destructive user command at startup.
//! Only a request-bound record in client.sqlite can explain a temporary
//! difference between the client catalog and the account directories.
use super::*;
use rusqlite::OpenFlags;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::io::ErrorKind;
use store::{account_directory, invalid_store};
use uuid::Uuid;

const MARKER: &str = "accountChange.v1";
const MAIN: &str = "messages.sqlite";
type FileId = (u64, u64);

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    key: String,
    request: String,
    directory: FileId,
    file: FileId,
    action: Action,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
enum Action {
    Add { stage: Uuid },
    Erase,
}

impl Action {
    fn receipt(&self) -> (&'static str, String) {
        let (method, params) = match self {
            Self::Add { .. } => ("connection.confirmIdentity", json!({})),
            Self::Erase => ("data.eraseAll", json!({"confirm":"ERASE_ALL_LOCAL_DATA"})),
        };
        (method, digest(&json!({"method":method, "params":params})))
    }
}

fn file(path: &Path) -> Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_file() && m.nlink() == 1 && m.uid() == unsafe { libc::geteuid() } => {
            Ok(Some(m))
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        _ => Err(invalid_store()),
    }
}
fn same(m: &fs::Metadata, node: FileId) -> bool {
    (m.dev(), m.ino()) == node
}

fn sync(dir: &Path) -> Result<()> {
    fs::File::open(dir)?.sync_all()?;
    Ok(())
}

fn staging(root: &Path, id: Uuid) -> PathBuf {
    root.join(format!(".vesivo-new-account-{id}"))
}

fn setting(db: &Connection, key: &str) -> Result<V> {
    parse(
        &db.query_row("SELECT value FROM settings WHERE key=?", [key], |row| {
            row.get::<_, String>(0)
        })?,
    )
}

impl Change {
    fn record(
        db: &Connection,
        key: &str,
        dir: &Path,
        file: FileId,
        action: Action,
    ) -> Result<Self> {
        // The worker dispatches only one mutating request at a time. Require
        // the exact method and confirmation in its already durable receipt.
        if !db.is_autocommit() {
            return Err(invalid_store());
        }
        let (method, hash) = action.receipt();
        let request = db.query_row(
            "SELECT max(request_id) FROM requests WHERE method=? AND digest=? AND status='started' HAVING count(*)=1",
            params![method, hash],
            |row| row.get(0),
        )?;
        let m = fs::symlink_metadata(dir)?;
        let change = Self {
            key: key.into(),
            request,
            directory: (m.dev(), m.ino()),
            file,
            action,
        };
        db.execute(
            "INSERT INTO settings(key,value) VALUES (?,?)",
            params![MARKER, serde_json::to_string(&change)?],
        )?;
        Ok(change)
    }

    fn read(db: &Connection) -> Result<Option<Self>> {
        let raw = db
            .query_row("SELECT value FROM settings WHERE key=?", [MARKER], |row| {
                row.get::<_, String>(0)
            })
            .optional()?;
        let Some(raw) = raw else { return Ok(None) };
        let change: Self = serde_json::from_str(&raw)?;
        let (method, hash) = change.action.receipt();
        let receipted = db.exists(
            "SELECT 1 FROM requests WHERE request_id=? AND method=? AND digest=?
            AND status IN ('started','failed','interrupted')",
            params![change.request, method, hash],
        )?;
        if !receipted || !fingerprint(&json!(change.key)) || !stable_id(&json!(change.request)) {
            return Err(invalid_store());
        }
        let connection = setting(db, "connection")?;
        let existing = db
            .query_row(
                "SELECT binding_json FROM accounts WHERE account_key=?",
                [&change.key],
                |r| r.get::<_, String>(0),
            )
            .optional()?;
        match change.action {
            Action::Add { stage } => {
                let binding = &connection["pendingBinding"];
                if existing.is_some()
                    || stage.is_nil()
                    || connection["identityState"] != "awaiting_confirmation"
                    || binding_key(binding)? != change.key
                    || binding["configInstance"]
                        != crate::feishu::pending_instance(
                            &connection,
                            &setting(db, "configInstance")?,
                        )?
                {
                    return Err(invalid_store());
                }
            }
            Action::Erase => {
                if binding_key(&parse(&existing.ok_or_else(invalid_store)?)?)? != change.key
                    || setting(db, "paused")? != true
                    || !setting(db, "activeKey")?.is_null()
                    || connection["identityState"] != "unverified"
                    || connection["independentStorageAccepted"] != false
                {
                    return Err(invalid_store());
                }
            }
        }
        Ok(Some(change))
    }

    fn inspect(&self, root: &Path) -> Result<(bool, Option<PathBuf>)> {
        let dir = account_directory(root, &self.key, false)?;
        if !same(&fs::symlink_metadata(&dir)?, self.directory) {
            return Err(invalid_store());
        }
        let main = file(&dir.join(MAIN))?;
        if let Some(m) = main.as_ref() {
            if m.len() == 0 || !same(m, self.file) {
                return Err(invalid_store());
            }
        } else {
            for ext in ["-wal", "-shm", "-journal"] {
                if file(&dir.join(format!("{MAIN}{ext}")))?.is_some() {
                    return Err(invalid_store());
                }
            }
        }
        if let Action::Add { stage } = self.action {
            let temp = staging(root, stage);
            if let Some(m) = file(&temp)? {
                if main.is_some() || !same(&m, self.file) || m.mode() & 0o077 != 0 {
                    return Err(invalid_store());
                }
                return Ok((false, Some(temp)));
            }
        }
        Ok((main.is_some(), None))
    }

    fn finish(&self, db: &Connection, present: bool) -> Result<()> {
        match self.action {
            Action::Add { .. } if present => {
                let binding = &setting(db, "connection")?["pendingBinding"];
                if binding_key(binding)? != self.key {
                    return Err(invalid_store());
                }
                db.execute(
                    "INSERT INTO accounts VALUES (?,?)",
                    params![self.key, binding.to_string()],
                )?;
            }
            Action::Erase if !present => {
                if db.execute("DELETE FROM accounts WHERE account_key=?", [&self.key])? != 1 {
                    return Err(invalid_store());
                }
            }
            _ => {}
        }
        if db.execute("DELETE FROM settings WHERE key=?", [MARKER])? != 1 {
            return Err(invalid_store());
        }
        Ok(())
    }
}

/// Called by the host on its read-only client probe. An absent, emptied,
/// replaced or foreign account database remains an error in every other case.
pub fn reconcile_account_set(
    db: &Connection,
    data: &Path,
    expected: &mut BTreeSet<String>,
) -> Result<()> {
    if let Some(change) = Change::read(db)? {
        if change.inspect(data)?.0 {
            expected.insert(change.key);
        } else {
            expected.remove(&change.key);
        }
    }
    Ok(())
}

impl Service {
    pub(super) fn account_change_pending(&self) -> Result<bool> {
        Ok(self
            .db
            .exists("SELECT 1 FROM settings WHERE key=?", [MARKER])?)
    }

    /// Included in Service::open's outer transaction. New bindings still
    /// require the user's identity confirmation before becoming active.
    pub(super) fn recover_account_change(&mut self, source: &Path) -> Result<()> {
        let Some(change) = Change::read(&self.db)? else {
            return Ok(());
        };
        let (present, temp) = change.inspect(source)?;
        match change.action {
            Action::Add { .. } => {
                // A trial never touches the live stage. A real worker only
                // discards its UUID-bound, unpublished initialization file.
                if source == self.root
                    && let Some(temp) = temp
                {
                    fs::remove_file(temp)?;
                    sync(&self.root)?;
                }
            }
            Action::Erase => {
                self.connection["reason"] = json!(
                    "上次彻底清除中断，活动已暂停。仍存在的消息库已保留。请核对后重新确认清除。"
                );
                self.set("connection", &self.connection)?;
            }
        }
        change.finish(&self.db, present)
    }

    pub(crate) fn confirm_store(&mut self, key: &str, binding: &V) -> Result<()> {
        if self.inbox.stores.contains_key(key) {
            return Ok(());
        }
        if self
            .db
            .exists("SELECT 1 FROM accounts WHERE account_key=?", [key])?
        {
            return Err(invalid_store());
        }
        let dir = account_directory(&self.root, key, true)?;
        for name in [
            MAIN,
            "messages.sqlite-wal",
            "messages.sqlite-shm",
            "messages.sqlite-journal",
            "messages.sqlite.lock",
        ] {
            if file(&dir.join(name))?.is_some() {
                return Err(invalid_store());
            }
        }
        let stage = Uuid::new_v4();
        let temp = staging(&self.root, stage);
        let handle = fs::OpenOptions::new()
            .create_new(true)
            .mode(0o600)
            .write(true)
            .open(&temp)?;
        let info = handle.metadata()?;
        let change = Change::record(
            &self.db,
            key,
            &dir,
            (info.dev(), info.ino()),
            Action::Add { stage },
        )?;
        let result = (|| {
            // An unpublished file can be discarded. An in-memory journal keeps
            // any interrupted SQLite sidecars out of the account directory.
            let mut db = Connection::open_with_flags(
                &temp,
                OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
            )?;
            db.execute_batch("PRAGMA journal_mode=MEMORY; PRAGMA synchronous=FULL;")?;
            let tx = db.transaction()?;
            tx.execute_batch(store::SCHEMA)?;
            tx.execute(
                "INSERT INTO bindings VALUES (?,?)",
                params![key, binding.to_string()],
            )?;
            tx.pragma_update(None, "user_version", 1)?;
            tx.commit()?;
            drop(db);
            handle.sync_all()?;
            if !file(&temp)?.is_some_and(|m| same(&m, change.file)) {
                return Err(invalid_store());
            }
            crate::storage::publish_new(&temp, &dir.join(MAIN))?;
            sync(&dir)?;
            sync(&self.root)?;
            let store = Store::open(&self.root, key, binding, self.now())?;
            self.atomic(|| change.finish(&self.db, true))?;
            self.inbox.stores.insert(key.into(), store);
            Ok(())
        })();
        if result.is_err() {
            self.maintenance = true;
            return fail("storage", "未完成消息库初始化。请重新打开应用并核对账号。");
        }
        result
    }

    pub(super) fn erase_accounts(&mut self) -> Result<()> {
        // Authorize only the file currently being erased. A crash between
        // two accounts cannot authorize deletion of the next one on reboot.
        for key in self.inbox.stores.keys().cloned().collect::<BTreeSet<_>>() {
            let dir = account_directory(&self.root, &key, false)?;
            let path = dir.join(MAIN);
            let store = &self.inbox.stores[&key];
            let node = store.file_id;
            if !file(&path)?.is_some_and(|m| same(&m, node))
                || store
                    .db
                    .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| {
                        r.get::<_, i64>(0)
                    })?
                    != 0
            {
                return Err(invalid_store());
            }
            let change = Change::record(&self.db, &key, &dir, node, Action::Erase)?;
            self.inbox.stores.remove(&key);
            // The client owner is still held. Don't unlink the main file with
            // a live account lock, a nonempty journal, or an unknown sidecar.
            if file(&dir.join("messages.sqlite.lock"))?.is_some() {
                return Err(invalid_store());
            }
            for ext in ["-wal", "-journal", "-shm"] {
                let side = dir.join(format!("{MAIN}{ext}"));
                if let Some(m) = file(&side)? {
                    if ext != "-shm" && m.len() != 0 {
                        return Err(invalid_store());
                    }
                    fs::remove_file(side)?;
                }
            }
            if !file(&path)?.is_some_and(|m| same(&m, node)) {
                return Err(invalid_store());
            }
            fs::remove_file(path)?;
            sync(&dir)?;
            self.atomic(|| change.finish(&self.db, false))?;
            if let Err(e) = fs::remove_dir(&dir)
                && !matches!(e.kind(), ErrorKind::NotFound | ErrorKind::DirectoryNotEmpty)
            {
                return Err(e.into());
            }
        }
        Ok(())
    }
}
