use super::*;

fn choice(level: &str) -> V {
    json!({
        "basis":"humanRequired",
        "kind":if level == "required" { "physicalAction" } else { "personalExpression" },
        "necessity":level,
        "summary":"到工位协助检查设备",
        "reason":"此处仅供本人查看，不能替代现场检查。"
    })
}

fn suggest(h: &Mock, v: &mut Service) -> V {
    h.decide(answer(&choice("required").to_string()));
    h.feed(v, incoming(PERSON, "om_visit", "请来工位看一下电脑。"));
    let t = waiting_for_owner(v, h);
    assert_eq!(t["ownerReview"], "human", "{t}");
    t
}

fn act(v: &mut Service, t: &V, action: &str) {
    call(v, "tasks.inbox", inbox_choice(t, action, ""));
}

#[test]
fn pending_sources_are_kept_and_deleting_bodies_erases_private_handling_details() {
    let (_dir, h, mut v) = setup();
    let t = suggest(&h, &mut v);
    act(&mut v, &t, "takeover");
    let keep = v.retained_sources(&v.active_key().unwrap()).unwrap();
    assert!(keep.messages.contains("om_visit"));
    v.agent_delete_bodies().unwrap();
    let erased = v.agent_task(s(&t["taskId"])).unwrap();
    assert_eq!(erased["bodyDeleted"], true);
    assert!(erased.get("humanHandling").is_none());
    assert!(erased.get("humanAccepted").is_none());
    assert!(!erased.to_string().contains("此处仅供本人查看"));
    assert_eq!(
        request(&mut v, "tasks.inbox", inbox_choice(&erased, "redraft", ""))["ok"],
        false
    );
    assert_eq!(h.writes(), 0);
}

#[test]
fn a_nudge_retires_only_the_assisted_draft_and_preserves_other_topics() {
    let (_dir, h, mut v) = setup();
    automatic(&mut v);
    let ask = |mid: &str, thread: &str, body: &str| {
        merged(
            incoming(GROUP, mid, body),
            &json!({"threadId":thread,"mentionOpenIds":[OWNER]}),
        )
    };
    h.decide(answer(&choice("required").to_string()));
    h.feed(&mut v, ask("om_visit", "omt_onsite", "请到现场来一趟。"));
    let t = waiting_for_owner(&v, &h);
    let id = s(&t["taskId"]);
    h.push(answer("具体在哪一层？"));
    act(&mut v, &t, "redraft");
    v.agent_tick().unwrap();
    let old = approval(&v);
    assert_eq!(old["arguments"]["parentMessageId"], "om_visit");
    h.feed(&mut v, ask("om_hurry", "omt_onsite", "麻烦尽快过来。"));
    let held = waiting_for_owner(&v, &h);
    assert_eq!(held["ownerReview"], "human");
    assert_eq!(
        held["source"]["messageIds"],
        json!(["om_visit", "om_hurry"])
    );
    assert_eq!((h.checks(), h.count()), (2, 1));
    assert_eq!(
        request(
            &mut v,
            "approvals.decide",
            json!({"approvalId":old["approvalId"],"decision":"approve"})
        )["ok"],
        false
    );
    h.push(answer("请在设置里打开通知。"));
    h.feed(&mut v, ask("om_settings", "omt_other", "通知在哪里打开？"));
    assert_eq!(h.writes(), 1);
    assert_eq!(h.sent.lock().unwrap()[0]["threadId"], "omt_other");
    assert_eq!(v.agent_task(id).unwrap()["ownerReview"], "human");
    let other = first(&v);
    assert_eq!(
        request(&mut v, "tasks.inbox", inbox_choice(&other, "handled", ""))["ok"],
        false
    );
}

#[test]
fn a_second_request_in_the_same_chat_does_not_fall_back_to_an_older_hold() {
    let (_dir, h, mut v) = setup();
    automatic(&mut v);
    let original = suggest(&h, &mut v);
    h.push(answer("在设置里。"));
    h.feed(
        &mut v,
        incoming(PERSON, "om_settings", "另一个问题，通知在哪里打开？"),
    );
    assert_eq!(h.writes(), 1);
    h.push(answer("在通知管理里。"));
    h.feed(&mut v, incoming(PERSON, "om_menu", "具体在哪个菜单？"));
    assert_eq!(h.writes(), 2);
    let t = v.agent_task(s(&original["taskId"])).unwrap();
    assert_eq!(t["source"], original["source"]);
    assert_eq!(t["ownerReview"], "human");
    h.feed(
        &mut v,
        merged(
            incoming(PERSON, "om_nudge", "什么时候能来？"),
            &json!({"parentId":"om_visit"}),
        ),
    );
    let t = v.agent_task(s(&original["taskId"])).unwrap();
    assert_eq!(t["source"]["messageIds"], json!(["om_visit", "om_nudge"]));
    assert_eq!(h.writes(), 2);
}

#[test]
fn a_private_rewrite_survives_a_stop_but_cannot_be_sent_without_a_new_review() {
    let (_dir, h, mut v) = setup();
    h.push(answer("原稿"));
    h.feed(&mut v, incoming(PERSON, "om_rewrite", "设备需要现场协助。"));
    let original = approval(&v);
    h.decide(answer(&choice("required").to_string()));
    call(
        &mut v,
        "approvals.decide",
        json!({"approvalId":original["approvalId"],"decision":"rewrite",
        "replyText":"私有编辑","instruction":"温和些，问对方工位号"}),
    );
    v.agent_tick().unwrap();
    let t = waiting_for_owner(&v, &h);
    assert_eq!(t["ownerReview"], "human");
    assert!(!t.to_string().contains("私有编辑"));
    h.push(answer("方便告诉我工位号吗？"));
    act(&mut v, &t, "redraft");
    v.agent_tick().unwrap();
    let next = approval(&v);
    assert_ne!(next["approvalId"], original["approvalId"]);
    assert_eq!(next["previousDraft"], "私有编辑");
    assert_eq!(next["arguments"]["text"], "方便告诉我工位号吗？");
    let assisted = first(&v);
    act(&mut v, &assisted, "takeover");
    let held = waiting_for_owner(&v, &h);
    assert_eq!(held["ownerReview"], "handling");
    assert!(v.agent_task(s(&held["taskId"])).unwrap()["rewrite"].is_null());
}

#[test]
fn a_repeated_recommendation_or_declined_draft_returns_to_the_same_card_and_transfers_once() {
    let (_dir, h, mut v) = setup();
    let t = suggest(&h, &mut v);
    let id = s(&t["taskId"]);
    act(&mut v, &t, "takeover");
    for response in [
        choice("recommended"),
        json!({"skip":true}),
        json!({"reaction":"OK"}),
    ] {
        let current = v.agent_task(id).unwrap();
        h.push(answer(&response.to_string()));
        act(&mut v, &current, "redraft");
        v.agent_tick().unwrap();
        let held = waiting_for_owner(&v, &h);
        assert_eq!(held["ownerReview"], "handling");
        assert_eq!(held["humanHandling"], t["humanHandling"]);
    }
    let current = v.agent_task(id).unwrap();
    h.push(answer("麻烦发一下工位号。"));
    act(&mut v, &current, "redraft");
    v.agent_tick().unwrap();
    let draft = approval(&v);
    call(
        &mut v,
        "approvals.decide",
        json!({"approvalId":draft["approvalId"],"decision":"reject"}),
    );
    let held = waiting_for_owner(&v, &h);
    assert_eq!(held["ownerReview"], "handling");
    let transfer = inbox_choice(&held, "track", "检查设备");
    call(&mut v, "tasks.inbox", transfer.clone());
    assert_eq!(request(&mut v, "tasks.inbox", transfer)["ok"], false);
    assert_eq!(v.agent_snapshot().unwrap()["workCount"], 1);
    assert_eq!(v.agent_task(id).unwrap()["status"], "cancelled");
    assert_eq!(first(&v)["title"], "检查设备");
    assert_eq!(first(&v)["localOnly"], true);
    assert_eq!(h.writes(), 0);
}

#[test]
fn a_private_stop_in_any_reply_stage_never_prepares_a_write_or_replays_on_restart() {
    for (stage, level) in [
        ("first", "required"),
        ("writer", "recommended"),
        ("review", "required"),
        ("reaction", "recommended"),
    ] {
        let (dir, h, mut v) = setup();
        automatic(&mut v);
        let expected = choice(level);
        let stop = answer(&expected.to_string());
        match stage {
            "first" => h.decide(stop),
            "writer" => h.push(stop),
            _ => {
                h.push(answer(if stage == "reaction" {
                    r#"{"reaction":"OK"}"#
                } else {
                    "我已经处理好了"
                }));
                h.fact_answers.lock().unwrap().push_back(stop);
            }
        }
        h.feed(
            &mut v,
            incoming(PERSON, "om_personal", "想请你亲自来一趟。"),
        );
        let t = waiting_for_owner(&v, &h);
        assert_eq!(t["ownerReview"], "human", "{stage} {t}");
        assert_eq!(
            t["humanHandling"],
            selected(&expected, &["kind", "necessity", "summary", "reason"])
        );
        assert!(t["suggestions"].is_null() && t["question"].is_null());
        assert!(!t.to_string().contains("我已经处理好了"));
        let calls = (
            1,
            usize::from(stage != "first"),
            usize::from(matches!(stage, "review" | "reaction")),
        );
        assert_eq!(
            (h.checks(), h.count(), h.fact_requests.lock().unwrap().len()),
            calls
        );
        drop(v);
        let mut v = restore(&dir, &h);
        for action in ["resume", "complete"] {
            assert_eq!(
                request(
                    &mut v,
                    "tasks.control",
                    json!({"taskId":t["taskId"],"action":action})
                )["ok"],
                false
            );
        }
        v.agent_tick().unwrap();
        let held = waiting_for_owner(&v, &h);
        assert_eq!(held["humanHandling"], t["humanHandling"]);
        assert_eq!(
            (h.checks(), h.count(), h.fact_requests.lock().unwrap().len()),
            calls
        );
        act(&mut v, &held, "dismiss");
        assert_eq!(first(&v)["reason"], "无需处理");
        assert_eq!(h.writes(), 0);
    }
}

#[test]
fn accepting_speaking_and_a_reminder_are_not_proof_of_completion() {
    let (dir, h, mut v) = setup();
    automatic(&mut v);
    let t = suggest(&h, &mut v);
    act(&mut v, &t, "takeover");
    let held = waiting_for_owner(&v, &h);
    assert_eq!(held["ownerReview"], "handling");
    assert_eq!(v.agent_snapshot().unwrap()["workCount"], 0);
    assert_eq!(
        request(&mut v, "tasks.inbox", inbox_choice(&t, "handled", ""))["ok"],
        false
    );
    h.feed(&mut v, incoming(PERSON, "om_hurry", "现在方便吗？"));
    let next = waiting_for_owner(&v, &h);
    assert_eq!(next["taskId"], t["taskId"]);
    assert_eq!(
        next["source"]["messageIds"],
        json!(["om_visit", "om_hurry"])
    );
    assert_eq!(next["ownerReview"], "handling");
    assert_eq!((h.checks(), h.count()), (1, 0));
    h.expect_extraction();
    h.feed(
        &mut v,
        merged(
            incoming(PERSON, "om_mine", "我稍后过去。"),
            &json!({"sender":{"type":"user","id":OWNER}}),
        ),
    );
    drop(v);
    let mut v = restore(&dir, &h);
    let ready = v.agent_task(s(&t["taskId"])).unwrap();
    assert_eq!(ready["status"], "waiting_owner");
    assert_eq!(ready["ownerReview"], "handling");
    assert_ne!(ready["humanReplied"], true);
    act(&mut v, &ready, "handled");
    let completed = v.agent_task(s(&t["taskId"])).unwrap();
    assert_eq!(completed["status"], "completed");
    assert_eq!(completed["result"]["evidence"]["confirmedBy"], "owner_gui");
    assert_eq!(
        request(&mut v, "tasks.inbox", inbox_choice(&ready, "handled", ""))["ok"],
        false
    );
    assert_eq!((h.checks(), h.writes()), (1, 0));
}

#[test]
fn assistance_stays_private_and_only_a_confirmed_reply_can_be_dispatched_once() {
    for lost in [false, true] {
        let (dir, h, mut v) = setup();
        automatic(&mut v);
        let t = suggest(&h, &mut v);
        h.decide(answer(QUESTION));
        act(&mut v, &t, "redraft");
        v.agent_tick().unwrap();
        let asked = pending(&v, &h);
        assert_eq!(asked["humanHandling"], t["humanHandling"]);
        h.decide(answer(r#"{"basis":"answered","facts":[]}"#));
        h.push(answer("请告诉我具体的工位号。"));
        call(&mut v, "tasks.inbox", respond(&asked, "先问工位号。"));
        v.agent_tick().unwrap();
        let a = approval(&v);
        for req in [
            &h.decision_requests.lock().unwrap()[1],
            &h.requests.lock().unwrap()[0],
            &h.fact_requests.lock().unwrap()[0],
        ] {
            let data = parse(s(&req["messages"][1]["content"])).unwrap();
            assert_eq!(data["humanAssistance"], true);
            assert!(data["canSuggestHuman"].is_null());
            assert!(!data.to_string().contains("此处仅供本人查看"));
        }
        assert_eq!(h.writes(), 0);
        h.stale.store(lost, SeqCst);
        approve(&mut v, &a["approvalId"]);
        let id = s(&t["taskId"]);
        assert_eq!(h.writes(), 1);
        if lost {
            let uncertain = v.agent_task(id).unwrap();
            assert_eq!(uncertain["status"], "unknown");
            for action in ["handled", "takeover", "redraft", "dismiss"] {
                assert_eq!(
                    request(&mut v, "tasks.inbox", inbox_choice(&uncertain, action, ""))["ok"],
                    false
                );
            }
            let calls = (h.checks(), h.count());
            h.feed(&mut v, incoming(PERSON, "om_wait", "能尽快过来吗？"));
            h.feed(
                &mut v,
                merged(
                    incoming(PERSON, "om_room", "我在二楼。"),
                    &json!({"parentId":"om_wait"}),
                ),
            );
            let keep = v.retained_sources(&v.active_key().unwrap()).unwrap();
            assert!(keep.messages.contains("om_wait") && keep.messages.contains("om_room"));
            let still = v.agent_task(id).unwrap();
            assert_eq!(still["status"], "unknown");
            assert_eq!(still["source"], uncertain["source"]);
            assert_eq!(still["pendingCalls"], uncertain["pendingCalls"]);
            assert_eq!(reply_turn(&still), reply_turn(&uncertain));
            assert_eq!((h.checks(), h.count()), calls);
            assert_eq!(h.writes(), 1);
            drop(v);
            v = restore(&dir, &h);
            h.stale.store(false, SeqCst);
            call(
                &mut v,
                "tasks.control",
                json!({"taskId":id,"action":"resume"}),
            );
        }
        let sent = v.agent_task(id).unwrap();
        assert_eq!(sent["status"], "waiting_owner", "{sent}");
        assert_eq!(sent["humanReplied"], true);
        assert_eq!(sent["ownerReview"], "handling");
        if lost {
            assert_eq!(
                sent["source"]["messageIds"],
                json!(["om_visit", "om_wait", "om_room"])
            );
            assert_eq!(sent["incoming"], "我在二楼。");
            assert!(sent.get("humanFollowUps").is_none());
        }
        assert_eq!(
            sent["result"]["evidence"]["operationIds"][0],
            v.known_ops(id).unwrap()[0]["operationId"]
        );
        assert!(items(&v.agent_snapshot().unwrap()["approvals"]).is_empty());
        assert!(items(&v.a_context(id).unwrap()).is_empty());
        assert_eq!(
            request(&mut v, "tasks.inbox", inbox_choice(&sent, "redraft", ""))["ok"],
            false
        );
        act(&mut v, &sent, "handled");
        assert_eq!(v.agent_task(id).unwrap()["status"], "completed");
        assert_eq!(h.writes(), 1);
    }
}
