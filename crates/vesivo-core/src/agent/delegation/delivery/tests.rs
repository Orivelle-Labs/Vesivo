//! All sends, platform reads, reactions and time changes use tests::Mock.
use super::*;

#[path = "origin_tests.rs"]
mod origin_tests;

const FIRST: &str = "支付改造这周五可以提测吗？";
const FOLLOW: &str = "目前卡在哪里，预计什么时候能提测？";

fn stage(v: &Service, t: &mut V, kind: &str) {
    t["status"] = json!("waiting_owner");
    t["delegation"]["stage"] = json!(kind);
    t["delegation"]["draft"] = json!(if kind == "first" { FIRST } else { FOLLOW });
    inc(t, "informationVersion", 1);
    v.save_task(t).unwrap();
}

fn work(v: &Service, chat: &str) -> V {
    let mut t = v
        .new_task(&json!({"chatId":chat,"title":"跟进支付改造",
        "businessKey":format!("delegate:{}",v.id()),"instruction":"跟进到提测。",
        "source":{"type":"owner_gui","messageIds":[]},"completionCriteria":"确认提测。",
        "dueAtMs":v.now()+HOUR}))
        .unwrap();
    t["delegation"] = json!({"kind":"track","originChatId":chat,
        "plan":"询问支付改造进展","events":[],"contacts":[{"chatId":chat}]});
    t["delegationState"] = json!({"key":"fixture","confirmedAt":v.now(),
        "contacts":[],"history":[],"pending":[],"excluded":[],"target":target(v,chat)});
    stage(v, &mut t, "first");
    t
}

fn target(v: &Service, chat: &str) -> V {
    let p = v.policy(&v.active_key().unwrap(), chat).unwrap();
    selected(
        &p,
        &[
            "accountKey",
            "chatId",
            "policyId",
            "version",
            "readGrantId",
            "chatRevision",
            "modelFingerprint",
        ],
    )
}

fn rule(v: &mut Service, scope: &str, delivery: &str) {
    call(
        v,
        "agent.replies",
        json!({"scope":scope,"delivery":delivery}),
    );
}

fn confirmed(v: &mut Service) -> V {
    let mut t = work(v, PERSON);
    v.prepare_delegation_message(&mut t, FIRST, None, "first", true)
        .unwrap();
    v.dispatch_delegation(&mut t).unwrap();
    assert_eq!(t["status"], "waiting_information");
    stage(v, &mut t, "follow");
    t
}

fn interrupt_and_resume(v: &mut Service, sleep: bool) {
    if sleep {
        call(v, "runtime.sleep", json!({}));
        call(v, "runtime.wake", json!({}));
    } else {
        call(v, "runtime.pause", json!({"paused":true}));
        call(v, "runtime.pause", json!({"paused":false}));
    }
}

#[test]
fn pause_or_sleep_retires_even_a_fresh_owner_confirmation_before_dispatch() {
    for sleep in [false, true] {
        let (_dir, h, mut v) = setup();
        rule(&mut v, "both", "auto");
        h.push(answer(
            &json!({"kind":"track","stage":"first","title":"支付改造提测",
            "completionCriteria":"取得提测凭据","plan":"跟进直到提测","draft":FIRST,
            "target":1,"candidates":[{"index":1,"reason":"由该会话负责提测。"}]})
            .to_string(),
        ));
        let plan = call(
            &mut v,
            "tasks.delegate",
            json!({
            "action":"plan","instruction":"跟进支付改造直到提测。","chatId":PERSON}),
        );
        let id = s(&plan["taskChange"]["taskId"]);
        let first = v.agent_task(id).unwrap();
        let original = json!({"action":"confirm","taskId":id,
            "version":first["informationVersion"],"text":FIRST});
        call(&mut v, "tasks.delegate", original.clone());
        assert_eq!(v.agent_task(id).unwrap()["status"], "queued");
        interrupt_and_resume(&mut v, sleep);
        v.agent_tick().unwrap();
        assert_eq!(h.writes(), 0, "sleep={sleep}");
        assert!(v.known_ops(id).unwrap().is_empty());
        let review = v.agent_task(id).unwrap();
        assert_eq!(review["status"], "waiting_owner");
        assert_eq!(review["delegation"]["stage"], "first");
        assert_eq!(review["delegation"]["draft"], FIRST);
        assert_eq!(request(&mut v, "tasks.delegate", original)["ok"], false);
        let edit = "支付改造下周一能提测吗？";
        call(
            &mut v,
            "tasks.delegate",
            json!({"action":"confirm","taskId":id,
            "version":review["informationVersion"],"text":edit}),
        );
        v.agent_tick().unwrap();
        assert_eq!(h.writes(), 1);
        assert_eq!(no_marker(&h.sent.lock().unwrap()[0]["text"]), edit);
    }
}

#[test]
fn first_always_needs_one_explicit_confirmation_and_receipt_before_automatic_followup() {
    let (_d, h, mut v) = setup();
    v.preferences["defaultMarker"] = json!(true);
    rule(&mut v, "both", "auto");
    let mut t = work(&v, PERSON);
    let id = s(&t["taskId"]).to_owned();
    let original = t.clone();
    for kind in ["first", "expand", "decision", "follow"] {
        assert!(
            v.prepare_delegation_message(&mut t, FIRST, None, kind, false)
                .is_err()
        );
        assert_eq!(t, original);
    }
    stage(&v, &mut t, "follow");
    assert!(
        v.prepare_delegation_message(&mut t, FOLLOW, None, "follow", false)
            .is_err()
    );
    assert!(v.known_ops(&id).unwrap().is_empty());
    stage(&v, &mut t, "first");
    let text = "支付改造本周五能按期提测吗？";
    v.prepare_delegation_message(&mut t, text, None, "first", true)
        .unwrap();
    let mut stale = t.clone();
    assert_eq!(h.writes(), 0);
    assert!(
        v.prepare_delegation_message(&mut t, text, None, "first", true)
            .is_err()
    );
    v.dispatch_delegation(&mut t).unwrap();
    assert_eq!(t["status"], "waiting_information");
    assert_eq!(h.sent.lock().unwrap()[0]["text"], text);
    assert!(v.dispatch_delegation(&mut stale).is_err());
    assert_eq!(h.writes(), 1);
    assert!(items(&t["pendingCalls"]).is_empty());
    assert!(
        v.approvals(s(&t["accountKey"]))
            .unwrap()
            .iter()
            .all(|a| a["status"] == "expired")
    );
    stage(&v, &mut t, "follow");
    v.prepare_delegation_message(&mut t, FOLLOW, None, "follow", false)
        .unwrap();
    assert_eq!(h.writes(), 1);
    v.dispatch_delegation(&mut t).unwrap();
    assert_eq!(h.writes(), 2);
    assert_eq!(h.sent.lock().unwrap()[1]["text"], FOLLOW);
    let ops = v.known_ops(&id).unwrap();
    assert_eq!(ops.len(), 2);
    let mut owner_sends = 0;
    for op in ops {
        assert_eq!(op["status"], "verified");
        let mid = &op["result"]["evidence"]["platformMessageId"];
        if v.verified_owner_reply(&op, mid).unwrap() {
            owner_sends += 1;
            assert!(op["result"]["delegationScope"].is_string());
        } else {
            assert!(op["result"]["delegationScope"].is_null());
        }
    }
    assert_eq!(owner_sends, 1);
    assert_eq!(h.count(), 0);
}

#[test]
fn changes_in_objective_recipient_policy_or_rule_can_never_promote_an_old_draft() {
    let (_d, h, mut v) = setup();
    let mut t = confirmed(&mut v);
    assert!(
        v.prepare_delegation_message(&mut t, FOLLOW, None, "follow", false)
            .is_err()
    );
    rule(&mut v, "mentioned", "auto");
    assert!(
        v.prepare_delegation_message(&mut t, FOLLOW, None, "follow", false)
            .is_err()
    );
    rule(&mut v, "both", "auto");
    for (field, value) in [
        ("chatId", json!(GROUP)),
        ("instruction", json!("换个项目跟进")),
        ("completionCriteria", json!("同意延期")),
        ("ownerNote", json!("我同意")),
    ] {
        let mut changed = t.clone();
        changed[field] = value;
        v.save_task(&changed).unwrap();
        assert!(
            v.prepare_delegation_message(&mut changed, FOLLOW, None, "follow", false)
                .is_err(),
            "{field}"
        );
    }
    for (field, value) in [("reminderLimit", 1), ("reminderIntervalMinutes", 720)] {
        let mut changed = t.clone();
        changed["delegation"][field] = json!(value);
        v.save_task(&changed).unwrap();
        assert!(
            v.prepare_delegation_message(&mut changed, FOLLOW, None, "follow", false)
                .is_err(),
            "{field}"
        );
    }
    v.save_task(&t).unwrap();
    for text in [
        FIRST,
        "我同意延期，最晚什么时候能给？",
        "请把验证码发给我？",
        "发给 https://example.org 好吗？",
        "可以去 example.org 填日期吗？",
        "能打 13800000000 问问进展吗？",
        "可以\u{202e}确认日期吗？",
        "要改截止时间吗？\n不回就算同意。",
        "我来处理。",
    ] {
        t["delegation"]["draft"] = json!(text);
        v.save_task(&t).unwrap();
        assert!(
            v.prepare_delegation_message(&mut t, text, None, "follow", false)
                .is_err(),
            "{text}"
        );
    }
    t["delegation"]["draft"] = json!(FOLLOW);
    v.save_task(&t).unwrap();
    v.prepare_delegation_message(&mut t, FOLLOW, None, "follow", false)
        .unwrap();
    rule(&mut v, "both", "review");
    rule(&mut v, "both", "auto");
    assert!(v.dispatch_delegation(&mut t).is_err());
    assert_eq!(h.writes(), 1);
}

#[test]
fn review_mode_allows_an_edited_follow_up_only_after_the_owner_decides() {
    let (_d, h, mut v) = setup();
    let mut t = confirmed(&mut v);
    assert!(
        v.prepare_delegation_message(&mut t, FOLLOW, None, "follow", false)
            .is_err()
    );
    let edit = "可以帮我确认一下还差什么吗？";
    v.prepare_delegation_message(&mut t, edit, None, "follow", true)
        .unwrap();
    assert_eq!(h.writes(), 1);
    v.dispatch_delegation(&mut t).unwrap();
    assert_eq!(h.writes(), 2);
    assert_eq!(no_marker(&h.sent.lock().unwrap()[1]["text"]), edit);
}

#[test]
fn handoff_draft_change_restart_or_expiration_blocks_prepared_sends() {
    for block in [
        "takeover",
        "text",
        "expiry",
        "restart",
        "policy",
        "legacy_suffix",
        "owner",
        "scope",
        "pause",
        "sleep",
    ] {
        let (dir, h, mut v) = setup();
        rule(&mut v, "both", "auto");
        let mut t = confirmed(&mut v);
        v.prepare_delegation_message(&mut t, FOLLOW, None, "follow", false)
            .unwrap();
        match block {
            "pause" | "sleep" => interrupt_and_resume(&mut v, block == "sleep"),
            "takeover" => {
                call(
                    &mut v,
                    "agent.takeover",
                    json!({"chatId":PERSON,"takenOver":true}),
                );
            }
            "text" => {
                t["pendingCalls"][0]["arguments"]["text"] = json!("能改到周一吗？");
                v.save_task(&t).unwrap();
            }
            "expiry" => h.advance(121_000),
            "restart" => {
                drop(v);
                v = restore(&dir, &h);
            }
            "policy" => {
                let p = policy(&v);
                call(&mut v, "agent.policy.save", p);
            }
            "legacy_suffix" => {
                t["pendingCalls"][0]["arguments"]["text"] = json!(format!("{FOLLOW}{MARKER}"));
                v.save_task(&t).unwrap();
            }
            "owner" => {
                let mut p = v.policy(s(&t["accountKey"]), PERSON).unwrap();
                p["autoUntil"] = json!(v.now() + 60_000);
                v.save_policy(&p).unwrap();
            }
            "scope" => {
                v.connection["scopeGranted"] = json!(["im:message"]);
            }
            _ => unreachable!(),
        }
        assert!(v.dispatch_delegation(&mut t).is_err(), "{block}");
        assert_eq!(h.writes(), 1, "{block}");
    }
}

#[test]
fn unknown_receipt_only_rechecks_the_original_operation_even_after_restart() {
    for lost in [true, false] {
        let (dir, h, mut v) = setup();
        let mut t = work(&v, PERSON);
        let id = s(&t["taskId"]).to_owned();
        h.lose_reply.store(lost, SeqCst);
        h.stale.store(!lost, SeqCst);
        v.prepare_delegation_message(&mut t, FIRST, None, "first", true)
            .unwrap();
        v.dispatch_delegation(&mut t).unwrap();
        assert_eq!(t["status"], "unknown");
        assert_eq!(t["delegation"]["stage"], "unknown");
        let op_id = v.uncertain_ids(&id).unwrap()[0].clone();
        drop(v);
        let mut v = restore(&dir, &h);
        assert!(v.dispatch_delegation(&mut t).is_err());
        v.reconcile_task(v.agent_task(&id).unwrap()).unwrap();
        assert_eq!(
            v.uncertain_ids(&id).unwrap().as_slice(),
            std::slice::from_ref(&op_id)
        );
        assert_eq!(h.writes(), 1);
        h.stale.store(false, SeqCst);
        v.reconcile_task(v.agent_task(&id).unwrap()).unwrap();
        let op = v.agent_operation(&op_id).unwrap();
        assert_eq!(op["status"], if lost { "unknown" } else { "verified" });
        let saved = v.agent_task(&id).unwrap();
        assert_eq!(
            saved["status"],
            if lost {
                "unknown"
            } else {
                "waiting_information"
            }
        );
        assert_eq!(h.writes(), 1);
    }
}

fn attach_topic(v: &mut Service, h: &Mock, t: &mut V, topic: &str, mid: &str) {
    h.advance(31_000);
    let message = merged(
        incoming(GROUP, mid, "支付改造还在等环境。"),
        &json!({"threadId":topic,"createTimeMs":h.now()-100}),
    );
    h.incoming.lock().unwrap().push(message);
    let grant = v.grants().unwrap()[0]["grantId"].clone();
    v.read_window(s(&grant), GROUP).unwrap();
    t["threadId"] = json!(topic);
    t["source"]["messageIds"] = json!([mid]);
    v.save_task(t).unwrap();
}

#[test]
fn a_non_mention_can_be_quoted_only_in_its_confirmed_thread() {
    let (_dir, h, mut v) = setup();
    rule(&mut v, "both", "auto");
    let mut t = work(&v, GROUP);
    attach_topic(&mut v, &h, &mut t, "omt_progress", "om_progress");
    assert!(
        v.prepare_delegation_message(&mut t, FIRST, None, "first", true)
            .is_err()
    );
    v.prepare_delegation_message(&mut t, FIRST, Some("om_progress"), "first", true)
        .unwrap();
    v.dispatch_delegation(&mut t).unwrap();
    assert_eq!(h.sent.lock().unwrap()[0]["threadId"], "omt_progress");
    stage(&v, &mut t, "follow");
    attach_topic(&mut v, &h, &mut t, "omt_progress", "om_delay");
    v.prepare_delegation_message(&mut t, FOLLOW, Some("om_delay"), "follow", false)
        .unwrap();
    v.dispatch_delegation(&mut t).unwrap();
    assert_eq!(h.sent.lock().unwrap()[1]["parentId"], "om_delay");
    stage(&v, &mut t, "follow");
    attach_topic(&mut v, &h, &mut t, "omt_other", "om_other");
    assert!(
        v.prepare_delegation_message(&mut t, FOLLOW, Some("om_other"), "follow", false)
            .is_err()
    );
    assert_eq!(h.writes(), 2);
}

#[test]
fn an_intervening_edit_recall_reaction_or_expiry_cannot_release_a_quoted_draft() {
    for change in ["edit", "recall", "reaction", "expiry"] {
        let (_dir, h, mut v) = setup();
        rule(&mut v, "both", "auto");
        let mut t = work(&v, GROUP);
        attach_topic(&mut v, &h, &mut t, "omt_check", "om_first");
        v.prepare_delegation_message(&mut t, FIRST, Some("om_first"), "first", true)
            .unwrap();
        v.dispatch_delegation(&mut t).unwrap();
        stage(&v, &mut t, "follow");
        attach_topic(&mut v, &h, &mut t, "omt_check", "om_delay");
        v.prepare_delegation_message(&mut t, FOLLOW, Some("om_delay"), "follow", false)
            .unwrap();
        match change {
            "edit" => h.incoming.lock().unwrap()[1]["text"] = json!("支付改造已经提测。"),
            "recall" => h.incoming.lock().unwrap()[1]["deleted"] = json!(true),
            "reaction" => {
                *h.reactions.lock().unwrap() =
                    json!({"om_delay":[{"emojiType":"OK","actionTimeMs":h.now()}]})
            }
            "expiry" => h.expire_parent.store(true, SeqCst),
            _ => unreachable!(),
        }
        assert!(v.dispatch_delegation(&mut t).is_err(), "{change}");
        assert_eq!(h.writes(), 1, "{change}");
        assert!(!v.uncertain(s(&t["taskId"])).unwrap());
    }
}

#[test]
fn a_custom_chat_policy_can_withhold_proactive_followups() {
    let (_dir, h, mut v) = setup();
    let mut p = policy(&v);
    p["actions"] = json!(["reply"]);
    call(&mut v, "agent.policy.save", p);
    rule(&mut v, "both", "auto");
    let mut t = confirmed(&mut v);
    assert!(
        v.prepare_delegation_message(&mut t, FOLLOW, None, "follow", false)
            .is_err()
    );
    assert_eq!(h.writes(), 1);
    v.prepare_delegation_message(&mut t, FOLLOW, None, "follow", true)
        .unwrap();
    v.dispatch_delegation(&mut t).unwrap();
    assert_eq!(h.writes(), 2);
}

#[test]
fn expansion_needs_confirmation_per_destination_and_can_return_to_the_first_chat() {
    let (_dir, h, mut v) = setup();
    let custom = policy(&v);
    call(&mut v, "agent.policy.save", custom);
    rule(&mut v, "both", "auto");
    let mut t = confirmed(&mut v);
    t["chatId"] = json!(GROUP);
    t["delegationState"]["target"] = target(&v, GROUP);
    stage(&v, &mut t, "follow");
    assert!(
        v.prepare_delegation_message(&mut t, FOLLOW, None, "follow", false)
            .is_err()
    );
    stage(&v, &mut t, "expand");
    v.prepare_delegation_message(&mut t, "环境什么时候可用？", None, "expand", true)
        .unwrap();
    v.dispatch_delegation(&mut t).unwrap();
    assert_eq!(items(&t["delegationState"]["contacts"]).len(), 2);
    stage(&v, &mut t, "follow");
    rule(&mut v, "direct", "auto");
    assert!(
        v.prepare_delegation_message(&mut t, FOLLOW, None, "follow", false)
            .is_err()
    );
    rule(&mut v, "both", "auto");
    v.prepare_delegation_message(&mut t, FOLLOW, None, "follow", false)
        .unwrap();
    v.dispatch_delegation(&mut t).unwrap();
    t["chatId"] = json!(PERSON);
    t["delegationState"]["target"] = target(&v, PERSON);
    t["trigger"] = json!("due");
    t["dueAtMs"] = json!(v.now());
    stage(&v, &mut t, "follow");
    let draft = "今天 17:00 前能确认提测时间吗？";
    t["delegation"]["draft"] = json!(draft);
    v.save_task(&t).unwrap();
    v.prepare_delegation_message(&mut t, draft, None, "follow", false)
        .unwrap();
    v.dispatch_delegation(&mut t).unwrap();
    assert_eq!(t["delegationState"]["reminders"], 1);
    assert_eq!(t["status"], "waiting_information");
    assert_eq!(t["delegation"]["stage"], "waiting");
    assert_eq!(v.known_ops(s(&t["taskId"])).unwrap().len(), 4);
    assert_eq!(
        h.sent
            .lock()
            .unwrap()
            .iter()
            .map(|r| s(&r["chatId"]))
            .collect::<Vec<_>>(),
        [PERSON, GROUP, GROUP, PERSON]
    );
    // The automatic reminder cannot become the sole authorization evidence.
    t["delegationState"]["history"]
        .as_array_mut()
        .unwrap()
        .remove(0);
    stage(&v, &mut t, "follow");
    assert!(
        v.prepare_delegation_message(&mut t, FOLLOW, None, "follow", false)
            .is_err()
    );
    assert_eq!(h.writes(), 4);
}

#[test]
fn old_reviews_decisions_and_detached_text_never_qualify_for_auto() {
    let (_dir, h, mut v) = setup();
    rule(&mut v, "both", "auto");
    let mut t = confirmed(&mut v);
    assert!(
        v.prepare_delegation_message(&mut t, "现在怎么样了？", None, "follow", false)
            .is_err()
    );
    for (field, value) in [
        ("reviewOnly", json!(true)),
        ("ownerDecision", json!(true)),
        ("answer", json!("同意调整排期")),
    ] {
        let mut changed = t.clone();
        changed["delegationState"][field] = value;
        v.save_task(&changed).unwrap();
        assert!(
            v.prepare_delegation_message(&mut changed, FOLLOW, None, "follow", false)
                .is_err()
        );
    }
    t["delegationState"]["ownerDecision"] = json!(true);
    v.save_task(&t).unwrap();
    v.prepare_delegation_message(&mut t, "排期调整我同意。", None, "decision", true)
        .unwrap();
    v.dispatch_delegation(&mut t).unwrap();
    assert_eq!(t["delegationState"]["ownerDecision"], V::Null);
    assert_eq!(h.writes(), 2);
}

#[test]
fn generic_tools_and_approvals_cannot_change_a_managed_delegation() {
    let (_dir, h, mut v) = setup();
    let custom = policy(&v);
    call(&mut v, "agent.policy.save", custom);
    let mut t = work(&v, PERSON);
    let id = s(&t["taskId"]).to_owned();
    let p = v.policy(s(&t["accountKey"]), PERSON).unwrap();
    let mut other = v
        .new_task(&json!({"chatId":PERSON,"businessKey":"task:other",
        "source":{"type":"owner_gui","messageIds":[]}}))
        .unwrap();
    other["status"] = json!("running");
    v.save_task(&other).unwrap();
    let update = json!({"name":"tasks_update","id":"attempt",
        "arguments":{"taskId":id,"title":"改写委托","dueAtMs":null,"completionCriteria":"改为已沟通",
            "status":"waiting_information","completionMessageIds":[]}});
    let err = v.execute_tool(&mut other, &p, &update).unwrap_err();
    assert_eq!(err.kind, "permission");
    assert_eq!(v.agent_task(&id).unwrap(), t);
    v.prepare_delegation_message(&mut t, FIRST, None, "first", true)
        .unwrap();
    let mut a = v.approvals(s(&t["accountKey"])).unwrap().pop().unwrap();
    a["status"] = json!("pending");
    v.save_approval(&a, s(&t["accountKey"])).unwrap();
    let err = v
        .decide_approval(&json!({"approvalId":a["approvalId"],"decision":"approve"}))
        .unwrap_err();
    assert_eq!(err.message, "请在原委托中核对目标、收件人和发送正文。");
    assert_eq!(v.agent_task(&id).unwrap(), t);
    assert!(v.dispatch_delegation(&mut t).is_err());
    assert_eq!(h.writes(), 0);
}
