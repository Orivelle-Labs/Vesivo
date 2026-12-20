//! Versioned data handover, independent of both the v4/v5 resource marker
//! and the legacy updater journal. Before admission the worker is passive.
//! The only native write to client.sqlite is the final registration while
//! the worker is waiting for runtime.startup.
use crate::{
    protocol::{NativeError, NativeResult},
    updates,
};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};
use uuid::Uuid;
mod catalog;
mod files;
#[cfg(test)]
mod tests;

const BRIDGE: &str = "1.1.0";
// Development builds share an isolated profile across build numbers. This
// sentinel is never a completed transition to the release channel.
const DEVELOPMENT: &str = "0.0.0";
const V5: [u64; 3] = [1, 2, 0];
const KEY: &str = "takeover.v1";
const JOURNAL: &str = "takeover.json";

fn storage() -> NativeError {
    NativeError::new(
        "storage",
        "无法安全保存接管记录或备份。请保留现有数据并检查磁盘。",
    )
}
fn invalid() -> NativeError {
    NativeError::new(
        "storage",
        "本机数据库、接管记录或恢复副本不一致。请保留原数据和更新备份，使用上次成功的版本恢复。",
    )
}
fn missing() -> NativeError {
    NativeError::new(
        "storage",
        "发现已有本机数据，但缺少对应数据库。请从同一份完整备份恢复。",
    )
}
fn busy() -> NativeError {
    NativeError::new(
        "conflict",
        "本机数据仍被占用，或无法确认锁的所有者。请完全退出其他 Vesivo 实例后重试。",
    )
}
fn separate_profiles() -> NativeError {
    NativeError::new(
        "unsupported",
        "开发版和正式版不能共用本机数据。请使用各自的数据目录。",
    )
}
fn valid(ok: bool) -> NativeResult<()> {
    if ok { Ok(()) } else { Err(invalid()) }
}
fn io<T>(v: std::io::Result<T>) -> NativeResult<T> {
    v.map_err(|_| storage())
}
fn sql<T>(v: rusqlite::Result<T>) -> NativeResult<T> {
    v.map_err(|e| match e.sqlite_error_code() {
        Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked) => busy(),
        Some(
            rusqlite::ErrorCode::DiskFull
            | rusqlite::ErrorCode::SystemIoFailure
            | rusqlite::ErrorCode::ReadOnly,
        ) => storage(),
        _ => invalid(),
    })
}
fn release(version: &str) -> NativeResult<&str> {
    let v = updates::version(version).map_err(|_| invalid())?;
    if v[0] == 0 && v[1] == 0 {
        return Ok(DEVELOPMENT);
    }
    valid(v >= [1, 1, 0])?;
    Ok(version)
}
fn manifest(version: &str) -> NativeResult<u8> {
    Ok(if updates::version(version)? >= V5 {
        5
    } else {
        4
    })
}

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Registration {
    schema_version: u8,
    status: String,
    from: String,
    target: String,
    last_completed_version: String,
    migration_id: Uuid,
    manifest_version: u8,
    data_versions: Versions,
}
#[derive(Deserialize, Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Versions {
    native: u8,
    client: u8,
    messages: u8,
}
const CURRENT: Versions = Versions {
    native: 6,
    client: 2,
    messages: 1,
};

impl Registration {
    fn verify(&self) -> NativeResult<()> {
        valid(
            self.schema_version == 1
                && self.data_versions == CURRENT
                && self.status == "completed"
                && !self.migration_id.is_nil()
                && self.last_completed_version == self.target
                && release(&self.target)? == self.target
                && (self.target != DEVELOPMENT || self.from == "fresh")
                && self.manifest_version == manifest(&self.target)?,
        )?;
        match self.from.as_str() {
            "fresh" => Ok(()),
            "legacy" => valid(self.manifest_version == 4),
            from => valid(
                from != DEVELOPMENT
                    && release(from)? == from
                    && updates::version(from)? < updates::version(&self.target)?,
            ),
        }
    }
    fn read(db: &Connection) -> NativeResult<Option<Self>> {
        let raw = sql(db
            .query_row("SELECT value FROM settings WHERE key=?", [KEY], |row| {
                row.get::<_, String>(0)
            })
            .optional())?;
        raw.map(|s| {
            let entry: Self = serde_json::from_str(&s).map_err(|_| invalid())?;
            entry.verify()?;
            Ok(entry)
        })
        .transpose()
    }
}

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Node {
    device: u64,
    inode: u64,
}
impl From<&fs::Metadata> for Node {
    fn from(m: &fs::Metadata) -> Self {
        Self {
            device: m.dev(),
            inode: m.ino(),
        }
    }
}
#[derive(Deserialize, Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Seal {
    version: i64,
    counts: BTreeMap<String, u64>,
    indexes: i64,
    full: String,
    restart: String,
    stable: String,
}
impl Seal {
    fn equivalent(&self, other: &Self) -> bool {
        self.version == other.version
            && self.indexes == other.indexes
            && self.counts == other.counts
            && self.stable == other.stable
    }
}
#[derive(Deserialize, Serialize, Debug)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Entry {
    original: Option<Node>,
    backup: Option<Seal>,
    migrated: Seal,
    // The trial cannot predict auto-generated instance ids or recovery
    // timestamps. Pin the exact live result once the local check succeeds.
    verified: Option<Verified>,
}
#[derive(Deserialize, Serialize, Debug)]
#[serde(deny_unknown_fields)]
struct Verified {
    node: Node,
    full: String,
    restart: String,
}
impl Entry {
    fn migrated_matches(&self, live: &Seal) -> bool {
        self.migrated.equivalent(live)
            && self
                .verified
                .as_ref()
                .is_none_or(|v| v.restart == live.restart)
    }
}
#[derive(Deserialize, Serialize, Debug, PartialEq, Eq, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum Phase {
    Prepared,
    Checked,
    Restoring,
}
#[derive(Deserialize, Serialize, Debug)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Journal {
    schema_version: u8,
    directory: Node,
    tx: Option<Uuid>,
    phase: Phase,
    expected: Registration,
    files: BTreeMap<String, Entry>,
    restored: BTreeSet<String>,
}
impl Journal {
    fn may_initialize(&self, id: &str) -> bool {
        self.phase == Phase::Prepared
            && self.expected.from == "fresh"
            && matches!(id, "native" | "client")
            && self
                .files
                .get(id)
                .is_some_and(|entry| entry.original.is_none() && entry.verified.is_none())
    }
    fn uninitialized(&self, id: &str, db: &Connection) -> NativeResult<bool> {
        Ok(self.may_initialize(id)
            && catalog::check_version(db, id, false)? == 0
            && !sql(
                db.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_schema)", [], |row| {
                    row.get::<_, bool>(0)
                }),
            )?)
    }
    fn path(data: &Path) -> PathBuf {
        data.join("updates").join(JOURNAL)
    }
    fn read(data: &Path) -> NativeResult<Option<Self>> {
        let path = Self::path(data);
        let updates = data.join("updates");
        if files::metadata(&updates)?.is_none() {
            return Ok(None);
        }
        files::directory(&updates, false)?;
        // The prepared journal travels inside its backup directory until
        // publication. If the process died between two renames, there is a
        // single inode-bound source for resuming the same migration.
        let mut staged = None;
        if files::db_file(&path)?.is_none() {
            for entry in io(fs::read_dir(&updates))? {
                let entry = io(entry)?;
                if entry.file_name().to_string_lossy().starts_with("takeover-") {
                    valid(staged.is_none())?;
                    files::directory(&entry.path(), false)?;
                    staged = Some(entry.path().join(JOURNAL));
                }
            }
            if staged.is_none() {
                return Ok(None);
            }
        }
        let bytes = files::read(staged.as_ref().unwrap_or(&path), 16 * 1024 * 1024)?;
        let log: Self = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        log.expected.verify()?;
        valid(
            log.schema_version == 1
                && log.directory == Node::from(&io(data.symlink_metadata())?)
                && log.files.contains_key("client")
                && log.files.contains_key("native")
                && log
                    .files
                    .keys()
                    .all(|k| matches!(k.as_str(), "client" | "native") || files::account_id(k))
                && log.files.values().all(|row| {
                    row.original.is_some() == row.backup.is_some()
                        && (row.backup.is_some() == (log.expected.from != "fresh"))
                        && (log.phase != Phase::Checked || row.verified.is_some())
                        && row.verified.as_ref().is_none_or(|v| {
                            row.original.as_ref().is_none_or(|n| n == &v.node)
                                && v.full.len() == 64
                                && v.restart.len() == 64
                        })
                })
                && (log.tx.is_none() || log.expected.from != "fresh")
                && log.restored.iter().all(|id| log.files.contains_key(id))
                && (log.restored.is_empty() || log.phase == Phase::Restoring),
        )?;
        if let Some(marker) = staged {
            valid(
                log.phase == Phase::Prepared && marker == log.path_for_backup(data).join(JOURNAL),
            )?;
            log.inspect_backups(data)?;
            io(fs::rename(&marker, &path))?;
            files::sync(&log.path_for_backup(data))?;
            files::sync(&updates)?;
        }
        Ok(Some(log))
    }
    fn path_for_backup(&self, data: &Path) -> PathBuf {
        data.join("updates")
            .join(format!("takeover-{}", self.expected.migration_id))
    }
    fn persist(&self, data: &Path) -> NativeResult<()> {
        files::publish(
            &Self::path(data),
            &serde_json::to_vec(self).map_err(|_| storage())?,
        )
    }
    fn inspect_backups(&self, data: &Path) -> NativeResult<()> {
        let dir = self.path_for_backup(data);
        files::directory(&dir, false)?;
        valid(io(dir.metadata())?.mode() & 0o077 == 0)?;
        for (id, entry) in &self.files {
            if let Some(seal) = &entry.backup {
                let backup = dir.join(format!("{id}.sqlite"));
                valid(files::db_file(&backup)?.is_some_and(|m| m.mode() & 0o077 == 0))?;
                let db = files::readonly(&backup)?;
                valid(&catalog::seal(&db, id)? == seal)?;
            }
        }
        Ok(())
    }
    fn match_directory(&self, inputs: &files::Inputs) -> NativeResult<()> {
        for (id, row) in &self.files {
            if let Some(node) = row
                .original
                .as_ref()
                .or_else(|| row.verified.as_ref().map(|v| &v.node))
            {
                valid(inputs.files.get(id) == Some(node))?;
            }
        }
        valid(inputs.files.keys().all(|id| self.files.contains_key(id)))
    }
    fn remove(&self, data: &Path) -> NativeResult<()> {
        let dir = self.path_for_backup(data);
        // Only after the registration or all restores are durable may the
        // internal backup go away. A crash here leaves a replayable journal.
        if files::metadata(&dir)?.is_some() {
            files::directory(&dir, false)?;
            io(fs::remove_dir_all(&dir))?;
        }
        io(fs::remove_file(Self::path(data)))?;
        files::sync(&data.join("updates"))
    }
}

fn check_previous_backup(data: &Path, tx: Uuid, id: &str, seal: &Seal) -> NativeResult<()> {
    let dir = data.join("updates").join(format!("backup-{tx}"));
    files::directory(&dir, false)?;
    valid(io(dir.metadata())?.mode() & 0o077 == 0)?;
    let path = dir.join(format!("{id}.sqlite"));
    valid(files::db_file(&path)?.is_some_and(|m| m.mode() & 0o077 == 0))?;
    let db = files::readonly(&path)?;
    valid(catalog::seal(&db, id)? == *seal)
}

fn create_journal(
    data: &Path,
    version: &str,
    tx: Option<Uuid>,
    from: &str,
    inputs: &files::Inputs,
) -> NativeResult<Journal> {
    inputs.budget()?;
    let updates = data.join("updates");
    files::directory(&updates, true)?;
    let id = Uuid::new_v4();
    let expected = Registration {
        schema_version: 1,
        status: "completed".into(),
        from: from.into(),
        target: version.into(),
        last_completed_version: version.into(),
        migration_id: id,
        manifest_version: manifest(version)?,
        data_versions: CURRENT,
    };
    expected.verify()?;
    let trial = inputs.scratch.0.join("trial");
    let backup = inputs.scratch.0.join("backup");
    files::directory(&trial, true)?;
    files::directory(&backup, true)?;
    if !inputs.accounts.is_empty() {
        files::directory(&trial.join("accounts"), true)?;
    }
    let mut before = BTreeMap::new();
    for key in inputs.files.keys() {
        let source = inputs.probe(data, key)?;
        catalog::schema(&source, key, false)?;
        let seal = catalog::seal(&source, key)?;
        if let Some(tx) = tx {
            check_previous_backup(data, tx, key, &seal)?;
        }
        let path = backup.join(format!("{key}.sqlite"));
        files::copy_database(&source, &path)?;
        let saved = files::readonly(&path)?;
        valid(catalog::seal(&saved, key)? == seal)?;
        if files::account_id(key) {
            files::directory(&trial.join("accounts").join(key), true)?;
        }
        files::copy_database(&saved, &files::database(&trial, key)?)?;
        before.insert(key.clone(), seal);
    }
    catalog::trial_copy(&trial, data)?;
    let mut records = BTreeMap::new();
    for key in ["client", "native"]
        .into_iter()
        .chain(inputs.accounts.iter().map(String::as_str))
    {
        let db = files::readonly(&files::database(&trial, key)?)?;
        catalog::schema(&db, key, true)?;
        let migrated = catalog::seal(&db, key)?;
        let entry = Entry {
            original: inputs.files.get(key).cloned(),
            backup: before.remove(key),
            migrated,
            verified: None,
        };
        records.insert(key.to_owned(), entry);
    }
    let journal = Journal {
        schema_version: 1,
        directory: Node::from(&io(data.symlink_metadata())?),
        tx,
        phase: Phase::Prepared,
        expected,
        files: records,
        restored: BTreeSet::new(),
    };
    files::publish(
        &backup.join(JOURNAL),
        &serde_json::to_vec(&journal).map_err(|_| storage())?,
    )?;
    let target = journal.path_for_backup(data);
    io(fs::rename(&backup, &target))?;
    files::sync(&updates)?;
    io(fs::rename(target.join(JOURNAL), Journal::path(data)))?;
    files::sync(&target)?;
    files::sync(&updates)?;
    Ok(journal)
}

pub(crate) struct Takeover {
    data: PathBuf,
    version: String,
    migration: Option<Uuid>,
    owners: Vec<vesivo_core::Owner>,
}
impl Takeover {
    pub(crate) fn begin(data: &Path, version: &str, tx: Option<Uuid>) -> NativeResult<Self> {
        let version = release(version)?;
        if version == DEVELOPMENT && tx.is_some() {
            return Err(separate_profiles());
        }
        let mut inputs = files::Inputs::inspect(data)?;
        let mut log = Journal::read(data)?;
        if let Some(j) = &log {
            if (j.expected.target == DEVELOPMENT) != (version == DEVELOPMENT) {
                return Err(separate_profiles());
            }
            // The bridge must finish or roll back its own journal. A later
            // manually copied app cannot safely decide which step to resume.
            if tx.is_none() && manifest(version)? == 5 && j.expected.target == BRIDGE {
                return Err(NativeError::new("unsupported", updates::BRIDGE_REQUIRED));
            }
        }
        if tx.is_none()
            && log.as_ref().is_some_and(|j| {
                j.tx.is_none() && j.phase == Phase::Restoring && j.expected.target == version
            })
        {
            drop(inputs);
            rollback_manual(data, version)?;
            inputs = files::Inputs::inspect(data)?;
            log = Journal::read(data)?;
            valid(log.is_none())?;
        }
        let mut guard = Self {
            owners: std::mem::take(&mut inputs.locks),
            data: data.to_owned(),
            version: version.into(),
            migration: None,
        };
        let registration = if inputs.files.contains_key("client") {
            let client = inputs.probe(data, "client")?;
            catalog::check_version(&client, "client", false)?;
            if log
                .as_ref()
                .map(|j| j.uninitialized("client", &client))
                .transpose()?
                .unwrap_or(false)
            {
                valid(inputs.accounts.is_empty())?;
                None
            } else {
                let reg = Registration::read(&client)?;
                catalog::verify_accounts(&client, &inputs.accounts, data)?;
                reg
            }
        } else {
            None
        };
        if let Some(log) = log {
            valid(log.expected.target == version)?;
            log.match_directory(&inputs)?;
            if registration.as_ref() == Some(&log.expected) {
                // A crash after commit or removal of pending.json cannot
                // reactivate the old backup. Only finish this cleanup.
                valid(log.phase == Phase::Checked && (tx.is_none() || log.tx == tx))?;
                log.remove(data)?;
            } else {
                valid(
                    log.tx == tx
                        && log.phase != Phase::Restoring
                        && registration.as_ref().map_or(
                            matches!(log.expected.from.as_str(), "fresh" | "legacy"),
                            |v| v.target == log.expected.from,
                        ),
                )?;
                log.inspect_backups(data)?;
                for id in inputs.files.keys() {
                    let db = inputs.probe(data, id)?;
                    if log.uninitialized(id, &db)? {
                        continue;
                    }
                    let live = catalog::seal(&db, id)?;
                    let entry = &log.files[id];
                    valid(
                        entry.verified.is_none() && entry.backup.as_ref() == Some(&live)
                            || entry.migrated_matches(&live),
                    )?;
                }
                guard.migration = Some(log.expected.migration_id);
                return Ok(guard);
            }
        }
        let fresh = inputs.files.is_empty() && !inputs.traces && tx.is_none();
        if !fresh
            && (version == DEVELOPMENT)
                != registration
                    .as_ref()
                    .is_some_and(|r| r.target == DEVELOPMENT)
        {
            return Err(separate_profiles());
        }
        if !fresh && (!inputs.files.contains_key("client") || !inputs.files.contains_key("native"))
        {
            return Err(missing());
        }
        if manifest(version)? == 5 && !fresh && registration.is_none() {
            return Err(NativeError::new("unsupported", updates::BRIDGE_REQUIRED));
        }
        let from = if let Some(previous) = registration {
            if updates::version(&previous.target)? > updates::version(version)? {
                return Err(NativeError::new(
                    "unsupported",
                    "本机数据已由较新版本接管。请使用上次成功的版本或更高版本。",
                ));
            }
            if previous.target == version {
                for id in inputs.files.keys() {
                    let db = inputs.probe(data, id)?;
                    catalog::schema(&db, id, true)?;
                }
                return Ok(guard);
            }
            previous.target
        } else if fresh {
            "fresh".to_owned()
        } else {
            "legacy".to_owned()
        };
        let journal = create_journal(data, version, tx, &from, &inputs)?;
        guard.migration = Some(journal.expected.migration_id);
        Ok(guard)
    }
    fn journal(&self) -> NativeResult<Journal> {
        let log = Journal::read(&self.data)?.ok_or_else(invalid)?;
        valid(
            self.migration == Some(log.expected.migration_id)
                && self.version == log.expected.target,
        )?;
        Ok(log)
    }
    fn check_owners(&self) -> NativeResult<()> {
        let mut worker = None;
        for prior in &self.owners {
            let pid = prior.successor().map_err(|_| busy())?;
            if worker.replace(pid).is_some_and(|old| old != pid) {
                return Err(busy());
            }
        }
        Ok(())
    }
    pub(crate) fn checked(&self) -> NativeResult<()> {
        self.check_owners()?;
        if self.migration.is_none() {
            return registered(&self.data, &self.version);
        }
        let mut log = self.journal()?;
        valid(log.phase != Phase::Restoring)?;
        for id in log.files.keys().cloned().collect::<Vec<_>>() {
            let path = files::database(&self.data, &id)?;
            let node = Node::from(&files::db_file(&path)?.ok_or_else(missing)?);
            let record = log.files.get_mut(&id).ok_or_else(invalid)?;
            if let Some(original) = &record.original {
                valid(node == *original)?;
            }
            let db = files::readonly(&path)?;
            let live = catalog::seal(&db, &id)?;
            valid(record.migrated_matches(&live))?;
            record.verified = Some(Verified {
                node,
                full: live.full,
                restart: live.restart,
            });
            log.persist(&self.data)?;
        }
        log.phase = Phase::Checked;
        log.persist(&self.data)
    }

    pub(crate) fn commit(&self) -> NativeResult<()> {
        self.check_owners()?;
        if self.migration.is_none() {
            return registered(&self.data, &self.version);
        }
        let log = self.journal()?;
        valid(log.phase == Phase::Checked)?;
        if let Some(tx) = log.tx {
            let marker = self
                .data
                .join("updates")
                .join(format!("backup-{tx}"))
                .join("confirmed");
            valid(files::db_file(&marker)?.is_some())?;
        }
        let path = self.data.join("client.sqlite");
        for (id, record) in &log.files {
            let path = files::database(&self.data, id)?;
            let meta = files::db_file(&path)?.ok_or_else(missing)?;
            let verified = record.verified.as_ref().ok_or_else(invalid)?;
            valid(verified.node == Node::from(&meta))?;
            if id != "client" {
                valid(catalog::seal(&files::readonly(&path)?, id)?.full == verified.full)?;
            }
        }
        let mut db = sql(Connection::open_with_flags(
            path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE | rusqlite::OpenFlags::SQLITE_OPEN_NOFOLLOW,
        ))?;
        sql(db.pragma_update(None, "synchronous", "FULL"))?;
        let txn = sql(db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate))?;
        let current = Registration::read(&txn)?;
        if current.as_ref() == Some(&log.expected) {
            return Ok(());
        }
        valid(
            catalog::seal(&txn, "client")?.full
                == log.files["client"]
                    .verified
                    .as_ref()
                    .ok_or_else(invalid)?
                    .full,
        )?;
        valid(current.as_ref().map_or(
            matches!(log.expected.from.as_str(), "fresh" | "legacy"),
            |old| old.target == log.expected.from,
        ))?;
        let text = serde_json::to_string(&log.expected).map_err(|_| storage())?;
        sql(txn.execute("INSERT INTO settings(key,value) VALUES (?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value",params![KEY,text]))?;
        sql(txn.commit())?;
        registered(&self.data, &self.version)
    }
    pub(crate) fn cleanup(&self) -> NativeResult<()> {
        if self.migration.is_none() || files::db_file(&Journal::path(&self.data))?.is_none() {
            return Ok(());
        }
        let log = self.journal()?;
        let client = files::readonly(&self.data.join("client.sqlite"))?;
        valid(Registration::read(&client)?.as_ref() == Some(&log.expected))?;
        log.remove(&self.data)
    }
}
pub(crate) fn require_space(root: &Path, bytes: u64) -> NativeResult<()> {
    files::check_budget(files::available(root)?, bytes, 1)
}

pub(crate) fn registered(data: &Path, version: &str) -> NativeResult<()> {
    let version = release(version)?;
    let db = files::readonly(&data.join("client.sqlite"))?;
    valid(Registration::read(&db)?.is_some_and(|r| r.target == version))
}

/// An unconfirmed manual install can return a legacy database to the
/// exact preflight snapshot. Never restore a newly created installation,
/// a different target, an updater transaction or an already exposed state.
pub(crate) fn rollback_manual(data: &Path, version: &str) -> NativeResult<()> {
    restore(data, version, None, true)
}

pub(crate) fn rollback(data: &Path, version: &str, tx: Option<Uuid>) -> NativeResult<()> {
    restore(data, version, tx, false)
}

fn restore(data: &Path, version: &str, tx: Option<Uuid>, manual: bool) -> NativeResult<()> {
    files::directory(data, false)?;
    let Some(mut log) = Journal::read(data)? else {
        return Ok(());
    };
    if manual
        && (log.expected.from == "fresh"
            || log.expected.target != release(version)?
            || log.tx.is_some())
    {
        return Ok(());
    }
    valid(
        log.expected.target == release(version)? && tx == log.tx && log.expected.from != "fresh",
    )?;
    if let Some(tx) = tx {
        valid(
            files::metadata(&data.join("updates").join(format!("backup-{tx}/confirmed")))?
                .is_none(),
        )?;
    }
    let inputs = files::Inputs::inspect(data)?;
    log.match_directory(&inputs)?;
    let previous = Registration::read(&inputs.probe(data, "client")?)?;
    if manual && previous.as_ref() == Some(&log.expected) {
        return Ok(());
    }
    valid(
        previous
            .as_ref()
            .map_or(log.expected.from == "legacy", |r| {
                r.target == log.expected.from
            }),
    )?;
    // Revalidate every file before restoring even one. A newly added
    // message, task, operation or receipt makes automatic restore unsafe.
    let mut changed = Vec::new();
    for (id, entry) in &log.files {
        let db = inputs.probe(data, id)?;
        let live = catalog::seal(&db, id)?;
        if entry.backup.as_ref() != Some(&live) {
            valid(entry.migrated_matches(&live) && !log.restored.contains(id))?;
            changed.push(id.clone());
        }
    }
    if !changed.is_empty() || log.phase != Phase::Restoring {
        log.inspect_backups(data)?;
        log.phase = Phase::Restoring;
        log.persist(data)?;
        for id in changed {
            let path = files::database(data, &id)?;
            let backup = log.path_for_backup(data).join(format!("{id}.sqlite"));
            let mut db = sql(Connection::open_with_flags(
                path,
                rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE
                    | rusqlite::OpenFlags::SQLITE_OPEN_NOFOLLOW,
            ))?;
            sql(db.restore("main", backup, None::<fn(rusqlite::backup::Progress)>))?;
            valid(log.files[&id].backup.as_ref() == Some(&catalog::seal(&db, &id)?))?;
            drop(db);
            log.restored.insert(id);
            log.persist(data)?;
        }
    }
    log.remove(data)
}
