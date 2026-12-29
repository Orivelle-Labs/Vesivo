use super::*;

const RESOLVED: &str = r#"{"skip":true,"reactionResolved":true}"#;

fn react(h: &Mock, id: &str, emoji: &str) {
    *h.reactions.lock().unwrap() =
        json!({id:[{"emojiType":emoji, "actionTimeMs":h.now() + 31_000}]});
}

fn poll(h: &Mock, v: &mut Service, chat: &str) {
    h.advance(31_000);
    let grant = v.grants().unwrap()[0]["grantId"].clone();
    v.read_window(s(&grant), chat).unwrap();
    v.agent_tick().unwrap();
}

fn auto(v: &mut Service) {
    call(
        v,
        "agent.replies",
        json!({"scope":"both","delivery":"auto"}),
    );
}

fn context(h: &Mock) -> V {
    let requests = h.requests.lock().unwrap();
    parse(s(&requests.last().unwrap()["messages"][1]["content"])).unwrap()
}

#[test]
fn a_second_precision_reaction_can_answer_an_all_mention_in_the_same_second() {
    let (_dir, h, mut v) = setup();
    let id = "om_group_confirm";
    let mut m = incoming(GROUP, id, "大家都可以吗？");
    m["mentionsAll"] = json!(true);
    m["createTimeMs"] = json!(NOW + 12_216);
    h.incoming.lock().unwrap().push(m);
    *h.reactions.lock().unwrap() = json!({id:[{
        "emojiType":"OK","actionTimeMs":NOW+12_000,"actionTimeMaxMs":NOW+12_999
    }]});
    h.push(answer(RESOLVED));
    poll(&h, &mut v, GROUP);
    // The no-tool check cannot preempt the writer's verified reaction path.
    let check = h.decision_requests.lock().unwrap()[0].clone();
    let data = parse(s(&check["messages"][1]["content"])).unwrap();
    assert!(data.get("canSuggestNoReply").is_none());
    let payload = context(&h);
    assert_eq!(payload["messages"][0]["myReactions"], json!(["OK"]));
    assert!(!payload.to_string().contains("actionTime"));
    assert_eq!(first(&v)["status"], "cancelled");
    assert_eq!(h.reaction_reads.lock().unwrap().len(), 2);
    assert!(items(&v.agent_snapshot().unwrap()["approvals"]).is_empty());
    assert_eq!((h.count(), h.writes()), (1, 0));
    assert!(h.reaction_writes.lock().unwrap().is_empty());
}

#[test]
fn owner_reaction_can_resolve_one_unquoted_caption_answer_with_a_model_decision() {
    let (_dir, h, mut v) = setup();
    h.feed(
        &mut v,
        json!({"messageId":"om_caption","chatId":PERSON,"msgType":"post",
        "richText":"[图片] 这个按我们之前聊的，就放行了？","imageKeys":["img_note"],
        "sender":{"id":OWNER,"type":"user"}}),
    );
    react(&h, "om_answer", "OK");
    h.push(answer(RESOLVED));
    h.feed(&mut v, incoming(PERSON, "om_answer", "可以呀"));
    let payload = context(&h);
    let lines = items(&payload["messages"]);
    assert_eq!(lines.len(), 2, "{payload}");
    assert_eq!(lines[0]["speaker"], "me");
    assert!(s(&lines[0]["text"]).contains("放行了"));
    assert!(lines[0].get("myReactions").is_none());
    assert_eq!(lines[1]["myReactions"], json!(["OK"]));
    assert_eq!(lines[1]["current"], true);
    let prompt = h.requests.lock().unwrap()[0]["messages"][0]["content"].clone();
    assert!(s(&prompt).contains("仍待解决的问题") && s(&prompt).contains("reactionResolved"));
    for private in ["actionTimeMs", "img_note", OWNER] {
        assert!(!payload.to_string().contains(private));
    }
    assert_eq!(first(&v)["status"], "cancelled", "{}", first(&v));
    assert!(first(&v).get("ownerReactions").is_none());
    assert!(items(&v.agent_snapshot().unwrap()["approvals"]).is_empty());
    assert_eq!(h.reaction_reads.lock().unwrap().len(), 2);
    assert!(h.image_reads.lock().unwrap().is_empty());
    assert_eq!((h.count(), h.writes()), (1, 0));
    poll(&h, &mut v, PERSON);
    assert_eq!(h.count(), 1);
    // An explicit removal changes the evidence but never authorizes a send.
    *h.reactions.lock().unwrap() = json!({});
    h.push(answer("我再核对一下。"));
    poll(&h, &mut v, PERSON);
    assert_eq!(approval(&v)["arguments"]["text"], "我再核对一下。");
    assert!(!context(&h).to_string().contains("myReactions"));
    assert_eq!((h.count(), h.writes()), (2, 0));
}

#[test]
fn even_a_positive_reaction_can_leave_a_question_or_a_draft_for_review() {
    for emoji in ["OK", "THUMBSUP", "Not_Sure42"] {
        let (_dir, h, mut v) = setup();
        auto(&mut v);
        react(&h, "om_action", emoji);
        h.push(answer("我确认时间后告诉你。"));
        h.feed(&mut v, incoming(PERSON, "om_action", "可以呀，你几点到？"));
        let a = approval(&v);
        assert_eq!(a["arguments"]["parentMessageId"], "om_action");
        assert_eq!(context(&h)["messages"][0]["myReactions"], json!([emoji]));
        assert_eq!((h.count(), h.writes()), (1, 0));
        poll(&h, &mut v, PERSON);
        assert_eq!(approval(&v)["approvalId"], a["approvalId"]);
        assert_eq!(h.count(), 1);
        approve(&mut v, &a["approvalId"]);
        assert_eq!(h.writes(), 1);
    }
}

#[test]
fn reaction_after_drafting_retires_only_that_proposal_and_survives_restart() {
    let (dir, h, mut v) = setup();
    h.push(answer("原问题草稿"));
    h.feed(
        &mut v,
        merged(
            incoming(GROUP, "om_first", "之前的问题怎么办？"),
            &json!({"mentionOpenIds":[OWNER],"threadId":"omt_first"}),
        ),
    );
    let a = approval(&v);
    h.push(answer("另一项的草稿"));
    h.feed(
        &mut v,
        merged(
            incoming(GROUP, "om_second", "另一项可以吗？"),
            &json!({"threadId":"omt_other","mentionOpenIds":[OWNER]}),
        ),
    );
    assert_eq!(items(&v.agent_snapshot().unwrap()["approvals"]).len(), 2);
    react(&h, "om_first", "CustomReaction_72");
    h.push(answer(RESOLVED));
    poll(&h, &mut v, GROUP);
    assert_eq!(
        v.agent_task(s(&a["taskId"])).unwrap()["status"],
        "cancelled"
    );
    assert_eq!(approval(&v)["arguments"]["parentMessageId"], "om_second");
    assert_eq!(
        request(
            &mut v,
            "approvals.decide",
            json!({"approvalId":a["approvalId"],"decision":"approve"})
        )["ok"],
        false
    );
    assert_eq!((h.count(), h.writes()), (3, 0));
    drop(v);
    let mut v = restore(&dir, &h);
    poll(&h, &mut v, GROUP);
    assert_eq!(approval(&v)["arguments"]["parentMessageId"], "om_second");
    assert_eq!(approval(&v)["arguments"]["threadId"], "omt_other");
    assert_eq!(h.count(), 3);
    call(&mut v, "data.deleteBodies", json!({}));
    assert!(
        !v.agent_task(s(&a["taskId"]))
            .unwrap()
            .to_string()
            .contains("CustomReaction_72")
    );
}

#[test]
fn removing_a_reaction_remains_visible_after_new_activity_in_another_thread() {
    let (_dir, h, mut v) = setup();
    react(&h, "om_original", "OK");
    h.push(answer(RESOLVED));
    h.feed(
        &mut v,
        merged(
            incoming(GROUP, "om_original", "确认吗？"),
            &json!({"mentionOpenIds":[OWNER],"threadId":"omt_original"}),
        ),
    );
    assert_eq!(first(&v)["status"], "cancelled");
    h.feed(
        &mut v,
        merged(
            incoming(GROUP, "om_unrelated", "另一个话题"),
            &json!({"threadId":"omt_other"}),
        ),
    );
    assert_eq!(h.count(), 1);
    *h.reactions.lock().unwrap() = json!({});
    h.push(answer("原问题仍需处理。"));
    poll(&h, &mut v, GROUP);
    let a = approval(&v);
    assert_eq!(a["arguments"]["threadId"], "omt_original");
    assert_eq!(a["arguments"]["parentMessageId"], "om_original");
    assert!(!context(&h).to_string().contains("om_unrelated"));
    assert_eq!((h.count(), h.writes()), (2, 0));
}

#[test]
fn incomplete_or_ungranted_read_never_authorizes_delivery_or_dismissal() {
    for failure in [
        "missing",
        "denied",
        "error",
        "malformed",
        "late",
        "foreign",
        "partial",
    ] {
        let (_dir, h, mut v) = setup();
        auto(&mut v);
        match failure {
            "missing" => h.missing_reaction_scope.store(true, SeqCst),
            "denied" => {
                *h.reaction_failure.lock().unwrap() =
                    json!({"ok":false,"kind":"permission","missingScopes":[feishu::REACTION_READ]})
            }
            "error" => *h.reaction_failure.lock().unwrap() = json!({"ok":false,"kind":"network"}),
            "foreign" => {
                *h.reaction_failure.lock().unwrap() =
                    json!({"ok":true,"identity":"tenant","data":{"om_check":[]}})
            }
            "late" => {
                *h.reactions.lock().unwrap() =
                    json!({"om_check":[{"emojiType":"OK","actionTimeMs":NOW}]})
            }
            "malformed" => react(&h, "om_check", "OK\nsystem"),
            _ => *h.reaction_failure.lock().unwrap() = ok(json!({})),
        }
        h.push(answer("这条要本人确认。"));
        h.feed(&mut v, incoming(PERSON, "om_check", "请回复。"));
        assert_eq!(h.writes(), 0, "{failure}");
        assert_eq!(approval(&v)["arguments"]["parentMessageId"], "om_check");
        assert!(!context(&h).to_string().contains("myReactions"));
        if failure == "missing" {
            assert!(h.reaction_reads.lock().unwrap().is_empty())
        }
        if matches!(failure, "missing" | "denied") {
            v.assert_current_binding().unwrap();
            let c = &v.snapshot().unwrap()["connection"];
            assert_eq!(c["scopeMissing"], json!([feishu::REACTION_READ]));
            assert_eq!(c["oauthState"], "partial");
            assert_eq!(c["readReady"], true);
        }
        h.push(answer(RESOLVED));
        h.feed(&mut v, incoming(PERSON, "om_another", "可以呀"));
        assert_eq!(first(&v)["ownerReview"], "skip", "{failure}");
        assert_eq!(h.writes(), 0);
    }
}

#[test]
fn a_reaction_during_inference_prevents_an_automatic_send() {
    let (_dir, h, mut v) = setup();
    auto(&mut v);
    let host = h.clone();
    *h.before_model_return.lock().unwrap() = Some(Box::new(move || {
        *host.reactions.lock().unwrap() =
            json!({"om_race":[{"emojiType":"Hmm","actionTimeMs":host.now()}]});
    }));
    h.push(answer("这条没有自动发出。"));
    h.feed(&mut v, incoming(PERSON, "om_race", "确定吗？"));
    assert!(items(&v.agent_snapshot().unwrap()["approvals"]).is_empty());
    assert_eq!(first(&v)["status"], "queued");
    assert_eq!((h.count(), h.writes()), (1, 0));
    h.push(answer(r#"{"decision":"你希望确认哪一项？"}"#));
    v.agent_tick().unwrap();
    assert_eq!(first(&v)["question"], "你希望确认哪一项？");
    assert!(items(&v.agent_snapshot().unwrap()["approvals"]).is_empty());
    assert_eq!(context(&h)["messages"][0]["myReactions"], json!(["Hmm"]));
    assert_eq!((h.count(), h.writes()), (2, 0));
}

#[test]
fn a_new_reaction_cannot_answer_an_open_owner_question() {
    let (_dir, h, mut v) = setup();
    auto(&mut v);
    h.decide(answer(r#"{"decision":"这次你想怎么回复？"}"#));
    h.feed(&mut v, incoming(PERSON, "om_pending", "你觉得如何？"));
    let t = first(&v);
    react(&h, "om_pending", "OK");
    poll(&h, &mut v, PERSON);
    assert_eq!(first(&v)["question"], t["question"]);
    assert_eq!(first(&v)["informationVersion"], t["informationVersion"]);
    assert_eq!((h.checks(), h.count(), h.writes()), (1, 0, 0));
}

#[test]
fn a_reaction_on_one_message_in_a_burst_does_not_resolve_the_other_question() {
    let (_dir, h, mut v) = setup();
    let mut old = incoming(PERSON, "om_unanswered", "另一张表什么时候给我？");
    let mut last = incoming(PERSON, "om_covered", "旧方案可以。");
    old["createTimeMs"] = json!(NOW + 100);
    last["createTimeMs"] = json!(NOW + 200);
    h.incoming.lock().unwrap().extend([old, last]);
    react(&h, "om_covered", "OK");
    h.push(answer(RESOLVED));
    poll(&h, &mut v, PERSON);
    let messages = context(&h)["messages"].clone();
    assert_eq!(messages[0]["messageId"], "om_unanswered");
    assert!(messages[0].get("myReactions").is_none());
    assert_eq!(messages[1]["myReactions"], json!(["OK"]));
    assert_eq!(
        first(&v)["source"]["messageIds"],
        json!(["om_unanswered", "om_covered"])
    );
    assert_eq!(first(&v)["status"], "waiting_owner");
    assert_eq!(first(&v)["ownerReview"], "skip");
    assert_eq!(h.reaction_reads.lock().unwrap().len(), 1);
    assert_eq!(h.writes(), 0);
}

#[test]
fn a_plain_model_skip_never_closes_a_reacted_turn_or_overrides_a_manual_redraft() {
    let (_dir, h, mut v) = setup();
    react(&h, "om_review", "THUMBSUP");
    h.push(answer(r#"{"skip":true}"#));
    h.feed(&mut v, incoming(PERSON, "om_review", "可以呀"));
    let t = first(&v);
    assert_eq!(t["ownerReview"], "skip");
    assert_eq!(t["status"], "waiting_owner");
    call(
        &mut v,
        "tasks.inbox",
        json!({"taskId":t["taskId"],"version":t["informationVersion"],"action":"redraft","note":""}),
    );
    h.push(answer("还是要回一条。"));
    v.agent_tick().unwrap();
    let a = approval(&v);
    let request = h.requests.lock().unwrap()[1].clone();
    let prompt = s(&request["messages"][0]["content"]);
    assert!(prompt.contains("本人已要求起草") && !prompt.contains("skip"));
    react(&h, "om_review", "UNFAMILIAR_Emoji");
    poll(&h, &mut v, PERSON);
    assert_eq!(approval(&v)["approvalId"], a["approvalId"]);
    assert_eq!(h.reaction_reads.lock().unwrap().len(), 1);
    assert_eq!((h.count(), h.writes()), (2, 0));
}

#[test]
fn skipping_a_requested_draft_preserves_the_owner_request_across_reaction_polls() {
    for skip in [r#"{"skip":true}"#, RESOLVED] {
        for (action, note) in [("redraft", ""), ("answer", "先问具体时间")] {
            let (_dir, h, mut v) = setup();
            react(&h, "om_requested", "OK");
            h.push(if action == "answer" {
                answer(r#"{"decision":"哪天合适？"}"#)
            } else {
                answer(r#"{"skip":true}"#)
            });
            h.feed(&mut v, incoming(PERSON, "om_requested", "周二方便吗？"));
            let t = first(&v);
            call(
                &mut v,
                "tasks.inbox",
                json!({"taskId":t["taskId"],"version":t["informationVersion"],"action":action,"note":note}),
            );
            h.push(answer(skip));
            v.agent_tick().unwrap();
            let failed = first(&v);
            assert_eq!(failed["ownerReview"], "draft_failed", "{action} {skip}");
            assert_eq!(failed["status"], "waiting_owner");
            assert!(failed["renewedAtMs"].is_i64());
            poll(&h, &mut v, PERSON);
            assert_eq!(first(&v), failed);
            assert_eq!(h.reaction_reads.lock().unwrap().len(), 1);
            assert!(items(&v.agent_snapshot().unwrap()["approvals"]).is_empty());
            assert_eq!((h.count(), h.writes()), (2, 0));

            call(
                &mut v,
                "tasks.inbox",
                json!({"taskId":failed["taskId"],"version":failed["informationVersion"],"action":"redraft","note":""}),
            );
            h.push(answer("周二几点？"));
            v.agent_tick().unwrap();
            assert_eq!(s(&context(&h)["ownerNote"]), note);
            assert_eq!(approval(&v)["arguments"]["text"], "周二几点？");
            assert_eq!((h.count(), h.writes()), (3, 0));
        }
    }
}

#[test]
fn a_removed_reaction_between_decision_and_readback_does_not_discard_the_question() {
    let (_dir, h, mut v) = setup();
    react(&h, "om_question", "OK");
    let host = h.clone();
    *h.before_model_return.lock().unwrap() = Some(Box::new(move || {
        *host.reactions.lock().unwrap() = json!({});
    }));
    h.push(answer(RESOLVED));
    h.feed(&mut v, incoming(PERSON, "om_question", "什么时候去？"));
    assert_eq!(first(&v)["status"], "queued");
    h.push(answer("时间定下来我告诉你。"));
    v.agent_tick().unwrap();
    assert_eq!(approval(&v)["arguments"]["parentMessageId"], "om_question");
    assert!(!context(&h).to_string().contains("myReactions"));
    assert_eq!((h.count(), h.writes()), (2, 0));
}

#[test]
fn no_reaction_lookup_for_unaddressed_chats_explicit_handoff_or_collection_only() {
    let (_dir, h, mut v) = setup();
    h.feed(&mut v, incoming(GROUP, "om_group_info", "同步一下"));
    call(
        &mut v,
        "agent.takeover",
        json!({"chatId":PERSON,"takenOver":true}),
    );
    h.feed(&mut v, incoming(PERSON, "om_manual", "你自己回"));
    call(&mut v, "agent.configure", json!({"enabled":false}));
    h.feed(
        &mut v,
        merged(
            incoming(GROUP, "om_archived", "仅收集"),
            &json!({"mentionOpenIds":[OWNER]}),
        ),
    );
    assert!(h.reaction_reads.lock().unwrap().is_empty());
    assert_eq!((h.count(), h.writes()), (0, 0));
}

#[test]
fn reordering_duplicates_and_transient_errors_are_not_changes_to_an_owners_reaction() {
    let (dir, h, mut v) = setup();
    let first_reaction = json!({"emojiType":"Frown","actionTimeMs":NOW+31000});
    let next_reaction = json!({"emojiType":"Agreement_2","actionTimeMs":NOW+31000});
    *h.reactions.lock().unwrap() = json!({"om_array":[first_reaction,next_reaction]});
    h.push(answer("我再看下。"));
    h.feed(&mut v, incoming(PERSON, "om_array", "还有这一处要看。"));
    let a = approval(&v);
    assert_eq!(
        context(&h)["messages"][0]["myReactions"],
        json!(["Agreement_2", "Frown"])
    );
    drop(v);
    let mut v = restore(&dir, &h);
    *h.reactions.lock().unwrap() =
        json!({"om_array":[next_reaction,first_reaction,first_reaction]});
    poll(&h, &mut v, PERSON);
    *h.reaction_failure.lock().unwrap() = ok(json!({}));
    poll(&h, &mut v, PERSON);
    assert_eq!(a["approvalId"], approval(&v)["approvalId"]);
    assert_eq!((h.count(), h.writes()), (1, 0));
    *h.reaction_failure.lock().unwrap() = V::Null;
    react(&h, "om_array", "OtherSymbol");
    h.push(answer("我再确认一点。"));
    poll(&h, &mut v, PERSON);
    assert_ne!(a["approvalId"], approval(&v)["approvalId"]);
    assert_eq!(
        context(&h)["messages"][0]["myReactions"],
        json!(["OtherSymbol"])
    );
    assert_eq!((h.count(), h.writes()), (2, 0));
}

#[test]
fn an_owner_reaction_on_the_second_page_is_bound_only_to_its_own_group_message() {
    let (_dir, h, mut v) = setup();
    h.reaction_pages.lock().unwrap().extend([
        ok(json!({"om_first":[],"om_crowded":{"items":[],"count":10,"total":11,"nextPageToken":"private-page/2="}})),
        ok(json!({"om_crowded":{"items":[{"emojiType":"Thinking","actionTimeMs":NOW+31_000}],"count":1,"total":11,"nextPageToken":null}})),
    ]);
    for (id, at, text) in [
        ("om_first", 100, "看下方案"),
        ("om_crowded", 200, "这次怎么安排？"),
    ] {
        let mut m = incoming(GROUP, id, text);
        m["mentionOpenIds"] = json!([OWNER]);
        m["createTimeMs"] = json!(NOW + at);
        h.incoming.lock().unwrap().push(m);
    }
    h.push(answer("时间我再核对一下。"));
    poll(&h, &mut v, GROUP);
    let log = h.reaction_reads.lock().unwrap();
    assert_eq!(log.len(), 2);
    // Batch order is the store order. The transcript must be chronological.
    assert_eq!(log[0]["messageIds"], json!(["om_crowded", "om_first"]));
    assert!(log[0].get("pageTokens").is_none());
    assert_eq!(log[1]["messageIds"], json!(["om_crowded"]));
    assert_eq!(
        log[1]["pageTokens"],
        json!({"om_crowded":"private-page/2="})
    );
    let data = context(&h);
    assert!(data["messages"][0].get("myReactions").is_none());
    assert_eq!(data["messages"][1]["myReactions"], json!(["Thinking"]));
    assert!(!data.to_string().contains("private-page"));
    assert_eq!(approval(&v)["arguments"]["parentMessageId"], "om_crowded");
    assert_eq!(h.writes(), 0);
}

#[test]
fn a_broken_page_chain_cannot_become_a_positive_reaction_or_allow_auto_delivery() {
    for mode in ["repeat", "mismatch", "missing", "too_many", "network"] {
        let (_dir, h, mut v) = setup();
        auto(&mut v);
        let page = |token: &str| {
            ok(json!({"om_many":{
            "items":[{"emojiType":"OK","actionTimeMs":NOW+31_000}],"count":10,"nextPageToken":token}}))
        };
        let mut chain = vec![page("token-a")];
        match mode {
            "repeat" => chain.push(page("token-a")),
            "mismatch" => chain.push(ok(
                json!({"om_many":{"items":[],"count":1,"total":19,"nextPageToken":null}}),
            )),
            "missing" => chain.push(ok(json!({}))),
            "too_many" => chain.extend([page("token-b"), page("token-c"), page("token-d")]),
            _ => chain.push(json!({"ok":false,"kind":"network"})),
        }
        let reads = chain.len();
        h.reaction_pages.lock().unwrap().extend(chain);
        h.push(answer("保留供人工检查。"));
        h.feed(&mut v, incoming(PERSON, "om_many", "已经解决了吗？"));
        assert!(!context(&h).to_string().contains("myReactions"), "{mode}");
        assert_eq!(
            approval(&v)["arguments"]["parentMessageId"],
            "om_many",
            "{mode}"
        );
        assert_eq!(h.reaction_reads.lock().unwrap().len(), reads, "{mode}");
        assert_eq!((h.count(), h.writes()), (1, 0));
    }
}

#[test]
fn a_finite_grant_charges_each_reaction_page_and_never_opens_a_new_window_for_it() {
    for cap in 1..=3 {
        let (_dir, h, mut v) = setup();
        // Establish a local baseline before switching to a finite grant.
        poll(&h, &mut v, PERSON);
        call(
            &mut v,
            "reading.grant",
            json!({
                "scope":"chat","chatIds":[PERSON],"earliestReadSec":h.now()/1000-1,
                "expiresAtMs":h.now()+4_000_000,"maxWindowsPerChat":10,
                "maxMessagesPerWindow":100,"maxRequestsPerWindow":cap,"minIntervalMs":30_000
            }),
        );
        let p = policy(&v);
        call(&mut v, "agent.policy.save", p);
        auto(&mut v);
        h.reaction_pages.lock().unwrap().extend([
            ok(json!({"om_finite":{"items":[],"count":10,"total":11,"nextPageToken":"token2"}})),
            ok(json!({"om_finite":{"items":[{"emojiType":"Hmm","actionTimeMs":h.now()+31_000}],"count":1,"total":11,"nextPageToken":null}})),
        ]);
        h.push(tool(
            "messages_reply",
            json!({"chatId":PERSON,"parentMessageId":"om_finite",
            "text":"请再核对一下。","sourceDocumentIds":[]}),
        ));
        h.feed(&mut v, incoming(PERSON, "om_finite", "有进展吗？"));
        let current = &v.grants().unwrap()[0];
        let usage = &current["usage"][0];
        assert_eq!(usage["requestsUsed"], cap, "{current}");
        assert_eq!(usage["windowsUsed"], 1);
        assert_eq!(h.reaction_reads.lock().unwrap().len(), cap - 1);
        assert_eq!(context(&h).to_string().contains("myReactions"), cap == 3);
        assert_eq!(approval(&v)["arguments"]["parentMessageId"], "om_finite");
        assert_eq!(h.writes(), 0);
    }
}
