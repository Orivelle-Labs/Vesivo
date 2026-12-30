use super::*;

fn config_mode(h: &Mock) -> V {
    preparation::managed(&h.config).unwrap()["apps"][0]["dpopMode"].clone()
}

fn finish(me: &mut Service) {
    call(me, "connection.complete", json!({}));
    me.connection_tick().unwrap();
}

fn extend(me: &mut Service) {
    call(
        me,
        "connection.authorizeTools",
        json!({"confirm":true,"capabilities":["documents","calendar_create","reply","message_search"]}),
    );
    me.connection_tick().unwrap();
}

#[cfg(windows)]
#[test]
fn windows_extension_and_manual_restore_cannot_replace_platform_ksp_with_a_weaker_provider() {
    let (root, h, mut me) = fixture();
    let mut tpm = status();
    tpm["data"]["dpopKeyProvider"] = json!("windows-platform-ksp");
    tpm["data"]["dpopKeySecurityLevel"] = json!("L1");
    h.respond("authStatus", Ok(tpm.clone()));
    login(&mut me);
    assert_eq!(me.connection["refresh"]["dpopKeySecurityLevel"], "L1");
    let key = me.active_key().unwrap();
    h.ops.lock().unwrap().clear();
    extend(&mut me);
    // The synthetic CLI defaults to software-file/L3 when no response is queued.
    finish(&mut me);
    assert!(!me.verified_connection());
    assert_eq!(me.connection["refresh"]["minimumDpopLevel"], "L1");
    assert!(
        !me.connection_view(false)
            .to_string()
            .contains("minimumDpopLevel")
    );
    drop(me);
    let mut me = Service::open(&root.0, h.clone()).unwrap();
    let mut software = status();
    software["data"]["dpopKeyProvider"] = json!("windows-software-ksp");
    software["data"]["dpopKeySecurityLevel"] = json!("L2");
    h.respond("authStatus", Ok(software));
    call(&mut me, "connection.start", json!({"mode":"restore"}));
    assert!(!me.verified_connection());
    assert_eq!(h.count("userInfo"), 0);
    h.respond("authStatus", Ok(tpm));
    call(&mut me, "connection.start", json!({"mode":"restore"}));
    assert!(me.verified_connection());
    assert_eq!(me.active_key().unwrap(), key);
    assert_eq!(h.count("userInfo"), 1);
    assert_eq!(h.count("completeLogin"), 1);
}

#[test]
fn preferred_bearer_login_reports_actual_protection_restores_and_renews() {
    let (root, h, mut me) = fixture();
    h.unbound.store(true, SeqCst);
    login(&mut me);
    let key = me.active_key().unwrap();
    let view = me.connection_view(false);
    assert_eq!(config_mode(&h), "preferred");
    assert_eq!(view["dpopMode"], "preferred");
    assert_eq!(view["refresh"]["tokenType"], "Bearer");
    assert_eq!(view["readReady"], true);
    assert!(view.get("dpopPinned").is_none() && view.get("bearerRecovery").is_none());
    assert_eq!(h.count("authStatus"), 1);
    assert_eq!(h.count("userInfo"), 1);
    assert_eq!(h.count("requireDpop"), 0);
    let records = call(&mut me, "diagnostics.list", json!({}));
    let summary = s(&records["records"][0]["summary"]);
    for text in [
        "DPoP · preferred",
        "已核对 Bearer",
        "登录凭据类型  Bearer",
        "已核对本人身份",
    ] {
        assert!(summary.contains(text), "{summary}");
    }
    for text in [
        "已验证 DPoP",
        "已核对设备绑定",
        "仅返回 Bearer",
        "dpop_required",
        SECRET,
        OWNER,
        APP,
    ] {
        assert!(!summary.contains(text), "{summary}");
    }
    drop(me);
    h.ops.lock().unwrap().clear();
    let mut me = Service::open(&root.0, h.clone()).unwrap();
    call(&mut me, "runtime.startup", json!({}));
    me.tick().unwrap();
    assert!(me.verified_connection());
    assert_eq!(me.active_key().unwrap(), key);
    assert_eq!(*h.ops.lock().unwrap(), ["authStatus", "userInfo"]);
    let mut stale = bearer_status();
    stale["data"]["status"] = json!("needs_refresh");
    let mut fresh = bearer_status();
    fresh["data"]["expiresAt"] = json!("2026-12-26T14:00:00+08:00");
    h.respond("authStatus", Ok(stale));
    h.respond("authStatus", Ok(fresh.clone()));
    me.assert_current_binding().unwrap();
    assert_eq!(
        me.connection["refresh"]["accessExpiresAt"],
        fresh["data"]["expiresAt"]
    );
    assert_eq!(h.count("authStatus"), 3);
    assert_eq!(h.count("userInfo"), 2);
    extend(&mut me);
    finish(&mut me);
    assert!(me.verified_connection());
    assert_eq!(me.active_key().unwrap(), key);
    assert_eq!(h.count("completeLogin"), 1);
    assert_eq!(h.count("requireDpop"), 0);
    call(&mut me, "connection.disconnect", json!({}));
    drop(me);
    h.ops.lock().unwrap().clear();
    let mut me = Service::open(&root.0, h.clone()).unwrap();
    call(&mut me, "runtime.startup", json!({}));
    me.tick().unwrap();
    assert!(!me.verified_connection() && h.ops.lock().unwrap().is_empty());
}

#[test]
fn upgrading_failed_127_reauthorizes_in_place_without_replaying_a_grant() {
    for twice in [false, true] {
        let (root, h, mut me) = fixture();
        prepare(&mut me);
        me.connection_tick().unwrap();
        h.respond("completeLogin",Ok(json!({"ok":false,"kind":"auth","subtype":"dpop_required","reason":"bearer_issued"})));
        finish(&mut me);
        let attempt = me.connection["attemptId"].clone();
        remove(&mut me.connection, "dpopMode");
        me.connection["multipleBearer"] = json!(twice);
        h.write(&config());
        me.changed().unwrap();
        drop(me);
        h.unbound.store(true, SeqCst);
        h.ops.lock().unwrap().clear();
        let mut me = Service::open(&root.0, h.clone()).unwrap();
        call(&mut me, "runtime.startup", json!({}));
        me.tick().unwrap();
        assert!(h.ops.lock().unwrap().is_empty());
        assert_eq!(config_mode(&h), "required");
        call(&mut me, "connection.start", json!({"mode":"reauthorize"}));
        me.connection_tick().unwrap();
        assert_eq!(*h.ops.lock().unwrap(), ["preferDpop", "beginLogin"]);
        assert_eq!(config_mode(&h), "preferred");
        finish(&mut me);
        assert!(!me.verified_connection());
        call(&mut me, "connection.confirmIdentity", json!({}));
        assert!(me.verified_connection() && me.connection_view(false)["readReady"] == true);
        assert_eq!(me.connection["attemptId"], attempt);
        assert_eq!(
            h.count("begin") + h.count("poll") + h.count("configInit"),
            0
        );
        assert_eq!(h.count("completeLogin"), 1);
        assert!(me.connection_view(false).get("bearerRecovery").is_none());
    }
}

#[test]
fn extending_tools_requires_the_bound_application_and_unchanged_login_policy() {
    for (other_app, mode) in [(true, "required"), (true, "preferred"), (false, "required")] {
        let (_root, h, mut me) = fixture();
        h.unbound.store(true, SeqCst);
        login(&mut me);
        let key = me.active_key().unwrap();
        h.ops.lock().unwrap().clear();
        let mut changed = config();
        if other_app {
            changed["apps"][0]["appId"] = json!("cli_changed");
            changed["apps"][0]["appSecret"]["id"] = json!("appsecret:cli_changed");
        }
        changed["apps"][0]["dpopMode"] = json!(mode);
        h.write(&changed);
        extend(&mut me);
        assert!(
            h.ops.lock().unwrap().is_empty(),
            "app changed: {other_app}, {mode}"
        );
        assert_eq!(preparation::managed(&h.config).unwrap(), changed);
        assert_eq!(me.connection["oauthState"], "needs_authorization");
        assert!(!me.verified_connection());
        assert_eq!(me.connection_view(false)["canOpenBrowser"], false);
        assert_eq!(me.active_key().unwrap(), key);
    }
}

#[test]
fn bound_account_accepts_a_matching_bearer_grant_and_restores_the_same_owner() {
    for mode in ["extend", "create", "reauthorize"] {
        let (dir, h, mut me) = fixture();
        login(&mut me);
        let key = me.active_key().unwrap();
        call(
            &mut me,
            "reading.inbox",
            json!({"confirm":true,"drafts":false,"modelFingerprint":null}),
        );
        let grants = me.grants().unwrap();
        assert_eq!(grants.len(), 1);
        if mode == "reauthorize" {
            h.respond("authStatus", Ok(bearer_status()));
            call(&mut me, "connection.start", json!({"mode":"restore"}));
            assert_eq!(me.connection_view(false)["dpopFailure"], "saved");
        }
        h.now.fetch_add(1_000, SeqCst);
        h.ops.lock().unwrap().clear();
        if mode == "extend" {
            extend(&mut me);
        } else {
            call(&mut me, "connection.start", json!({"mode":mode}));
            me.connection_tick().unwrap();
        }
        assert_eq!(config_mode(&h), "required");
        assert!(!me.verified_connection());
        h.unbound.store(true, SeqCst);
        let mut issued = bearer_status();
        if mode == "extend" {
            issued["data"]["scopes"]
                .as_array_mut()
                .unwrap()
                .push(json!(MESSAGE_SEARCH));
            h.respond("completeLogin", Ok(json!({"ok":true,"type":"complete","userOpenId":OWNER,
                "granted":issued["data"]["scopes"],"missing":[],"refreshIssued":true,"expiresAt":LOGIN_EXPIRY})));
        }
        h.respond("authStatus", Ok(issued.clone()));
        finish(&mut me);
        assert!(me.verified_connection(), "{mode}");
        assert_eq!(me.active_key().unwrap(), key);
        assert_eq!(me.grants().unwrap(), grants);
        let view = me.connection_view(false);
        assert_eq!(view["readReady"], true);
        assert_eq!(view["refresh"]["tokenType"], "Bearer");
        assert_eq!(view["dpopMode"], "preferred");
        assert!(view.get("dpopPinned").is_none());
        assert!(view["extensionNotice"].is_null());
        assert!(contains(&view["grantedCapabilities"], "reply"));
        assert_eq!(
            contains(&view["grantedCapabilities"], "message_search"),
            mode == "extend"
        );
        assert_eq!(config_mode(&h), "preferred");
        assert_eq!(
            *h.ops.lock().unwrap(),
            [
                "beginLogin",
                "preferDpop",
                "completeLogin",
                "authStatus",
                "userInfo",
                "get"
            ]
        );
        let history = call(&mut me, "diagnostics.list", json!({}));
        let summary = s(&history["records"][0]["summary"]);
        assert!(
            summary.contains("DPoP · preferred") && summary.contains("已核对 Bearer"),
            "{summary}"
        );
        drop(me);
        h.ops.lock().unwrap().clear();
        h.respond("authStatus", Ok(issued));
        let mut me = Service::open(&dir.0, h.clone()).unwrap();
        call(&mut me, "runtime.startup", json!({}));
        me.tick().unwrap();
        assert!(me.verified_connection());
        assert_eq!(me.active_key().unwrap(), key);
        assert_eq!(me.grants().unwrap(), grants);
        assert_eq!(*h.ops.lock().unwrap(), ["authStatus", "userInfo"]);
    }
}

#[test]
fn interrupted_exchange_restores_the_profile_without_accepting_an_unreported_bearer() {
    for unbound in [false, true] {
        let (dir, h, mut me) = fixture();
        login(&mut me);
        let owner = me.active_key().unwrap();
        extend(&mut me);
        h.ops.lock().unwrap().clear();
        *h.cancel_after.lock().unwrap() = "completeLogin".to_owned();
        finish(&mut me);
        assert_eq!(*h.ops.lock().unwrap(), ["preferDpop", "completeLogin"]);
        assert_eq!(config_mode(&h), "preferred");
        assert_eq!(me.connection["refresh"]["status"], "local_metadata");
        assert!(!me.verified_connection());
        drop(me);
        h.cancelled.store(false, SeqCst);
        h.unbound.store(unbound, SeqCst);
        h.ops.lock().unwrap().clear();
        let mut me = Service::open(&dir.0, h.clone()).unwrap();
        call(&mut me, "runtime.startup", json!({}));
        me.connection_tick().unwrap();
        assert_eq!(config_mode(&h), "required");
        assert_eq!(me.verified_connection(), !unbound);
        assert_eq!(me.active_key().unwrap(), owner);
        assert_eq!(me.connection_view(false)["dpopPinned"], true);
        if unbound {
            assert_eq!(*h.ops.lock().unwrap(), ["requireDpop", "authStatus"]);
            assert_eq!(me.connection_view(false)["dpopFailure"], "readback");
        } else {
            assert_eq!(
                *h.ops.lock().unwrap(),
                ["requireDpop", "authStatus", "userInfo"]
            );
        }
    }
}

#[test]
fn bound_grant_needs_a_matching_receipt_and_the_original_identity_before_unpinning() {
    for case in [
        "app", "owner", "tenant", "expiry", "refresh", "key", "network",
    ] {
        let (dir, h, mut me) = fixture();
        login(&mut me);
        let owner = me.active_key().unwrap();
        h.ops.lock().unwrap().clear();
        extend(&mut me);
        let mut actual = bearer_status();
        match case {
            "app" => actual["data"]["appId"] = json!("cli_wrong"),
            "owner" => actual["data"]["userOpenId"] = json!("ou_wrong"),
            "tenant" => h.respond(
                "userInfo",
                Ok(success(json!({"userOpenId":OWNER,"tenantId":"other"}))),
            ),
            "expiry" => actual["data"]["expiresAt"] = json!("2026-01-01T00:00:00Z"),
            "refresh" => actual["data"]["refreshTokenPresent"] = json!(false),
            "key" => actual["data"]["dpopKeyStatus"] = json!("missing"),
            "network" => h.respond("userInfo", Ok(denied("network"))),
            _ => unreachable!(),
        }
        h.respond("authStatus", Ok(actual.clone()));
        if !matches!(case, "app" | "tenant" | "network") {
            h.respond("authStatus", Ok(actual));
        }
        finish(&mut me);
        assert!(!me.verified_connection(), "{case}");
        assert_eq!(me.connection_view(false)["dpopPinned"], true);
        assert_eq!(me.connection_view(false)["readReady"], false);
        assert_eq!(me.active_key().unwrap(), owner);
        assert_eq!(me.connection["scopeGranted"], scopes());
        assert_eq!(h.count("completeLogin"), 1);
        assert_eq!(
            h.count("userInfo"),
            usize::from(matches!(case, "tenant" | "network"))
        );
        assert_eq!(
            h.count("authStatus"),
            if matches!(case, "app" | "tenant" | "network") {
                1
            } else {
                2
            }
        );
        if case == "network" {
            drop(me);
            h.ops.lock().unwrap().clear();
            h.unbound.store(true, SeqCst);
            let mut me = Service::open(&dir.0, h.clone()).unwrap();
            call(&mut me, "runtime.startup", json!({}));
            me.tick().unwrap();
            assert!(h.ops.lock().unwrap().is_empty());
            call(&mut me, "connection.start", json!({"mode":"restore"}));
            assert!(me.verified_connection());
            assert_eq!(me.active_key().unwrap(), owner);
            assert!(me.connection_view(false).get("dpopPinned").is_none());
            assert_eq!(*h.ops.lock().unwrap(), ["authStatus", "userInfo"]);
        }
    }
}

#[test]
fn bearer_grants_keep_the_previous_windows_provider_floor_for_the_next_dpop_login() {
    let (dir, h, mut me) = fixture();
    login(&mut me);
    let owner = me.active_key().unwrap();
    h.unbound.store(true, SeqCst);
    extend(&mut me);
    h.respond("userInfo", Ok(denied("network")));
    finish(&mut me);
    assert_eq!(me.connection["refresh"]["status"], "reported");
    // Exercise the portable receipt and persistence checks with the same
    // pending level a Windows platform KSP login leaves at this boundary.
    me.connection["refresh"]["minimumDpopLevel"] = json!("L1");
    me.changed().unwrap();
    drop(me);
    let mut me = Service::open(&dir.0, h.clone()).unwrap();
    call(&mut me, "connection.start", json!({"mode":"restore"}));
    assert!(me.verified_connection());
    assert_eq!(me.connection["previousDpopLevel"], "L1");
    me.assert_current_binding().unwrap();
    extend(&mut me);
    finish(&mut me);
    assert!(me.verified_connection());
    assert_eq!(me.connection["previousDpopLevel"], "L1");
    assert_eq!(me.connection_view(false)["refresh"]["tokenType"], "Bearer");
    h.ops.lock().unwrap().clear();
    h.unbound.store(false, SeqCst);
    extend(&mut me);
    finish(&mut me);
    assert!(!me.verified_connection());
    assert_eq!(h.count("userInfo"), 0);
    assert_eq!(me.active_key().unwrap(), owner);
    assert_eq!(me.connection["previousDpopLevel"], "L1");
}

#[test]
fn bound_extension_checks_the_original_profile_at_exchange_and_repins_new_dpop() {
    for change in ["app", "mode", "none"] {
        let (_dir, h, mut me) = fixture();
        login(&mut me);
        h.ops.lock().unwrap().clear();
        extend(&mut me);
        let mut profile = config();
        if change == "app" {
            profile["apps"][0]["appId"] = json!("cli_other");
            profile["apps"][0]["appSecret"]["id"] = json!("appsecret:cli_other");
        } else if change == "mode" {
            profile["apps"][0]["dpopMode"] = json!("preferred");
        }
        h.write(&profile);
        finish(&mut me);
        assert_eq!(preparation::managed(&h.config).unwrap(), profile);
        assert_eq!(me.verified_connection(), change == "none");
        assert_eq!(me.connection_view(false)["dpopPinned"], true);
        if change == "none" {
            assert_eq!(
                *h.ops.lock().unwrap(),
                [
                    "beginLogin",
                    "preferDpop",
                    "completeLogin",
                    "authStatus",
                    "userInfo",
                    "requireDpop",
                    "get"
                ]
            );
            assert_eq!(me.connection["refresh"]["tokenType"], "DPoP");
            assert!(me.connection.get("preferredGrant").is_none());
        } else {
            assert_eq!(*h.ops.lock().unwrap(), ["beginLogin"]);
        }
    }
}

#[test]
fn bearer_can_upgrade_but_only_a_new_grant_may_replace_a_bound_login() {
    let (root, h, mut me) = fixture();
    h.unbound.store(true, SeqCst);
    login(&mut me);
    let key = me.active_key().unwrap();
    extend(&mut me);
    assert_eq!(config_mode(&h), "preferred");
    h.unbound.store(false, SeqCst);
    finish(&mut me);
    assert!(me.verified_connection());
    assert_eq!(me.connection_view(false)["dpopPinned"], true);
    assert_eq!(config_mode(&h), "required");
    assert_eq!(me.active_key().unwrap(), key);
    assert_eq!(h.count("requireDpop"), 1);
    // A pre-upgrade DPoP account has no explicit policy marker.
    remove(&mut me.connection, "dpopMode");
    me.changed().unwrap();
    drop(me);
    h.ops.lock().unwrap().clear();
    let mut me = Service::open(&root.0, h.clone()).unwrap();
    call(&mut me, "runtime.startup", json!({}));
    me.tick().unwrap();
    assert!(me.verified_connection());
    extend(&mut me);
    assert_eq!(config_mode(&h), "required");
    h.respond(
        "completeLogin",
        Ok(json!({"ok":false,"kind":"auth","subtype":"dpop_required","reason":"bearer_issued"})),
    );
    finish(&mut me);
    assert!(!me.verified_connection());
    assert_eq!(me.connection_view(false)["dpopPinned"], true);
    // An unbound local login cannot be used to resume a pinned account.
    h.unbound.store(true, SeqCst);
    me.connection_tick().unwrap();
    assert!(!me.verified_connection());
    assert_eq!(me.connection_view(false)["dpopFailure"], "readback");
    call(
        &mut me,
        "connection.start",
        json!({"mode":"reauthorize","requireDpop":true}),
    );
    me.connection_tick().unwrap();
    finish(&mut me);
    assert!(!me.verified_connection());
    assert_eq!(me.connection_view(false)["dpopFailure"], "readback");
    assert_eq!(h.count("preferDpop"), 1);
    assert_eq!(h.count("requireDpop"), 1);
    assert_eq!(h.count("userInfo"), 1);
    assert_eq!(config_mode(&h), "required");
    call(&mut me, "connection.start", json!({"mode":"reauthorize"}));
    me.connection_tick().unwrap();
    finish(&mut me);
    assert!(me.verified_connection());
    assert_eq!(me.active_key().unwrap(), key);
    assert_eq!(h.count("preferDpop"), 2);
    assert_eq!(h.count("userInfo"), 2);
    assert_eq!(config_mode(&h), "preferred");
}

#[test]
fn preferred_never_turns_a_stale_or_broken_status_into_a_verified_login() {
    for (k, value) in [
        ("tokenType", json!("unknown")),
        ("tokenType", V::Null),
        ("expiresAt", json!("2026-01-01T00:00:00Z")),
        ("refreshTokenPresent", json!(false)),
        ("dpopKeyStatus", json!("missing")),
        ("userOpenId", json!("ou_other")),
        ("appId", json!("cli_other")),
    ] {
        let (_root, h, mut me) = fixture();
        prepare(&mut me);
        me.connection_tick().unwrap();
        let mut bad = bearer_status();
        bad["data"][k] = value;
        h.respond("authStatus", Ok(bad.clone()));
        h.respond("authStatus", Ok(bad));
        finish(&mut me);
        assert!(!me.verified_connection(), "{k}");
        assert_eq!(h.count("userInfo"), 0, "{k}");
        assert_eq!(h.count("completeLogin"), 1);
        assert!(
            me.connection_handle("connection.confirmIdentity", &json!({}))
                .is_err()
        );
    }
}

#[test]
fn preferred_never_uses_legacy_bearer_or_switches_type_during_refresh() {
    let (root, h, mut me) = fixture();
    h.unbound.store(true, SeqCst);
    login(&mut me);
    let mut stale = bearer_status();
    stale["data"]["status"] = json!("needs_refresh");
    h.respond("authStatus", Ok(stale));
    h.respond("authStatus", Ok(status()));
    assert!(me.assert_current_binding().is_err());
    assert!(!me.verified_connection());
    assert_eq!(me.connection["refresh"]["tokenType"], "Bearer");
    remove(&mut me.connection, "dpopMode");
    me.connection["oauthState"] = json!("complete");
    me.changed().unwrap();
    drop(me);
    h.ops.lock().unwrap().clear();
    let mut me = Service::open(&root.0, h.clone()).unwrap();
    call(&mut me, "runtime.startup", json!({}));
    me.tick().unwrap();
    assert!(!me.verified_connection());
    assert_eq!(me.connection_view(false)["dpopFailure"], "saved");
    assert!(h.ops.lock().unwrap().is_empty());
}

#[test]
fn bearer_extension_recovers_after_an_interrupted_identity_check_without_replaying_login() {
    for changed_user in [false, true] {
        let (root, h, mut me) = fixture();
        h.unbound.store(true, SeqCst);
        login(&mut me);
        let key = me.active_key().unwrap();
        extend(&mut me);
        h.respond("userInfo", Ok(denied("network")));
        finish(&mut me);
        assert!(!me.verified_connection());
        assert_eq!(me.connection["oauthState"], "network_error");
        assert!(me.connection_view(false).get("dpopPinned").is_none());
        assert!(!me.connection_view(false).to_string().contains("loginTag"));
        drop(me);
        h.ops.lock().unwrap().clear();
        let mut me = Service::open(&root.0, h.clone()).unwrap();
        call(&mut me, "runtime.startup", json!({}));
        me.tick().unwrap();
        assert!(h.ops.lock().unwrap().is_empty());
        if changed_user {
            let mut swapped = bearer_status();
            swapped["data"]["userOpenId"] = json!("ou_swapped");
            h.respond("authStatus", Ok(swapped.clone()));
            h.respond("authStatus", Ok(swapped));
        }
        call(&mut me, "connection.start", json!({"mode":"restore"}));
        assert_eq!(me.verified_connection(), !changed_user);
        assert_eq!(h.count("userInfo"), usize::from(!changed_user));
        assert_eq!(h.count("beginLogin") + h.count("completeLogin"), 0);
        assert_eq!(me.active_key().unwrap(), key);
        assert_eq!(config_mode(&h), "preferred");
        if changed_user {
            assert_eq!(me.connection["identityState"], "mismatch");
            assert_eq!(me.connection["oauthState"], "cancelled");
            call(&mut me, "connection.start", json!({"mode":"create"}));
            assert!(me.connection["refresh"].get("loginTag").is_none());
            me.connection_tick().unwrap();
            finish(&mut me);
            assert!(me.verified_connection());
            assert_eq!(me.active_key().unwrap(), key);
            assert_eq!(h.count("beginLogin"), 1);
            assert_eq!(h.count("completeLogin"), 1);
            assert_eq!(h.count("begin") + h.count("configInit"), 0);
        }
        assert!(me.connection["refresh"].get("loginTag").is_none());
    }
}

#[test]
fn starting_then_cancelling_does_not_validate_a_legacy_bearer() {
    let (root, h, mut me) = fixture();
    h.unbound.store(true, SeqCst);
    login(&mut me);
    remove(&mut me.connection, "dpopMode");
    h.write(&config());
    me.changed().unwrap();
    drop(me);
    h.ops.lock().unwrap().clear();
    let mut me = Service::open(&root.0, h.clone()).unwrap();
    call(&mut me, "connection.start", json!({"mode":"reauthorize"}));
    me.connection_tick().unwrap();
    call(&mut me, "connection.cancel", json!({}));
    call(&mut me, "connection.start", json!({"mode":"restore"}));
    assert!(!me.verified_connection());
    assert_eq!(h.count("completeLogin") + h.count("userInfo"), 0);
}

#[test]
fn bearer_restore_does_not_relax_strict_configuration_or_use_a_different_login() {
    for change in ["policy", "appId", "userOpenId"] {
        let (_dir, h, mut me) = fixture();
        h.unbound.store(true, SeqCst);
        login(&mut me);
        let key = me.active_key().unwrap();
        h.ops.lock().unwrap().clear();
        if change == "policy" {
            h.write(&config());
        } else {
            let mut other = bearer_status();
            other["data"][change] = json!(if change == "appId" {
                "cli_other"
            } else {
                "ou_other"
            });
            h.respond("authStatus", Ok(other));
        }
        call(&mut me, "connection.start", json!({"mode":"restore"}));
        assert!(!me.verified_connection());
        assert_eq!(me.active_key().unwrap(), key);
        assert_eq!(
            h.count("userInfo") + h.count("preferDpop") + h.count("beginLogin"),
            0
        );
        assert_eq!(h.count("authStatus"), usize::from(change != "policy"));
    }
}

#[test]
fn bearer_without_refresh_or_full_permissions_is_still_an_authenticated_limited_account() {
    let (_dir, h, mut me) = fixture();
    prepare(&mut me);
    me.connection_tick().unwrap();
    let mut local = bearer_status();
    local["data"]["refreshTokenPresent"] = json!(false);
    local["data"]["refreshExpiresAt"] = V::Null;
    local["data"]["scopes"] = json!(["im:chat:read"]);
    h.respond("completeLogin",Ok(json!({"ok":true,"type":"complete","userOpenId":OWNER,
        "granted":["im:chat:read"],"missing":["im:message"],"refreshIssued":false,"expiresAt":LOGIN_EXPIRY})));
    h.respond("authStatus", Ok(local));
    finish(&mut me);
    call(&mut me, "connection.confirmIdentity", json!({}));
    assert!(me.verified_connection());
    let view = me.connection_view(false);
    assert_eq!(view["oauthState"], "partial");
    assert_eq!(view["refresh"]["issued"], false);
    assert!(view["refresh"]["expiresAt"].is_null());
    assert_eq!(view["readReady"], false);
    assert_eq!(view["sendAvailable"], false);
    assert_eq!(h.count("beginLogin"), 1);
}

#[test]
fn preferred_validates_configuration_again_before_exchange_and_never_replays() {
    let (_dir, h, mut me) = fixture();
    prepare(&mut me);
    me.connection_tick().unwrap();
    assert_eq!(config_mode(&h), "preferred");
    h.write(&config());
    h.ops.lock().unwrap().clear();
    finish(&mut me);
    assert!(h.ops.lock().unwrap().is_empty());
    assert!(!me.verified_connection());
    assert_eq!(me.connection["oauthState"], "needs_authorization");
}

#[test]
fn bearer_uses_same_document_and_calendar_scope_and_receipt_checks() {
    let (_root, h, mut me) = fixture();
    h.unbound.store(true, SeqCst);
    let args = event_args();
    let ctx = tool_context(&mut me, "calendar_create", &args);
    me.assert_current_binding().unwrap();
    let result = me.external_tool("calendar_create", &args, &ctx).unwrap();
    assert_eq!(result["status"], "verified");
    assert_eq!(h.count("createEvent"), 1);
    assert_eq!(h.count("inviteAttendees"), 1);
    let args = json!({"documentId":DOC});
    let ctx = merged(ctx, &json!({"toolName":"documents_read","arguments":args}));
    let doc = me.external_tool("documents_read", &args, &ctx).unwrap();
    assert_eq!(doc["data"]["documentId"], DOC);
    me.connection["scopeGranted"] = json!(READ_SCOPES);
    assert!(me.external_tool("documents_read", &args, &ctx).is_err());
    assert_eq!(h.count("documentBody"), 1);
}
