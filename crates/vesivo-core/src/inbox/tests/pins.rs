use super::*;

fn pin(v: &mut Service, hours: i64) -> V {
    call(v, "chats.pin", json!({"chatId":CHAT,"hours":hours}))
}
fn group(snapshot: &V) -> &V {
    items(&snapshot["chats"])
        .iter()
        .find(|c| c["chatId"] == CHAT)
        .unwrap()
}

#[test]
fn explicit_group_search_is_quiet_and_never_imports_a_pin() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let mut v = connected(&root, &h);
    *h.directory.lock().unwrap() = page(json!([oracle()["directory"][0]]));
    discover(&mut v);
    let mut older = oracle()["directory"][1].clone();
    older["pinnedUntilMs"] = json!(BASE + 1_000_000);
    *h.directory.lock().unwrap() = page(json!([older]));
    let search = json!({"chatType":"group","recent":true});
    let found = call(&mut v, "chats.discover", search.clone());
    let row = group(&found["snapshot"]);
    assert_eq!(row["selected"], true);
    assert!(row.get("activity").is_none() && row.get("pinnedUntilMs").is_none());
    let fresh = merged(older.clone(), &json!({"chatId":"oc_fresh"}));
    *h.directory.lock().unwrap() = page(json!([older, fresh]));
    let mixed = discover(&mut v);
    assert!(mixed["items"][0].get("activity").is_none());
    assert_eq!(mixed["items"][1]["activity"]["kind"], "discovered");
    let repeated = call(&mut v, "chats.discover", search);
    assert_eq!(repeated["page"], mixed);
    assert!(h.calls("listMessages").is_empty());
}

#[test]
fn muted_pin_is_local_survives_rename_and_restart_and_expires_at_the_deadline() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let mut v = connected(&root, &h);
    *h.mute.lock().unwrap() = ok(json!({CHAT:true}));
    discover(&mut v);
    let before = v.snapshot().unwrap();
    let internal = v.chats().unwrap();
    let calls = h.methods.lock().unwrap().len();
    let until = BASE + 2 * 3_600_000;
    let r = json!({"method":"chats.pin","requestId":v.id(),"expectedRevision":v.revision().unwrap(),
        "params":{"chatId":CHAT,"hours":2}});
    let reply = v.handle(&r, false);
    let after = &reply["data"];
    let row = group(after);
    assert_eq!(row["pinnedUntilMs"], until);
    assert_eq!(row["muted"], true);
    assert_eq!(row["actions"]["read_context"], false);
    for key in ["readGrants", "agent", "data"] {
        assert_eq!(after[key], before[key]);
    }
    assert_eq!(v.chats().unwrap(), internal);
    assert!(v.permission(CHAT).unwrap().is_null());
    h.advance(1000);
    let duplicate = v.handle(&r, false);
    assert_eq!(duplicate["duplicate"], true);
    assert_eq!(group(&duplicate["data"])["pinnedUntilMs"], until);
    assert_eq!(h.methods.lock().unwrap().len(), calls);
    h.directory.lock().unwrap()["data"]["items"][1]["name"] = json!("新群名");
    h.directory.lock().unwrap()["data"]["items"][1]["pinnedUntilMs"] = json!(until + 999);
    let renamed = discover(&mut v);
    assert_eq!(renamed["items"][1]["name"], "新群名");
    assert_eq!(renamed["items"][1]["pinnedUntilMs"], until);
    drop(v);
    let mut v = Service::open(&root.0, h.clone()).unwrap();
    call(&mut v, "runtime.startup", json!({}));
    v.connection_tick().unwrap();
    h.at.store(until - 1, SeqCst);
    assert_eq!(group(&v.snapshot().unwrap())["pinnedUntilMs"], until);
    h.advance(1);
    assert!(group(&v.snapshot().unwrap()).get("pinnedUntilMs").is_none());
    assert!(discover(&mut v)["items"][1].get("pinnedUntilMs").is_none());
}

#[test]
fn pinning_and_unpinning_do_not_acknowledge_messages_or_consume_a_read_window() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let mut v = connected(&root, &h);
    let grant = manual(&mut v);
    h.push(page(json!([])));
    assert_eq!(run(&mut v, &grant)["ok"], true);
    h.advance(1000);
    h.push(page(json!([peer("om_unread", 500)])));
    assert_eq!(run(&mut v, &grant)["ok"], true);
    let before = v.snapshot().unwrap();
    assert_eq!(group(&before)["activity"]["unreadCount"], 1);
    let calls = h.methods.lock().unwrap().len();
    for hours in [2, 0] {
        let after = pin(&mut v, hours);
        assert_eq!(group(&after)["activity"], group(&before)["activity"]);
        assert_eq!(after["readGrants"], before["readGrants"]);
        assert_eq!(after["agent"], before["agent"]);
    }
    assert_eq!(h.methods.lock().unwrap().len(), calls);
}

#[test]
fn only_current_included_groups_can_be_pinned_and_changed_identities_do_not_inherit() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let mut v = connected(&root, &h);
    let mut topic = oracle()["directory"][1].clone();
    topic["chatMode"] = json!("topic");
    let person = oracle()["directory"][0].clone();
    *h.directory.lock().unwrap() = page(json!([person, topic]));
    discover(&mut v);
    let revision = v.revision().unwrap();
    for p in [
        json!({"chatId":CHAT}),
        json!({"chatId":CHAT,"hours":-1}),
        json!({"chatId":CHAT,"hours":2.5}),
        json!({"chatId":CHAT,"hours":999}),
        json!({"chatId":CHAT,"hours":24,"selected":true}),
    ] {
        assert_eq!(
            request(&mut v, "chats.pin", p)["error"]["kind"],
            "validation"
        );
    }
    assert_eq!(v.revision().unwrap(), revision);
    for id in ["oc_unknown", "oc_fixture_person"] {
        let p = json!({"chatId":id,"hours":2});
        assert_eq!(
            request(&mut v, "chats.pin", p)["error"]["kind"],
            "permission"
        );
    }
    assert_eq!(
        group(&pin(&mut v, 168))["pinnedUntilMs"],
        BASE + 168 * 3_600_000
    );
    assert_eq!(
        group(&pin(&mut v, 24))["pinnedUntilMs"],
        BASE + 24 * 3_600_000
    );
    assert!(group(&pin(&mut v, 0)).get("pinnedUntilMs").is_none());
    pin(&mut v, 2);
    *h.directory.lock().unwrap() = page(json!([merged(person, &json!({"chatId":CHAT}))]));
    assert!(discover(&mut v)["items"][0].get("pinnedUntilMs").is_none());
    *h.directory.lock().unwrap() = page(json!([topic]));
    assert!(discover(&mut v)["items"][0].get("pinnedUntilMs").is_none());

    let settings = json!({"chatId":CHAT,"selected":true,"decision":"allowed","readMode":"off",
        "paused":false,"marker":false,"actions":{},"expiresAtMs":null});
    for patch in [
        json!({"paused":true}),
        json!({"expiresAtMs":BASE + 1000}),
        json!({"selected":false,"decision":"denied"}),
    ] {
        pin(&mut v, 2);
        call(&mut v, "chats.update", merged(settings.clone(), &patch));
        if let Some(until) = patch["expiresAtMs"].as_i64() {
            h.at.store(until, SeqCst);
        }
        assert!(group(&v.snapshot().unwrap()).get("pinnedUntilMs").is_none());
        let p = json!({"chatId":CHAT,"hours":2});
        assert_eq!(
            request(&mut v, "chats.pin", p)["error"]["kind"],
            "permission"
        );
        call(&mut v, "chats.update", settings.clone());
    }
    assert!(group(&v.snapshot().unwrap()).get("pinnedUntilMs").is_none());
}

#[test]
fn pins_stay_with_the_verified_account_and_clear_with_the_directory() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let mut v = connected(&root, &h);
    discover(&mut v);
    pin(&mut v, 24);
    let first = v.active_key().unwrap();
    let second = accounts::prepare_second(&mut v);
    assert!(group(&v.snapshot().unwrap()).get("pinnedUntilMs").is_none());
    let p = json!({"chatId":CHAT,"hours":0});
    assert_eq!(request(&mut v, "chats.pin", p)["error"]["kind"], "auth");
    call(&mut v, "connection.confirmIdentity", json!({}));
    v.db.execute(
        "INSERT INTO discovered SELECT ?1,chat_id,json_remove(chat_json,'$.pinnedUntilMs')
        FROM discovered WHERE account_key=?2",
        params![second, first],
    )
    .unwrap();
    assert!(group(&v.snapshot().unwrap()).get("pinnedUntilMs").is_none());
    pin(&mut v, 2);
    let deadline = |key: &str| {
        v.db.query_row(
            "SELECT json_extract(chat_json,'$.pinnedUntilMs')
             FROM discovered WHERE account_key=? AND chat_id=?",
            params![key, CHAT],
            |r| r.get::<_, i64>(0),
        )
        .unwrap()
    };
    assert_eq!(deadline(&first), BASE + 24 * 3_600_000);
    assert_eq!(deadline(&second), BASE + 2 * 3_600_000);
    call(
        &mut v,
        "data.clearConfiguration",
        json!({"confirm":"CLEAR_LOCAL_CONFIGURATION"}),
    );
    assert!(!v.db.exists("SELECT 1 FROM discovered", []).unwrap());
}
