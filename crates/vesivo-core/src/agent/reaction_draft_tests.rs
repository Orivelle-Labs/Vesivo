use super::*;

const SYMBOL: &str = "Custom_72";
const SUGGEST: &str = r#"{"reaction":"Custom_72"}"#;
const MSG: &str = "om_following";

fn observe(h: &Mock, v: &mut Service) {
    *h.reactions.lock().unwrap() =
        json!({"om_prior":[{"emojiType":SYMBOL,"actionTimeMs":h.now()+31_000}]});
    h.push(answer(r#"{"skip":true,"reactionResolved":true}"#));
    h.feed(v, incoming(PERSON, "om_prior", "收到，我来处理"));
    assert_eq!(first(v)["status"], "cancelled");
}

fn propose(h: &Mock, v: &mut Service) -> V {
    observe(h, v);
    h.push(answer(SUGGEST));
    h.feed(v, incoming(PERSON, MSG, "处理好了"));
    let a = approval(v);
    assert_eq!(a["toolName"], "messages_react", "{a}");
    assert_eq!(
        a["arguments"],
        json!({"chatId":PERSON,"parentMessageId":MSG,"emojiType":SYMBOL})
    );
    assert_eq!(a["incoming"], "处理好了");
    assert!(h.reaction_writes.lock().unwrap().is_empty());
    a
}

fn payload(h: &Mock) -> V {
    let requests = h.requests.lock().unwrap();
    let last = requests.last().unwrap();
    assert!(
        !items(&last["tools"])
            .iter()
            .any(|tool| tool["name"] == "messages_react")
    );
    parse(s(&last["messages"][1]["content"])).unwrap()
}

fn confirm(a: &V) -> V {
    json!({"approvalId":a["approvalId"],"decision":"approve"})
}

#[test]
fn even_auto_mode_requires_owner_to_approve_one_exact_observed_reaction() {
    let (_dir, h, mut v) = setup();
    call(
        &mut v,
        "agent.replies",
        json!({"scope":"both","delivery":"auto"}),
    );
    let a = propose(&h, &mut v);
    let data = payload(&h);
    assert_eq!(
        data["reactionHistory"],
        json!([{"emojiType":SYMBOL,"uses":1}])
    );
    assert_eq!(data["messages"][0]["previousReactions"], json!([SYMBOL]));
    assert!(data["messages"][1].get("myReactions").is_none());
    assert!(!data.to_string().contains("actionTimeMs"));
    let id = s(&a["taskId"]);
    let t = v.agent_task(id).unwrap();
    assert_eq!(t["status"], "waiting_owner");
    assert!(t["autoRuleId"].is_null());
    assert!(v.known_ops(id).unwrap().is_empty());
    for extra in [
        json!({"replyText":"好的"}),
        json!({"review":true}),
        json!({"emojiType":"OTHER"}),
        json!({"parentMessageId":"om_prior"}),
        json!({"decision":"rewrite","replyText":"好的","instruction":"更简短"}),
    ] {
        assert_eq!(
            request(&mut v, "approvals.decide", merged(confirm(&a), &extra))["ok"],
            false
        );
    }
    v.agent_tick().unwrap();
    assert_eq!((h.count(), h.writes()), (2, 0));
    assert!(h.reaction_writes.lock().unwrap().is_empty());
    approve(&mut v, &a["approvalId"]);
    let t = v.agent_task(id).unwrap();
    assert_eq!(t["status"], "completed", "{t}");
    assert_eq!(t["result"]["summary"], "已确认添加表情并核验。");
    assert_eq!(t["ownerReactions"][MSG], json!([SYMBOL]));
    assert!(v.a_context(id).unwrap().as_array().unwrap().is_empty());
    assert!(items(&v.agent_snapshot().unwrap()["approvals"]).is_empty());
    assert_eq!(
        request(&mut v, "approvals.decide", confirm(&a))["ok"],
        false
    );
    assert_eq!(h.reaction_writes.lock().unwrap().len(), 1);
    assert_eq!((h.count(), h.writes()), (2, 0));
    assert_eq!(v.known_ops(id).unwrap()[0]["status"], "verified");
    h.push(answer(SUGGEST));
    h.feed(&mut v, incoming(PERSON, "om_next", "已经交付了"));
    assert_eq!(payload(&h)["reactionHistory"][0]["uses"], 2);
    assert_eq!(approval(&v)["arguments"]["parentMessageId"], "om_next");
    assert_eq!(h.reaction_writes.lock().unwrap().len(), 1);
}

#[test]
fn an_expired_suggestion_can_only_be_rechecked_and_confirmed_separately() {
    let (_dir, h, mut v) = setup();
    let a = propose(&h, &mut v);
    h.advance(601_000);
    assert_eq!(
        request(&mut v, "approvals.decide", confirm(&a))["ok"],
        false
    );
    assert_eq!(
        v.agent_snapshot().unwrap()["approvals"][0]["canRecheck"],
        true
    );
    call(
        &mut v,
        "approvals.decide",
        json!({"approvalId":a["approvalId"],"decision":"recheck"}),
    );
    v.agent_tick().unwrap();
    let renewed = approval(&v);
    assert_ne!(a["approvalId"], renewed["approvalId"]);
    assert_eq!(renewed["toolName"], "messages_react");
    assert!(h.reaction_writes.lock().unwrap().is_empty());
    assert_eq!(
        request(&mut v, "approvals.decide", confirm(&a))["ok"],
        false
    );
    approve(&mut v, &renewed["approvalId"]);
    assert_eq!(h.reaction_writes.lock().unwrap().len(), 1);
    assert_eq!((h.count(), h.writes()), (2, 0));
}

#[test]
fn an_unknown_result_can_only_be_read_back_even_after_expiry() {
    let (dir, h, mut v) = setup();
    let a = propose(&h, &mut v);
    *h.reaction_result.lock().unwrap() = json!({"ok":false,"kind":"network","resultUnknown":true});
    approve(&mut v, &a["approvalId"]);
    let id = s(&a["taskId"]);
    assert_eq!(v.agent_task(id).unwrap()["status"], "unknown");
    assert_eq!(h.reaction_writes.lock().unwrap().len(), 1);
    drop(v);
    let mut v = restore(&dir, &h);
    let resume = json!({"taskId":id,"action":"resume"});
    h.advance(601_000);
    call(&mut v, "tasks.control", resume.clone());
    assert_eq!(v.agent_task(id).unwrap()["status"], "unknown");
    h.reactions.lock().unwrap()[MSG] = json!([{"emojiType":SYMBOL,"actionTimeMs":h.now()-601_000}]);
    call(&mut v, "tasks.control", resume);
    v.agent_tick().unwrap();
    let t = v.agent_task(id).unwrap();
    assert_eq!(t["status"], "completed", "{t}");
    assert_eq!(v.known_ops(id).unwrap()[0]["status"], "verified");
    assert_eq!(h.reaction_writes.lock().unwrap().len(), 1);
    assert_eq!((h.count(), h.writes()), (2, 0));
}

#[test]
fn the_model_cannot_invent_a_habit_choose_the_target_or_mix_text_with_a_reaction() {
    for choice in [
        "no_history",
        "invented",
        "target",
        "tool",
        "mix",
        "quoted",
        "missing_scope",
        "other_chat",
    ] {
        let (_dir, h, mut v) = setup();
        if choice != "no_history" {
            observe(&h, &mut v);
        }
        if choice == "missing_scope" {
            h.missing_reaction_scope.store(true, SeqCst);
        }
        h.push(match choice {
            "invented" => answer(r#"{"reaction":"UNOBSERVED"}"#),
            "target" => answer(r#"{"reaction":"Custom_72","parentMessageId":"om_prior"}"#),
            "tool" => tool("messages_react",json!({"chatId":PERSON,"parentMessageId":MSG,"emojiType":SYMBOL})),
            "mix" => merged(tool("messages_reply",json!({"chatId":PERSON,"parentMessageId":MSG,"text":"好的","sourceDocumentIds":[]})),&json!({"content":SUGGEST})),
            "quoted" => tool("messages_reply",json!({"chatId":PERSON,"parentMessageId":MSG,"text":SUGGEST,"sourceDocumentIds":[]})),
            _ => answer(SUGGEST),
        });
        let m = if choice == "other_chat" {
            merged(
                incoming(GROUP, MSG, "事情处理好了"),
                &json!({"mentionOpenIds":[OWNER]}),
            )
        } else {
            incoming(PERSON, MSG, "处理完了")
        };
        h.feed(&mut v, m);
        if matches!(choice, "no_history" | "missing_scope" | "other_chat") {
            assert!(
                !payload(&h).to_string().contains("reactionHistory"),
                "{choice}"
            );
        }
        assert_eq!(
            h.count(),
            if choice == "no_history" { 1 } else { 2 },
            "{choice}"
        );
        assert!(
            items(&v.agent_snapshot().unwrap()["approvals"]).is_empty(),
            "{choice}"
        );
        assert_eq!(h.writes(), 0);
        assert!(h.reaction_writes.lock().unwrap().is_empty());
    }
}

#[test]
fn a_manual_text_request_retires_the_suggestion_and_does_not_count_it_as_history() {
    let (_dir, h, mut v) = setup();
    let a = propose(&h, &mut v);
    call(
        &mut v,
        "tasks.inbox",
        json!({"action":"redraft","taskId":a["taskId"],"version":a["informationVersion"],"note":""}),
    );
    h.push(answer("好的，辛苦了。"));
    v.agent_tick().unwrap();
    assert_eq!(approval(&v)["arguments"]["text"], "好的，辛苦了。");
    assert!(payload(&h).get("reactionHistory").is_none());
    assert_eq!(
        request(&mut v, "approvals.decide", confirm(&a))["ok"],
        false
    );
    let turn = v.agent_task(s(&a["taskId"])).unwrap();
    call(
        &mut v,
        "tasks.inbox",
        json!({"action":"dismiss","taskId":a["taskId"],"version":turn["informationVersion"],"note":""}),
    );
    h.push(answer(SUGGEST));
    h.feed(&mut v, incoming(PERSON, "om_future", "搞定了"));
    assert_eq!(payload(&h)["reactionHistory"][0]["uses"], 1);
    assert!(h.reaction_writes.lock().unwrap().is_empty());
    assert_eq!(h.writes(), 0);
}

#[test]
fn never_add_if_the_owner_already_reacted_the_source_changed_or_confirmation_lapsed() {
    for reason in [
        "same",
        "different",
        "edit",
        "recall",
        "invalid_time",
        "expired",
        "missing_scope",
        "interrupted",
    ] {
        let (_dir, h, mut v) = setup();
        let a = propose(&h, &mut v);
        match reason {
            "same" | "different" => {
                let kind = if reason == "same" { SYMBOL } else { "Confused" };
                h.reactions.lock().unwrap()[MSG] =
                    json!([{"emojiType":kind,"actionTimeMs":h.now()}]);
            }
            "edit" => {
                h.incoming.lock().unwrap().last_mut().unwrap()["text"] = json!("还需要你确认吗？")
            }
            "recall" => h.incoming.lock().unwrap().last_mut().unwrap()["deleted"] = json!(true),
            "invalid_time" => {
                h.reactions.lock().unwrap()[MSG] =
                    json!([{"emojiType":SYMBOL,"actionTimeMs":h.now()+1_000_000}]);
            }
            "expired" => h.expire_parent.store(true, SeqCst),
            "missing_scope" => h.missing_reaction_scope.store(true, SeqCst),
            _ => h.interrupt_parent.store(true, SeqCst),
        }
        let result = request(&mut v, "approvals.decide", confirm(&a));
        if result["ok"] == true {
            v.agent_tick().unwrap();
        }
        let t = v.agent_task(s(&a["taskId"])).unwrap();
        assert_ne!(t["status"], "completed", "{reason}, {t}");
        assert_eq!(h.writes(), 0);
        assert!(h.reaction_writes.lock().unwrap().is_empty(), "{reason}");
        match reason {
            "same" | "different" => {
                assert_eq!(t["ownerReview"], "reaction_stopped");
                assert!(s(&t["reason"]).contains("已在飞书回应"), "{t}");
            }
            "edit" => {
                assert_eq!(t["incoming"], "还需要你确认吗？");
                assert!(s(&t["reason"]).contains("原消息已变化"), "{t}");
            }
            "recall" => {
                assert!(t["incoming"].is_null() && latest(&t).is_null());
                assert_eq!(t["reason"], "原消息已撤回，未添加表情。");
            }
            "invalid_time" => assert!(s(&t["reason"]).contains("无法核对"), "{t}"),
            _ => {}
        }
        if reason != "interrupted" && reason != "missing_scope" {
            let expected = if reason == "recall" {
                "cancelled"
            } else {
                "waiting_owner"
            };
            assert_eq!(t["status"], expected, "{reason}, {t}");
            assert!(items(&v.agent_snapshot().unwrap()["approvals"]).is_empty());
        }
    }
}

#[test]
fn a_reaction_added_during_review_replaces_the_suggestion_and_preserves_an_unanswered_question() {
    let (_dir, h, mut v) = setup();
    let a = propose(&h, &mut v);
    h.reactions.lock().unwrap()[MSG] = json!([{"emojiType":"Curious","actionTimeMs":h.now()}]);
    h.push(answer("是刚才那一项吗？"));
    h.advance(31_000);
    let g = v.grants().unwrap()[0]["grantId"].clone();
    v.read_window(s(&g), PERSON).unwrap();
    v.agent_tick().unwrap();
    let data = payload(&h);
    assert_eq!(data["messages"][1]["myReactions"], json!(["Curious"]));
    assert!(data.get("reactionHistory").is_none());
    assert_eq!(approval(&v)["toolName"], "messages_reply");
    assert_eq!(
        request(&mut v, "approvals.decide", confirm(&a))["ok"],
        false
    );
    assert!(h.reaction_writes.lock().unwrap().is_empty());
}

#[test]
fn a_decline_or_a_takeover_revokes_only_the_current_suggestion() {
    for action in ["reject", "takeover", "dismiss", "agent.takeover"] {
        let (_dir, h, mut v) = setup();
        let a = propose(&h, &mut v);
        match action {
            "reject" => call(
                &mut v,
                "approvals.decide",
                json!({"approvalId":a["approvalId"],"decision":"reject"}),
            ),
            "agent.takeover" => call(&mut v, action, json!({"chatId":PERSON,"takenOver":true})),
            _ => call(
                &mut v,
                "tasks.inbox",
                json!({"action":action,"taskId":a["taskId"],"version":a["informationVersion"],"note":""}),
            ),
        };
        assert_eq!(
            request(&mut v, "approvals.decide", confirm(&a))["ok"],
            false
        );
        assert!(items(&v.agent_snapshot().unwrap()["approvals"]).is_empty());
        assert!(h.reaction_writes.lock().unwrap().is_empty());
        assert_eq!((h.count(), h.writes()), (2, 0));
    }
}

#[test]
fn deleting_bodies_removes_pending_and_verified_reaction_history() {
    let (_dir, h, mut v) = setup();
    let a = propose(&h, &mut v);
    approve(&mut v, &a["approvalId"]);
    h.push(answer(SUGGEST));
    h.feed(&mut v, incoming(PERSON, "om_future", "确认收到"));
    let next = approval(&v);
    let account = v.active_key().unwrap();
    call(&mut v, "data.deleteBodies", json!({}));
    assert!(
        v.agent_tasks(&account, None)
            .unwrap()
            .iter()
            .all(|t| !t.to_string().contains(SYMBOL))
    );
    assert!(
        v.approvals(&account)
            .unwrap()
            .iter()
            .all(|a| !a.to_string().contains(SYMBOL))
    );
    assert!(
        v.known_ops(s(&a["taskId"]))
            .unwrap()
            .iter()
            .all(|op| !op.to_string().contains(SYMBOL))
    );
    assert_eq!(
        request(&mut v, "approvals.decide", confirm(&next))["ok"],
        false
    );
    assert_eq!(h.reaction_writes.lock().unwrap().len(), 1);
}

#[test]
fn manually_closing_a_reacted_message_supplies_an_example_for_the_next_group_post() {
    let (_dir, h, mut v) = setup();
    let addressed = |mid: &str, body: &str| {
        merged(
            incoming(GROUP, mid, body),
            &json!({"mentionOpenIds":[OWNER]}),
        )
    };
    *h.reactions.lock().unwrap() =
        json!({"om_prior":[{"emojiType":SYMBOL,"actionTimeMs":h.now()+31_000}]});
    h.push(answer(r#"{"skip":true}"#));
    h.feed(&mut v, addressed("om_prior", "按这个更新了"));
    let turn = first(&v);
    assert_eq!(turn["ownerReview"], "skip");
    call(
        &mut v,
        "tasks.inbox",
        json!({"action":"dismiss","taskId":turn["taskId"],"version":turn["informationVersion"],"note":""}),
    );
    h.push(answer(SUGGEST));
    h.feed(&mut v, addressed(MSG, "已同步，同步结果见附件"));
    let a = approval(&v);
    assert_eq!(
        a["arguments"],
        json!({"chatId":GROUP,"parentMessageId":MSG,"emojiType":SYMBOL})
    );
    assert!(h.reaction_writes.lock().unwrap().is_empty());
    approve(&mut v, &a["approvalId"]);
    assert_eq!(h.reaction_writes.lock().unwrap().len(), 1);
    assert_eq!(h.writes(), 0);
}

#[test]
fn a_follow_up_or_an_explicit_text_request_cannot_receive_a_single_reaction_instead() {
    for manual in [false, true] {
        let (_dir, h, mut v) = setup();
        let a = propose(&h, &mut v);
        h.push(answer(SUGGEST));
        if manual {
            call(
                &mut v,
                "tasks.inbox",
                json!({"taskId":a["taskId"],"version":a["informationVersion"],"action":"redraft","note":""}),
            );
            v.agent_tick().unwrap();
        } else {
            h.feed(
                &mut v,
                incoming(PERSON, "om_detail", "还有个问题，你下午几点来？"),
            );
        }
        assert!(payload(&h).get("reactionHistory").is_none());
        assert_eq!(
            request(&mut v, "approvals.decide", confirm(&a))["ok"],
            false
        );
        let turn = v.agent_task(s(&a["taskId"])).unwrap();
        assert_eq!(turn["status"], "waiting_owner", "{turn}");
        assert_eq!(turn["ownerReview"], "draft_failed");
        assert!(items(&v.agent_snapshot().unwrap()["approvals"]).is_empty());
        assert!(h.reaction_writes.lock().unwrap().is_empty());
        assert_eq!((h.count(), h.writes()), (3, 0));
    }
}

#[test]
fn a_second_precision_receipt_survives_restart_and_cannot_verify_a_later_reaction() {
    let (dir, h, mut v) = setup();
    let a = propose(&h, &mut v);
    let id = s(&a["taskId"]);
    let at = h.now();
    h.advance(456);
    let action = json!({"emojiType":SYMBOL,"actionTimeMs":at,"actionTimeMaxMs":at+999});
    *h.reaction_result.lock().unwrap() = ok(merged(action.clone(), &json!({"messageId":MSG})));
    approve(&mut v, &a["approvalId"]);
    let op = &v.known_ops(id).unwrap()[0];
    assert_eq!(op["status"], "accepted");
    assert_eq!(op["result"]["data"]["actionTimeMs"], at);
    assert_eq!(op["result"]["data"]["actionTimeMaxMs"], at + 456);
    drop(v);
    let mut v = restore(&dir, &h);
    h.advance(1000);
    let resume = json!({"taskId":id,"action":"resume"});
    for later in [
        json!({"emojiType":SYMBOL,"actionTimeMs":at+457}),
        json!({"emojiType":SYMBOL,"actionTimeMs":at+1000,"actionTimeMaxMs":at+1999}),
    ] {
        h.reactions.lock().unwrap()[MSG] = json!([later]);
        call(&mut v, "tasks.control", resume.clone());
        assert_eq!(v.agent_task(id).unwrap()["status"], "unknown");
    }
    h.reactions.lock().unwrap()[MSG] = json!([action]);
    call(&mut v, "tasks.control", resume);
    assert_eq!(v.agent_task(id).unwrap()["status"], "completed");
    assert_eq!(h.reaction_writes.lock().unwrap().len(), 1);
    assert_eq!(h.writes(), 0);
}

#[test]
fn a_failed_or_unconfirmed_platform_write_does_not_count_as_a_verified_reaction() {
    for rejected in [false, true] {
        let (dir, h, mut v) = setup();
        let a = propose(&h, &mut v);
        *h.reaction_result.lock().unwrap() = if rejected {
            json!({"ok":false,"kind":"permission"})
        } else {
            ok(json!({"messageId":MSG,"emojiType":SYMBOL,"actionTimeMs":h.now()}))
        };
        approve(&mut v, &a["approvalId"]);
        let id = s(&a["taskId"]);
        let turn = v.agent_task(id).unwrap();
        assert_eq!(
            turn["status"],
            if rejected { "waiting_owner" } else { "unknown" }
        );
        assert!(turn.get("ownerReactions").is_none());
        assert_eq!(v.uncertain(id).unwrap(), !rejected);
        let step = items(&turn["steps"]).last().unwrap();
        assert_eq!(
            step["result"]["summary"],
            if rejected {
                "飞书未接受这条表情回应。"
            } else {
                "表情回应仍待核对。"
            }
        );
        if !rejected {
            let original = h.now();
            drop(v);
            v = restore(&dir, &h);
            h.advance(1000);
            for (emoji, at) in [
                (SYMBOL, original - 1),
                ("Other", original),
                (SYMBOL, h.now()),
            ] {
                h.reactions.lock().unwrap()[MSG] = json!([{"emojiType":emoji,"actionTimeMs":at}]);
                call(
                    &mut v,
                    "tasks.control",
                    json!({"taskId":id,"action":"resume"}),
                );
                assert_eq!(v.agent_task(id).unwrap()["status"], "unknown");
            }
            h.reactions.lock().unwrap()[MSG] =
                json!([{"emojiType":SYMBOL,"actionTimeMs":original}]);
            call(
                &mut v,
                "tasks.control",
                json!({"taskId":id,"action":"resume"}),
            );
            assert_eq!(v.agent_task(id).unwrap()["status"], "completed");
        }
        assert_eq!(
            request(&mut v, "approvals.decide", confirm(&a))["ok"],
            false
        );
        assert_eq!(h.reaction_writes.lock().unwrap().len(), 1);
    }
}
