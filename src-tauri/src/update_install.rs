// An update never installs into an arbitrary path. Both bundles stay on the
// installation volume until the new native services have completed startup.
use super::*;
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet, ffi::CString, os::unix::ffi::OsStrExt, path::Component, process::Command,
};

const NAME: &str = "Vesivo.app";
const MAX_EXPANDED: u64 = 1024 * 1024 * 1024;
const PENDING: &str = "pending.json";
const UNAVAILABLE: &str = "请先将 Vesivo.app 安装到应用程序目录，再从那里打开并更新。";
const RECOVERY: &str = "上次更新没有正常完成。请保留更新备份，使用原版本恢复。";

fn installed() -> NativeResult<PathBuf> {
    let exe = io(std::env::current_exe())?;
    let app = exe.ancestors().nth(3).ok_or_else(|| error(UNAVAILABLE))?;
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or_else(|| error(UNAVAILABLE))?;
    if !(app == Path::new("/Applications/Vesivo.app")
        || app == home.join("Applications").join(NAME))
        || app.join("Contents/MacOS/vesivo") != exe
        || io(app.canonicalize())? != app
    {
        return Err(error(UNAVAILABLE));
    }
    Ok(app.to_owned())
}

// The downloaded archive and installed app are already on disk. Reserve
// room on the actual destination volume for the new app before writing it.
fn expanded_size(bytes: &[u8]) -> NativeResult<u64> {
    let gz = flate2::read::GzDecoder::new(bytes).take(MAX_EXPANDED + 1);
    let mut archive = tar::Archive::new(gz);
    let mut total = 0u64;
    for (i, item) in io(archive.entries())?.enumerate() {
        let entry = io(item)?;
        let kind = entry.header().entry_type();
        valid(i < 20000 && (kind.is_file() || kind.is_dir()) && entry.size() <= LIMIT)?;
        total = total
            .checked_add(entry.size())
            .ok_or_else(|| error(INVALID))?;
        valid(total <= MAX_EXPANDED)?;
    }
    Ok(total)
}
fn extract(bytes: &[u8], base: &Path) -> NativeResult<PathBuf> {
    crate::takeover::require_space(base, expanded_size(bytes)?)?;
    let decoder = flate2::read::GzDecoder::new(bytes).take(MAX_EXPANDED + 1);
    let mut archive = tar::Archive::new(decoder);
    let mut total = 0u64;
    let mut seen = HashSet::new();
    for item in io(archive.entries())? {
        let mut entry = io(item)?;
        let path = io(entry.path())?.into_owned();
        let mut parts = path.components();
        valid(
            parts.next() == Some(Component::Normal(NAME.as_ref()))
                && parts.all(|p| matches!(p, Component::Normal(_)))
                && seen.len() < 20000
                && seen.insert(path.clone()),
        )?;
        let kind = entry.header().entry_type();
        valid(kind.is_file() || kind.is_dir())?;
        total = total
            .checked_add(entry.size())
            .ok_or_else(|| error(INVALID))?;
        valid(total <= MAX_EXPANDED && entry.size() <= LIMIT)?;
        let dest = base.join(path);
        if kind.is_dir() {
            io(fs::create_dir_all(dest))?;
            continue;
        }
        io(fs::create_dir_all(
            dest.parent().ok_or_else(|| error(INVALID))?,
        ))?;
        let mode = if io(entry.header().mode())? & 0o111 != 0 {
            0o755
        } else {
            0o644
        };
        let mut file = io(fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(mode)
            .open(dest))?;
        valid(io(std::io::copy(&mut entry, &mut file))? == entry.size())?;
        io(file.sync_all())?;
    }
    valid(!seen.is_empty())?;
    Ok(base.join(NAME))
}

fn read_bundle(app: &Path, expected: &str) -> NativeResult<Vec<(PathBuf, &'static str)>> {
    valid(io(app.canonicalize())? == app && io(app.symlink_metadata())?.is_dir())?;
    let plist = io(Command::new("/usr/bin/plutil")
        .args(["-convert", "json", "-o", "-"])
        .arg(app.join("Contents/Info.plist"))
        .output())?;
    valid(plist.status.success())?;
    let info: Value = serde_json::from_slice(&plist.stdout).map_err(|_| error(INVALID))?;
    valid(
        info["CFBundleIdentifier"] == "app.vesivo.client"
            && info["CFBundleShortVersionString"] == expected
            && info["CFBundleExecutable"] == "vesivo"
            && info.get("LSEnvironment").is_none(),
    )?;
    let stat = io(app
        .join("Contents/Resources/resources/manifest.json")
        .symlink_metadata())?;
    valid(stat.is_file() && stat.nlink() == 1 && stat.len() <= 1024 * 1024)?;
    let manifest: Value = serde_json::from_slice(&io(fs::read(
        app.join("Contents/Resources/resources/manifest.json"),
    ))?)
    .map_err(|_| error(INVALID))?;
    use crate::worker::transition::{HELPER, HELPER_ID, bundle_layout};
    bundle_layout(app, expected, &info["CFBundleVersion"], &manifest)?;
    let line = version(expected)?;
    let mut programs = vec![
        (app.to_owned(), "app.vesivo.client"),
        (
            app.join("Contents/Resources/resources/cli/lark-cli"),
            "app.vesivo.client.cli.lark-cli",
        ),
    ];
    if line < [1, 2, 0] {
        programs.push((
            app.join("Contents/Resources/resources/runtime/node"),
            "app.vesivo.client.runtime.node",
        ))
    }
    if line >= [1, 1, 0] {
        programs.push((app.join(HELPER), HELPER_ID))
    }
    Ok(programs)
}
fn verify_bundle(app: &Path, expected: &str, scratch: &Path) -> NativeResult<()> {
    let config: Value = serde_json::from_str(CONFIG).map_err(|_| error(INVALID))?;
    let sha1 = config["signing"]["certificateSha1"]
        .as_str()
        .ok_or_else(|| error(INVALID))?;
    for (path, id) in read_bundle(app, expected)? {
        let requirement = format!("=identifier \"{id}\" and certificate leaf = H\"{sha1}\"");
        valid(
            io(Command::new("/usr/bin/codesign")
                .args(["--verify", "--strict", "-R", &requirement])
                .arg(&path)
                .output())?
            .status
            .success(),
        )?;
        let prefix = scratch.join(uuid::Uuid::new_v4().to_string());
        let mut arg = std::ffi::OsString::from("--extract-certificates=");
        arg.push(&prefix);
        valid(
            io(Command::new("/usr/bin/codesign")
                .arg("--display")
                .arg(arg)
                .arg(&path)
                .output())?
            .status
            .success(),
        )?;
        let mut leaf = prefix.into_os_string();
        leaf.push("0");
        let cert = io(fs::read(&leaf))?;
        io(fs::remove_file(leaf))?;
        valid(config["signing"]["certificateSha256"] == format!("{:x}", Sha256::digest(cert)))?;
    }
    Ok(())
}

fn swap(app: &Path, other: &Path) -> NativeResult<()> {
    let left = io(app.symlink_metadata())?;
    let right = io(other.symlink_metadata())?;
    valid(
        left.is_dir()
            && right.is_dir()
            && left.dev() == right.dev()
            && io(app.canonicalize())? == app
            && io(other.canonicalize())? == other,
    )?;
    let a = CString::new(app.as_os_str().as_bytes()).map_err(|_| error(INVALID))?;
    let b = CString::new(other.as_os_str().as_bytes()).map_err(|_| error(INVALID))?;
    // SAFETY: both arguments are NUL-terminated and live for the duration of the call.
    if unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_SWAP) } != 0 {
        return Err(error(STORAGE));
    }
    Ok(())
}

fn backup_database(source: &Path, destination: &Path) -> NativeResult<()> {
    if !io(source.try_exists())? {
        return Ok(());
    }
    let m = io(source.symlink_metadata())?;
    valid(m.is_file() && m.nlink() == 1 && io(source.canonicalize())? == source)?;
    io(fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(destination))?;
    let source = Connection::open_with_flags(source, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|_| error(STORAGE))?;
    source
        .backup("main", destination, None)
        .map_err(|_| error(STORAGE))?;
    let dest = Connection::open_with_flags(destination, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|_| error(STORAGE))?;
    let check: String = dest
        .query_row("PRAGMA quick_check", [], |r| r.get(0))
        .map_err(|_| error(STORAGE))?;
    valid(check == "ok")?;
    io(io(fs::File::open(destination))?.sync_all())
}

fn backup(data: &Path, dir: &Path) -> NativeResult<()> {
    for name in ["native.sqlite", "client.sqlite"] {
        backup_database(&data.join(name), &dir.join(name))?;
    }
    let accounts = data.join("accounts");
    if io(accounts.try_exists())? {
        valid(io(accounts.canonicalize())? == accounts)?;
        for entry in io(fs::read_dir(accounts))? {
            let file = io(entry)?;
            let id = file.file_name().to_string_lossy().into_owned();
            if id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit()) {
                backup_database(
                    &file.path().join("messages.sqlite"),
                    &dir.join(format!("{id}.sqlite")),
                )?;
            }
        }
    }
    io(io(fs::File::open(dir))?.sync_all())
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Transaction {
    id: uuid::Uuid,
    from: String,
    to: String,
    original: u64,
    replacement: u64,
}
impl Transaction {
    fn sibling(&self, app: &Path) -> PathBuf {
        app.with_file_name(format!(".vesivo-update-{}", self.id))
    }
    fn backup(&self, root: &Path) -> PathBuf {
        root.join(format!("backup-{}", self.id))
    }
}
pub(super) struct Staged {
    app: PathBuf,
    tx: Transaction,
    armed: bool,
}
impl Drop for Staged {
    fn drop(&mut self) {
        if !self.armed {
            let _ = fs::remove_dir_all(self.tx.sibling(&self.app));
        }
    }
}
pub(super) fn stage(bytes: Vec<u8>, target: &str) -> NativeResult<Staged> {
    stage_at(installed()?, &bytes, CURRENT, target)
}
fn permitted_hop(current: &str, target: &str) -> NativeResult<()> {
    let from = version(current)?;
    let to = version(target)?;
    valid(
        to > from
            && (if from == [1, 0, 0] {
                to == [1, 1, 0]
            } else {
                from >= [1, 1, 0]
            }),
    )
}
fn stage_at(app: PathBuf, bytes: &[u8], current: &str, target: &str) -> NativeResult<Staged> {
    permitted_hop(current, target)?;
    let mut tx = Transaction {
        id: uuid::Uuid::new_v4(),
        from: current.to_owned(),
        to: target.to_owned(),
        original: io(app.metadata())?.ino(),
        replacement: 0,
    };
    let sibling = tx.sibling(&app);
    io(fs::DirBuilder::new().mode(0o700).create(&sibling))?;
    let result = (|| {
        verify_bundle(&app, current, &sibling)?;
        let bundle = extract(bytes, &sibling)?;
        verify_bundle(&bundle, target, &sibling)?;
        tx.replacement = io(bundle.metadata())?.ino();
        Ok(Staged {
            app,
            tx,
            armed: false,
        })
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(sibling);
    }
    result
}
impl Staged {
    pub(super) fn activate(self, root: &Path, data: &Path) -> NativeResult<()> {
        let backup_dir = self.tx.backup(root);
        io(fs::DirBuilder::new().mode(0o700).create(&backup_dir))?;
        backup(data, &backup_dir)?;
        let sibling = self.tx.sibling(&self.app);
        let bundle = sibling.join(NAME);
        valid(
            io(self.app.metadata())?.ino() == self.tx.original
                && io(bundle.metadata())?.ino() == self.tx.replacement,
        )?;
        verify_bundle(&bundle, &self.tx.to, &sibling)?;
        self.record_and_swap(root)
    }
    fn record_and_swap(mut self, root: &Path) -> NativeResult<()> {
        let backup_dir = self.tx.backup(root);
        let bundle = self.tx.sibling(&self.app).join(NAME);
        let tmp = backup_dir.join(PENDING);
        let mut journal = io(fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp))?;
        serde_json::to_writer(&mut journal, &self.tx).map_err(|_| error(STORAGE))?;
        io(journal.sync_all())?;
        io(fs::hard_link(&tmp, root.join(PENDING)))?;
        self.armed = true;
        io(io(fs::File::open(root))?.sync_all())?;
        swap(&self.app, &bundle)?;
        // If killed on either side of the swap, inode pairs identify the two trees on startup.
        let _ = fs::File::open(self.app.parent().unwrap()).and_then(|f| f.sync_all());
        Ok(())
    }
}

pub(crate) struct Activation {
    app: PathBuf,
    root: PathBuf,
    tx: Transaction,
}
impl Activation {
    pub(crate) fn begin(data: &Path) -> NativeResult<Option<Self>> {
        let root = data.join("updates");
        if !io(root.join(PENDING).try_exists())? {
            return Ok(None);
        }
        Self::begin_at(root, installed()?, CURRENT)
    }
    fn begin_at(root: PathBuf, app: PathBuf, current: &str) -> NativeResult<Option<Self>> {
        private_dir(&root)?;
        let journal = root.join(PENDING);
        let stat = io(journal.symlink_metadata())?;
        valid(stat.is_file() && stat.len() < 4096)?;
        let tx: Transaction =
            serde_json::from_slice(&io(fs::read(journal))?).map_err(|_| error(RECOVERY))?;
        permitted_hop(&tx.from, &tx.to)?;
        let sibling = tx.sibling(&app);
        valid(io(sibling.try_exists())?)?;
        private_dir(&sibling)?;
        let other = sibling.join(NAME);
        let pair = (io(app.metadata())?.ino(), io(other.metadata())?.ino());
        if current == tx.from && pair == (tx.original, tx.replacement) {
            // Interrupted before swap or a completed rollback. No business data is replayed.
            io(fs::remove_file(root.join(PENDING)))?;
            let _ = fs::remove_dir_all(sibling);
            return Ok(None);
        }
        valid(current == tx.to && pair == (tx.replacement, tx.original))?;
        verify_bundle(&other, &tx.from, &sibling)?;
        let activation = Self { app, root, tx };
        Ok(Some(activation))
    }
    pub(crate) fn id(&self) -> uuid::Uuid {
        self.tx.id
    }
    pub(crate) fn confirmed(&self) -> NativeResult<bool> {
        let path = self.tx.backup(&self.root).join("confirmed");
        if !io(path.try_exists())? {
            return Ok(false);
        }
        let meta = io(path.symlink_metadata())?;
        valid(
            meta.is_file()
                && meta.len() < 4096
                && io(fs::read(path))?
                    == serde_json::to_vec(&self.tx).map_err(|_| error(RECOVERY))?,
        )?;
        Ok(true)
    }
    pub(crate) fn confirm(&self) -> NativeResult<()> {
        if self.confirmed()? {
            return Ok(());
        }
        let dir = self.tx.backup(&self.root);
        private_dir(&dir)?;
        valid(io(dir.join("starting").try_exists())?)?;
        valid(
            io(self.app.metadata())?.ino() == self.tx.replacement
                && io(self.tx.sibling(&self.app).join(NAME).metadata())?.ino() == self.tx.original,
        )?;
        let tmp = dir.join(format!("confirm-{}", uuid::Uuid::new_v4()));
        let mut file = io(fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp))?;
        serde_json::to_writer(&mut file, &self.tx).map_err(|_| error(STORAGE))?;
        io(file.sync_all())?;
        io(fs::rename(tmp, dir.join("confirmed")))?;
        io(io(fs::File::open(dir))?.sync_all())
    }
    pub(crate) fn validate(&self) -> NativeResult<()> {
        // A confirmed exchange is resumed even if persistence was interrupted.
        if self.confirmed()? {
            return verify_bundle(&self.app, &self.tx.to, &self.tx.sibling(&self.app));
        }
        let backup = self.tx.backup(&self.root);
        valid(io(backup.try_exists())?)?;
        private_dir(&backup)?;
        let marker = backup.join("starting");
        valid(!io(marker.try_exists())?)?;
        io(fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(marker))?;
        io(io(fs::File::open(backup))?.sync_all())?;
        verify_bundle(&self.app, &self.tx.to, &self.tx.sibling(&self.app))
    }
    pub(crate) fn rollback(&self) -> NativeResult<()> {
        valid(!self.confirmed()?)?;
        let sibling = self.tx.sibling(&self.app);
        let prior = sibling.join(NAME);
        valid(
            io(prior.metadata())?.ino() == self.tx.original
                && io(self.app.metadata())?.ino() == self.tx.replacement,
        )?;
        verify_bundle(&prior, &self.tx.from, &sibling)?;
        swap(&self.app, &prior)
    }
    pub(crate) fn finish(self) -> NativeResult<()> {
        valid(self.confirmed()?)?;
        io(fs::remove_file(self.root.join(PENDING)))?;
        io(io(fs::File::open(&self.root))?.sync_all())?;
        let _ = fs::remove_dir_all(self.tx.sibling(&self.app));
        let _ = fs::remove_dir_all(self.tx.backup(&self.root));
        let _ = fs::remove_file(self.root.join("update.tar.gz"));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::scratch;
    use super::*;

    #[test]
    fn only_the_bridge_can_take_over_the_original_version() {
        for (source, target) in [("1.0.0", "1.1.0"), ("1.1.0", "1.2.0"), ("1.2.0", "1.2.1")] {
            permitted_hop(source, target).unwrap();
        }
        for (source, target) in [
            ("1.0.0", "1.2.0"),
            ("1.0.0", "1.1.1"),
            ("1.1.0", "1.1.0"),
            ("1.2.0", "1.1.0"),
            ("0.0.99", "1.2.0"),
        ] {
            assert!(permitted_hop(source, target).is_err());
        }
    }

    fn archive(path: &str, kind: tar::EntryType) -> Vec<u8> {
        let mut builder = tar::Builder::new(flate2::write::GzEncoder::new(
            Vec::new(),
            flate2::Compression::fast(),
        ));
        let mut header = tar::Header::new_gnu();
        header.set_mode(0o6755);
        header.set_size(4);
        header.set_entry_type(kind);
        header.set_cksum();
        builder
            .append_data(&mut header, path, &b"test"[..])
            .unwrap();
        builder.into_inner().unwrap().finish().unwrap()
    }
    #[test]
    fn allow_only_one_real_bundle_without_links() {
        let dir = scratch();
        for kind in [
            tar::EntryType::Symlink,
            tar::EntryType::Link,
            tar::EntryType::Fifo,
        ] {
            assert!(extract(&archive("Vesivo.app/entry", kind), &dir).is_err());
        }
        assert!(extract(&archive("Other.app/entry", tar::EntryType::Regular), &dir).is_err());
        let bytes = archive("Vesivo.app/Contents/MacOS/vesivo", tar::EntryType::Regular);
        let app = extract(&bytes, &dir).unwrap();
        let meta = app.join("Contents/MacOS/vesivo").metadata().unwrap();
        assert_eq!(meta.mode() & 0o6111, 0o111);
        assert!(extract(&bytes, &dir).is_err());
        assert!(verify_bundle(&app, "1.0.0", &dir).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn database_backup_includes_wal_and_does_not_replace_live_data() {
        let dir = scratch();
        let path = dir.join("native.sqlite");
        let db = Connection::open(&path).unwrap();
        db.execute_batch(
            "PRAGMA journal_mode=WAL; CREATE TABLE test (n INTEGER); INSERT INTO test VALUES (1);",
        )
        .unwrap();
        let destination = dir.join("snapshot");
        private_dir(&destination).unwrap();
        backup(&dir, &destination).unwrap();
        db.execute_batch("UPDATE test SET n=2;").unwrap();
        let copy = Connection::open(destination.join("native.sqlite")).unwrap();
        let value = |db: &Connection| {
            db.query_row("SELECT n FROM test", [], |r| r.get::<_, i64>(0))
                .unwrap()
        };
        assert_eq!((value(&copy), value(&db)), (1, 2));
        assert!(backup(&dir, &destination).is_err());
        drop((db, copy));
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn swapping_twice_restores_the_prior_tree() {
        let dir = scratch();
        let app = dir.join(NAME);
        let prior = dir.join("other");
        private_dir(&app).unwrap();
        private_dir(&prior).unwrap();
        let id = app.metadata().unwrap().ino();
        swap(&app, &prior).unwrap();
        assert_eq!(prior.metadata().unwrap().ino(), id);
        swap(&app, &prior).unwrap();
        assert_eq!(app.metadata().unwrap().ino(), id);
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    #[ignore = "requires the actual sealed macOS release and its update channel"]
    fn release_archive() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../.local/github-release");
        let key = public_key(&std::env::var("VESIVO_RELEASE_UPDATER_PUBLIC_KEY").unwrap()).unwrap();
        let tag = std::env::var("VESIVO_RELEASE_TAG").unwrap();
        let manifest = if version(tag.strip_prefix('v').unwrap()).unwrap() >= [1, 2, 0] {
            "release.json"
        } else {
            "latest.json"
        };
        let candidate = Candidate::parse(&fs::read(root.join(manifest)).unwrap(), "0.0.0")
            .unwrap()
            .unwrap();
        assert_eq!(tag, format!("v{}", candidate.version));
        let bytes = fs::read(root.join(format!("Vesivo-{tag}-macos-arm64.app.tar.gz"))).unwrap();
        candidate.verify(&key, &bytes).unwrap();
        let dir = scratch();
        let app = extract(&bytes, &dir).unwrap();
        verify_bundle(&app, &candidate.version, &dir).unwrap();
        fs::remove_dir_all(dir).unwrap();
        if std::env::var("VESIVO_TEST_UPGRADE_PAIR").as_deref() == Ok("1") {
            exercise_upgrade(&key, &candidate.version, &bytes);
        }
    }

    // Optional rehearsal with two real signed archives. The executable never runs.
    fn exercise_upgrade(key: &PublicKey, target: &str, bytes: &[u8]) {
        let previous = Path::new(env!("CARGO_MANIFEST_DIR")).join("../.local/previous-release");
        let manifest = if previous.join("release.json").exists() {
            "release.json"
        } else {
            "latest.json"
        };
        let old = Candidate::parse(&fs::read(previous.join(manifest)).unwrap(), "0.0.0")
            .unwrap()
            .unwrap();
        let prior =
            fs::read(previous.join(format!("Vesivo-v{}-macos-arm64.app.tar.gz", old.version)))
                .unwrap();
        old.verify(key, &prior).unwrap();
        let dir = scratch();
        let app = extract(&prior, &dir).unwrap();
        let data = dir.join("data");
        let root = data.join("updates");
        private_dir(&data).unwrap();
        private_dir(&root).unwrap();
        let db = data.join("native.sqlite");
        Connection::open(&db)
            .unwrap()
            .execute_batch("CREATE TABLE messages (n INTEGER); INSERT INTO messages VALUES(1);")
            .unwrap();
        let activate = || {
            let next = stage_at(app.clone(), bytes, &old.version, target).unwrap();
            next.activate(&root, &data).unwrap();
            Activation::begin_at(root.clone(), app.clone(), target)
                .unwrap()
                .unwrap()
        };
        let pending = activate();
        pending.validate().unwrap();
        let snapshot = pending.tx.backup(&root).join("native.sqlite");
        // Simulate an interruption after the first database write.
        Connection::open(&db)
            .unwrap()
            .execute_batch("UPDATE messages SET n=2;")
            .unwrap();
        let retry = Activation::begin_at(root.clone(), app.clone(), target)
            .unwrap()
            .unwrap();
        assert!(retry.validate().is_err());
        retry.rollback().unwrap();
        assert!(
            Activation::begin_at(root.clone(), app.clone(), &old.version)
                .unwrap()
                .is_none()
        );
        verify_bundle(&app, &old.version, &dir).unwrap();
        let value = |file: &Path| {
            Connection::open(file)
                .unwrap()
                .query_row("SELECT n FROM messages", [], |r| r.get::<_, i64>(0))
                .unwrap()
        };
        assert_eq!((value(&snapshot), value(&db)), (1, 2));
        let success = activate();
        success.validate().unwrap();
        success.confirm().unwrap();
        success.confirm().unwrap();
        assert!(success.rollback().is_err());
        success.finish().unwrap();
        assert!(!root.join(PENDING).exists());
        verify_bundle(&app, target, &dir).unwrap();
        assert!(snapshot.exists());
        fs::remove_dir_all(dir).unwrap();
        println!("Verified signed bundle swap, interrupted activation, rollback and retry");
    }
}

#[cfg(test)]
#[path = "transition_tests.rs"]
mod transition_tests;
