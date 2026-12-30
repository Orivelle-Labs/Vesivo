use super::*;

fn audit(h: &Mock, response: V) {
    h.fact_answers.lock().unwrap().push_back(response);
}

fn proof(source: &str, quote: &str) -> V {
    json!({"source":source,"quote":quote})
}

fn grounded(h: &Mock, basis: &str, source: &str, quote: &str, claim: &str) {
    let evidence = proof(source, quote);
    h.decide(answer(
        &json!({"basis":basis,"facts":[evidence]}).to_string(),
    ));
    audit(
        h,
        answer(&json!({"facts":[{"claim":claim,"evidence":evidence}]}).to_string()),
    );
}

fn input(request: &V) -> V {
    parse(s(&request["messages"][1]["content"])).unwrap()
}

#[test]
fn a_missing_personal_fact_is_asked_privately_before_drafting_and_never_authorizes_a_send() {
    for (incoming_text, question, options, note, body) in [
        (
            "你是不是去税务了",
            "你去税务了吗？",
            ["去了", "没去"],
            "没去",
            "没去呀。",
        ),
        (
            "见到小林了嘛",
            "你见到小林了吗？",
            ["见到了", "没见到"],
            "见到了",
            "见到了。",
        ),
    ] {
        let (dir, h, mut v) = setup();
        automatic(&mut v);
        h.decide(answer(
            &json!({"fact":question,"suggestions":options}).to_string(),
        ));
        h.feed(&mut v, incoming(PERSON, "om_fact", incoming_text));
        let t = pending(&v, &h);
        assert_eq!(t["questionKind"], "fact");
        assert_eq!(t["question"], question);
        assert_eq!(t["suggestions"], json!(options));
        assert!(t["ownerNote"].is_null());
        assert_eq!(
            (h.checks(), h.count(), h.fact_requests.lock().unwrap().len()),
            (1, 0, 0)
        );
        drop(v);
        let mut v = restore(&dir, &h);
        let t = pending(&v, &h);
        assert_eq!(t["questionKind"], "fact");
        grounded(&h, "answered", "ownerNote", note, note);
        h.push(answer(body));
        call(&mut v, "tasks.inbox", respond(&t, note));
        v.agent_tick().unwrap();
        let new_task = first(&v);
        assert!(new_task["questionKind"].is_null() && new_task["question"].is_null());
        assert_eq!(new_task["usage"]["modelCalls"], 4);
        assert_eq!(new_task["usage"]["tokens"], 50 + 50 + 150 + 50);
        let a = approval(&v);
        assert_eq!(a["arguments"]["text"], body);
        assert_eq!(h.writes(), 0);
        let checked = input(&h.fact_requests.lock().unwrap()[0]);
        assert_eq!(checked["candidate"], body);
        assert_eq!(checked["ownerQuestion"], question);
        assert_eq!(checked["ownerNote"], note);
        for private in [
            "preferences",
            "references",
            "suggestions",
            "previousDraft",
            "autoRuleId",
            "cloudDocuments",
        ] {
            assert!(checked.get(private).is_none());
        }
        approve(&mut v, &a["approvalId"]);
        assert_eq!(h.writes(), 1);
        assert_eq!(h.sent.lock().unwrap()[0]["text"], body);
    }
}

#[test]
fn a_short_fact_answer_resolves_a_rephrased_group_question_before_manual_review() {
    let question = "今天网络有限速吗？";
    let repeated = "今天网络有没有限速？";
    for (custom, note) in [(false, "没有"), (true, "没有限速")] {
        let (dir, h, mut v) = setup();
        automatic(&mut v);
        if custom {
            let mut p = policy(&v);
            p["chatId"] = json!(GROUP);
            call(&mut v, "agent.policy.save", p);
        }
        assert_eq!(
            yes(&v.policy(&v.active_key().unwrap(), GROUP).unwrap()["draftOnly"]),
            !custom
        );
        h.decide(answer(
            &json!({"fact":question,"suggestions":["有限速",note]}).to_string(),
        ));
        h.feed(
            &mut v,
            merged(
                incoming(
                    GROUP,
                    "om_network",
                    "@_user_1 @_user_2 两位老师，今天网络有限速吗？网速很慢。",
                ),
                &json!({"mentionOpenIds":[OWNER,"ou_second"],"mentionRefs":[
                {"key":"@_user_1","openId":OWNER},{"key":"@_user_2","openId":"ou_second"}]}),
            ),
        );
        let asked = pending(&v, &h);
        call(&mut v, "tasks.inbox", respond(&asked, note));
        drop(v);
        let mut v = restore(&dir, &h);
        grounded(&h, "answered", "ownerNote", note, "今天没有限速");
        h.push(answer(
            &json!({"fact":repeated,"suggestions":["有，确实限速了","没有限速"]}).to_string(),
        ));
        h.push(answer("今天没有限速。是哪些网站比较慢？"));
        v.agent_tick().unwrap();
        assert_eq!((h.checks(), h.count(), h.writes()), (2, 2, 0));
        let a = approval(&v);
        assert_eq!(a["arguments"]["text"], "今天没有限速。是哪些网站比较慢？");
        assert_eq!(a["arguments"]["parentMessageId"], "om_network");
        assert_eq!(first(&v)["usage"]["modelCalls"], 5);
        let writers = h.requests.lock().unwrap();
        let check = h.decision_requests.lock().unwrap();
        let review = h.fact_requests.lock().unwrap();
        assert_eq!(review.len(), 1);
        assert!(input(&check[0]).get("answeredFact").is_none());
        for req in [&check[1], &writers[0], &writers[1], &review[0]] {
            let data = input(req);
            assert_eq!(data["answeredFact"], true);
            assert_eq!(data["ownerQuestion"], question);
            assert_eq!(data["ownerNote"], note);
            assert!(!data.to_string().contains("确实限速了"));
            assert!(data.get("suggestions").is_none());
        }
        assert_eq!(input(&writers[1])["proposedFactQuestion"], repeated);
        assert_eq!(writers[0]["tools"], writers[1]["tools"]);
        assert_eq!(items(&writers[1]["tools"]).len(), 1);
        assert!(input(&review[0]).get("proposedFactQuestion").is_none());
        assert!(
            !v.a_context(s(&asked["taskId"]))
                .unwrap()
                .to_string()
                .contains(repeated)
        );
    }
}

#[test]
fn a_fact_recheck_is_bounded_and_cannot_silence_a_new_gap_or_bypass_review() {
    for outcome in [
        "new_fact",
        "unsupported_draft",
        "unchecked",
        "partial",
        "redraft",
    ] {
        let (_dir, h, mut v) = setup();
        automatic(&mut v);
        h.decide(answer(r#"{"fact":"你去现场了吗？"}"#));
        h.feed(
            &mut v,
            incoming(PERSON, "om_site", "去现场了吗？见到小林了吗？"),
        );
        let asked = pending(&v, &h);
        let note = if outcome == "partial" {
            "去了。上周去的。"
        } else {
            "去了"
        };
        call(&mut v, "tasks.inbox", respond(&asked, note));
        let quote = if outcome == "partial" {
            "去了。"
        } else {
            note
        };
        let proof =
            answer(&json!({"basis":"answered","facts":[proof("ownerNote",quote)]}).to_string());
        if outcome != "unchecked" {
            h.decide(proof.clone());
        }
        if outcome == "redraft" {
            h.push(answer(r#"{"skip":true}"#));
            v.agent_tick().unwrap();
            let failed = first(&v);
            call(&mut v, "tasks.inbox", inbox_choice(&failed, "redraft", ""));
            h.decide(proof);
        }
        let gap = answer(r#"{"fact":"你见到小林了吗？","suggestions":["见到了","没见到"]}"#);
        h.push(gap.clone());
        match outcome {
            "new_fact" => h.push(gap),
            "unsupported_draft" => {
                h.push(answer("去了，也见到小林了。"));
                audit(&h, gap);
            }
            _ => (),
        }
        v.agent_tick().unwrap();
        let second = pending(&v, &h);
        assert_eq!(second["question"], "你见到小林了吗？");
        assert_eq!(second["suggestions"], json!(["见到了", "没见到"]));
        assert_eq!(
            h.count(),
            if matches!(outcome, "unchecked" | "partial") {
                1
            } else {
                2
            }
        );
        assert_eq!(
            h.fact_requests.lock().unwrap().len(),
            usize::from(outcome == "unsupported_draft")
        );
        assert_eq!(
            v.agent_task(s(&asked["taskId"])).unwrap()["ownerNote"],
            note
        );
    }
}

#[test]
fn a_failed_fact_recheck_reuses_the_image_without_approving_or_sending() {
    for failure in ["network", "rate_limit", "deadline"] {
        let (_dir, h, mut v) = setup();
        automatic(&mut v);
        h.decide(answer(r#"{"fact":"是你本人拍的吗？"}"#));
        h.feed(&mut v, json!({"messageId":"om_photo","chatId":PERSON,"msgType":"post",
        "richText":"[图片] 这张是你拍的吗？","imageKeys":["img_fixture"],"sender":{"type":"user","id":PEER}}));
        let t = pending(&v, &h);
        let reads = h.image_reads.lock().unwrap().len();
        h.decide(answer(
            r#"{"basis":"answered","facts":[{"source":"ownerNote","quote":"不是"}]}"#,
        ));
        h.push(answer(r#"{"fact":"你拍的照片吗？"}"#));
        if failure == "deadline" {
            let clock = h.clone();
            *h.before_model_return.lock().unwrap() = Some(Box::new(move || clock.advance(120_000)));
        } else {
            h.push(json!({"ok":false,"error":{"kind":failure,"message":"offline"}}));
        }
        call(&mut v, "tasks.inbox", respond(&t, "不是"));
        v.agent_tick().unwrap();
        assert_eq!(first(&v)["status"], "waiting_owner");
        assert!(items(&v.agent_snapshot().unwrap()["approvals"]).is_empty());
        assert_eq!(h.writes(), 0);
        assert_eq!(h.image_reads.lock().unwrap().len(), reads + 1);
        let requests = h.requests.lock().unwrap();
        assert_eq!(items(&requests[0]["images"]).len(), 1);
        if failure == "deadline" {
            assert_eq!(requests.len(), 1);
        } else {
            assert_eq!(requests.len(), 2);
            assert_eq!(requests[0]["images"], requests[1]["images"]);
        }
        assert!(h.fact_requests.lock().unwrap().is_empty());
    }
}

#[test]
fn the_writer_cannot_smuggle_an_unsupported_affirmation_denial_or_reaction_into_a_reply() {
    for (body, reaction, custom) in [
        ("没去税务呀，咋突然这么问😂", false, false),
        ("见到了，你咋知道的？", false, true),
        ("你怎么知道的？", false, false),
        ("OK", true, false),
    ] {
        let (_dir, h, mut v) = setup();
        if custom {
            let p = policy(&v);
            call(&mut v, "agent.policy.save", p);
        }
        automatic(&mut v);
        // The first check missed the implication. The second sees the
        // actual proposed text or reaction, without seeing the first verdict.
        h.push(if reaction {
            answer(r#"{"reaction":"OK"}"#)
        } else if custom {
            tool("messages_reply",json!({"chatId":PERSON,"parentMessageId":"om_fact","text":body,"sourceDocumentIds":[]}))
        } else {
            answer(body)
        });
        audit(&h, answer(r#"{"fact":"实际情况是什么？"}"#));
        h.feed(
            &mut v,
            incoming(
                PERSON,
                "om_fact",
                if body.contains("税务") {
                    "你是不是去税务了"
                } else {
                    "见到小林了嘛"
                },
            ),
        );
        let t = pending(&v, &h);
        assert_eq!(t["questionKind"], "fact");
        assert_eq!(t["question"], "实际情况是什么？");
        let review = input(&h.fact_requests.lock().unwrap()[0]);
        assert_eq!(review["candidate"], body);
        assert_eq!(yes(&review["reaction"]), reaction);
        assert!(review.get("basis").is_none());
        assert!(!v.agent_snapshot().unwrap().to_string().contains(body));
        assert_eq!(t["usage"]["modelCalls"], 3);
    }
}

#[test]
fn a_peer_a_guess_an_unselected_option_and_an_old_clearance_are_not_owner_evidence() {
    for output in [
        r#"{"independent":true}"#,
        r#"{"basis":"independent"}"#,
        r#"{"basis":"independent","facts":[],"facts":[]}"#,
        r#"{"basis":"independent","facts":[{"source":"om_guess","quote":"你去了吧"}]}"#,
        r#"{"basis":"independent","facts":[{"source":"ownerNote","quote":"去了"}]}"#,
        r#"{"basis":"independent","facts":[{"source":"suggestions","quote":"没去"}]}"#,
        r#"{"basis":"independent","facts":[{"source":"previousDraft","quote":"没去"}]}"#,
        r#"{"basis":"independent","facts":[{"source":"om_fake","quote":"没去"}]}"#,
        r#"{"basis":"independent","facts":[{"source":"answer9","quote":"没去"}]}"#,
    ] {
        let (_dir, h, mut v) = setup();
        automatic(&mut v);
        h.decide(answer(output));
        h.feed(&mut v, incoming(PERSON, "om_guess", "你去了吧"));
        pending(&v, &h);
        assert_eq!(h.count(), 0, "{output}");
        assert!(h.fact_requests.lock().unwrap().is_empty());
    }
}

#[test]
fn a_wrong_quote_a_claim_not_in_the_draft_or_an_invalid_review_cannot_release_it() {
    for output in [
        answer(r#"{"facts":[]}"#),
        answer(r#"{"facts":[{"claim":"去了","evidence":{"source":"ownerNote","quote":"去"}}]}"#),
        answer(r#"{"facts":[{"claim":"没去","evidence":{"source":"ownerNote","quote":"没去"}}]}"#),
        answer(r#"{"facts":[{"claim":"去了","evidence":{"source":"om_fact","quote":"去了吗"}}]}"#),
        answer(
            r#"{"facts":[{"claim":"去了","evidence":{"source":"candidate","quote":"去了呀"}}]}"#,
        ),
        answer(r#"{"facts":[],"fact":"去了吗？"}"#),
        answer(r#"{"basis":"independent","facts":[]}"#),
        answer("可以发送"),
        tool("messages_reply", json!({"text":"去了呀"})),
    ] {
        let (_dir, h, mut v) = setup();
        h.decide(answer(r#"{"fact":"你去了吗？"}"#));
        h.feed(&mut v, incoming(PERSON, "om_fact", "去了吗"));
        let question = pending(&v, &h);
        h.decide(answer(
            r#"{"basis":"answered","facts":[{"source":"ownerNote","quote":"没去"}]}"#,
        ));
        h.push(answer("去了呀"));
        audit(&h, output);
        call(&mut v, "tasks.inbox", respond(&question, "没去"));
        v.agent_tick().unwrap();
        let held = pending(&v, &h);
        assert_eq!(held["questionKind"], "fact");
        assert!(!held.to_string().contains("去了呀"));
    }
}

#[test]
fn an_exact_recent_owner_statement_is_usable_but_a_clipped_negation_is_not() {
    for quote in ["我没去税务。", "去税务。"] {
        let (_dir, h, mut v) = setup();
        let mut mine = incoming(PERSON, "om_owner", "我没去税务。");
        mine["sender"]["id"] = json!(OWNER);
        mine["createTimeMs"] = json!(h.now() + 1000);
        h.incoming.lock().unwrap().push(mine);
        grounded(&h, "independent", "om_owner", quote, "没去");
        if quote.starts_with('我') {
            h.push(answer("没去呀。"));
        }
        h.expect_extraction();
        h.feed(&mut v, incoming(PERSON, "om_fact", "你是不是去税务了"));
        let request = input(&h.decision_requests.lock().unwrap()[0]);
        assert_eq!(request["messages"][0]["messageId"], "om_owner");
        assert_eq!(request["messages"][0]["ownerStatement"], true);
        assert!(request["messages"][0]["at"].is_string());
        assert!(request["messages"][1].get("ownerStatement").is_none());
        if quote.starts_with('我') {
            assert_eq!(approval(&v)["arguments"]["text"], "没去呀。");
            let check = input(&h.fact_requests.lock().unwrap()[0]);
            assert_eq!(check["messages"][0]["ownerStatement"], true);
        } else {
            assert_eq!(pending(&v, &h)["questionKind"], "fact");
            assert!(h.fact_requests.lock().unwrap().is_empty());
        }
        assert_eq!(h.writes(), 0);
    }
}

#[test]
fn an_unanswered_owner_fact_survives_a_peer_guess_and_a_later_claim_cannot_use_it() {
    let (_dir, h, mut v) = setup();
    automatic(&mut v);
    h.decide(answer(
        r#"{"fact":"你见到小林了吗？","suggestions":["见到了","没见到"]}"#,
    ));
    h.feed(&mut v, incoming(PERSON, "om_first", "见到小林了嘛"));
    let first = pending(&v, &h);
    h.decide(answer(r#"{"basis":"independent","facts":[]}"#));
    h.feed(&mut v, incoming(PERSON, "om_guess", "我猜你见到了"));
    let follow = pending(&v, &h);
    assert_eq!(follow["taskId"], first["taskId"]);
    assert_eq!(follow["question"], first["question"]);
    assert_eq!(follow["questionKind"], "fact");
    assert_eq!(
        request(&mut v, "tasks.inbox", respond(&first, "见到了"))["ok"],
        false
    );
    assert_eq!(h.count(), 0);
    // Even a matching follow-up ID does not make the sender the owner.
    h.decide(answer(r#"{"basis":"resolved","followUpId":"om_sure","facts":[{"source":"om_sure","quote":"你肯定见到了"}]}"#));
    h.feed(&mut v, incoming(PERSON, "om_sure", "你肯定见到了"));
    let waiting = pending(&v, &h);
    assert_eq!(waiting["question"], first["question"]);
    assert_eq!(h.count(), 0);
}

#[test]
fn a_revision_does_not_reuse_the_draft_as_evidence_and_accepts_a_private_correction() {
    let (_dir, h, mut v) = setup();
    h.push(answer("找他有什么事？"));
    h.feed(&mut v, incoming(PERSON, "om_fact", "想问一下小林的事"));
    let old = approval(&v);
    h.push(answer("刚刚见过了。"));
    audit(&h, answer(r#"{"fact":"你见到小林了吗？"}"#));
    call(
        &mut v,
        "approvals.decide",
        json!({"approvalId":old["approvalId"],"decision":"rewrite",
        "replyText":"我已经见到他了","instruction":"说得自然点"}),
    );
    v.agent_tick().unwrap();
    let t = pending(&v, &h);
    assert_eq!(t["questionKind"], "fact");
    assert!(yes(&t["rewriting"]));
    assert_eq!(
        request(
            &mut v,
            "approvals.decide",
            json!({"approvalId":old["approvalId"],"decision":"approve"})
        )["ok"],
        false
    );
    let data = input(&h.fact_requests.lock().unwrap()[1]);
    assert_eq!(data["candidate"], "刚刚见过了。");
    assert!(!data.to_string().contains("我已经见到他了"));
    grounded(&h, "answered", "ownerNote", "还没见到", "还没见到");
    h.push(answer("还没见到呢。"));
    call(&mut v, "tasks.inbox", respond(&t, "还没见到"));
    v.agent_tick().unwrap();
    let new = approval(&v);
    assert_ne!(new["approvalId"], old["approvalId"]);
    assert_eq!(new["arguments"]["text"], "还没见到呢。");
    assert_eq!(h.writes(), 0);
}

#[test]
fn a_later_reply_after_a_tool_is_audited_before_persisting_any_of_the_new_calls() {
    let (_dir, h, mut v) = setup();
    let p = policy(&v);
    call(&mut v, "agent.policy.save", p);
    h.push(tool("memory_search", json!({"query":"report"})));
    h.push(tool(
        "messages_reply",
        json!({"chatId":PERSON,"parentMessageId":"om_fact",
        "sourceDocumentIds":[],"text":"已经提交了。"}),
    ));
    audit(&h, answer(r#"{"fact":"报告已经提交了吗？"}"#));
    h.feed(&mut v, incoming(PERSON, "om_fact", "report 有进度吗"));
    let t = pending(&v, &h);
    assert_eq!(t["question"], "报告已经提交了吗？");
    assert_eq!(t["usage"]["toolCalls"], 1);
    assert_eq!(
        (h.checks(), h.count(), h.fact_requests.lock().unwrap().len()),
        (1, 2, 1)
    );
}

#[test]
fn a_lookup_does_not_let_an_empty_review_override_a_known_personal_fact() {
    let (_dir, h, mut v) = setup();
    let p = policy(&v);
    call(&mut v, "agent.policy.save", p);
    let mut task = owner_task();
    task["instruction"] = json!("我没交报告。查询资料后告诉对方进度。");
    h.decide(answer(
        r#"{"basis":"independent","facts":[{"source":"ownerInstruction","quote":"我没交报告。"}]}"#,
    ));
    h.push(tool("memory_search", json!({"query":"report"})));
    h.push(tool(
        "messages_reply",
        json!({"chatId":PERSON,"parentMessageId":null,
        "sourceDocumentIds":[],"text":"已经交了。"}),
    ));
    audit(&h, answer(r#"{"facts":[]}"#));
    call(&mut v, "tasks.create", task.clone());
    v.agent_tick().unwrap();
    let t = pending(&v, &h);
    assert_eq!(t["questionKind"], "fact");
    assert_eq!(t["usage"]["toolCalls"], 1);
    assert_eq!(h.checks(), 1);
    let review = input(&h.fact_requests.lock().unwrap()[0]);
    assert_eq!(review["candidate"], "已经交了。");
    assert_eq!(review["ownerInstruction"], task["instruction"]);
    assert!(review.get("requiresOwnerFact").is_none());
}

#[test]
fn failed_review_does_not_leave_a_candidate_or_reuse_automatic_permission_on_retry() {
    let (_dir, h, mut v) = setup();
    automatic(&mut v);
    h.push(answer("没有见到呢"));
    audit(
        &h,
        json!({"ok":false,"error":{"kind":"network","message":"private"}}),
    );
    h.feed(&mut v, incoming(PERSON, "om_fact", "见到小林了嘛"));
    let t = first(&v);
    assert_eq!(t["status"], "waiting_owner");
    assert!(t["autoRuleId"].is_null() && items(&t["pendingCalls"]).is_empty());
    assert!(items(&v.agent_snapshot().unwrap()["approvals"]).is_empty());
    assert!(
        !v.a_context(s(&t["taskId"]))
            .unwrap()
            .to_string()
            .contains("没有见到呢")
    );
    assert_eq!(h.writes(), 0);
    h.decide(answer(r#"{"fact":"你见到小林了吗？"}"#));
    call(
        &mut v,
        "tasks.inbox",
        json!({"taskId":t["taskId"],"version":t["informationVersion"],"action":"redraft","note":""}),
    );
    v.agent_tick().unwrap();
    assert_eq!(pending(&v, &h)["questionKind"], "fact");
    assert_eq!((h.checks(), h.count()), (2, 1));
}

#[test]
fn casual_conversation_and_a_peers_own_experience_do_not_require_personal_evidence() {
    for (incoming_text, body) in [
        ("早上好！", "早呀！"),
        ("我见到小林了", "他怎么说？"),
        ("税务大厅在哪里？", "你问的是哪个区的？"),
    ] {
        let (_dir, h, mut v) = setup();
        automatic(&mut v);
        h.push(answer(body));
        h.feed(&mut v, incoming(PERSON, "om_peer", incoming_text));
        assert_eq!(h.sent.lock().unwrap()[0]["text"], body);
        assert_eq!(first(&v)["status"], "completed");
        assert_eq!(
            (h.checks(), h.count(), h.fact_requests.lock().unwrap().len()),
            (1, 1, 1)
        );
    }
}

#[test]
fn one_answer_does_not_fill_two_gaps_and_the_next_draft_can_cite_both_answers() {
    let (_dir, h, mut v) = setup();
    automatic(&mut v);
    h.decide(answer(
        r#"{"fact":"你去税务了吗？","suggestions":["去了","没去"]}"#,
    ));
    h.feed(
        &mut v,
        incoming(PERSON, "om_both", "去税务了？见到小林了吗？"),
    );
    let first = pending(&v, &h);
    h.decide(answer(
        r#"{"basis":"answered","facts":[{"source":"ownerNote","quote":"去了"}]}"#,
    ));
    h.push(answer("去了，也见到他了。"));
    audit(
        &h,
        answer(r#"{"fact":"你见到小林了吗？","suggestions":["见到了","没见到"]}"#),
    );
    call(&mut v, "tasks.inbox", respond(&first, "去了"));
    v.agent_tick().unwrap();
    let second = pending(&v, &h);
    assert_eq!(second["question"], "你见到小林了吗？");
    assert_eq!(second["suggestions"], json!(["见到了", "没见到"]));
    assert_eq!(
        request(&mut v, "tasks.inbox", respond(&first, "没去"))["ok"],
        false
    );
    let went = proof("answer0", "去了");
    let missed = proof("ownerNote", "没见到");
    h.decide(answer(
        &json!({"basis":"answered","facts":[went,missed]}).to_string(),
    ));
    h.push(answer("去了，没见到他。"));
    audit(&h,answer(&json!({"facts":[{"claim":"去了","evidence":went},{"claim":"没见到","evidence":missed}]}).to_string()));
    call(&mut v, "tasks.inbox", respond(&second, "没见到"));
    v.agent_tick().unwrap();
    assert_eq!(approval(&v)["arguments"]["text"], "去了，没见到他。");
    let data = input(&h.fact_requests.lock().unwrap()[1]);
    assert_eq!(
        data["priorOwnerAnswers"],
        json!([{"ownerQuestion":"你去税务了吗？","ownerNote":"去了"}])
    );
    assert_eq!(data["ownerQuestion"], "你见到小林了吗？");
    assert_eq!(data["ownerNote"], "没见到");
    assert!(!data.to_string().contains("也见到他了"));
    assert_eq!(h.writes(), 0);
}

#[test]
fn the_writer_may_stop_and_the_controls_cannot_be_sent_as_a_tool_body() {
    let (_dir, h, mut v) = setup();
    h.push(answer(r#"{"fact":"你发过报告了吗？"}"#));
    h.feed(&mut v, incoming(PERSON, "om_send", "报告发过了么？"));
    assert_eq!(pending(&v, &h)["questionKind"], "fact");
    assert!(h.fact_requests.lock().unwrap().is_empty());
    for raw in [
        r#"{"fact":"是吗？","decision":"怎么做？"}"#,
        r#"{"fact":"是吗？","suggestions":["是","是"]}"#,
        r#"{"fact":"是吗？","send":true}"#,
        r#"{"facts":[]}"#,
        r#"{"basis":"independent","facts":[]}"#,
    ] {
        assert!(reply_choice(&answer(raw)).is_err());
        assert!(
            reply_choice(&tool(
                "messages_reply",
                json!({"text":format!("你好 {raw}")})
            ))
            .is_err()
        );
    }
}

#[test]
fn a_reply_after_calendar_creation_can_cite_only_the_live_scoped_receipt() {
    const CAL: &str = "fixture@group.calendar.feishu.cn";
    const START: &str = "2026-11-24T10:00:00+08:00";
    for (calendar, at, status, visible) in [
        (CAL, NOW + 1000, "verified", true),
        (
            "other@group.calendar.feishu.cn",
            NOW + 1000,
            "verified",
            false,
        ),
        (CAL, NOW - 1000, "verified", false),
        (CAL, NOW + 1000, "accepted", false),
    ] {
        let (_dir, h, mut v) = setup();
        let mut p = policy(&v);
        p["calendarId"] = json!(CAL);
        p["actions"] = json!(["calendar_read", "calendar_create", "reply"]);
        call(&mut v, "agent.policy.save", p);
        let mut task = owner_task();
        task["instruction"] = json!("创建会议后告诉对方。");
        let id = call(&mut v, "tasks.create", task)["taskChange"]["taskId"].clone();
        let mut t = v.agent_task(s(&id)).unwrap();
        let p = v.policy(s(&t["accountKey"]), PERSON).unwrap();
        let mut history = v.initial_context(&mut t, &p).unwrap();
        assert_eq!(
            parse(s(&history[1]["content"])).unwrap()["knownOperations"],
            json!([])
        );

        // Resume just after the tool returned. The initial model input predates
        // the write. Neither the raw tool text nor a cached prompt can prove it.
        h.advance(1000);
        let args = json!({"calendarId":calendar,"summary":"私密会议标题","startTime":START,
            "endTime":"2026-11-24T10:30:00+08:00","timeZone":"Asia/Shanghai","attendeeIds":[]});
        let result = json!({"ok":status=="verified","status":status,
            "data":{"operationId":"op_event","eventId":"event_1","summary":"私密会议标题"}});
        v.db.execute(
            "INSERT INTO agent_operations VALUES('op_event',?,?,?,'calendar','calendar_create',?,?,?,?,?,?,?,?)",
            params![s(&id),s(&t["accountKey"]),PERSON,call_digest("calendar_create",&args),
                args.to_string(),status,result.to_string(),s(&p["policyId"]),n(&p["version"]),at,at],
        ).unwrap();
        push(&mut history, tool("calendar_create", args)).unwrap();
        push(
            &mut history,
            json!({"role":"tool","toolCallId":"call_calendar_create",
            "content":result.to_string()}),
        )
        .unwrap();
        v.save_context(s(&id), &history).unwrap();
        v.save_task(&t).unwrap();
        h.push(tool(
            "messages_reply",
            json!({"chatId":PERSON,"parentMessageId":null,
            "sourceDocumentIds":[],"text":"已创建日程。"}),
        ));
        let quote = format!("已创建日程，开始时间为 {START}");
        let evidence = proof("op_event", &quote);
        audit(
            &h,
            answer(&json!({"facts":[{"claim":"已创建日程","evidence":evidence}]}).to_string()),
        );
        v.agent_tick().unwrap();
        let review = input(&h.fact_requests.lock().unwrap()[0]);
        assert!(!review.to_string().contains("私密会议标题"));
        assert_eq!(h.writes(), 0);
        if visible {
            assert_eq!(review["verifiedActions"][0]["text"], quote);
            assert_eq!(approval(&v)["arguments"]["text"], "已创建日程。");
        } else {
            assert!(review.get("verifiedActions").is_none());
            assert_eq!(first(&v)["questionKind"], "fact");
            assert!(items(&v.agent_snapshot().unwrap()["approvals"]).is_empty());
        }
    }
}

#[test]
fn only_scoped_verified_action_metadata_is_available_and_an_echo_cannot_certify_itself() {
    let (_dir, _, v) = setup();
    let mut data = json!({"messages":[{"source":"agent_echo","speaker":"me","text":"刚见到了。","messageId":"om_echo",
        "ownerStatement":true,"sender":{"id":OWNER},"previousReactions":["OK"],"myReactions":["OK"]}]});
    let source = json!({"knownOperations":[
        {"operationId":"op1","toolName":"calendar_create","status":"verified","startTime":"2026-11-23T18:00:00Z","eventId":"event_1"},
        {"operationId":"op2","toolName":"messages_reply","status":"unknown","text":"我收到了。","platformMessageId":"om_echo"},
        {"operationId":"op3","toolName":"messages_reply","status":"verified","text":"我收到了。","platformMessageId":"om_reply"}
    ]});
    v.mark_fact_sources(&json!({}), &source, &mut data).unwrap();
    assert_eq!(items(&data["verifiedActions"]).len(), 2);
    assert!(!data.to_string().contains("我收到了"));
    for key in [
        "ownerStatement",
        "sender",
        "previousReactions",
        "myReactions",
    ] {
        assert!(data["messages"][0].get(key).is_none());
    }
    let supported = |id: &str, quote: &str| {
        owner_facts::supported(&data, &[serde_json::from_value(proof(id, quote)).unwrap()])
    };
    assert!(supported(
        "op1",
        "已创建日程，开始时间为 2026-11-23T18:00:00Z"
    ));
    assert!(!supported("op1", "已到场"));
    assert!(!supported("op2", "已发送消息"));
    assert!(supported("op3", "已发送消息"));
    assert!(!supported("op3", "我收到了。"));
    assert!(!supported("om_echo", "刚见到了。"));
}
