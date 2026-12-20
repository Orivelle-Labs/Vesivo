// Compiled only in an isolated copy of each staged candidate's test harness.
use super::*;
use crate::{model, takeover};
use rusqlite::Connection;
use std::os::unix::fs::DirBuilderExt;
struct Reject;
impl model::Vault for Reject {
    fn set(&self, _: &str, _: &[u8]) -> NativeResult<()> {
        panic!("credential write")
    }
    fn get(&self, _: &str) -> NativeResult<Vec<u8>> {
        panic!("credential read")
    }
    fn delete(&self, _: &str) -> NativeResult<()> {
        panic!("credential deletion")
    }
}

// Logical bytes at defined checkpoints. This excludes filesystem overhead.
fn file_bytes(root: &Path) -> u64 {
    fs::read_dir(root)
        .unwrap()
        .map(|item| {
            let entry = item.unwrap();
            assert!(!entry.file_type().unwrap().is_symlink());
            if entry.file_type().unwrap().is_dir() {
                file_bytes(&entry.path())
            } else {
                entry.metadata().unwrap().len()
            }
        })
        .sum()
}

#[test]
fn candidate_opens_legacy_store_without_credentials_or_external_login() {
    let stage = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let run = stage.parent().unwrap();
    let version = env!("CARGO_PKG_VERSION");
    let kind = match version {
        "1.1.0" => "T",
        "1.2.0" => "R",
        _ => panic!("wrong version"),
    };
    let app = run.join(kind).join("Vesivo.app");
    let resources = app.join("Contents/Resources/resources");
    let data = run.join(FIXTURE.0);
    if kind == "T" {
        fs::DirBuilder::new().mode(0o700).create(&data).unwrap();
        let db = Connection::open(data.join("client.sqlite")).unwrap();
        db.execute_batch(include_str!("takeover/tests/legacy-client.sql"))
            .unwrap();
        let key: String = db
            .query_row("SELECT account_key FROM accounts", [], |r| r.get(0))
            .unwrap();
        assert!(key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit()));
        let account = data.join("accounts").join(key);
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&account)
            .unwrap();
        Connection::open(account.join("messages.sqlite"))
            .unwrap()
            .execute_batch(include_str!("takeover/tests/legacy-messages.sql"))
            .unwrap();
        Connection::open(data.join("native.sqlite")).unwrap().execute_batch("
            CREATE TABLE model_config(id INTEGER PRIMARY KEY CHECK(id=1),endpoint TEXT NOT NULL,model TEXT NOT NULL,key_account TEXT NOT NULL);
            INSERT INTO model_config VALUES(1,'https://offline.invalid/v1','fixture','existing-key');
            CREATE TABLE native_receipts(request_id TEXT PRIMARY KEY,method TEXT NOT NULL,status TEXT NOT NULL);
            INSERT INTO native_receipts VALUES('previous-request','model.save','started');
            PRAGMA user_version=2;").unwrap();
        drop(db);
        assert!(
            matches!(takeover::Takeover::begin(&data,"1.2.0",None),Err(e) if e.kind=="unsupported")
        );
    }
    let mut record = None;
    for attempt in 1..=2 {
        let before = file_bytes(&data);
        let lock = fs::File::open(&data).unwrap();
        lock.try_lock().unwrap();
        let guard = takeover::Takeover::begin(&data, version, None).unwrap();
        let prepared = file_bytes(&data);
        let assets = verify_assets(&resources).unwrap();
        let helper = transition::helper(&assets.cli).unwrap();
        assert_eq!(helper, app.join(transition::HELPER));
        let model = Arc::new(
            model::ModelStore::open_with_vault(&data.join("native.sqlite"), Arc::new(Reject))
                .unwrap(),
        );
        assert!(
            matches!(model.claim("previous-request", "model.save"),Err(e) if e.kind=="conflict")
        );
        let worker = Worker::start(assets, helper, &data, model, Arc::new(|_| {})).unwrap();
        worker.sync_model_metadata().unwrap();
        let snapshot = worker.internal("snapshot", json!({}), None).unwrap();
        assert_eq!(snapshot["ok"], true);
        assert_eq!(snapshot["data"]["runtime"]["engine"], "rust");
        assert_eq!(
            snapshot["data"]["connection"]["identityState"],
            "unverified"
        );
        assert_eq!(snapshot["data"]["writesEnabled"], false);
        assert_eq!(snapshot["data"]["data"]["messageCount"], 2);
        assert!(!snapshot.to_string().contains("existing-key"));
        guard.checked().unwrap();
        let checked = file_bytes(&data);
        guard.commit().unwrap();
        let committed = file_bytes(&data);
        guard.cleanup().unwrap();
        takeover::registered(&data, version).unwrap();
        worker.stop().unwrap();
        drop(worker);
        assert!(!data.join("client.owner").exists());
        let stopped = file_bytes(&data);
        println!(
            "{kind}, launch {attempt}: logical bytes before={before}, prepared={prepared}, checked={checked}, committed={committed}, stopped={stopped}"
        );
        let db = Connection::open(data.join("client.sqlite")).unwrap();
        let raw: String = db
            .query_row(
                "SELECT value FROM settings WHERE key='takeover.v1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let reg: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(reg["status"], "completed");
        assert_eq!(reg["target"], version);
        assert_eq!(reg["lastCompletedVersion"], version);
        assert_eq!(reg["from"], if kind == "T" { "legacy" } else { "1.1.0" });
        assert_eq!(reg["manifestVersion"], if kind == "T" { 4 } else { 5 });
        assert_eq!(
            reg["dataVersions"],
            json!({"native":6,"client":2,"messages":1})
        );
        if let Some(first) = record.replace(reg.clone()) {
            assert_eq!(first, reg, "restart must not recreate the migration record");
        }
        let key: String = db
            .query_row("SELECT account_key FROM accounts", [], |r| r.get(0))
            .unwrap();
        assert_eq!(key, FIXTURE.1);
        let messages =
            Connection::open(data.join("accounts").join(&key).join("messages.sqlite")).unwrap();
        let rows: i64 = messages.query_row("SELECT count(*) FROM messages WHERE account_key = ? AND ((message_id='om_history' AND baseline=1) OR (message_id='om_fresh' AND baseline=0))", [&key], |r| r.get(0)).unwrap();
        assert_eq!(rows, 2);
        assert!(
            db.prepare("SELECT 1 FROM grants WHERE decision='allowed'")
                .unwrap()
                .exists([])
                .unwrap()
        );
        assert!(
            Connection::open(data.join("native.sqlite"))
                .unwrap()
                .prepare("SELECT 1 FROM model_config WHERE key_account='existing-key'")
                .unwrap()
                .exists([])
                .unwrap()
        );
        println!(
            "{kind}, launch {attempt}: verified compiled resource pins, helper, locks, preserved 2 messages, grant and model reference, no credential operation"
        );
    }
}
