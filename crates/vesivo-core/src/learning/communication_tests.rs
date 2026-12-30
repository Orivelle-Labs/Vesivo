//! Use the normal inbox, approval, receipt and IPC paths with the in-process
//! synthetic host. No external message, account or model is required.
use super::*;

const TEXTS: [&str; 3] = [
    "三哥，测试环境可以用了没？",
    "三哥，刚才那个问题我复现了。",
    "三哥，明天的会改到几点了？",
];

fn enabled() -> (Dir, Arc<Mock>, Service) {
    let (dir, h, mut v) = setup();
    v.db.execute(
        "UPDATE discovered SET chat_json=json_set(chat_json,'$.name','张三') WHERE chat_id=?",
        [PERSON],
    )
    .unwrap();
    call(
        &mut v,
        "agent.learning",
        json!({"enabled":true,"scheduled":false,"hour":22,"weekDay":0,"modelFingerprint":fp()}),
    );
    (dir, h, v)
}

fn collect(v: &mut Service, h: &Mock, chat: &str, mut messages: Vec<V>) {
    h.advance(31_000);
    for (i, m) in messages.iter_mut().enumerate() {
        if m["createTimeMs"].is_null() {
            m["createTimeMs"] = json!(h.now() - 5000 + 100 * i as i64);
        }
    }
    h.incoming.lock().unwrap().extend(messages);
    let grant = v.grants().unwrap()[0]["grantId"].clone();
    v.read_window(s(&grant), chat).unwrap();
}

fn sent_by_owner(chat: &str, texts: &[&str]) -> Vec<V> {
    texts
        .iter()
        .enumerate()
        .map(|(i, text)| {
            let who = if chat == GROUP { "group" } else { "owner" };
            let mut m = incoming(chat, &format!("om_{who}_{i}"), text);
            m["sender"]["id"] = json!(OWNER);
            m
        })
        .collect()
}

fn suggestions(v: &mut Service) -> V {
    let data = call(v, "communication.suggestions", json!({}));
    assert!(data["suggestions"].is_array(), "{data}");
    data["suggestions"].clone()
}

fn change(v: &mut Service, p: V) -> V {
    let changed = call(v, "communication.resolve", p);
    assert!(stable_id(&changed["communicationChange"]["changeId"]));
    changed["communicationChange"]["changeId"].clone()
}

fn settings(v: &mut Service) -> V {
    call(v, "communication.get", json!({"chatId":PERSON}))
}

fn save(v: &mut Service, patch: V) -> V {
    let mut before = settings(v);
    extend(&mut before["profile"], patch);
    call(v, "communication.save", before.clone());
    before["profile"].clone()
}

#[test]
fn owner_can_dismiss_edit_apply_and_undo_a_suggestion_without_changing_other_preferences() {
    let (_dir, h, mut v) = enabled();
    let previous = save(
        &mut v,
        json!({"role":"同事","alias":"张三哥","pron":"你","style":"简洁直接","extra":"少用客套话"}),
    );
    collect(&mut v, &h, PERSON, sent_by_owner(PERSON, &TEXTS));
    let shown = suggestions(&mut v);
    assert_eq!(items(&shown).len(), 1);
    let item = &shown[0];
    assert_eq!(item["alias"], "三哥");
    assert_eq!(item["currentAlias"], "张三哥");
    assert_eq!(item["chatId"], PERSON);
    assert_eq!(s(&item["id"]).len(), 64);
    assert_eq!(item.as_object().unwrap().len(), 5);
    for token in [PEER, OWNER, "om_owner", "evidenceKey", "少用客套话"] {
        assert!(!shown.to_string().contains(token));
    }
    assert_eq!(items(&item["proof"]).len(), TEXTS.len());
    for (proof, text) in items(&item["proof"]).iter().zip(TEXTS.iter().rev()) {
        assert_eq!(proof["text"], *text);
        assert!(n(&proof["atMs"]) > NOW);
    }
    assert_eq!(settings(&mut v)["profile"], previous);
    assert_eq!(suggestions(&mut v), shown);
    let version = settings(&mut v)["version"].clone();
    assert_eq!(
        request(
            &mut v,
            "communication.resolve",
            json!({"action":"confirm","id":item["id"],"alias":"张三哥"})
        )["error"]["kind"],
        "validation"
    );
    assert_eq!(settings(&mut v)["version"], version);
    let dismissed = change(&mut v, json!({"action":"dismiss","id":item["id"]}));
    assert_eq!(suggestions(&mut v), json!([]));
    assert_eq!(settings(&mut v)["profile"], previous);
    call(
        &mut v,
        "communication.resolve",
        json!({"action":"undo","changeId":dismissed}),
    );
    let restored = suggestions(&mut v);
    assert_eq!(restored[0]["alias"], "三哥");

    let applied = change(
        &mut v,
        json!({"action":"confirm","id":restored[0]["id"],"alias":"小三哥"}),
    );
    assert_eq!(
        settings(&mut v)["profile"],
        merged(previous.clone(), &json!({"alias":"小三哥"}))
    );
    assert_eq!(suggestions(&mut v), json!([]));
    call(
        &mut v,
        "communication.resolve",
        json!({"action":"undo","changeId":applied}),
    );
    assert_eq!(settings(&mut v)["profile"], previous);
    let again = suggestions(&mut v);
    assert_eq!(again[0]["alias"], "三哥");
    assert_ne!(again[0]["id"], restored[0]["id"]);
    let outdated = request(
        &mut v,
        "communication.resolve",
        json!({"action":"confirm","id":restored[0]["id"],"alias":"三哥"}),
    );
    assert_eq!(outdated["ok"], false);
    assert_eq!(settings(&mut v)["profile"], previous);
    change(
        &mut v,
        json!({"action":"confirm","id":again[0]["id"],"alias":"三哥"}),
    );
    assert_eq!(settings(&mut v)["profile"]["alias"], "三哥");
    assert_eq!(suggestions(&mut v), json!([]));
    assert_eq!((h.count(), h.writes()), (0, 0));
}

#[test]
fn suggestion_evidence_rechecks_sender_identity_scope_opt_out_and_deleted_text() {
    let (dir, h, mut v) = enabled();
    collect(&mut v, &h, PERSON, sent_by_owner(PERSON, &TEXTS));
    let shown = suggestions(&mut v);
    assert_eq!(shown[0]["alias"], "三哥");
    assert!(
        v.communication_candidates("another_account")
            .unwrap()
            .is_empty()
    );
    let db = message_db(&dir, &v);
    v.db.execute("UPDATE agent_samples SET status='processed'", [])
        .unwrap();
    assert_eq!(suggestions(&mut v), shown);
    for peer in ["ou_another", "unverified"] {
        v.db.execute(
            "UPDATE discovered SET chat_json=json_set(chat_json,'$.p2pTargetId',?) WHERE chat_id=?",
            params![peer, PERSON],
        )
        .unwrap();
        assert_eq!(suggestions(&mut v), json!([]));
    }
    v.db.execute(
        "UPDATE discovered SET chat_json=json_set(chat_json,'$.p2pTargetId',?) WHERE chat_id=?",
        params![PEER, PERSON],
    )
    .unwrap();
    assert_eq!(suggestions(&mut v), shown);
    save(&mut v, json!({"never":true}));
    assert_eq!(suggestions(&mut v), json!([]));
    save(&mut v, json!({"never":false,"alias":"三哥"}));
    assert_eq!(suggestions(&mut v), json!([]));
    save(&mut v, json!({"alias":""}));
    let suggestion = suggestions(&mut v);
    assert_eq!(suggestion[0]["alias"], "三哥");

    let original: String = db
        .query_row(
            "SELECT message_json FROM messages WHERE message_id='om_owner_0'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    for (field, value) in [
        ("$.bodyDeleted", json!(true)),
        ("$.deleted", json!(true)),
        ("$.sender.id", json!(PEER)),
        ("$.sender.type", json!("app")),
        ("$.msgType", json!("post")),
        ("$.mentionOpenIds", json!(["ou_unrelated"])),
        ("$.text", json!("三哥，这条已经修改了。")),
    ] {
        db.execute("UPDATE messages SET message_json=json_set(?1,?2,json(?3)) WHERE message_id='om_owner_0'",params![original, field, value.to_string()]).unwrap();
        let current = suggestions(&mut v);
        if field == "$.text" {
            assert_ne!(current[0]["id"], suggestion[0]["id"]);
        } else {
            assert_eq!(current, json!([]), "{field}");
        }
        let response = request(
            &mut v,
            "communication.resolve",
            json!({"action":"confirm","id":suggestion[0]["id"],"alias":"三哥"}),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(settings(&mut v)["profile"]["alias"], "");
    }
    db.execute(
        "UPDATE messages SET message_json=? WHERE message_id='om_owner_0'",
        [original],
    )
    .unwrap();
    assert_eq!(suggestions(&mut v), suggestion);
    let grant = v.grants().unwrap()[0]["grantId"].clone();
    call(&mut v, "reading.revoke", json!({"grantId":grant}));
    assert_eq!(suggestions(&mut v), json!([]));
    assert_eq!((h.writes(), h.count()), (0, 0));
}

#[test]
fn unknown_and_verified_sends_are_not_manual_examples_and_learning_cannot_reuse_discarded_rows() {
    let (_dir, h, mut v) = enabled();
    let a = v.active_key().unwrap();
    v.db.execute("INSERT INTO agent_operations VALUES('op','t',?,?,'auto:1','messages_reply','hash',?,'unknown',NULL,'p',1,?,?)",
        params![a, PERSON, json!({"chatId":PERSON,"text":TEXTS[0]}).to_string(),NOW,NOW]).unwrap();
    collect(&mut v, &h, PERSON, sent_by_owner(PERSON, &TEXTS));
    assert_eq!(suggestions(&mut v), json!([]));
    v.finish_operation(
        "op",
        "verified",
        &json!({"data":{"platformMessageId":"om_owner_0"}}),
    )
    .unwrap();
    assert_eq!(suggestions(&mut v), json!([]));
    v.finish_operation(
        "op",
        "verified",
        &json!({"data":{"platformMessageId":"om_other"}}),
    )
    .unwrap();
    assert_eq!(suggestions(&mut v)[0]["alias"], "三哥");
    call(
        &mut v,
        "agent.learning",
        json!({"enabled":false,"scheduled":false,"hour":22,"weekDay":0,"modelFingerprint":null}),
    );
    assert_eq!(suggestions(&mut v), json!([]));
    call(
        &mut v,
        "agent.learning",
        json!({"enabled":true,"scheduled":false,"hour":22,"weekDay":0,"modelFingerprint":fp()}),
    );
    assert_eq!(suggestions(&mut v), json!([]));
    assert_eq!((h.writes(), h.count()), (0, 0));
}

#[test]
fn a_verified_salutation_edit_can_complete_evidence_but_a_model_greeting_cannot() {
    let (_dir, h, mut v) = enabled();
    h.push(answer("我先核实一下。"));
    h.feed(
        &mut v,
        incoming(
            PERSON,
            "om_request",
            "这是别人的消息，不应出现在称呼证据里。",
        ),
    );
    let approved = approval(&v);
    call(
        &mut v,
        "approvals.decide",
        json!({"approvalId":approved["approvalId"],"decision":"approve","review":true,"replyText":TEXTS[0]}),
    );
    v.agent_tick().unwrap();
    assert_eq!((h.count(), h.writes()), (1, 1));
    let mut rows = sent_by_owner(PERSON, &TEXTS[1..]);
    rows.push(h.sent.lock().unwrap()[0].clone());
    collect(&mut v, &h, PERSON, rows);
    let shown = suggestions(&mut v);
    assert_eq!(shown[0]["alias"], "三哥");
    assert_eq!(shown[0]["proof"][2]["text"], TEXTS[0]);
    assert!(!shown.to_string().contains("别人的消息"));
    assert!(!shown.to_string().contains("我先核实"));
    v.db.execute("UPDATE agent_approvals SET approval_json=json_set(approval_json,'$.draft','三哥，模型已经使用了这个称呼。')", []).unwrap();
    assert_eq!(suggestions(&mut v), json!([]));
    v.db.execute("UPDATE agent_approvals SET approval_json=json_set(approval_json,'$.draft','我先核实一下。')", []).unwrap();
    v.db.execute("UPDATE agent_operations SET status='unknown'", [])
        .unwrap();
    assert_eq!(suggestions(&mut v), json!([]));
    assert_eq!((h.count(), h.writes()), (1, 1));
}

#[test]
fn group_incoming_repeated_or_conflicting_addresses_never_add_up_to_a_private_suggestion() {
    let (_dir, h, mut v) = enabled();
    let group = [
        "领导，明天几点？",
        "领导，后天有空吗？",
        "领导，测试完成了。",
    ];
    collect(&mut v, &h, GROUP, sent_by_owner(GROUP, &group));
    let mut rows = sent_by_owner(PERSON, &[TEXTS[0], TEXTS[1], "三哥, 测试环境可以用了没!"]);
    rows.push(incoming(PERSON, "om_peer", TEXTS[2]));
    collect(&mut v, &h, PERSON, rows);
    assert_eq!(suggestions(&mut v), json!([]));
    let mut more = sent_by_owner(PERSON, &["领导，几点过来？", TEXTS[2]]);
    more[0]["messageId"] = json!("om_conflict");
    more[1]["messageId"] = json!("om_latest");
    collect(&mut v, &h, PERSON, more);
    assert_eq!(suggestions(&mut v), json!([]));
    assert_eq!((h.writes(), h.count()), (0, 0));
}

#[test]
fn an_older_private_sample_requires_separate_recipient_evidence() {
    let (dir, h, mut v) = enabled();
    let mut rows = vec![incoming(PERSON, "om_request", "我下午都在，哪些需要跟进？")];
    for mut m in sent_by_owner(PERSON, &TEXTS) {
        m["parentId"] = json!("om_request");
        rows.push(m);
    }
    collect(&mut v, &h, PERSON, rows);
    for i in 0..3 {
        v.db.execute(
            "UPDATE agent_samples SET sample_id=? WHERE ref=?",
            params![v.id(), format!("om_owner_{i}")],
        )
        .unwrap();
    }
    assert_eq!(suggestions(&mut v)[0]["alias"], "三哥");
    let db = message_db(&dir, &v);
    db.execute("UPDATE messages SET message_json=json_set(message_json,'$.sender.id','ou_unrelated') WHERE message_id='om_request'", []).unwrap();
    assert_eq!(suggestions(&mut v), json!([]));
    call(&mut v, "data.deleteBodies", json!({}));
    assert_eq!(suggestions(&mut v), json!([]));
    assert_eq!((h.writes(), h.count()), (0, 0));
}

#[test]
fn review_respects_pause_and_an_undo_cannot_overwrite_later_owner_choices() {
    let (_dir, h, mut v) = enabled();
    collect(&mut v, &h, PERSON, sent_by_owner(PERSON, &TEXTS));
    let shown = suggestions(&mut v);
    call(&mut v, "runtime.pause", json!({"paused":true}));
    assert_eq!(suggestions(&mut v), json!([]));
    let apply = json!({"action":"confirm","id":shown[0]["id"],"alias":"三哥"});
    assert_eq!(
        request(&mut v, "communication.resolve", apply.clone())["ok"],
        false
    );
    call(&mut v, "runtime.pause", json!({"paused":false}));
    assert_eq!(suggestions(&mut v), shown);
    let id = change(&mut v, apply);
    let manual = save(&mut v, json!({"alias":"张经理","role":"合作伙伴"}));
    assert_eq!(
        request(
            &mut v,
            "communication.resolve",
            json!({"action":"undo","changeId":id})
        )["ok"],
        false
    );
    assert_eq!(settings(&mut v)["profile"], manual);
    assert_eq!(suggestions(&mut v), json!([]));
    assert_eq!((h.count(), h.writes()), (0, 0));
}

#[test]
fn dismissal_survives_restart_and_old_records_without_a_verified_peer_are_not_suggested() {
    let (dir, h, mut v) = enabled();
    collect(&mut v, &h, PERSON, sent_by_owner(PERSON, &TEXTS));
    let shown = suggestions(&mut v);
    let id = change(&mut v, json!({"action":"dismiss","id":shown[0]["id"]}));
    h.advance(5 * 60_000);
    assert_eq!(
        request(
            &mut v,
            "communication.resolve",
            json!({"action":"undo","changeId":id})
        )["ok"],
        false
    );
    drop(v);
    let mut v = restore(&dir, &h);
    call(&mut v, "runtime.pause", json!({"paused":false}));
    assert_eq!(
        v.communication_candidates(&v.active_key().unwrap())
            .unwrap()
            .len(),
        1
    );
    assert_eq!(suggestions(&mut v), json!([]));
    v.db.execute(
        "UPDATE agent_samples SET sample_id=? WHERE ref='om_owner_0'",
        [v.id()],
    )
    .unwrap();
    assert!(
        v.communication_candidates(&v.active_key().unwrap())
            .unwrap()
            .is_empty()
    );
    assert_eq!((h.count(), h.writes()), (0, 0));
}
