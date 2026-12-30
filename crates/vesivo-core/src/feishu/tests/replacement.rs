use super::*;

const NEW: &str = "cli_NewApplication";
const FIRST_ID: &str = "20261225121839ABCD012345ABCDEFA0";
const SECOND_ID: &str = "20261225122322DEFA012345ABCDEFA9";

fn complete(me: &mut Service) {
    call(me, "connection.complete", json!({}));
    me.connection_tick().unwrap();
}

fn reject(me: &mut Service, h: &Mock, log: &str) {
    h.respond(
        "completeLogin",
        Ok(json!({"ok":false,"kind":"auth","subtype":"dpop_required",
        "reason":"bearer_issued","feishuLogId":log,"message":SECRET})),
    );
    complete(me);
}

fn first_failure(me: &mut Service, h: &Mock) {
    prepare(me);
    assert!(me.connection_view(false).get("bearerRecovery").is_none());
    me.connection_tick().unwrap();
    reject(me, h, FIRST_ID);
    assert_eq!(me.connection_view(false)["bearerRecovery"], "single");
    assert_eq!(h.count("authStatus"), 0);
    assert_eq!(h.count("userInfo"), 0);
}

fn select(me: &mut Service, h: &Mock, app: &str) -> PathBuf {
    call(me, "connection.start", json!({"mode":"replaceApp"}));
    assert_eq!(me.connection_view(false)["replacingApp"], true);
    let dir = me.selected_directory().unwrap();
    assert_ne!(dir, me.feishu_root());
    me.connection_tick().unwrap();
    assert!(
        s(&call(me, "connection.openBrowser", json!({}))["effect"]["openOfficialUrl"])
            .starts_with("https://open.feishu.cn/page/cli?")
    );
    h.respond("poll", Ok(json!({"client_id":app,"client_secret":SECRET})));
    me.connection_tick().unwrap();
    dir
}

fn diagnostic(me: &mut Service) -> String {
    let id = me.connection_view(false)["diagnosticId"].clone();
    let report = call(me, "diagnostics.export", json!({"id":id,"confirm":true}));
    s(&report["summary"]).to_owned()
}

#[test]
fn same_app_returns_before_config_or_oauth_and_original_retry_stays_pinned() {
    let (_dir, h, mut me) = fixture();
    first_failure(&mut me, &h);
    let original = fs::read(&h.config).unwrap();
    let id = me.connection_view(false)["diagnosticId"].clone();
    let attempt = me.connection["attemptId"].clone();
    let dir = select(&mut me, &h, APP);
    assert_eq!(me.connection_view(false)["bearerRecovery"], "same");
    assert_eq!(me.connection_view(false)["diagnosticId"], id);
    assert!(!dir.exists() && !me.replacing_app() && !me.connection_busy());
    assert_eq!(h.count("configInit"), 1);
    assert_eq!(h.count("beginLogin"), 1);
    assert_eq!(fs::read(&h.config).unwrap(), original);
    assert!(h.secure.lock().unwrap().is_empty());
    call(&mut me, "connection.start", json!({"mode":"reauthorize"}));
    me.connection_tick().unwrap();
    assert_eq!(me.connection["attemptId"], attempt);
    assert_eq!(h.count("begin"), 2);
    assert_eq!(h.count("beginLogin"), 2);
    assert!(
        h.cli_slots
            .lock()
            .unwrap()
            .iter()
            .all(|(_, slot)| slot.is_null())
    );
    complete(&mut me);
    assert_eq!(me.connection["identityState"], "awaiting_confirmation");
    assert!(me.connection_view(false).get("bearerRecovery").is_none());
}

#[test]
fn repeated_clicks_do_not_register_twice_and_cancel_retires_the_previous_same_app_notice() {
    let (_root, h, mut me) = fixture();
    first_failure(&mut me, &h);
    select(&mut me, &h, APP);
    assert_eq!(me.connection_view(false)["bearerRecovery"], "same");
    let request = json!({"requestId":me.id(),"method":"connection.start",
        "params":{"mode":"replaceApp"},"expectedRevision":me.revision().unwrap()});
    assert_eq!(me.handle(&request, false)["ok"], true);
    me.connection_tick().unwrap();
    let attempt = me.connection["attemptId"].clone();
    assert_eq!(me.handle(&request, false)["duplicate"], true);
    assert_eq!(me.connection["attemptId"], attempt);
    assert_eq!(h.count("begin"), 3);
    h.respond("poll", Ok(json!({"client_id":NEW,"client_secret":SECRET})));
    me.connection_tick().unwrap();
    call(&mut me, "connection.cancel", json!({}));
    assert_eq!(me.connection_view(false)["bearerRecovery"], "single");
    assert_eq!(me.handle(&request, false)["duplicate"], true);
    assert!(!me.connection_busy());
    assert_eq!(h.count("begin"), 3);
}

#[test]
fn two_distinct_failures_stop_creation_and_keep_diagnostics_tied_to_the_exchange() {
    let (root, h, mut me) = fixture();
    first_failure(&mut me, &h);
    let original = me.connection.clone();
    let first = diagnostic(&mut me);
    assert!(first.contains(FIRST_ID) && !first.contains(SECOND_ID));
    h.now.fetch_add(3000, SeqCst);
    let dir = select(&mut me, &h, NEW);
    reject(&mut me, &h, SECOND_ID);
    assert_eq!(me.connection["authorizationApp"], APP);
    assert_eq!(me.connection["attemptId"], original["attemptId"]);
    assert_eq!(me.connection_view(false)["bearerRecovery"], "multiple");
    assert_eq!(h.count("authStatus"), 0);
    assert!(!dir.exists() && !me.connection_busy());
    let second = diagnostic(&mut me);
    assert!(second.contains(SECOND_ID) && !second.contains(FIRST_ID));
    let tag = |report: &str| {
        report
            .lines()
            .find(|s| s.contains("本机应用标识"))
            .unwrap()
            .to_string()
    };
    assert_ne!(tag(&first), tag(&second));
    for text in [&first, &second] {
        for private in [APP, NEW, OWNER, SECRET, &me.profile_instance] {
            assert!(!text.contains(private));
        }
    }
    drop(me);
    let mut me = Service::open(&root.0, h.clone()).unwrap();
    assert_eq!(diagnostic(&mut me), second);
    assert!(
        me.connection_handle("connection.start", &json!({"mode":"replaceApp"}))
            .is_err()
    );
    call(&mut me, "connection.start", json!({"mode":"reauthorize"}));
    me.connection_tick().unwrap();
    reject(&mut me, &h, "20261225122322EXTRA\nsecret");
    assert_eq!(me.connection_view(false)["bearerRecovery"], "multiple");
    let retried = diagnostic(&mut me);
    assert_eq!(tag(&retried), tag(&first));
    assert!(retried.contains("本次未提供"));
    assert!(!retried.contains("EXTRA"));
    assert_eq!(h.count("begin"), 2);
}

#[test]
fn only_exact_bearer_issuance_allows_new_selection_and_old_diagnostic_is_recognized() {
    let (root, h, mut me) = fixture();
    prepare(&mut me);
    me.connection_tick().unwrap();
    h.respond(
        "completeLogin",
        Ok(json!({"ok":false,"kind":"auth","subtype":"dpop_required"})),
    );
    complete(&mut me);
    assert!(me.connection_view(false).get("bearerRecovery").is_none());
    assert!(
        me.connection_handle("connection.start", &json!({"mode":"replaceApp"}))
            .is_err()
    );
    call(&mut me, "connection.start", json!({"mode":"reauthorize"}));
    me.connection_tick().unwrap();
    reject(&mut me, &h, FIRST_ID);
    // Version 1.2.6 did not write the explicit connection flag.
    remove(&mut me.connection, "bearerIssued");
    me.changed().unwrap();
    drop(me);
    let mut me = Service::open(&root.0, h.clone()).unwrap();
    assert_eq!(me.connection_view(false)["bearerRecovery"], "single");
    let mut changed = config();
    changed["apps"][0]["appId"] = json!(NEW);
    h.write(&changed);
    assert!(
        me.connection_handle("connection.start", &json!({"mode":"replaceApp"}))
            .is_err()
    );
    let mut restored = config();
    restored["apps"][0]["dpopMode"] = me.connection["dpopMode"].clone();
    h.write(&restored);
    assert_eq!(h.count("begin"), 1);
    call(&mut me, "connection.start", json!({"mode":"replaceApp"}));
    assert!(
        me.connection_handle("connection.start", &json!({"mode":"replaceApp"}))
            .is_err()
    );
    assert!(
        me.connection_handle(
            "connection.prepare",
            &json!({"acceptIndependentStorage":true})
        )
        .is_err()
    );
    call(&mut me, "connection.cancel", json!({}));
    me.connection_tick().unwrap();
    assert_eq!(h.count("begin"), 1);
    assert_eq!(me.connection_view(false)["bearerRecovery"], "single");
}

#[test]
fn interrupted_selection_resumes_the_same_preparation_and_cancel_restores_the_original() {
    let (root, h, mut me) = fixture();
    first_failure(&mut me, &h);
    let original = me.connection.clone();
    let bytes = fs::read(&h.config).unwrap();
    call(&mut me, "connection.start", json!({"mode":"replaceApp"}));
    let path = me.selected_directory().unwrap();
    let attempt = me.connection["attemptId"].clone();
    me.connection_tick().unwrap();
    drop(me);
    let mut me = Service::open(&root.0, h.clone()).unwrap();
    assert_eq!(me.connection["configState"], "recovery_required");
    assert_eq!(me.connection_view(false)["replacingApp"], true);
    call(&mut me, "runtime.startup", json!({}));
    me.connection_tick().unwrap();
    assert_eq!(h.count("poll"), 1);
    assert!(
        me.connection_handle("connection.start", &json!({"mode":"create"}))
            .is_err()
    );
    assert!(
        me.connection_handle(
            "connection.archivePreparation",
            &json!({"confirm":true,"attemptId":attempt})
        )
        .is_err()
    );
    call(&mut me, "connection.start", json!({"mode":"restore"}));
    me.connection_tick().unwrap();
    assert_eq!(me.connection["attemptId"], attempt);
    assert_eq!(h.count("begin"), 2);
    assert_eq!(me.connection["oauthState"], "waiting_browser");
    call(&mut me, "connection.cancel", json!({}));
    me.connection_tick().unwrap();
    assert_eq!(me.connection, original);
    assert!(!path.exists());
    assert_eq!(fs::read(&h.config).unwrap(), bytes);
    assert_eq!(h.count("poll"), 1);
    assert!(h.secure.lock().unwrap().is_empty());
}

#[test]
fn non_bearer_candidate_failure_never_marks_two_apps_as_incompatible() {
    let (_root, h, mut me) = fixture();
    first_failure(&mut me, &h);
    let dir = select(&mut me, &h, NEW);
    h.respond(
        "completeLogin",
        Ok(json!({"ok":false,"kind":"network","message":SECRET})),
    );
    complete(&mut me);
    assert!(!dir.exists());
    assert_eq!(me.connection_view(false)["bearerRecovery"], "failed");
    assert_eq!(me.configured_app().unwrap(), APP);
    assert_eq!(h.count("authStatus"), 0);
    assert!(!diagnostic(&mut me).contains(FIRST_ID));
}

#[test]
fn upgrade_without_diagnostics_recognizes_only_the_exact_prior_issuance_result() {
    let (root, h, mut me) = fixture();
    first_failure(&mut me, &h);
    remove(&mut me.connection, "bearerIssued");
    me.set("diagnostics.failure", &V::Null).unwrap();
    let legacy = "飞书本次只返回了普通登录凭据（Bearer），缺少设备绑定（DPoP）。已保留配置，请联系飞书支持核对本次签发。";
    me.connection["reason"] = json!(format!("{legacy}未知"));
    me.changed().unwrap();
    drop(me);
    let mut me = Service::open(&root.0, h.clone()).unwrap();
    assert!(me.connection_view(false).get("bearerRecovery").is_none());
    me.connection["reason"] = json!(legacy);
    me.changed().unwrap();
    drop(me);
    let me = Service::open(&root.0, h.clone()).unwrap();
    let view = me.connection_view(false);
    assert_eq!(view["bearerRecovery"], "single");
    assert!(view["diagnosticId"].is_null());
    assert_eq!(h.count("beginLogin"), 1);
}

#[test]
fn rejected_or_expired_selection_returns_without_configuring_or_scheduling_any_retry() {
    for error in ["access_denied", "expired_token"] {
        let (_root, h, mut me) = fixture();
        first_failure(&mut me, &h);
        call(&mut me, "connection.start", json!({"mode":"replaceApp"}));
        me.connection_tick().unwrap();
        h.respond("poll", Ok(json!({"error":error})));
        me.connection_tick().unwrap();
        assert_eq!(me.connection_view(false)["bearerRecovery"], "failed");
        assert!(!me.connection_busy() && !me.replacing_app());
        assert_eq!(me.configured_app().unwrap(), APP);
        assert_eq!(h.count("configInit"), 1);
        assert_eq!(h.count("beginLogin"), 1);
        assert!(!diagnostic(&mut me).contains(FIRST_ID));
    }
}

#[test]
fn changed_configuration_between_exchange_and_result_never_counts_as_a_second_app() {
    let (_root, h, mut me) = fixture();
    first_failure(&mut me, &h);
    let path = select(&mut me, &h, NEW);
    let file = path.join("config/config.json");
    let result =
        json!({"ok":false,"kind":"auth","subtype":"dpop_required","reason":"bearer_issued"});
    me.await_authorization(
        false,
        Box::new(move || {
            Mock::write_config(&file, &config());
            Ok(Some(result.clone()))
        }),
    )
    .unwrap();
    assert_eq!(me.connection_view(false)["bearerRecovery"], "failed");
    assert_eq!(me.configured_app().unwrap(), APP);
    assert!(!path.exists());
}

fn with_existing_account(me: &mut Service, h: &Mock) -> String {
    login(me);
    let old = me.active_key().unwrap();
    me.paused = false;
    me.set("paused", &json!(false)).unwrap();
    me.aset("enabled", &json!(true)).unwrap();
    me.model = json!({"ready":true,"fingerprint":"fixture-preserved"});
    let grant = json!({"grantId":"grant","scope":"global","automatic":true,"expiresAtMs":null,"maxWindowsPerChat":null});
    me.db
        .execute(
            "INSERT INTO grants VALUES ('grant',?,?,'allowed')",
            params![old, grant.to_string()],
        )
        .unwrap();
    call(me, "connection.start", json!({"mode":"create"}));
    me.connection_tick().unwrap();
    reject(me, h, FIRST_ID);
    assert_eq!(me.connection_view(false)["bearerRecovery"], "single");
    old
}

fn allowed(me: &Service, key: &str) -> bool {
    me.db
        .exists(
            "SELECT 1 FROM grants WHERE account_key=? AND decision='allowed'",
            [key],
        )
        .unwrap()
}

#[test]
fn reselecting_the_bound_app_still_allows_checked_recovery_without_changing_inbox_or_agent() {
    let (_dir, h, mut me) = fixture();
    let owner = with_existing_account(&mut me, &h);
    let original = fs::read(&h.config).unwrap();
    let candidate = select(&mut me, &h, APP);
    assert!(!candidate.exists());
    let view = me.connection_view(false);
    assert_eq!(view["bearerRecovery"], "same");
    assert_eq!(view["canRestoreOriginal"], true);
    h.ops.lock().unwrap().clear();
    call(&mut me, "connection.start", json!({"mode":"restore"}));
    assert_eq!(*h.ops.lock().unwrap(), ["authStatus", "userInfo"]);
    assert!(me.verified_connection() && !me.paused);
    assert_eq!(me.active_key().unwrap(), owner);
    assert!(allowed(&me, &owner));
    assert_eq!(me.aget("enabled", V::Null).unwrap(), true);
    assert_eq!(me.model["fingerprint"], "fixture-preserved");
    assert_eq!(fs::read(&h.config).unwrap(), original);
}

#[test]
fn candidate_is_isolated_until_explicit_switch_and_new_profile_survives_restart() {
    check_isolated_candidate(false);
}

#[test]
fn new_bearer_app_is_separate_from_the_original_bound_profile_and_permissions() {
    check_isolated_candidate(true);
}

fn check_isolated_candidate(bearer: bool) {
    let (root, h, mut me) = fixture();
    let old = with_existing_account(&mut me, &h);
    h.unbound.store(bearer, SeqCst);
    let old_instance = me.config_instance.clone();
    let old_model = me.model.clone();
    let original = fs::read(&h.config).unwrap();
    h.cli_slots.lock().unwrap().clear();
    let dir = select(&mut me, &h, NEW);
    let slot = me.connection["cliSlot"].clone();
    let candidate = dir.join("config/config.json");
    assert_ne!(slot, old_instance);
    assert_eq!(me.configured_app().unwrap(), NEW);
    assert_eq!(me.active_key().unwrap(), old);
    assert_eq!(me.binding().unwrap()["appId"], APP);
    assert!(me.require_identity().is_err());
    complete(&mut me);
    assert_eq!(me.connection["identityState"], "awaiting_confirmation");
    assert_eq!(me.active_key().unwrap(), old);
    assert_eq!(me.config_instance, old_instance);
    assert!(allowed(&me, &old));
    assert_eq!(me.aget("enabled", V::Null).unwrap(), true);
    assert!(!me.paused && !me.verified_connection());
    assert_eq!(me.connection_view(false)["readReady"], false);
    assert_eq!(me.connection_view(false)["replacingApp"], true);
    for private in [
        APP,
        NEW,
        SECRET,
        "cliSlot",
        "previousConnection",
        "pendingBinding",
    ] {
        assert!(!me.connection_view(false).to_string().contains(private));
    }
    let pending = me.connection["pendingBinding"].clone();
    assert_eq!(pending["configInstance"], slot);
    assert_eq!(pending["appId"], NEW);
    assert!(
        me.connection_handle("connection.start", &json!({"mode":"create"}))
            .is_err()
    );
    call(&mut me, "connection.confirmIdentity", json!({}));
    assert_eq!(h.count("authStatus"), 3);
    assert_eq!(h.count("userInfo"), 3);
    let new_key = me.active_key().unwrap();
    assert_ne!(new_key, old);
    assert_eq!(me.binding().unwrap(), pending);
    assert_eq!(me.config_instance, slot);
    assert_eq!(me.model, old_model);
    assert_eq!(
        me.connection["refresh"]["tokenType"],
        if bearer { "Bearer" } else { "DPoP" }
    );
    assert_eq!(
        me.connection["dpopMode"],
        if bearer { "preferred" } else { "required" }
    );
    assert_eq!(me.aget("enabled", V::Null).unwrap(), false);
    assert!(me.paused && me.verified_connection() && !me.replacing_app());
    assert_eq!(me.connection["scopeGranted"], json!(READ_SCOPES));
    assert!(!allowed(&me, &new_key) && !allowed(&me, &old));
    assert!(
        me.db
            .exists("SELECT 1 FROM accounts WHERE account_key=?", [&old])
            .unwrap()
    );
    assert_eq!(fs::read(&h.config).unwrap(), original);
    assert!(candidate.is_file());
    assert!(
        h.cli_slots
            .lock()
            .unwrap()
            .iter()
            .any(|(name, v)| name == "completeLogin" && *v == slot)
    );
    assert!(h.cli_slots.lock().unwrap().iter().all(|(_, v)| *v == slot));
    drop(me);
    let mut me = Service::open(&root.0, h.clone()).unwrap();
    call(&mut me, "runtime.startup", json!({}));
    me.connection_tick().unwrap();
    assert!(me.verified_connection());
    assert_eq!(me.active_key().unwrap(), new_key);
    assert_eq!(me.configured_app().unwrap(), NEW);
    assert!(h.cli_slots.lock().unwrap().iter().all(|(_, v)| *v == slot));
    // When the new profile later hits an issuance error, it becomes the
    // rollback target for the next choice, never the legacy directory.
    call(&mut me, "connection.start", json!({"mode":"create"}));
    me.connection_tick().unwrap();
    reject(&mut me, &h, FIRST_ID);
    let other = select(&mut me, &h, "cli_Third");
    call(&mut me, "connection.cancel", json!({}));
    assert_eq!(me.connection["cliSlot"], slot);
    assert_eq!(me.configured_app().unwrap(), NEW);
    assert!(candidate.is_file() && !other.exists());
}

#[test]
fn restart_does_not_confirm_candidate_and_changed_identity_or_dpop_blocks_switch() {
    let (root, h, mut me) = fixture();
    let old = with_existing_account(&mut me, &h);
    let original = me.connection.clone();
    let path = select(&mut me, &h, NEW);
    complete(&mut me);
    drop(me);
    h.ops.lock().unwrap().clear();
    let mut me = Service::open(&root.0, h.clone()).unwrap();
    call(&mut me, "runtime.startup", json!({}));
    me.connection_tick().unwrap();
    assert!(h.ops.lock().unwrap().is_empty());
    assert_eq!(me.connection["identityState"], "awaiting_confirmation");
    for (field, value) in [
        ("appId", APP),
        ("userOpenId", "ou_another"),
        ("dpopKeyStatus", "missing"),
    ] {
        let mut changed = status();
        changed["data"]["appId"] = json!(NEW);
        changed["data"][field] = json!(value);
        h.respond("authStatus", Ok(changed));
        assert!(
            me.connection_handle("connection.confirmIdentity", &json!({}))
                .is_err()
        );
        assert_eq!(me.active_key().unwrap(), old);
        assert!(allowed(&me, &old));
        assert!(!me.verified_connection());
    }
    assert_eq!(h.count("userInfo"), 0);
    h.respond(
        "userInfo",
        Ok(success(json!({"userOpenId":OWNER,"tenantId":"other"}))),
    );
    assert!(
        me.connection_handle("connection.confirmIdentity", &json!({}))
            .is_err()
    );
    call(&mut me, "connection.cancel", json!({}));
    assert_eq!(me.connection, original);
    assert_eq!(me.active_key().unwrap(), old);
    assert!(allowed(&me, &old));
    assert_eq!(me.aget("enabled", V::Null).unwrap(), true);
    assert!(!me.paused && !path.exists());
}

#[test]
fn failed_commit_cannot_move_active_key_or_revoke_original_grants() {
    let (_root, h, mut me) = fixture();
    let old = with_existing_account(&mut me, &h);
    let instance = me.config_instance.clone();
    select(&mut me, &h, NEW);
    complete(&mut me);
    me.db
        .execute_batch(
            "CREATE TEMP TRIGGER refuse_switch BEFORE UPDATE ON settings
        WHEN NEW.key='configInstance' BEGIN SELECT RAISE(ABORT, 'synthetic'); END;",
        )
        .unwrap();
    let request = json!({"method":"connection.confirmIdentity","params":{},"requestId":me.id(),
        "expectedRevision":me.revision().unwrap()});
    let result = me.handle(&request, false);
    assert_eq!(result["ok"], false);
    assert_eq!(me.active_key().unwrap(), old);
    assert_eq!(me.get("configInstance", V::Null).unwrap(), instance);
    assert_eq!(me.config_instance, instance);
    assert_eq!(me.get("connection", V::Null).unwrap(), me.connection);
    assert!(allowed(&me, &old) && !me.paused && !me.verified_connection());
    assert_eq!(me.aget("enabled", V::Null).unwrap(), true);
    me.db.execute_batch("DROP TRIGGER refuse_switch").unwrap();
    call(&mut me, "connection.confirmIdentity", json!({}));
    assert_eq!(me.binding().unwrap()["appId"], NEW);
}

#[test]
fn tampered_profile_or_config_path_cannot_alias_the_original() {
    let (_root, h, mut me) = fixture();
    first_failure(&mut me, &h);
    let original = fs::read(&h.config).unwrap();
    call(&mut me, "connection.start", json!({"mode":"replaceApp"}));
    let candidate = me.selected_directory().unwrap();
    let id = me.connection["cliSlot"].clone();
    for invalid in [json!("../"), V::Null, json!(me.config_instance)] {
        me.connection["cliSlot"] = invalid;
        assert!(me.validate_app_selection().is_err());
    }
    me.connection["cliSlot"] = id;
    fs::remove_dir(candidate.join("config")).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(h.config.parent().unwrap(), candidate.join("config")).unwrap();
    #[cfg(windows)]
    drop(crate::platform::create_private_file(candidate.join("config")).unwrap());
    assert!(me.configured_app().is_err());
    #[cfg(unix)]
    call(&mut me, "connection.cancel", json!({}));
    #[cfg(windows)]
    assert!(
        me.connection_handle("connection.cancel", &json!({}))
            .is_err()
    );
    assert_eq!(fs::read(&h.config).unwrap(), original);
    assert_eq!(me.configured_app().unwrap(), APP);
}
