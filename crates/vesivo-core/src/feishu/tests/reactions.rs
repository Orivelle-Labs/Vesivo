use super::*;

fn without_reactions() -> V {
    let mut old = status();
    old["data"]["scopes"]
        .as_array_mut()
        .unwrap()
        .retain(|scope| scope != REACTION_READ);
    old
}

#[test]
fn explicit_api_scope_denial_survives_cached_status_until_a_new_grant() {
    let (_dir, host, mut me) = fixture();
    login(&mut me);
    me.reaction_scope_denied().unwrap();
    me.assert_current_binding().unwrap();
    assert_eq!(me.connection["scopeMissing"], json!([REACTION_READ]));
    assert!(me.connection_view(false).get("reactionDeniedFor").is_none());
    let repair = json!({"confirm":true,"capabilities":["reactions"]});
    call(&mut me, "connection.authorizeTools", repair);
    me.connection_tick().unwrap();
    assert_eq!(host.login_scopes.lock().unwrap()[1], scopes());
    call(&mut me, "connection.complete", json!({}));
    me.connection_tick().unwrap();
    assert_eq!(me.connection["scopeGranted"], scopes());
    assert_eq!(me.connection["oauthState"], "complete");
    assert!(me.connection.get("reactionDeniedFor").is_none());
}

#[test]
fn initial_login_requests_reactions_without_send_and_partial_access_keeps_the_inbox() {
    let (_dir, host, mut me) = fixture();
    let mut partial = status();
    partial["data"]["scopes"] = json!(INBOX_SCOPES);
    host.respond("authStatus", Ok(partial));
    login(&mut me);
    let requested = host.login_scopes.lock().unwrap()[0].clone();
    assert_eq!(requested, json!(READ_SCOPES));
    assert_eq!(items(&requested).len(), 5);
    assert!(contains(&requested, "im:message.reactions:read"));
    assert!(!contains(&requested, "im:message.send_as_user"));
    let view = me.connection_view(false);
    assert_eq!(view["oauthState"], "partial");
    assert_eq!(view["scopeMissing"], json!([REACTION_READ]));
    assert_eq!(view["readReady"], true);
    assert_eq!(view["sendAvailable"], false);
    let inbox = json!({"confirm":true,"drafts":false,"modelFingerprint":null});
    let started = call(&mut me, "reading.inbox", inbox);
    assert_eq!(started["readGrants"][0]["automatic"], true);
}

#[test]
fn renewal_keeps_approved_tools_but_reaction_repair_never_switches_apps() {
    let (_dir, host, mut me) = fixture();
    login(&mut me);
    let binding = me.binding().unwrap();
    host.respond("authStatus", Ok(without_reactions()));
    me.assert_current_binding().unwrap();
    assert_eq!(me.connection["scopeMissing"], json!([REACTION_READ]));
    call(&mut me, "connection.start", json!({"mode":"create"}));
    me.connection_tick().unwrap();
    assert_eq!(host.login_scopes.lock().unwrap()[1], scopes());
    // The local token's actual grant takes precedence over the requested scopes.
    host.respond("authStatus", Ok(without_reactions()));
    call(&mut me, "connection.complete", json!({}));
    me.connection_tick().unwrap();
    assert_eq!(me.connection["oauthState"], "partial");
    assert_eq!(me.binding().unwrap(), binding);
    call(
        &mut me,
        "connection.authorizeTools",
        json!({"confirm":true,"capabilities":["reactions"]}),
    );
    let mut other = config();
    other["apps"][0]["appId"] = json!("cli_changed");
    other["apps"][0]["appSecret"]["id"] = json!("appsecret:cli_changed");
    host.write(&other);
    me.connection_tick().unwrap();
    assert!(!me.verified_connection());
    assert_eq!(me.connection_view(false)["canOpenBrowser"], false);
    assert_eq!(me.binding().unwrap(), binding);
    assert_eq!(host.count("beginLogin"), 2);
    assert_eq!(host.count("configInit"), 1);
}

#[test]
fn old_grants_are_rechecked_without_prompting_and_only_explicit_repair_restores_reactions() {
    for prior in ["ready", "complete"] {
        let (dir, host, mut me) = fixture();
        login(&mut me);
        let binding = me.binding().unwrap();
        let old = without_reactions();
        me.connection["scopeGranted"] = old["data"]["scopes"].clone();
        me.connection["oauthState"] = json!(prior);
        me.connection["scopeMissing"] = json!([]);
        me.changed().unwrap();
        drop(me);

        let mut me = Service::open(&dir.0, host.clone()).unwrap();
        let request = json!({"confirm":true,"capabilities":["reactions"]});
        assert_eq!(me.connection["scopeMissing"], json!([REACTION_READ]));
        assert!(!me.verified_connection());
        assert!(
            me.connection_handle("connection.authorizeTools", &request)
                .is_err()
        );
        host.respond("authStatus", Ok(old));
        call(&mut me, "runtime.startup", json!({}));
        me.connection_tick().unwrap();
        assert!(me.verified_connection());
        assert_eq!(me.connection["oauthState"], "partial");
        assert_eq!(host.count("beginLogin"), 1);
        assert!(
            me.connection_handle(
                "connection.authorizeTools",
                &json!({"confirm":false,"capabilities":["reactions"]})
            )
            .is_err()
        );
        call(&mut me, "connection.authorizeTools", request.clone());
        me.connection_tick().unwrap();
        assert_eq!(host.login_scopes.lock().unwrap()[1], scopes());
        call(&mut me, "connection.complete", json!({}));
        me.connection_tick().unwrap();
        assert_eq!(me.binding().unwrap(), binding);
        assert!(me.verified_connection());
        assert_eq!(me.connection["oauthState"], "complete");
        assert_eq!(me.connection["scopeMissing"], json!([]));
        assert_eq!(me.connection["scopeGranted"], scopes());
        assert!(
            me.connection_handle("connection.authorizeTools", &request)
                .is_err()
        );
        assert_eq!(host.count("beginLogin"), 2);
        assert_eq!(host.count("configInit"), 1);
    }
}

#[test]
fn reaction_grant_does_not_substitute_for_chat_permissions_or_duplicate_extensions() {
    let (_dir, host, mut me) = fixture();
    login(&mut me);
    let mut partial = status();
    partial["data"]["scopes"] = json!([CHAT_READ, MESSAGE_READ, REACTION_READ]);
    host.respond("authStatus", Ok(partial));
    me.assert_current_binding().unwrap();
    let view = me.connection_view(false);
    assert_eq!(view["readReady"], false);
    assert_eq!(view["scopeMissing"], json!([DIRECT_READ, GROUP_READ]));
    let extended = tool_scopes(
        &json!([
            REACTION_READ,
            "im:message.send_as_user",
            "im:message.send_as_user",
            "unknown"
        ]),
        &json!(["reactions", "reply"]),
    )
    .unwrap();
    let mut expected = json!(READ_SCOPES);
    expected
        .as_array_mut()
        .unwrap()
        .push(json!("im:message.send_as_user"));
    assert_eq!(json!(extended), expected);
    assert!(tool_scopes(&json!([]), &json!(["reactions", "reactions"])).is_err());
}
