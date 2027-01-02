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
const CLEANUP: &str = "cleanup.json";
#[path = "update_cleanup.rs"]
mod cleanup;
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
    rename_with(app, other, libc::RENAME_SWAP)
}

fn rename_with(from: &Path, to: &Path, flags: libc::c_uint) -> NativeResult<()> {
    let a = CString::new(from.as_os_str().as_bytes()).map_err(|_| error(INVALID))?;
    let b = CString::new(to.as_os_str().as_bytes()).map_err(|_| error(INVALID))?;
    // SAFETY: both arguments are NUL-terminated and live for the duration of the call.
    if unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), flags) } != 0 {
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

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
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
    activation: Activation,
    armed: bool,
}
pub(super) enum Outcome {
    Installed,
    Recoverable(crate::protocol::NativeError),
    Unverified,
}
impl Drop for Staged {
    fn drop(&mut self) {
        if !self.armed {
            // A busy refusal or a failed extraction can occur before activation.
            // A failed cleanup leaves its receipt for another attempt on startup.
            let _ = self.activation.retire(false);
        }
    }
}
pub(super) fn stage(root: PathBuf, bytes: Vec<u8>, target: &str) -> NativeResult<Staged> {
    stage_at(root, installed()?, &bytes, CURRENT, target)
}
fn permitted_hop(current: &str, target: &str) -> NativeResult<()> {
    valid(manifest::channel::valid_transition(
        version(current)?,
        version(target)?,
    ))
}
fn stage_at(
    root: PathBuf,
    app: PathBuf,
    bytes: &[u8],
    current: &str,
    target: &str,
) -> NativeResult<Staged> {
    let staged = Staged::reserve(root, app, current, target)?;
    let a = &staged.activation;
    let sibling = a.tx.sibling(&a.app);
    verify_bundle(&a.app, current, &sibling)?;
    let bundle = extract(bytes, &sibling)?;
    verify_bundle(&bundle, target, &sibling)?;
    Ok(staged)
}
impl Staged {
    // Publish the original installer's two linked receipts *before* the
    // first extraction or SQLite snapshot. Until the exchange, both a kill
    // and a normal cancellation leave the original app as the live inode.
    fn reserve(root: PathBuf, app: PathBuf, current: &str, target: &str) -> NativeResult<Self> {
        // Apply the live channel policy before publishing either receipt.
        // Existing transactions still resume with the original permitted_hop.
        valid(online_hop(version(current)?, version(target)?))?;
        private_dir(&root)?;
        valid(!cleanup::exists(&root.join(PENDING))? && !cleanup::exists(&root.join(CLEANUP))?)?;
        let mut tx = Transaction {
            id: uuid::Uuid::new_v4(),
            from: current.to_owned(),
            to: target.to_owned(),
            original: io(app.metadata())?.ino(),
            replacement: 0,
        };
        let sibling = tx.sibling(&app);
        let backup = tx.backup(&root);
        let bundle = sibling.join(NAME);
        let receipt = backup.join(PENDING);
        io(fs::DirBuilder::new().mode(0o700).create(&sibling))?;
        if let Err(e) = fs::DirBuilder::new().mode(0o700).create(&backup) {
            let _ = fs::remove_dir(&sibling);
            return io(Err(e));
        }
        let result = (|| {
            io(fs::create_dir(&bundle))?;
            tx.replacement = io(bundle.metadata())?.ino();
            cleanup::write(&receipt, &tx)?;
            cleanup::sync(&backup)?;
            cleanup::sync(&sibling)?;
            cleanup::sync(sibling.parent().ok_or_else(|| error(STORAGE))?)?;
            io(fs::hard_link(&receipt, root.join(PENDING)))
        })();
        if let Err(e) = result {
            // Nothing has been copied yet. Do not remove a pre-existing journal.
            let _ = fs::remove_file(receipt);
            let _ = fs::remove_dir(backup);
            let _ = fs::remove_dir(bundle);
            let _ = fs::remove_dir(sibling);
            return Err(e);
        }
        let staged = Self {
            activation: Activation { app, root, tx },
            armed: false,
        };
        cleanup::sync(&staged.activation.root)?;
        Ok(staged)
    }
    pub(super) fn activate(mut self, data: &Path) -> Outcome {
        match self.backup_and_exchange(data) {
            Ok(()) => Outcome::Installed,
            Err(e) if self.can_relaunch().is_ok() => Outcome::Recoverable(e),
            Err(_) => Outcome::Unverified,
        }
    }
    // A failed sync can be reported *after* the swap. Match the live
    // directory against the transaction and recheck its signature before
    // asking the OS to relaunch anything at the installed path.
    fn can_relaunch(&self) -> NativeResult<()> {
        let a = &self.activation;
        let applied = self.armed && a.check_pair(true).is_ok();
        if !applied {
            a.check_pair(false)?;
        }
        let version = if applied { &a.tx.to } else { &a.tx.from };
        verify_bundle(&a.app, version, &a.tx.sibling(&a.app))?;
        a.check_pair(applied)
    }
    fn backup_and_exchange(&mut self, data: &Path) -> NativeResult<()> {
        let a = &self.activation;
        valid(a.root == data.join("updates"))?;
        a.check_pair(false)?;
        let sibling = a.tx.sibling(&a.app);
        backup(data, &a.tx.backup(&a.root))?;
        verify_bundle(&sibling.join(NAME), &a.tx.to, &sibling)?;
        self.exchange()
    }
    fn exchange(&mut self) -> NativeResult<()> {
        let a = &self.activation;
        a.check_pair(false)?;
        self.armed = true;
        swap(&a.app, &a.tx.sibling(&a.app).join(NAME))?;
        // An interrupted exchange is identified by its two directory inodes.
        cleanup::sync(a.app.parent().ok_or_else(|| error(STORAGE))?)?;
        cleanup::sync(&a.tx.sibling(&a.app))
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
        if !cleanup::exists(&root.join(PENDING))? && !cleanup::exists(&root.join(CLEANUP))? {
            return Ok(None);
        }
        Self::begin_at(root, installed()?, CURRENT)
    }
    fn begin_at(root: PathBuf, app: PathBuf, current: &str) -> NativeResult<Option<Self>> {
        private_dir(&root)?;
        if cleanup::exists(&root.join(CLEANUP))? {
            cleanup::resume(&root, &app, current)?;
            return Ok(None);
        }
        if !cleanup::exists(&root.join(PENDING))? {
            return Ok(None);
        }
        let tx: Transaction = cleanup::read(&root.join(PENDING), 2)?;
        permitted_hop(&tx.from, &tx.to)?;
        let activation = Self { app, root, tx };
        if current == activation.tx.from {
            // Interrupted before swap or a completed rollback. No business data is replayed.
            activation.retire(false)?;
            return Ok(None);
        }
        valid(current == activation.tx.to)?;
        activation.check_pair(true)?;
        let sibling = activation.tx.sibling(&activation.app);
        verify_bundle(&sibling.join(NAME), &activation.tx.from, &sibling)?;
        Ok(Some(activation))
    }
    pub(crate) fn id(&self) -> uuid::Uuid {
        self.tx.id
    }
    pub(crate) fn confirmed(&self) -> NativeResult<bool> {
        let path = self.tx.backup(&self.root).join("confirmed");
        if !cleanup::exists(&path)? {
            return Ok(false);
        }
        valid(cleanup::read::<Transaction>(&path, 1)? == self.tx)?;
        Ok(true)
    }
    pub(crate) fn confirm(&self) -> NativeResult<()> {
        self.check_pair(true)?;
        if self.confirmed()? {
            return Ok(());
        }
        let dir = self.tx.backup(&self.root);
        let marker = io(dir.join("starting").symlink_metadata())?;
        valid(marker.is_file() && marker.len() == 0 && marker.nlink() == 1)?;
        let tmp = dir.join(format!("confirm-{}", uuid::Uuid::new_v4()));
        cleanup::write(&tmp, &self.tx)?;
        rename_with(&tmp, &dir.join("confirmed"), libc::RENAME_EXCL)?;
        cleanup::sync(&dir)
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
        self.check_pair(true)?;
        valid(!self.confirmed()?)?;
        let sibling = self.tx.sibling(&self.app);
        let prior = sibling.join(NAME);
        verify_bundle(&prior, &self.tx.from, &sibling)?;
        // The host has restored the data before requesting an app rollback.
        // The original 1.0.0 binary will only remove the sibling and pending
        // link. Remove snapshots first so it cannot strand message copies.
        if self.tx.from == "1.0.0" {
            self.clear_legacy_snapshots()?;
        }
        swap(&self.app, &prior)?;
        cleanup::sync(&sibling)?;
        cleanup::sync(self.app.parent().ok_or_else(|| error(STORAGE))?)
    }
    pub(crate) fn finish(self) -> NativeResult<()> {
        self.retire(true)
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
            assert!(online_hop(
                version(source).unwrap(),
                version(target).unwrap()
            ));
        }
        for (source, target) in [
            ("1.0.0", "1.2.0"),
            ("1.0.0", "1.1.1"),
            ("1.1.0", "1.1.0"),
            ("1.2.0", "1.1.0"),
            ("0.0.99", "1.2.0"),
        ] {
            assert!(permitted_hop(source, target).is_err());
            assert!(!online_hop(
                version(source).unwrap(),
                version(target).unwrap()
            ));
        }
    }

    #[test]
    fn a_new_install_cannot_reserve_a_major_or_skip_a_minor() {
        let data = scratch();
        let root = data.join("updates");
        for target in ["1.4.0", "2.0.0", "3.2.18"] {
            assert!(Staged::reserve(root.clone(), data.join(NAME), "1.2.17", target).is_err());
            assert!(!root.exists());
        }
        fs::remove_dir_all(data).unwrap();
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
        let manifest = manifest_name(version(tag.strip_prefix('v').unwrap()).unwrap());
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
        if manifest == "release.json" {
            assert_eq!(
                std::env::var("VESIVO_TEST_UPGRADE_PAIR").as_deref(),
                Ok("1")
            );
            let previous = root.with_file_name("previous-release");
            assert_eq!(
                fs::read(root.join("latest.json")).unwrap(),
                fs::read(previous.join("latest.json")).unwrap()
            );
        }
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
        if target == "1.2.0" {
            assert_eq!(old.version, "1.1.0");
            assert_eq!(manifest, "latest.json");
        } else if version(target).unwrap() > [1, 2, 0] {
            assert_eq!(
                std::env::var("VESIVO_PREVIOUS_TAG").unwrap(),
                format!("v{}", old.version)
            );
            assert!(version(&old.version).unwrap() >= [1, 2, 0]);
            assert_eq!(manifest, "release.json");
        }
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
        let client = data.join("client.sqlite");
        Connection::open(&client).unwrap().execute_batch(
            "CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT); INSERT INTO settings VALUES('paused','false');"
        ).unwrap();
        let paused = |file: &Path| {
            Connection::open_with_flags(file, OpenFlags::SQLITE_OPEN_READ_ONLY)
                .unwrap()
                .query_row("SELECT value FROM settings WHERE key='paused'", [], |r| {
                    r.get::<_, String>(0)
                })
                .unwrap()
        };
        // The worker has stopped, then the backup cannot create its first
        // file. The original signed bundle must still be safe to relaunch.
        let failure = stage_at(root.clone(), app.clone(), bytes, &old.version, target).unwrap();
        fs::write(
            failure.activation.tx.backup(&root).join("native.sqlite"),
            [],
        )
        .unwrap();
        assert!(matches!(failure.activate(&data), Outcome::Recoverable(_)));
        assert!(!root.join(PENDING).exists());
        assert_eq!(paused(&client), "false");
        let activate = || {
            let next = stage_at(root.clone(), app.clone(), bytes, &old.version, target).unwrap();
            assert!(matches!(next.activate(&data), Outcome::Installed));
            Activation::begin_at(root.clone(), app.clone(), target)
                .unwrap()
                .unwrap()
        };
        let pending = activate();
        pending.validate().unwrap();
        assert_eq!(
            paused(&pending.tx.backup(&root).join("client.sqlite")),
            "false"
        );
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
        let value = |file: &Path| {
            Connection::open(file)
                .unwrap()
                .query_row("SELECT n FROM messages", [], |r| r.get::<_, i64>(0))
                .unwrap()
        };
        assert_eq!((value(&snapshot), value(&db)), (1, 2));
        retry.rollback().unwrap();
        assert!(
            Activation::begin_at(root.clone(), app.clone(), &old.version)
                .unwrap()
                .is_none()
        );
        verify_bundle(&app, &old.version, &dir).unwrap();
        assert_eq!(value(&db), 2);
        assert!(!snapshot.exists());
        assert_eq!(paused(&client), "false");
        Connection::open(&client)
            .unwrap()
            .execute("UPDATE settings SET value='true' WHERE key='paused'", [])
            .unwrap();
        let success = activate();
        assert_eq!(
            paused(&success.tx.backup(&root).join("client.sqlite")),
            "true"
        );
        success.validate().unwrap();
        success.confirm().unwrap();
        success.confirm().unwrap();
        assert!(success.rollback().is_err());
        success.finish().unwrap();
        assert!(!root.join(PENDING).exists());
        verify_bundle(&app, target, &dir).unwrap();
        assert!(!snapshot.exists());
        assert_eq!(paused(&client), "true");
        fs::remove_dir_all(dir).unwrap();
        println!("Verified signed bundle swap, interrupted activation, rollback and retry");
    }
}

#[cfg(test)]
#[path = "transition_tests.rs"]
mod transition_tests;
