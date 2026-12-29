use super::*;

fn state(v: &Service) -> V {
    v.snapshot().unwrap()["runtime"]["mentionInbox"].clone()
}

fn grant_search(h: &Mock) {
    h.status.lock().unwrap()["data"]["scopes"]
        .as_array_mut()
        .unwrap()
        .push(json!(feishu::MESSAGE_SEARCH));
}

fn enable(v: &mut Service, enabled: bool) -> V {
    call(v, "reading.mentions", json!({"enabled":enabled}))["runtime"]["mentionInbox"].clone()
}

#[test]
fn opt_in_and_search_permission_are_independent_of_reading_and_local_search() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let (mut v, grant) = threads::setup(&root, &h, "topic");
    assert_eq!(state(&v)["status"], "off");
    for params in [
        json!({}),
        json!({"enabled":"yes"}),
        json!({"enabled":true,"chatId":CHAT}),
    ] {
        assert_eq!(
            request(&mut v, "reading.mentions", params)["error"]["kind"],
            "validation"
        );
    }
    let view = enable(&mut v, true);
    assert_eq!(view["status"], "needs_authorization");
    assert_eq!(view["chatIds"], json!([CHAT]));
    h.advance(60_000);
    v.mention_tick().unwrap();
    assert!(h.calls("searchMentions").is_empty());
    // Normal collection and local search continue without the additional scope.
    h.push(page(json!([merged(
        peer("om_visible", 55_000),
        &json!({"threadId":"omt_live","text":"上线准备"})
    )])));
    h.push(page(json!([])));
    v.read_window(&grant, CHAT).unwrap();
    let reads = h.methods.lock().unwrap().len();
    assert_eq!(
        call(&mut v, "data.topics", json!({"chatId":CHAT,"query":"上线"}))["total"],
        1
    );
    assert_eq!(h.methods.lock().unwrap().len(), reads);
    grant_search(&h);
    v.assert_current_binding().unwrap();
    assert_eq!(state(&v)["status"], "ready");
    h.searches
        .lock()
        .unwrap()
        .push_back(json!({"ok":false,"kind":"permission","subtype":"missing_scope"}));
    h.advance(60_000);
    v.mention_tick().unwrap();
    v.assert_current_binding().unwrap();
    assert_eq!(state(&v)["status"], "needs_authorization");
    assert!(v.verified_connection());
    assert_eq!(v.snapshot().unwrap()["connection"]["readReady"], true);
    h.advance(60_000);
    v.mention_tick().unwrap();
    assert_eq!(h.calls("searchMentions").len(), 1);
    assert_eq!(enable(&mut v, false)["status"], "off");
    assert_eq!(
        call(&mut v, "data.topics", json!({"chatId":CHAT}))["total"],
        1
    );
}

#[test]
fn scheduler_pauses_recovers_and_starts_a_new_interval_after_disable() {
    let root = Scratch::new();
    let h = Mock::fixture();
    grant_search(&h);
    let (mut v, grant) = threads::setup(&root, &h, "group");
    v.mention_tick().unwrap();
    assert!(h.calls("searchMentions").is_empty());
    assert_eq!(enable(&mut v, true)["status"], "ready");
    let start = h.now();
    h.advance(2_000);
    h.searches.lock().unwrap().push_back(page(json!([])));
    v.mention_tick().unwrap();
    assert_eq!(h.calls("searchMentions")[0]["startTimeSec"], start / 1000);
    assert_eq!(state(&v)["lastCheckMs"], h.now());
    h.advance(59_999);
    v.mention_tick().unwrap();
    assert_eq!(h.calls("searchMentions").len(), 1);
    h.advance(1);
    h.searches
        .lock()
        .unwrap()
        .push_back(json!({"ok":false,"kind":"network"}));
    v.mention_tick().unwrap();
    assert_eq!(state(&v)["status"], "error");
    assert_eq!(state(&v)["lastCheckMs"], start + 2_000);
    assert!(v.snapshot().unwrap()["runtime"]["inbox"]["error"].is_null());
    call(
        &mut v,
        "reading.pause",
        json!({"grantId":grant,"paused":true}),
    );
    assert_eq!(state(&v)["status"], "paused");
    h.advance(100_000);
    v.mention_tick().unwrap();
    assert_eq!(h.calls("searchMentions").len(), 2);
    call(
        &mut v,
        "reading.pause",
        json!({"grantId":grant,"paused":false}),
    );
    h.advance(6_000);
    h.searches.lock().unwrap().push_back(page(json!([])));
    v.mention_tick().unwrap();
    assert_eq!(state(&v)["status"], "ready");
    assert_eq!(state(&v)["lastCheckMs"], h.now());
    enable(&mut v, false);
    h.advance(500_000);
    v.mention_tick().unwrap();
    assert_eq!(h.calls("searchMentions").len(), 3);
    let enabled = h.now();
    enable(&mut v, true);
    h.advance(5_000);
    h.searches.lock().unwrap().push_back(page(json!([])));
    v.mention_tick().unwrap();
    assert_eq!(h.calls("searchMentions")[3]["startTimeSec"], enabled / 1000);
    call(&mut v, "reading.revoke", json!({"grantId":grant}));
    assert_eq!(state(&v)["status"], "empty");
    assert_eq!(state(&v)["chatIds"], json!([]));
    h.advance(60_000);
    v.mention_tick().unwrap();
    assert_eq!(h.calls("searchMentions").len(), 4);
}

#[test]
fn startup_without_a_window_collects_new_replies_and_resets_on_configuration_clear() {
    for mode in ["topic", "group"] {
        let root = Scratch::new();
        let h = Mock::fixture();
        grant_search(&h);
        let (mut v, _) = threads::setup(&root, &h, mode);
        enable(&mut v, true);
        drop(v);
        h.advance(60_000);
        h.searches
            .lock()
            .unwrap()
            .push_back(page(json!(["om_after_sleep"])));
        h.reads.lock().unwrap().push_back(ok(json!({"message":merged(peer("om_after_sleep",52_000),&json!({
            "threadId":"omt_wake","text":"今天几点开始灰度？","mentionOpenIds":["ou_fixture_owner"]
        }))})));
        let mut v = Service::open(&root.0, h.clone()).unwrap();
        call(&mut v, "runtime.startup", json!({}));
        v.tick().unwrap();
        assert_eq!(h.calls("searchMentions").len(), 1);
        let view = state(&v);
        assert_eq!(view["enabled"], true);
        assert_eq!(view["lastCheckMs"], h.now());
        let topic = call(
            &mut v,
            "data.topics",
            json!({"chatId":CHAT,"query":"灰度","filter":"at"}),
        );
        assert_eq!(topic["topics"][0]["threadId"], "omt_wake");
        let details = call(
            &mut v,
            "data.messages",
            json!({"chatId":CHAT,"threadId":"omt_wake","query":"灰度"}),
        );
        assert_eq!(details["messages"][0]["mentionBackfill"], true);
        assert!(details["messages"][0].get("mentionEnabledAtMs").is_none());
        assert_eq!(details["hitMessageId"], "om_after_sleep");
        assert_eq!(v.snapshot().unwrap()["data"]["messageCount"], 1);
        assert_eq!(v.snapshot().unwrap()["data"]["taskCount"], 0);
        call(
            &mut v,
            "data.clearConfiguration",
            json!({"confirm":"CLEAR_LOCAL_CONFIGURATION"}),
        );
        assert!(!v.db.exists("SELECT 1 FROM settings WHERE key LIKE 'mentionInbox:%' OR key LIKE 'chatBaseline:%:mentions'",[]).unwrap());
        assert!(
            v.snapshot().unwrap()["runtime"]
                .get("mentionInbox")
                .is_none()
        );
    }
}
