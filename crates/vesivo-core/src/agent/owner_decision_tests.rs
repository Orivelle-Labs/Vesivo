use super::*;

#[path = "owner_fact_tests.rs"]
mod facts;

const QUESTION: &str =
    r#"{"decision":"这次你希望怎么安排？","suggestions":["先保留原状","采用新方案","暂不决定"]}"#;

fn automatic(v: &mut Service) {
    call(
        v,
        "agent.replies",
        json!({"scope":"both","delivery":"auto"}),
    );
}

fn respond(t: &V, note: &str) -> V {
    json!({"taskId":t["taskId"],"version":t["informationVersion"],"action":"answer","note":note})
}

fn pending(v: &Service, h: &Mock) -> V {
    let t = first(v);
    assert_eq!(t["status"], "waiting_owner");
    assert!(text(&t["question"], 1000));
    assert!(t["autoRuleId"].is_null() && items(&t["pendingCalls"]).is_empty());
    assert!(items(&v.agent_snapshot().unwrap()["approvals"]).is_empty());
    assert!(v.known_ops(s(&t["taskId"])).unwrap().is_empty());
    assert!(items(&v.a_context(s(&t["taskId"])).unwrap()).is_empty());
    assert_eq!(h.writes(), 0);
    assert!(h.reaction_writes.lock().unwrap().is_empty());
    t
}

#[test]
fn first_pass_asks_before_any_draft_and_only_the_current_answer_can_continue() {
    for (auto, custom) in [(false, false), (true, false), (true, true)] {
        let (dir, h, mut v) = setup();
        if custom {
            let p = policy(&v);
            call(&mut v, "agent.policy.save", p);
        }
        if auto {
            automatic(&mut v);
        }
        h.decide(answer(QUESTION));
        h.feed(
            &mut v,
            incoming(PERSON, "om_choose", "这个方向就这样定了？"),
        );
        let t = pending(&v, &h);
        assert_eq!((h.checks(), h.count()), (1, 0));
        assert_eq!(t["usage"]["modelCalls"], 1);
        assert_eq!(t["usage"]["tokens"], 50);
        assert_eq!(
            t["suggestions"],
            json!(["先保留原状", "采用新方案", "暂不决定"])
        );
        let input = h.decision_requests.lock().unwrap()[0].clone();
        let data = parse(s(&input["messages"][1]["content"])).unwrap();
        assert_eq!(data["messages"][0]["current"], true);
        assert!(data.get("preferences").is_none() && data.get("memories").is_none());
        assert!(data.get("ownerNote").is_none() && data.get("policy").is_none());
        drop(v);
        let mut v = restore(&dir, &h);
        let waiting = pending(&v, &h);
        assert_eq!(waiting["question"], t["question"]);
        assert_eq!(waiting["suggestions"], t["suggestions"]);
        assert_eq!(h.checks(), 1);
        h.decide(answer(r#"{"basis":"answered","facts":[]}"#));
        h.push(answer("先维持原状吧。"));
        let params = respond(&waiting, "暂时维持现状");
        call(&mut v, "tasks.inbox", params.clone());
        assert_eq!(request(&mut v, "tasks.inbox", params)["ok"], false);
        v.agent_tick().unwrap();
        assert_eq!((h.checks(), h.count(), h.writes()), (2, 1, 0));
        for req in [
            &h.decision_requests.lock().unwrap()[1],
            &h.requests.lock().unwrap()[0],
        ] {
            let data = parse(s(&req["messages"][1]["content"])).unwrap();
            assert_eq!(data["ownerNote"], "暂时维持现状");
            assert_eq!(data["ownerQuestion"], waiting["question"]);
            assert!(!data.to_string().contains("采用新方案"));
        }
        let a = approval(&v);
        assert_eq!(a["arguments"]["text"], "先维持原状吧。");
        approve(&mut v, &a["approvalId"]);
        assert_eq!(h.writes(), 1);
        assert_eq!(h.sent.lock().unwrap()[0]["text"], "先维持原状吧。");
    }
}

#[test]
fn group_broadcast_followup_is_a_request_for_a_choice_not_the_owners_consent() {
    let (_dir, h, mut v) = setup();
    automatic(&mut v);
    h.decide(answer(
        r#"{"decision":"你明天中午参加聚餐吗？","suggestions":["参加","不参加","还没确定"]}"#,
    ));
    h.feed(
        &mut v,
        merged(
            incoming(GROUP, "om_invite", "@_all 明天中午一起吃饭，大家有时间吗？"),
            &json!({"mentionsAll":true}),
        ),
    );
    let first = pending(&v, &h);
    h.decide(answer(
        r#"{"decision":"明天中午的聚餐你打算参加吗？","suggestions":["参加","不参加","还没确定"]}"#,
    ));
    h.feed(
        &mut v,
        merged(
            incoming(GROUP, "om_nudge", "@_all 大家有无问题"),
            &json!({"mentionsAll":true,"parentId":"om_invite"}),
        ),
    );
    let second = pending(&v, &h);
    assert_eq!(second["taskId"], first["taskId"]);
    assert_eq!(
        second["source"]["messageIds"],
        json!(["om_invite", "om_nudge"])
    );
    assert_eq!(
        request(&mut v, "tasks.inbox", respond(&first, "参加"))["ok"],
        false
    );
    assert_eq!((h.checks(), h.count()), (2, 0));
    let data = parse(s(
        &h.decision_requests.lock().unwrap()[1]["messages"][1]["content"],
    ))
    .unwrap();
    assert!(
        items(&data["messages"])
            .iter()
            .all(|m| yes(&m["current"]) && yes(&m["mentionsAll"]))
    );
    assert_eq!(data["messages"][1]["replyTo"], "om_invite");
    assert_eq!(data["openQuestion"]["question"], first["question"]);
    assert!(!data.to_string().contains("还没确定"));
    assert!(data["ownerNote"].is_null());
    call(
        &mut v,
        "tasks.inbox",
        json!({"taskId":second["taskId"],"version":second["informationVersion"],"action":"takeover","note":""}),
    );
    assert_eq!((h.count(), h.writes()), (0, 0));
}

#[test]
fn a_plain_reply_tool_or_invalid_clearance_cannot_enter_auto_delivery() {
    for output in [
        answer("没问题，感谢安排～"),
        answer(r#"{"basis":"answered","facts":[]}"#),
        answer(r#"{"independent":false}"#),
        answer(r#"{"basis":"independent","facts":[],"decision":"如何处理？"}"#),
        answer(r#"{"basis":"answered","basis":"independent","facts":[]}"#),
        answer(r#"{"skip":true}"#),
        answer(r#"{"reaction":"OK"}"#),
        answer(r#"{"basis":"resolved","followUpId":"om_gate","facts":[]}"#),
        tool(
            "messages_reply",
            json!({"chatId":PERSON,"text":"没问题","parentMessageId":"om_gate","sourceDocumentIds":[]}),
        ),
        merged(
            tool("messages_reply", json!({})),
            &json!({"content":"{\"basis\":\"independent\",\"facts\":[]}"}),
        ),
    ] {
        let (_dir, h, mut v) = setup();
        automatic(&mut v);
        h.decide(output);
        h.feed(&mut v, incoming(PERSON, "om_gate", "请确认"));
        let task = pending(&v, &h);
        assert!(!s(&task["question"]).contains("没问题"));
        assert_eq!((h.checks(), h.count()), (1, 0));
    }
}

#[test]
fn a_failed_decision_call_never_runs_the_writer_and_can_be_retried() {
    let (_dir, h, mut v) = setup();
    automatic(&mut v);
    h.decide(json!({"ok":false,"error":{"kind":"protocol","message":"private"}}));
    h.feed(&mut v, incoming(PERSON, "om_gate", "请确认"));
    let t = first(&v);
    assert_eq!(t["status"], "waiting_owner");
    assert!(t["autoRuleId"].is_null());
    assert_eq!((h.checks(), h.count(), h.writes()), (1, 0, 0));
    assert_eq!(t["usage"]["unreportedModelCalls"], 1);
    assert!(items(&v.agent_snapshot().unwrap()["approvals"]).is_empty());
    h.decide(answer(QUESTION));
    call(
        &mut v,
        "tasks.inbox",
        json!({"taskId":t["taskId"],"version":t["informationVersion"],"action":"redraft","note":""}),
    );
    v.agent_tick().unwrap();
    pending(&v, &h);
    assert_eq!((h.checks(), h.count()), (2, 0));
}

#[test]
fn an_owner_task_and_a_due_followup_cannot_make_fresh_decisions() {
    let (_dir, h, mut v) = setup();
    let p = policy(&v);
    call(&mut v, "agent.policy.save", p);
    h.decide(answer(QUESTION));
    call(&mut v, "tasks.create", owner_task());
    v.agent_tick().unwrap();
    let job = pending(&v, &h);
    assert_eq!((h.checks(), h.count()), (1, 0));
    let check = parse(s(
        &h.decision_requests.lock().unwrap()[0]["messages"][1]["content"],
    ))
    .unwrap();
    assert_eq!(check["task"]["trigger"], "owner");
    assert_eq!(check["ownerInstruction"], job["instruction"]);
    h.decide(answer(r#"{"basis":"answered","facts":[]}"#));
    h.push(tool(
        "tasks_wait",
        json!({"reason":"先等对方补充","dueAtMs":h.now()+60_000}),
    ));
    call(&mut v, "tasks.inbox", respond(&job, "先等对方补充"));
    v.agent_tick().unwrap();
    assert_eq!(first(&v)["status"], "waiting_information");
    h.decide(answer(QUESTION));
    h.advance(61_000);
    v.agent_tick().unwrap();
    let due = pending(&v, &h);
    assert_eq!(due["trigger"], "due");
    assert_eq!(due["taskId"], job["taskId"]);
    assert_eq!((h.checks(), h.count()), (3, 1));
    let check = parse(s(
        &h.decision_requests.lock().unwrap()[2]["messages"][1]["content"],
    ))
    .unwrap();
    assert_eq!(check["task"]["trigger"], "due");
    assert!(check.get("ownerNote").is_none());
    assert_eq!(
        request(&mut v, "tasks.inbox", respond(&job, "先等对方补充"))["ok"],
        false
    );
}

#[test]
fn a_model_created_task_description_does_not_count_as_an_owner_answer() {
    let (_dir, h, mut v) = setup();
    let p = policy(&v);
    call(&mut v, "agent.policy.save", p);
    let fields = merged(
        owner_task(),
        &json!({"businessKey":"commitment:planned","source":{"type":"owner_gui","messageIds":[]}}),
    );
    let t = v.new_task(&fields).unwrap();
    h.decide(answer(r#"{"basis":"answered","facts":[]}"#));
    v.run_task(t).unwrap();
    pending(&v, &h);
    assert_eq!((h.checks(), h.count()), (1, 0));
    let check = parse(s(
        &h.decision_requests.lock().unwrap()[0]["messages"][1]["content"],
    ))
    .unwrap();
    assert!(check.get("ownerInstruction").is_none());
    assert_eq!(check["task"]["instruction"], fields["instruction"]);
}

#[test]
fn delegated_incoming_keeps_the_task_and_waits_for_an_explicit_answer() {
    let (_dir, h, mut v) = setup();
    let p = policy(&v);
    call(&mut v, "agent.policy.save", p);
    automatic(&mut v);
    h.push(tool(
        "tasks_wait",
        json!({"reason":"等待对方的材料","dueAtMs":h.now()+60_000}),
    ));
    call(&mut v, "tasks.create", owner_task());
    v.agent_tick().unwrap();
    let job = first(&v);
    assert_eq!((h.checks(), h.count()), (1, 1));
    h.decide(answer(QUESTION));
    h.feed(
        &mut v,
        incoming(PERSON, "om_evidence", "需要改用新方案，按这个继续吗？"),
    );
    let t = first(&v);
    assert_eq!(t["taskId"], job["taskId"]);
    assert_eq!(t["dueAtMs"], job["dueAtMs"]);
    assert_eq!(t["status"], "waiting_owner", "{t}");
    assert_eq!(t["question"], "这次你希望怎么安排？");
    assert_eq!((h.checks(), h.count(), h.writes()), (2, 1, 0));
    let check = parse(s(
        &h.decision_requests.lock().unwrap()[1]["messages"][1]["content"],
    ))
    .unwrap();
    assert_eq!(check["ownerInstruction"], job["instruction"]);
    assert_eq!(check["messages"][0]["current"], true);
    assert_eq!(
        request(&mut v, "tasks.inbox", respond(&t, "  "))["ok"],
        false
    );
    assert_eq!(
        request(
            &mut v,
            "tasks.control",
            json!({"action":"resume","taskId":t["taskId"]})
        )["ok"],
        false
    );
    for action in ["pause", "resume"] {
        call(
            &mut v,
            "tasks.control",
            json!({"action":action,"taskId":t["taskId"]}),
        );
    }
    assert_eq!(first(&v)["question"], t["question"]);
    h.decide(answer(r#"{"basis":"answered","facts":[]}"#));
    h.push(tool("messages_reply",json!({"chatId":PERSON,"text":"先按原方案推进。","parentMessageId":"om_evidence","sourceDocumentIds":[]})));
    call(&mut v, "tasks.inbox", respond(&t, "先按原方案推进"));
    v.agent_tick().unwrap();
    let check = parse(s(
        &h.decision_requests.lock().unwrap()[2]["messages"][1]["content"],
    ))
    .unwrap();
    assert_eq!(check["ownerQuestion"], t["question"]);
    assert_eq!(check["ownerNote"], "先按原方案推进");
    assert_eq!(approval(&v)["taskId"], job["taskId"]);
    assert_eq!((h.checks(), h.count(), h.writes()), (3, 2, 0));
    assert_eq!(
        request(&mut v, "tasks.inbox", respond(&t, "改用新方案"))["ok"],
        false
    );
}

#[test]
fn only_the_current_independent_draft_is_eligible_for_automatic_delivery() {
    let (_dir, h, mut v) = setup();
    automatic(&mut v);
    h.decide(answer(
        "```json\n{\"basis\":\"independent\",\"facts\":[]}\n```",
    ));
    h.push(answer("入口在设置里。"));
    h.feed(&mut v, incoming(PERSON, "om_info", "入口在哪里？"));
    assert_eq!((h.checks(), h.count(), h.writes()), (1, 1, 1));
    assert!(v.agent.automatic_reply.is_none());
    assert_eq!(first(&v)["status"], "completed");

    let (_dir, h, mut v) = setup();
    automatic(&mut v);
    h.decide(answer(QUESTION));
    h.feed(&mut v, incoming(PERSON, "om_old", "确认吗？"));
    let mut legacy = pending(&v, &h);
    // Simulate a queued pre-upgrade automatic plan. A valid current rule,
    // pristine args and a pending call do not establish a current decision.
    remove(&mut legacy, &["question", "suggestions", "reason"]);
    legacy["autoRuleId"] = v.reply_settings(s(&legacy["accountKey"])).unwrap()["id"].clone();
    assert!(legacy["autoRuleId"].is_string());
    legacy["status"] = json!("queued");
    legacy["pendingCalls"] = tool(
        "messages_reply",
        json!({"chatId":PERSON,"text":"好的","parentMessageId":"om_old","sourceDocumentIds":[]}),
    )["toolCalls"]
        .clone();
    v.save_task(&legacy).unwrap();
    v.run_task(legacy).unwrap();
    assert_eq!(h.writes(), 0);
    assert_eq!(approval(&v)["arguments"]["text"], "好的");
}
