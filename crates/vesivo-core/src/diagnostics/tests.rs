use super::*;
use std::{
    fs,
    sync::atomic::{AtomicI64, Ordering::SeqCst},
};

const NOW: i64 = 1_800_000_000_000;
struct Local(AtomicI64);
impl Host for Local {
    fn now(&self) -> i64 {
        self.0.load(SeqCst)
    }
    fn emit(&self, _: V) {
        panic!("diagnostics must not publish business state")
    }
    fn call(&self, _: &str, _: V) -> Result<V> {
        panic!("unexpected external operation")
    }
}
struct Dir(PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn fixture() -> (Dir, Arc<Local>, Service) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../.local/diagnostic-tests")
        .join(Uuid::new_v4().to_string());
    crate::platform::create_private_dir_all(&root).unwrap();
    let dir = Dir(root.canonicalize().unwrap());
    let host = Arc::new(Local(AtomicI64::new(NOW)));
    let service = Service::open(&dir.0, host.clone()).unwrap();
    (dir, host, service)
}
fn request(sv: &mut Service, m: &str, p: V) -> V {
    sv.handle(
        &json!({"requestId":Uuid::new_v4(),"method":m,"params":p}),
        false,
    )
}
fn list(sv: &mut Service) -> V {
    let r = request(sv, "diagnostics.list", json!({}));
    assert_eq!(r["ok"], true);
    r["data"].clone()
}
fn fail_login(sv: &mut Service) {
    sv.connection["sessionId"] = json!(Uuid::new_v4());
    sv.auth_begin(Operation::Authorize);
    sv.auth_step(Stage::Config);
    sv.auth_step(Stage::Browser);
    sv.auth_step(Stage::Wait);
    sv.auth_step(Stage::Exchange);
    sv.auth_end(Code::BearerIssued, None);
}
#[test]
fn retention_expires_diagnostics_on_an_idle_tick_without_new_writes() {
    for days in [1, 3, 7] {
        let (_dir, h, mut sv) = fixture();
        assert_eq!(
            sv.handle(
                &json!({"requestId":"start","method":"runtime.startup","params":{}}),
                true
            )["ok"],
            true
        );
        let version = list(&mut sv)["version"].clone();
        assert_eq!(
            request(
                &mut sv,
                "diagnostics.configure",
                json!({"version":version,"enabled":true,"days":days})
            )["ok"],
            true
        );
        fail_login(&mut sv);
        sv.db.execute(
            "INSERT INTO agent_calls VALUES ('fixture','task','policy',1,'interrupted',2,?,?)",
            rusqlite::params![json!({"known":false,"apiLocalDiagnostic":{"stage":"http_wait_entered","termination":"stopped"},
                "diagnosticCode":"model_http_422","httpDiagnostic":{"httpStatus":422,"errorCode":"model_unavailable"}}).to_string(), NOW],
        ).unwrap();
        let revision = sv.revision().unwrap();
        h.0.store(NOW + days * 86_400_000 - 3_600_000, SeqCst);
        sv.tick().unwrap();
        assert_eq!(items(&list(&mut sv)["records"]).len(), 1);
        assert!(sv.db.exists("SELECT 1 FROM agent_calls WHERE json_type(usage_json,'$.apiLocalDiagnostic')='object'",[]).unwrap());
        h.0.fetch_add(3_600_000, SeqCst);
        sv.tick().unwrap();
        assert!(
            !sv.db
                .exists(
                    "SELECT 1 FROM settings WHERE key GLOB 'diagnostics.record:*'",
                    []
                )
                .unwrap()
        );
        assert!(sv.db.exists("SELECT 1 FROM agent_calls WHERE status='interrupted' AND reserved_tokens=2 AND usage_json=?", [json!({"known":false}).to_string()]).unwrap());
        assert_eq!(sv.revision().unwrap(), revision);
    }
}

#[test]
fn scoped_settings_pause_expiry_and_explicit_clear_are_independent_of_business_revisions() {
    let (dir, h, mut sv) = fixture();
    let initial = list(&mut sv);
    assert_eq!(initial["settings"], json!({"enabled":true,"days":7}));
    let revision = sv.revision().unwrap();
    fail_login(&mut sv);
    let old = list(&mut sv);
    let old_id = old["records"][0]["id"].clone();
    assert!(old_id.is_string());
    let change = json!({"version":old["version"],"enabled":false,"days":1});
    let saved = request(&mut sv, "diagnostics.configure", change.clone());
    assert_eq!(saved["ok"], true);
    assert_eq!(
        request(&mut sv, "diagnostics.configure", change)["error"]["kind"],
        "conflict"
    );
    fail_login(&mut sv);
    let paused = list(&mut sv);
    assert_eq!(paused["records"][0]["temporary"], true);
    assert_eq!(paused["records"][1]["id"], old_id);
    assert_eq!(sv.revision().unwrap(), revision);
    assert!(!sv.db.exists("SELECT 1 FROM requests", []).unwrap());
    drop(sv);
    let mut sv = Service::open(&dir.0, h.clone()).unwrap();
    let reopened = list(&mut sv);
    assert_eq!(reopened["settings"], json!({"enabled":false,"days":1}));
    assert_eq!(items(&reopened["records"]).len(), 1);
    h.0.store(NOW + 86_400_001, SeqCst);
    sv.cleanup_diagnostics();
    assert!(items(&list(&mut sv)["records"]).is_empty());
    assert!(
        !sv.db
            .exists(
                "SELECT 1 FROM settings WHERE key GLOB 'diagnostics.record:*'",
                []
            )
            .unwrap()
    );
    fail_login(&mut sv);
    let clear = json!({"version":list(&mut sv)["version"],"confirm":true});
    let cleared = request(&mut sv, "diagnostics.clear", clear.clone());
    assert_eq!(cleared["ok"], true);
    assert_eq!(cleared["data"]["records"], json!([]));
    assert!(sv.current_diagnostic_id().is_none());
    assert_eq!(
        request(&mut sv, "diagnostics.clear", clear)["error"]["kind"],
        "conflict"
    );
    assert_eq!(list(&mut sv)["settings"]["enabled"], false);
}
#[test]
fn rejected_fields_and_corrupt_storage_never_provide_a_log_injection_channel() {
    let (_dir, _host, mut sv) = fixture();
    for (m, p) in [
        ("diagnostics.list", json!({"account":"other"})),
        (
            "diagnostics.export",
            json!({"id":Uuid::new_v4(),"confirm":true,"path":"test.txt"}),
        ),
        (
            "diagnostics.export",
            json!({"id":Uuid::new_v4(),"confirm":false}),
        ),
        (
            "diagnostics.configure",
            json!({"version":"a".repeat(64),"enabled":true,"days":8}),
        ),
        (
            "diagnostics.clear",
            json!({"version":"a".repeat(64),"confirm":false}),
        ),
        ("diagnostics.clear", json!({"confirm":true})),
        ("diagnostics.record", json!({"message":"injected"})),
    ] {
        assert_eq!(request(&mut sv, m, p)["error"]["kind"], "validation");
    }
    fail_login(&mut sv);
    let id = list(&mut sv)["records"][0]["id"].clone();
    sv.db.execute("UPDATE settings SET value=json_set(value,'$.extra','DO_NOT_FORWARD') WHERE key GLOB 'diagnostics.record:*'",[]).unwrap();
    let view = list(&mut sv);
    assert_eq!(view["records"], json!([]));
    assert!(!view.to_string().contains("DO_NOT_FORWARD"));
    assert_eq!(
        request(
            &mut sv,
            "diagnostics.export",
            json!({"id":id,"confirm":true})
        )["error"]["kind"],
        "conflict"
    );
    sv.set(
        "diagnostics.preferences.v1",
        &json!({"days":5,"enabled":true}),
    )
    .unwrap();
    fail_login(&mut sv);
    let damaged = list(&mut sv);
    assert_eq!(damaged["unavailable"], true);
    assert_eq!(damaged["records"][0]["temporary"], true);
    assert!(!damaged.to_string().contains("DO_NOT_FORWARD"));
}
#[test]
fn local_history_evicts_the_oldest_entries_and_enforces_a_total_byte_budget() {
    let (_dir, h, mut sv) = fixture();
    for i in 0..501 {
        h.0.store(NOW + i, SeqCst);
        fail_login(&mut sv);
    }
    let records = list(&mut sv);
    assert_eq!(items(&records["records"]).len(), 500);
    assert_eq!(
        records["records"][0]["id"],
        json!(sv.current_diagnostic_id().unwrap())
    );
    // Pad valid JSON with whitespace to exercise the independent size limit.
    sv.db.execute("UPDATE settings SET value=value||printf('%5000s','') WHERE key GLOB 'diagnostics.record:*'",[]).unwrap();
    h.0.store(NOW + 502, SeqCst);
    fail_login(&mut sv);
    let (bytes,count):(i64,i64)=sv.db.query_row("SELECT sum(length(key)+length(CAST(value AS BLOB))),count(*) FROM settings WHERE key GLOB 'diagnostics.record:*'",[],|r|Ok((r.get(0)?,r.get(1)?))).unwrap();
    assert!(bytes <= 2_000_000 && (1..500).contains(&count));
    assert_eq!(
        list(&mut sv)["records"][0]["id"],
        json!(sv.current_diagnostic_id().unwrap())
    );
}
#[test]
fn storage_write_failure_leaves_only_the_failing_attempt_in_memory() {
    let (_dir, _host, mut sv) = fixture();
    sv.db.execute_batch("CREATE TEMP TRIGGER reject_record BEFORE INSERT ON settings WHEN new.key GLOB 'diagnostics.record:*' BEGIN SELECT RAISE(ABORT,'blocked'); END;").unwrap();
    fail_login(&mut sv);
    let current = list(&mut sv);
    assert_eq!(current["records"][0]["temporary"], true);
    assert!(
        !sv.db
            .exists(
                "SELECT 1 FROM settings WHERE key GLOB 'diagnostics.record:*'",
                []
            )
            .unwrap()
    );
    assert!(sv.db.is_autocommit());
    sv.auth_begin(Operation::Authorize);
    assert_eq!(list(&mut sv)["records"], json!([]));
}
