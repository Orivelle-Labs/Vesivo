use super::super::super::tests::scratch;
use super::*;

fn fixture() -> (PathBuf, Staged, PathBuf) {
    fixture_for("1.1.0", "1.2.0")
}

fn fixture_for(from: &str, to: &str) -> (PathBuf, Staged, PathBuf) {
    let data = scratch();
    let root = data.join("updates");
    let app = data.join(NAME);
    private_dir(&app).unwrap();
    let staged = Staged::reserve(root.clone(), app, from, to).unwrap();
    let account = "a".repeat(64);
    let messages = data.join("accounts").join(&account);
    fs::create_dir_all(&messages).unwrap();
    Connection::open(messages.join("messages.sqlite"))
        .unwrap()
        .execute_batch("CREATE TABLE test(n TEXT); INSERT INTO test VALUES ('synthetic message')")
        .unwrap();
    let dir = staged.activation.tx.backup(&root);
    backup(&data, &dir).unwrap();
    let snapshot = dir.join(format!("{account}.sqlite"));
    let value: String = Connection::open_with_flags(&snapshot, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .unwrap()
        .query_row("SELECT n FROM test", [], |r| r.get(0))
        .unwrap();
    assert_eq!(value, "synthetic message");
    (data, staged, snapshot)
}

fn restart(data: &Path, current: &str) -> NativeResult<()> {
    let a = Activation::begin_at(data.join("updates"), data.join(NAME), current)?;
    assert!(a.is_none());
    Ok(())
}

fn assert_clean(data: &Path, tx: &Transaction, applied: bool) {
    let root = data.join("updates");
    assert!(!root.join(PENDING).exists());
    assert!(!root.join(CLEANUP).exists());
    assert!(!tx.backup(&root).exists());
    assert!(!tx.sibling(&data.join(NAME)).exists());
    assert_eq!(node(&data.join(NAME)).unwrap().1, tx.pair(applied).0);
    assert!(
        data.join("accounts")
            .join("a".repeat(64))
            .join("messages.sqlite")
            .is_file()
    );
}

#[test]
fn cancelled_reverted_and_interrupted_backup_never_strand_messages() {
    for phase in ["drop", "during-backup", "before-swap", "after-rollback"] {
        let (data, mut staged, snapshot) = fixture();
        let a = &staged.activation;
        let tx = a.tx.clone();
        assert!(Staged::reserve(a.root.clone(), a.app.clone(), &tx.from, &tx.to).is_err());
        if phase == "drop" {
            drop(staged);
        } else {
            if phase == "during-backup" {
                fs::write(&snapshot, b"partial").unwrap();
                fs::write(snapshot.with_extension("sqlite-journal"), b"partial").unwrap();
            }
            if phase == "after-rollback" {
                let other = tx.sibling(&a.app).join(NAME);
                swap(&a.app, &other).unwrap();
                fs::write(snapshot.parent().unwrap().join("starting"), []).unwrap();
                swap(&a.app, &other).unwrap();
            }
            // Leave exactly the files that would survive a process exit.
            staged.armed = true;
            drop(staged);
            restart(&data, &tx.from).unwrap();
        }
        restart(&data, &tx.from).unwrap();
        assert_clean(&data, &tx, false);
        fs::remove_dir_all(data).unwrap();
    }
}

fn published(applied: bool) -> (PathBuf, Activation, PathBuf) {
    let (data, mut staged, snapshot) = fixture();
    let a = &staged.activation;
    let a = Activation {
        root: a.root.clone(),
        app: a.app.clone(),
        tx: a.tx.clone(),
    };
    if applied {
        staged.exchange().unwrap();
        fs::write(snapshot.parent().unwrap().join("starting"), []).unwrap();
        a.confirm().unwrap();
    } else {
        staged.armed = true;
        drop(staged);
    }
    fs::write(a.root.join("update.tar.gz"), "archive").unwrap();
    a.prepare_cleanup(applied).unwrap();
    (data, a, snapshot)
}

#[test]
fn cleanup_restarts_on_both_sides_of_each_unlink() {
    for applied in [false, true] {
        for phase in 0..=5 {
            let (data, a, snapshot) = published(applied);
            let other = a.tx.sibling(&a.app);
            let version = if applied { &a.tx.to } else { &a.tx.from };
            if phase >= 1 {
                fs::remove_file(a.root.join(PENDING)).unwrap();
            }
            if phase >= 2 {
                fs::remove_file(snapshot).unwrap();
            }
            if phase >= 3 {
                fs::remove_dir_all(a.tx.backup(&a.root)).unwrap();
            }
            if phase >= 4 {
                fs::remove_dir_all(other.join(NAME)).unwrap();
            }
            if phase >= 5 {
                fs::remove_dir(other).unwrap();
            }
            restart(&data, version).unwrap();
            restart(&data, version).unwrap();
            assert_clean(&data, &a.tx, applied);
            assert_eq!(a.root.join("update.tar.gz").exists(), !applied);
            fs::remove_dir_all(data).unwrap();
        }
    }
}

#[test]
fn legacy_rollback_keeps_its_receipt_but_not_message_copies() {
    let (data, mut staged, snapshot) = fixture_for("1.0.0", "1.1.0");
    let a = &staged.activation;
    let a = Activation {
        root: a.root.clone(),
        app: a.app.clone(),
        tx: a.tx.clone(),
    };
    staged.exchange().unwrap();
    a.check_pair(true).unwrap();
    let journal = a.root.join("takeover.json");
    fs::write(&journal, "still restoring").unwrap();
    assert!(a.clear_legacy_snapshots().is_err());
    assert!(snapshot.is_file());
    fs::remove_file(journal).unwrap();
    a.clear_legacy_snapshots().unwrap();
    a.clear_legacy_snapshots().unwrap();
    assert!(!snapshot.exists());
    a.check_pair(true).unwrap();
    swap(&a.app, &a.tx.sibling(&a.app).join(NAME)).unwrap();
    restart(&data, &a.tx.from).unwrap();
    assert_clean(&data, &a.tx, false);
    fs::remove_dir_all(data).unwrap();
}

#[test]
fn cleanup_cannot_delete_a_replaced_download_or_unrelated_backup() {
    let (data, a, _) = published(true);
    let archive = a.root.join("update.tar.gz");
    fs::rename(&archive, data.join("original-download")).unwrap();
    fs::write(&archive, "new").unwrap();
    let unrelated = a.root.join(format!("backup-{}", uuid::Uuid::new_v4()));
    private_dir(&unrelated).unwrap();
    fs::write(unrelated.join("native.sqlite"), "keep").unwrap();
    restart(&data, &a.tx.to).unwrap();
    assert_clean(&data, &a.tx, true);
    assert_eq!(fs::read(archive).unwrap(), b"new");
    assert_eq!(fs::read(unrelated.join("native.sqlite")).unwrap(), b"keep");
    fs::remove_dir_all(data).unwrap();
}

#[test]
fn never_dispose_an_unconfirmed_exchange_or_a_mismatched_backup() {
    let (data, mut staged, snapshot) = fixture();
    let a = &staged.activation;
    let a = Activation {
        root: a.root.clone(),
        app: a.app.clone(),
        tx: a.tx.clone(),
    };
    staged.exchange().unwrap();
    assert!(a.prepare_cleanup(true).is_err());
    assert!(a.prepare_cleanup(false).is_err());
    let receipt = a.tx.backup(&a.root).join(PENDING);
    fs::remove_file(&receipt).unwrap();
    write(&receipt, &a.tx).unwrap();
    assert!(a.check_pair(true).is_err());
    assert!(snapshot.is_file());
    assert!(a.root.join(PENDING).is_file());
    assert!(!a.root.join(CLEANUP).exists());
    fs::remove_dir_all(data).unwrap();
}

#[test]
fn failed_activation_cannot_relaunch_a_replaced_application_directory() {
    let (data, staged, _) = fixture();
    let app = &staged.activation.app;
    fs::rename(app, data.join("original")).unwrap();
    private_dir(app).unwrap();
    assert!(matches!(staged.activate(&data), Outcome::Unverified));
    assert!(data.join("original").is_dir() && data.join(NAME).is_dir());
    fs::remove_dir_all(data).unwrap();
}

#[test]
fn never_clean_unrelated_or_replaced_directories() {
    for kind in [
        "backup",
        "sibling",
        "bundle",
        "symlink",
        "unknown-file",
        "wrong-version",
    ] {
        let (data, a, snapshot) = published(true);
        fs::remove_file(a.root.join(PENDING)).unwrap();
        let other = a.tx.sibling(&a.app);
        let dir = a.tx.backup(&a.root);
        let mut version = &a.tx.to;
        match kind {
            "symlink" => {
                let old = data.join("moved");
                fs::rename(&dir, &old).unwrap();
                std::os::unix::fs::symlink(old, &dir).unwrap();
            }
            "unknown-file" => fs::write(dir.join("personal"), "keep").unwrap(),
            "wrong-version" => version = &a.tx.from,
            _ => {
                let path = match kind {
                    "backup" => dir.clone(),
                    "sibling" => other.clone(),
                    _ => other.join(NAME),
                };
                fs::rename(&path, data.join("moved")).unwrap();
                private_dir(&path).unwrap();
                fs::write(path.join("personal"), "keep").unwrap();
            }
        }
        assert!(restart(&data, version).is_err());
        assert!(dir.is_dir() && other.is_dir());
        if kind != "backup" {
            assert!(snapshot.is_file());
        }
        assert!(a.root.join(CLEANUP).is_file());
        fs::remove_dir_all(data).unwrap();
    }
}
