use super::*;
use std::{fs, sync::Mutex};
const NOW: i64 = 1710000000000;
#[derive(Default)]
struct Local(Mutex<Vec<i64>>);
impl Host for Local {
    fn emit(&self, event: V) {
        assert_eq!(event["event"], "state");
        self.0
            .lock()
            .unwrap()
            .push(n(&event["snapshot"]["revision"]));
    }
    fn call(&self, kind: &str, _: V) -> Result<V> {
        panic!("unexpected external call: {kind}")
    }
    fn now(&self) -> i64 {
        NOW
    }
    fn id(&self) -> String {
        "fixture-id".to_owned()
    }
}
struct Dir(PathBuf);
impl Dir {
    fn new() -> Self {
        let p = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../.local/regression")
            .join(uuid::Uuid::new_v4().to_string());
        crate::platform::create_private_dir_all(&p).unwrap();
        Self(p.canonicalize().unwrap())
    }
    fn open(&self, host: &Arc<Local>) -> Service {
        Service::open(&self.0, host.clone()).unwrap()
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}
fn oracle() -> V {
    parse(include_str!("oracle.json")).unwrap()
}
fn observation(service: &mut Service, host: &Local, r: &V) -> V {
    let v = service.handle(r, internal_method(s(&r["method"])));
    let events = std::mem::take(&mut *host.0.lock().unwrap());
    json!([
        v["ok"],
        v["revision"],
        v["error"]["kind"],
        yes(&v["duplicate"]),
        events
    ])
}
#[test]
fn fresh_snapshot_and_hashes_match_javascript_except_engine() {
    let dir = Dir::new();
    let host = Arc::new(Local::default());
    let mut service = dir.open(&host);
    let o = oracle();
    assert_eq!(o["now"], NOW);
    assert_eq!(binding_key(&o["binding"]).unwrap(), o["key"]);
    assert_eq!(digest(&o["value"]), o["sha"]);
    let mut expected = o["snapshot"].clone();
    assert_eq!(
        expected["runtime"]
            .as_object_mut()
            .unwrap()
            .remove("nodeVersion"),
        Some(json!("v24.18.0"))
    );
    expected["runtime"]["engine"] = json!("rust");
    expected["communicationAvailable"] = json!(false);
    // The archived client shared the daily switch and hour with weekly maintenance.
    expected["agent"]["learning"]["weekly"] = json!(true);
    expected["agent"]["learning"]["weeklyHour"] = json!(22);
    // Picture learning is independent of text consent. No historical
    // picture is eligible on a fresh installation or an unconfigured account.
    expected["agent"]["learning"]["includeImages"] = json!(false);
    expected["agent"]["learning"]["imagesSince"] = V::Null;
    assert_eq!(service.snapshot().unwrap(), expected);
    for _ in 0..3 {
        service.tick().unwrap();
    }
    assert_eq!(service.snapshot().unwrap(), expected);
}
#[test]
fn every_method_on_empty_storage_matches_js_admission_and_revision() {
    let o = oracle();
    let results = o["admission"].as_object().unwrap();
    let fields: V = parse(include_str!("contract.json")).unwrap();
    assert_eq!(results.len(), 59);
    assert_eq!(
        fields["fields"]["chats.markRead"],
        json!(["chatId", "activityId"])
    );
    assert_eq!(
        fields["fields"]["tasks.handled"],
        json!(["action", "chatId", "changeId"])
    );
    assert_eq!(
        fields["fields"]["tasks.local"],
        json!([
            "action", "taskId", "version", "title", "note", "dueAtMs", "dueDay", "entries",
            "changeId"
        ])
    );
    assert_eq!(
        fields["fields"].as_object().unwrap().len(),
        results.len() + 19
    );
    for (m, parameters) in [
        ("runtime.cancelUpdate", json!(["prepareId"])),
        ("chats.pin", json!(["chatId", "hours"])),
        (
            "tasks.deleteCompleted",
            json!(["workVersion", "taskIds", "selection", "selectionDigest"]),
        ),
        (
            "tasks.delegate",
            json!([
                "action",
                "instruction",
                "chatId",
                "messageId",
                "focusItemId",
                "sourceTaskId",
                "suggestionId",
                "taskId",
                "version",
                "text",
                "note"
            ]),
        ),
        ("reading.mentions", json!(["enabled"])),
        (
            "data.topics",
            json!(["chatId", "filter", "query", "offset", "limit", "threadId"]),
        ),
        (
            "memory.organize",
            json!(["modelFingerprint", "memoryVersion"]),
        ),
        (
            "memory.resolve",
            json!(["action", "groupId", "text", "memoryId", "changeId"]),
        ),
        ("communication.get", json!(["chatId"])),
        (
            "communication.save",
            json!(["chatId", "version", "profile", "members", "clearMembers"]),
        ),
        ("communication.suggestions", json!([])),
        (
            "communication.resolve",
            json!(["action", "id", "alias", "changeId"]),
        ),
        ("diagnostics.list", json!([])),
        (
            "diagnostics.configure",
            json!(["version", "enabled", "days"]),
        ),
        ("diagnostics.clear", json!(["version", "confirm"])),
        ("diagnostics.export", json!(["id", "confirm"])),
    ] {
        assert_eq!(fields["fields"][m], parameters);
    }
    let mut failures = vec![];
    for (method, expected) in results {
        assert!(fields["fields"][method].is_array());
        let dir = Dir::new();
        let host = Arc::new(Local::default());
        let mut sv = dir.open(&host);
        let r = json!({"requestId":method,"method":method,"params":{},"expectedRevision":0});
        let actual = observation(&mut sv, &host, &r);
        if actual != *expected {
            failures.push(format!("{method} expected {expected} got {actual}"))
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
#[test]
fn organizing_without_a_local_owner_is_refused() {
    let dir = Dir::new();
    let host = Arc::new(Local::default());
    let mut sv = dir.open(&host);
    let r = json!({"requestId":"organize","method":"memory.organize","params":{"modelFingerprint":"f".repeat(64),"memoryVersion":"version-1"},"expectedRevision":0});
    assert_eq!(sv.handle(&r, false)["error"]["kind"], "auth");
    assert!(host.0.lock().unwrap().is_empty());
}
#[test]
fn close_preference_survives_other_edits_and_restart() {
    let dir = Dir::new();
    let host = Arc::new(Local::default());
    let mut sv = dir.open(&host);
    for (id, params, expected) in [
        (
            "quit",
            json!({"appearance":"light","defaultMarker":false,"closeBehavior":"quit"}),
            true,
        ),
        (
            "old",
            json!({"appearance":"dark","defaultMarker":true}),
            true,
        ),
        (
            "bad",
            json!({"appearance":"light","defaultMarker":false,"closeBehavior":"hide"}),
            false,
        ),
        (
            "null",
            json!({"appearance":"light","defaultMarker":false,"closeBehavior":null}),
            false,
        ),
    ] {
        let r = json!({"method":"preferences.save","params":params,"requestId":id,
            "expectedRevision":sv.snapshot().unwrap()["revision"]});
        let result = sv.handle(&r, false);
        assert_eq!(result["ok"], expected, "{result}");
        if !expected {
            assert_eq!(result["error"]["kind"], "validation");
        }
    }
    drop(sv);
    let prefs = dir.open(&host).snapshot().unwrap()["preferences"].clone();
    assert_eq!(prefs["appearance"], "dark");
    assert_eq!(prefs["defaultMarker"], true);
    assert_eq!(prefs["closeBehavior"], "quit");
}
#[test]
fn lifecycle_events_duplicates_and_update_barrier_match_js() {
    let dir = Dir::new();
    let host = Arc::new(Local::default());
    let mut sv = dir.open(&host);
    for row in items(&oracle()["sequence"]) {
        assert_eq!(
            observation(&mut sv, &host, &row["request"]),
            row["expected"],
            "{}",
            row["request"]
        );
    }
    drop(sv);
    let sv = dir.open(&host);
    let value = sv.snapshot().unwrap();
    assert_eq!(
        value["preferences"],
        json!({"appearance":"dark","defaultMarker":true,"automaticUpdates":false})
    );
    assert_eq!(value["runtime"]["paused"], true);
    assert!(!sv.maintenance && !sv.startup_handled && !sv.sleeping);
}
#[test]
fn update_handoff_retains_run_state_on_abort_restart_and_retry() {
    for paused in [false, true] {
        let dir = Dir::new();
        let host = Arc::new(Local::default());
        let mut sv = dir.open(&host);
        let set = json!({"method":"runtime.pause","requestId":"set","params":{"paused":paused},
            "expectedRevision":sv.revision().unwrap()});
        assert_eq!(sv.handle(&set, false)["ok"], true);
        let rev = sv.revision().unwrap();
        let prepare =
            |id: &str| json!({"method":"runtime.prepareUpdate","requestId":id,"params":{}});
        let release = |id: &str| json!({"method":"runtime.cancelUpdate","requestId":"native-release","params":{"prepareId":id}});
        let mut change = json!({"method":"preferences.save","requestId":"edit","expectedRevision":rev,
            "params":{"appearance":"dark","defaultMarker":true}});
        let first = "native-first";
        assert_eq!(sv.handle(&prepare(first), true)["data"]["ready"], true);
        assert_eq!(sv.handle(&release(first), false)["ok"], false);
        assert_ne!(
            sv.handle(&release("native-other"), true)["data"]["released"],
            true
        );
        assert_eq!(sv.handle(&change, false)["ok"], false);
        assert_eq!(sv.prepared_update.as_deref(), Some(first));
        assert_eq!(sv.handle(&release(first), true)["data"]["released"], true);
        assert!(sv.prepared_update.is_none());
        assert_eq!(sv.snapshot().unwrap()["runtime"]["paused"], paused);
        assert_eq!(sv.revision().unwrap(), rev);
        assert_eq!(sv.handle(&change, false)["ok"], true);
        assert_eq!(
            sv.handle(&prepare("native-retry"), true)["data"]["ready"],
            true
        );
        assert_ne!(sv.handle(&release(first), true)["data"]["released"], true);
        assert_eq!(sv.prepared_update.as_deref(), Some("native-retry"));
        drop(sv);
        let mut next = dir.open(&host);
        assert!(!next.maintenance && next.prepared_update.is_none());
        assert_eq!(next.snapshot().unwrap()["runtime"]["paused"], paused);
        change["requestId"] = json!("after");
        change["expectedRevision"] = json!(next.revision().unwrap());
        assert_eq!(next.handle(&change, false)["ok"], true);
    }
}

#[test]
fn update_cancellation_cannot_release_data_maintenance_or_change_sleep() {
    let dir = Dir::new();
    let host = Arc::new(Local::default());
    let mut sv = dir.open(&host);
    let prepare = json!({"method":"runtime.prepareUpdate","requestId":"native-first","params":{}});
    let release = json!({"method":"runtime.cancelUpdate","requestId":"native-release","params":{"prepareId":"native-first"}});
    sv.maintenance = true;
    assert_eq!(sv.handle(&prepare, true)["ok"], false);
    assert_ne!(sv.handle(&release, true)["data"]["released"], true);
    assert!(sv.maintenance);
    sv.maintenance = false;
    assert_eq!(sv.handle(&prepare, true)["ok"], true);
    sv.maintenance = true;
    assert_eq!(sv.handle(&release, true)["data"]["released"], true);
    assert!(sv.maintenance);
    sv.maintenance = false;
    assert_eq!(sv.handle(&prepare, true)["ok"], true);
    let sleep = json!({"method":"runtime.sleep","requestId":"native-sleep","params":{}});
    assert_eq!(sv.handle(&sleep, true)["ok"], true);
    assert_eq!(sv.handle(&release, true)["data"]["released"], true);
    assert!(!sv.maintenance && sv.sleeping);
    assert_eq!(sv.handle(&prepare, true)["ok"], false);
}

#[test]
fn removed_methods_internal_commands_and_extra_fields_cannot_claim_receipts() {
    let dir = Dir::new();
    let host = Arc::new(Local::default());
    let mut sv = dir.open(&host);
    let contract = parse(include_str!("contract.json")).unwrap();
    for method in items(&contract["internal"])
        .iter()
        .cloned()
        .chain([json!("tasks.review"), json!("memory.samples")])
    {
        let r = json!({"method":method,"params":{},"expectedRevision":0,"requestId":"native-fake"});
        assert_eq!(sv.handle(&r, false)["error"]["kind"], "validation");
    }
    for (m, _) in contract["fields"].as_object().unwrap() {
        let r =
            json!({"method":m,"params":{"extra":true},"expectedRevision":0,"requestId":"invalid"});
        assert_eq!(sv.handle(&r, true)["error"]["kind"], "validation");
    }
    assert_eq!(sv.revision().unwrap(), 0);
    assert!(!sv.db.exists("SELECT 1 FROM requests", []).unwrap());
}
#[test]
fn malformed_legacy_task_rolls_back_all_boot_repairs_and_releases_owner() {
    let dir = Dir::new();
    let host = Arc::new(Local::default());
    let sv = dir.open(&host);
    assert!(Service::open(&dir.0, host.clone()).is_err());
    sv.db.execute_batch("INSERT INTO requests VALUES('crash','preferences.save','d','started',NULL,0);
        INSERT INTO runs(run_id,grant_id,account_key,chat_id,status,started_ms) VALUES('one','g','a','c','running',0);
        INSERT INTO agent_tasks VALUES('t','a','c','b','running','broken');").unwrap();
    drop(sv);
    assert!(Service::open(&dir.0, host.clone()).is_err());
    assert!(!dir.0.join("client.owner").exists());
    let db = Connection::open(dir.0.join("client.sqlite")).unwrap();
    assert!(
        db.exists(
            "SELECT 1 FROM requests WHERE status='started' AND error_kind IS NULL",
            []
        )
        .unwrap()
    );
    assert!(
        db.exists("SELECT 1 FROM runs WHERE status='running'", [])
            .unwrap()
    );
    db.execute("DELETE FROM agent_tasks WHERE task_id='t'", [])
        .unwrap();
    drop(db);
    let sv = dir.open(&host);
    assert!(
        sv.db
            .exists(
                "SELECT 1 FROM requests WHERE status='interrupted' AND error_kind='unknown'",
                []
            )
            .unwrap()
    );
    assert!(
        sv.db
            .exists(
                "SELECT 1 FROM runs WHERE status='interrupted' AND error_kind='process'",
                []
            )
            .unwrap()
    );
}
