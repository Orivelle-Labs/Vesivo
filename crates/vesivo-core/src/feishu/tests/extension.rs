use super::*;

const LOG: &str = "20261230185008SYNTHETIC123";

#[test]
fn broader_read_grants_count_but_a_second_required_scope_cannot_be_skipped() {
    let mut scopes = json!([
        "docx:document",
        "drive:drive:readonly",
        "bitable:app",
        "calendar:calendar:readonly"
    ]);
    let available = granted_capabilities(&scopes);
    for capability in [
        "documents",
        "legacy_docs",
        "spreadsheets",
        "bases",
        "calendar_read",
    ] {
        assert!(available.contains(&capability));
    }
    for missing in [
        "document_media",
        "cloud_files",
        "calendar_create",
        "calendar_invite",
        "reply",
    ] {
        assert!(!available.contains(&missing));
    }
    let requested = tool_scopes(&scopes, &json!(["document_media", "cloud_files"])).unwrap();
    assert_eq!(
        requested,
        [
            READ_SCOPES,
            &[
                "calendar:calendar:readonly",
                "docs:document.media:download",
                "docs:permission.member:auth",
                "drive:file:download",
            ]
        ]
        .concat()
    );
    scopes
        .as_array_mut()
        .unwrap()
        .push(json!("docs:permission.member:auth"));
    let available = granted_capabilities(&scopes);
    assert!(available.contains(&"document_media") && available.contains(&"cloud_files"));
}

fn request() -> V {
    json!({"confirm":true,"capabilities":["reply","message_search"]})
}
fn begin(me: &mut Service) {
    call(me, "connection.authorizeTools", request());
    assert!(!me.verified_connection());
    me.connection_tick().unwrap();
    assert_eq!(me.connection["oauthState"], "waiting_browser");
}
fn complete(me: &mut Service) {
    call(me, "connection.complete", json!({}));
    me.connection_tick().unwrap();
}
fn reject(me: &mut Service, h: &Mock) {
    h.respond(
        "completeLogin",
        Ok(json!({"ok":false,"kind":"auth","subtype":"dpop_required",
        "reason":"bearer_issued","feishuLogId":LOG,"message":SECRET})),
    );
    complete(me);
    assert_eq!(me.connection["identityState"], "restoring");
    assert!(!me.verified_connection());
    assert_eq!(me.connection_view(false)["canOpenBrowser"], false);
}

#[test]
fn existing_reply_and_broader_permissions_do_not_start_an_exchange_or_stop_the_account() {
    let (_dir, h, mut me) = fixture();
    login(&mut me);
    let view = me.connection_view(false);
    let before = me.connection.clone();
    let epoch = me.epoch;
    h.ops.lock().unwrap().clear();
    for caps in [
        json!(["reply"]),
        json!([
            "calendar_read",
            "calendar_create",
            "calendar_invite",
            "documents",
            "reply"
        ]),
    ] {
        for key in items(&caps) {
            assert!(contains(&view["grantedCapabilities"], s(key)));
        }
        let p = json!({"capabilities":caps,"confirm":true});
        assert_eq!(
            me.connection_handle("connection.authorizeTools", &p)
                .unwrap_err()
                .kind,
            "conflict"
        );
    }
    for caps in [json!(["reply", "reply"]), json!(["unknown"]), json!([])] {
        let p = json!({"capabilities":caps,"confirm":true});
        assert_eq!(
            me.connection_handle("connection.authorizeTools", &p)
                .unwrap_err()
                .kind,
            "validation"
        );
    }
    assert!(!contains(&view["grantedCapabilities"], "message_search"));
    assert_eq!(me.epoch, epoch);
    assert_eq!(me.connection, before);
    assert!(me.verified_connection() && !me.connection_busy());
    assert!(h.ops.lock().unwrap().is_empty());
}

#[test]
fn bearer_issuance_rechecks_original_dpop_and_preserves_inbox_grant_and_diagnostics() {
    let (dir, h, mut me) = fixture();
    login(&mut me);
    call(
        &mut me,
        "reading.inbox",
        json!({"confirm":true,"drafts":false,"modelFingerprint":null}),
    );
    let grants = me.grants().unwrap();
    assert_eq!(grants.len(), 1);
    let owner = me.active_key().unwrap();
    let config = fs::read(&h.config).unwrap();
    let paused = me.paused;
    h.ops.lock().unwrap().clear();
    begin(&mut me);
    let ask = &h.login_scopes.lock().unwrap()[1].clone();
    for scope in ["im:message.send_as_user", MESSAGE_SEARCH] {
        assert_eq!(items(ask).iter().filter(|s| *s == scope).count(), 1);
    }
    assert!(me.connection_view(false)["grantedCapabilities"].is_null());
    reject(&mut me, &h);
    assert_eq!(
        *h.ops.lock().unwrap(),
        ["beginLogin", "preferDpop", "completeLogin", "requireDpop"]
    );
    me.connection_tick().unwrap();
    assert!(me.verified_connection());
    assert_eq!(me.active_key().unwrap(), owner);
    assert_eq!(me.grants().unwrap(), grants);
    assert_eq!(me.paused, paused);
    assert_eq!(fs::read(&h.config).unwrap(), config);
    let view = me.connection_view(false);
    assert_eq!(view["dpopPinned"], true);
    assert_eq!(view["refresh"]["tokenType"], "DPoP");
    assert_eq!(view["readReady"], true);
    assert_eq!(view["scopeGranted"], scopes());
    assert!(s(&view["extensionNotice"]).contains("未绑定本机"));
    for field in [
        "extension",
        "dpopFailure",
        "bearerRecovery",
        "diagnosticId",
        "canRestoreOriginal",
    ] {
        assert!(view.get(field).is_none(), "{field}");
    }
    assert_eq!(
        *h.ops.lock().unwrap(),
        [
            "beginLogin",
            "preferDpop",
            "completeLogin",
            "requireDpop",
            "authStatus",
            "userInfo"
        ]
    );
    let history = call(&mut me, "diagnostics.list", json!({}));
    assert!(items(&history["records"]).iter().any(|r| r["warn"] == true
        && s(&r["summary"]).contains("bearer_issued")
        && s(&r["summary"]).contains(LOG)));
    assert!(!history.to_string().contains(SECRET));
    drop(me);
    let mut me = Service::open(&dir.0, h.clone()).unwrap();
    call(&mut me, "runtime.startup", json!({}));
    me.connection_tick().unwrap();
    assert!(me.verified_connection());
    assert!(me.connection_view(false)["extensionNotice"].is_null());
    assert_eq!(h.count("completeLogin"), 1);
    assert_eq!(me.grants().unwrap(), grants);
}

#[test]
fn decline_timeout_cancel_and_interruption_recover_only_the_original_verified_session() {
    for case in [
        "begin",
        "declined",
        "network",
        "cancel",
        "expired",
        "idle_expiry",
        "restart",
        "polling",
    ] {
        let (dir, h, mut me) = fixture();
        login(&mut me);
        let key = me.active_key().unwrap();
        h.ops.lock().unwrap().clear();
        if case == "begin" {
            h.respond("beginLogin", Ok(denied("network")));
            call(&mut me, "connection.authorizeTools", request());
            me.connection_tick().unwrap();
        } else {
            begin(&mut me);
            match case {
                "declined" | "network" => {
                    h.respond(
                        "completeLogin",
                        Ok(if case == "declined" {
                            json!({"ok":false,"kind":"auth","reason":"owner_declined"})
                        } else {
                            denied("network")
                        }),
                    );
                    complete(&mut me);
                }
                "cancel" => {
                    call(&mut me, "connection.cancel", json!({}));
                }
                "expired" | "idle_expiry" => {
                    h.now.fetch_add(60_001, SeqCst);
                    if case == "expired" {
                        call(&mut me, "connection.complete", json!({}));
                    }
                }
                "restart" | "polling" => {
                    if case == "polling" {
                        call(&mut me, "connection.complete", json!({}));
                    }
                    drop(me);
                    me = Service::open(&dir.0, h.clone()).unwrap();
                    call(&mut me, "runtime.startup", json!({}));
                }
                _ => unreachable!(),
            }
        }
        me.connection_tick().unwrap();
        assert!(me.verified_connection(), "{case}");
        assert_eq!(me.active_key().unwrap(), key);
        assert!(s(&me.connection_view(false)["extensionNotice"]).contains("恢复原连接"));
        assert_eq!(h.count("beginLogin"), 1);
        assert_eq!(
            h.count("completeLogin"),
            usize::from(matches!(case, "declined" | "network"))
        );
        assert_eq!(h.count("authStatus"), 1);
        assert_eq!(h.count("userInfo"), 1);
        assert_eq!(h.count("begin"), 0);
        assert_eq!(h.count("preferDpop"), h.count("completeLogin"));
        assert_eq!(h.count("requireDpop"), h.count("completeLogin"));
        assert_eq!(preparation::managed(&h.config).unwrap(), config());
        assert!(
            me.connection_handle("connection.complete", &json!({}))
                .is_err()
        );
    }
}

#[test]
fn missing_reply_can_be_granted_as_bearer_without_enabling_sending() {
    let (_dir, h, mut me) = fixture();
    let mut original = status();
    original["data"]["scopes"] = json!(READ_SCOPES);
    h.respond("authStatus", Ok(original));
    login(&mut me);
    let owner = me.active_key().unwrap();
    assert!(!contains(
        &me.connection_view(false)["grantedCapabilities"],
        "reply"
    ));
    let request = json!({"confirm":true,"capabilities":["reply"]});
    h.ops.lock().unwrap().clear();
    call(&mut me, "connection.authorizeTools", request.clone());
    me.connection_tick().unwrap();
    let granted = json!([READ_SCOPES, &["im:message.send_as_user"]].concat());
    assert_eq!(h.login_scopes.lock().unwrap()[1], granted);
    let mut actual = bearer_status();
    actual["data"]["scopes"] = granted.clone();
    h.respond(
        "completeLogin",
        Ok(json!({"ok":true,"type":"complete","userOpenId":OWNER,
        "granted":granted,"missing":[],"refreshIssued":true,"expiresAt":LOGIN_EXPIRY})),
    );
    h.respond("authStatus", Ok(actual));
    complete(&mut me);
    let view = me.snapshot().unwrap();
    assert_eq!(me.active_key().unwrap(), owner);
    assert_eq!(view["connection"]["readReady"], true);
    assert_eq!(view["connection"]["refresh"]["tokenType"], "Bearer");
    assert_eq!(view["connection"]["scopeGranted"], granted);
    assert!(contains(
        &view["connection"]["grantedCapabilities"],
        "reply"
    ));
    assert_eq!(view["connection"]["sendAvailable"], false);
    assert_eq!(view["autonomousEnabled"], false);
    assert_eq!(
        me.connection_handle("connection.authorizeTools", &request)
            .unwrap_err()
            .kind,
        "conflict"
    );
    assert!(me.verified_connection());
    assert_eq!(h.count("completeLogin"), 1);
    assert_eq!(h.count("sendText") + h.count("replyText"), 0);
}

#[test]
fn failed_policy_switch_before_exchange_checks_the_old_login_without_consuming_the_code() {
    for response in [Ok(denied("auth")), Err(safe_error("process"))] {
        let (_dir, h, mut me) = fixture();
        login(&mut me);
        let key = me.active_key().unwrap();
        h.ops.lock().unwrap().clear();
        begin(&mut me);
        h.respond("preferDpop", response);
        complete(&mut me);
        assert_eq!(me.connection["identityState"], "restoring");
        me.connection_tick().unwrap();
        assert!(me.verified_connection());
        assert_eq!(me.active_key().unwrap(), key);
        assert_eq!(me.connection_view(false)["dpopPinned"], true);
        assert_eq!(preparation::managed(&h.config).unwrap(), config());
        assert_eq!(
            *h.ops.lock().unwrap(),
            ["beginLogin", "preferDpop", "authStatus", "userInfo"]
        );
        assert!(s(&me.connection_view(false)["extensionNotice"]).contains("恢复原连接"));
    }
}

#[test]
fn failed_rollback_stops_until_manual_recheck_without_replaying_the_grant() {
    let (_dir, h, mut me) = fixture();
    login(&mut me);
    let key = me.active_key().unwrap();
    h.ops.lock().unwrap().clear();
    begin(&mut me);
    h.respond("completeLogin", Ok(denied("network")));
    h.respond("requireDpop", Err(safe_error("process")));
    complete(&mut me);
    me.connection_tick().unwrap();
    assert_eq!(
        *h.ops.lock().unwrap(),
        ["beginLogin", "preferDpop", "completeLogin", "requireDpop"]
    );
    assert!(!me.verified_connection() && !me.connection_busy());
    assert_eq!(me.connection_view(false)["canRecheckDpop"], true);
    assert_eq!(me.connection_view(false)["readReady"], false);
    h.ops.lock().unwrap().clear();
    call(&mut me, "connection.start", json!({"mode":"restore"}));
    assert_eq!(
        *h.ops.lock().unwrap(),
        ["requireDpop", "authStatus", "userInfo"]
    );
    assert!(me.verified_connection());
    assert_eq!(me.active_key().unwrap(), key);
    assert_eq!(preparation::managed(&h.config).unwrap(), config());
}

#[test]
fn an_extension_never_switches_accounts_and_a_failed_check_cannot_resume_inbox_or_retry_login() {
    for case in [
        "application",
        "user",
        "tenant",
        "unbound",
        "missing_key",
        "network",
        "changed_profile",
        "lost_grant",
        "receipt_user",
        "receipt_tenant",
    ] {
        let (_dir, h, mut me) = fixture();
        login(&mut me);
        let owner = me.active_key().unwrap();
        call(
            &mut me,
            "reading.inbox",
            json!({"confirm":true,"drafts":false,"modelFingerprint":null}),
        );
        let grants = me.grants().unwrap();
        h.ops.lock().unwrap().clear();
        begin(&mut me);
        if !case.starts_with("receipt_") {
            reject(&mut me, &h);
        }
        let mut checked = status();
        match case {
            "application" => checked["data"]["appId"] = json!("cli_other"),
            "user" => checked["data"]["userOpenId"] = json!("ou_other"),
            "unbound" => checked = bearer_status(),
            "missing_key" => checked["data"]["dpopKeyStatus"] = json!("missing"),
            "lost_grant" => checked = denied("auth"),
            "network" => h.respond("userInfo",Ok(denied("network"))),
            "tenant" | "receipt_tenant" => h.respond("userInfo",Ok(success(json!({"userOpenId":OWNER,"tenantId":"other"})))),
            "receipt_user" => h.respond("completeLogin",Ok(json!({"ok":true,"type":"complete",
                "userOpenId":"ou_other","granted":[MESSAGE_SEARCH],"missing":[],"displayName":"other"}))),
            "changed_profile" => {
                let mut other = config();
                other["apps"][0]["appId"] = json!("cli_other");
                other["apps"][0]["appSecret"]["id"] = json!("appsecret:cli_other");
                h.write(&other);
            }
            _ => unreachable!()
        }
        h.respond("authStatus", Ok(checked));
        if case.starts_with("receipt_") {
            complete(&mut me);
        } else {
            me.connection_tick().unwrap();
        }
        assert!(!me.verified_connection(), "{case}");
        assert!(!me.connection_busy());
        assert_eq!(me.active_key().unwrap(), owner);
        assert!(me.connection["pendingBinding"].is_null());
        assert_eq!(me.connection["scopeGranted"], scopes());
        assert_eq!(me.grants().unwrap(), grants);
        let view = me.connection_view(false);
        assert_eq!(view["readReady"], false);
        assert_eq!(view["dpopPinned"], true);
        assert!(view["extensionNotice"].is_null() && view["grantedCapabilities"].is_null());
        assert_eq!(
            h.count("userInfo"),
            usize::from(matches!(case, "tenant" | "receipt_tenant" | "network")),
            "{case}"
        );
        assert_eq!(h.count("beginLogin"), 1);
        assert_eq!(h.count("completeLogin"), 1);
        assert_eq!(h.count("preferDpop"), 1);
        assert_eq!(
            h.count("requireDpop"),
            usize::from(case != "receipt_tenant")
        );
        assert_eq!(h.count("configInit"), 0);
    }
}

#[test]
fn restore_old_issuance_failure_checks_the_existing_profile_without_reauthorizing_or_provisioning()
{
    for case in [
        "single",
        "same",
        "missing",
        "different_user",
        "no_owner",
        "transport",
    ] {
        let (dir, h, mut me) = fixture();
        login(&mut me);
        let owner = me.active_key().unwrap();
        // 1.2.14 kept these fields through reselecting the same application.
        let c = &mut me.connection;
        c["authorizationApp"] = json!(APP);
        c["dpopPinned"] = json!(true);
        c["dpopFailure"] = json!("issuance");
        c["bearerIssued"] = json!(true);
        c["identityState"] = json!("unverified");
        c["oauthState"] = json!("needs_authorization");
        if case == "same" {
            c["replacementResult"] = json!("same");
        }
        if case == "no_owner" {
            me.set("activeKey", &V::Null).unwrap();
        }
        me.changed().unwrap();
        drop(me);
        h.ops.lock().unwrap().clear();
        let mut me = Service::open(&dir.0, h.clone()).unwrap();
        call(&mut me, "runtime.startup", json!({}));
        me.connection_tick().unwrap();
        assert!(h.ops.lock().unwrap().is_empty());
        let view = me.connection_view(false);
        if case == "no_owner" {
            assert!(view["canRestoreOriginal"].is_null());
            continue;
        }
        assert_eq!(view["canRestoreOriginal"], true);
        if case == "missing" {
            fs::remove_file(&h.config).unwrap();
        }
        if case == "different_user" {
            let mut other = status();
            other["data"]["userOpenId"] = json!("ou_other");
            h.respond("authStatus", Ok(other));
        }
        if case == "transport" {
            h.respond("authStatus", Err(safe_error("network")));
        }
        call(&mut me, "connection.start", json!({"mode":"restore"}));
        assert_eq!(me.active_key().unwrap(), owner);
        assert_eq!(me.verified_connection(), matches!(case, "single" | "same"));
        assert_eq!(h.count("authStatus"), usize::from(case != "missing"));
        assert_eq!(h.count("userInfo"), usize::from(me.verified_connection()));
        assert!(
            h.ops
                .lock()
                .unwrap()
                .iter()
                .all(|op| matches!(op.as_str(), "authStatus" | "userInfo"))
        );
        assert!(me.connection_view(false)["canRestoreOriginal"].is_null());
        assert!(!me.connection_busy());
        if case == "transport" {
            assert_eq!(me.connection["identityState"], "unverified");
            assert_eq!(me.connection["oauthState"], "network_error");
            call(&mut me, "connection.start", json!({"mode":"restore"}));
            assert!(me.verified_connection());
            assert_eq!(h.count("authStatus"), 2);
            assert_eq!(h.count("userInfo"), 1);
            assert_eq!(h.count("beginLogin") + h.count("completeLogin"), 0);
        }
    }
}

#[test]
fn only_checked_grants_become_available_and_failed_repairs_keep_endpoint_denials() {
    for case in ["full", "partial", "denied"] {
        let (_dir, h, mut me) = fixture();
        login(&mut me);
        me.reaction_scope_denied().unwrap();
        h.ops.lock().unwrap().clear();
        begin(&mut me);
        if case == "denied" {
            reject(&mut me, &h);
            me.connection_tick().unwrap();
        } else {
            let mut checked = status();
            if case == "full" {
                checked["data"]["scopes"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!(MESSAGE_SEARCH));
            }
            h.respond("authStatus", Ok(checked));
            complete(&mut me);
        }
        assert!(me.verified_connection());
        let view = me.connection_view(false);
        assert_eq!(
            contains(&view["grantedCapabilities"], "message_search"),
            case == "full"
        );
        assert_eq!(
            contains(&view["grantedCapabilities"], "reactions"),
            case != "denied"
        );
        assert_eq!(view["extensionNotice"].is_null(), case == "full");
        assert_eq!(
            view["oauthState"],
            if case == "denied" {
                "partial"
            } else {
                "complete"
            }
        );
        assert_eq!(view["readReady"], true);
        assert_eq!(h.count("completeLogin"), 1);
    }
}

#[test]
fn restarting_during_recovery_rechecks_once_and_late_cancellation_cannot_disconnect() {
    let (dir, h, mut me) = fixture();
    login(&mut me);
    let key = me.active_key().unwrap();
    begin(&mut me);
    reject(&mut me, &h);
    assert!(
        me.connection_handle("connection.cancel", &json!({}))
            .is_err()
    );
    drop(me);
    h.ops.lock().unwrap().clear();
    let mut me = Service::open(&dir.0, h.clone()).unwrap();
    call(&mut me, "runtime.startup", json!({}));
    assert_eq!(me.connection["identityState"], "restoring");
    me.connection_tick().unwrap();
    assert!(
        me.connection_handle("connection.cancel", &json!({}))
            .is_err()
    );
    assert!(me.verified_connection());
    assert_eq!(me.active_key().unwrap(), key);
    assert!(s(&me.connection_view(false)["extensionNotice"]).contains("未绑定本机"));
    assert_eq!(*h.ops.lock().unwrap(), ["authStatus", "userInfo"]);
}

#[test]
fn disconnect_preempts_an_extension_and_never_resumes_the_login() {
    let (dir, h, mut me) = fixture();
    login(&mut me);
    begin(&mut me);
    reject(&mut me, &h);
    call(&mut me, "connection.disconnect", json!({}));
    h.ops.lock().unwrap().clear();
    me.connection_tick().unwrap();
    drop(me);
    let mut me = Service::open(&dir.0, h.clone()).unwrap();
    call(&mut me, "runtime.startup", json!({}));
    me.connection_tick().unwrap();
    assert!(h.ops.lock().unwrap().is_empty());
    assert!(!me.verified_connection() && me.paused);
    assert!(me.connection.get("extension").is_none());
    assert_eq!(me.connection["oauthState"], "disconnected");
}
