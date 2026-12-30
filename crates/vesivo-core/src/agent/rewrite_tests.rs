use super::*;

#[test]
fn cancelling_or_revoking_a_queued_revision_forgets_its_private_inputs() {
    for cause in ["cancel", "complete", "exclude", "policy"] {
        let (_dir, h, mut v) = setup();
        h.push(answer("第一版"));
        h.feed(&mut v, incoming(PERSON, "om_cancel", "帮我核对"));
        let old = approval(&v);
        let id = s(&old["taskId"]);
        call(
            &mut v,
            "approvals.decide",
            rewrite(&old, "我手动改写的内容", "这次的私有内容"),
        );
        match cause {
            "exclude" => v.agent_exclude_chat(PERSON).unwrap(),
            "policy" => {
                let p = policy(&v);
                call(&mut v, "agent.policy.save", p);
            }
            _ => {
                call(&mut v, "tasks.control", json!({"taskId":id,"action":cause}));
            }
        }
        assert!(
            v.agent_task(id).unwrap().get("rewrite").is_none(),
            "{cause}"
        );
        assert!(items(&v.a_context(id).unwrap()).is_empty());
        assert!(items(&v.agent_snapshot().unwrap()["approvals"]).is_empty());
        assert_eq!((h.count(), h.writes()), (1, 0));
    }
}

#[test]
fn rewrite_preserves_all_four_thousand_characters_and_requires_fresh_approval() {
    let (_dir, h, mut v) = setup();
    h.push(answer("第一版"));
    h.feed(&mut v, incoming(PERSON, "om_rewrite", "请核对"));
    let original = approval(&v);
    let edit = "汉".repeat(4000);
    assert_eq!(
        request(
            &mut v,
            "approvals.decide",
            rewrite(&original, &format!("{edit}字"), "调整语气")
        )["ok"],
        false
    );
    let revised = "𠀀".repeat(4000);
    h.push(answer(&revised));
    call(
        &mut v,
        "approvals.decide",
        rewrite(&original, &edit, "调整语气"),
    );
    v.agent_tick().unwrap();
    let next = approval(&v);
    assert_ne!(next["approvalId"], original["approvalId"]);
    assert_eq!(next["previousDraft"], edit);
    assert_eq!(next["arguments"]["text"], revised);
    assert_eq!(
        parse(s(&h.requests.lock().unwrap()[1]["messages"][1]["content"])).unwrap()["previousDraft"],
        edit
    );
    assert_eq!(h.writes(), 0);
    approve(&mut v, &next["approvalId"]);
    assert_eq!(h.writes(), 1);
    assert_eq!(h.sent.lock().unwrap()[0]["text"], revised);
}

#[test]
fn revision_uses_plain_text_and_drops_legacy_footers_echoed_by_the_model() {
    let (_dir, h, mut v) = setup();
    h.push(answer(&format!("初稿{MARKER}")));
    h.feed(&mut v, incoming(PERSON, "om_signature", "能帮忙吗"));
    let a = approval(&v);
    assert_eq!(a["arguments"]["text"], "初稿");
    for body in [
        "  ".to_owned(),
        format!("重复标识{MARKER}{MARKER}"),
        MARKER.to_owned(),
    ] {
        assert_eq!(
            request(&mut v, "approvals.decide", rewrite(&a, &body, "简短点"))["ok"],
            false
        );
    }
    h.push(answer(&format!("可以。{MARKER}")));
    call(
        &mut v,
        "approvals.decide",
        rewrite(&a, "我可以。", "简短点"),
    );
    v.agent_tick().unwrap();
    let revised = approval(&v);
    assert_eq!(revised["arguments"]["text"], "可以。");
    assert_eq!(revised["previousDraft"], "我可以。");
    assert!(
        !h.requests.lock().unwrap()[1]
            .to_string()
            .contains("由 Vesivo 代回复")
    );
    assert_eq!(h.writes(), 0);
}

#[test]
fn long_turn_keeps_the_direct_quote_and_both_ends_inside_the_text_limit() {
    let (_dir, h, mut v) = setup();
    h.advance(31_000);
    let mut input = vec![];
    for i in 0..17 {
        let mut m = incoming(GROUP, &format!("om_line{i}"), "补充说明");
        m["createTimeMs"] = json!(h.now() - 400 + i);
        m["mentionOpenIds"] = json!([OWNER]);
        m["threadId"] = json!("omt_one");
        input.push(m);
    }
    input[1]["text"] = json!("我和同事之前一起排查的。");
    input[16]["text"] = json!("我俩之前查过这里。");
    input[16]["parentId"] = json!("om_line1");
    h.incoming.lock().unwrap().extend(input);
    let grant = v.grants().unwrap()[0]["grantId"].clone();
    h.push(answer("原来如此。"));
    v.read_window(s(&grant), GROUP).unwrap();
    v.agent_tick().unwrap();
    assert_eq!(items(&first(&v)["source"]["messageIds"]).len(), 17);
    let req = h.requests.lock().unwrap()[0].clone();
    let data = parse(s(&req["messages"][1]["content"])).unwrap();
    let rows = items(&data["messages"]);
    assert_eq!(rows.len(), 16);
    assert_eq!(rows[0]["messageId"], "om_line0");
    assert_eq!(rows[1]["messageId"], "om_line1");
    assert_eq!(rows[15]["messageId"], "om_line16");
    assert_eq!(rows[15]["replyTo"], "om_line1");
    assert_eq!(approval(&v)["arguments"]["parentMessageId"], "om_line16");
    assert_eq!(approval(&v)["arguments"]["threadId"], "omt_one");
}

#[test]
fn a_threaded_revision_preserves_its_private_route_and_rejects_a_model_override() {
    for forged in [false, true] {
        let (_dir, h, mut v) = setup();
        h.feed(
            &mut v,
            merged(
                incoming(GROUP, "om_plan", "原话题方案"),
                &json!({"threadId":"omt_plan"}),
            ),
        );
        let proposal =
            json!({"chatId":GROUP,"parentMessageId":null,"text":"初稿","sourceDocumentIds":[]});
        h.push(tool("messages_reply", proposal));
        h.feed(&mut v,merged(incoming(GROUP,"om_child","看下这个方案"),&json!({
            "mentionOpenIds":[OWNER],"threadId":"omt_plan","parentId":"om_plan","rootId":"om_plan"
        })));
        let original = approval(&v);
        assert_eq!(original["arguments"]["parentMessageId"], "om_child");
        assert_eq!(original["arguments"]["threadId"], "omt_plan");
        h.feed(
            &mut v,
            merged(
                incoming(GROUP, "om_unrelated", "另一个话题里的方案"),
                &json!({"threadId":"omt_other"}),
            ),
        );
        let mut revised = json!({"chatId":GROUP,"parentMessageId":"om_child","text":"改写完成","sourceDocumentIds":[]});
        if forged {
            revised["threadId"] = json!("omt_other");
        }
        h.push(tool("messages_reply", revised));
        call(
            &mut v,
            "approvals.decide",
            rewrite(&original, "手动修改", "更口语化"),
        );
        v.agent_tick().unwrap();
        let next = approval(&v);
        assert_eq!(next["arguments"]["parentMessageId"], "om_child");
        assert_eq!(next["arguments"]["threadId"], "omt_plan");
        assert_eq!(next["rewriteFailed"] == true, forged);
        assert_eq!(
            next["arguments"]["text"],
            if forged {
                "手动修改"
            } else {
                "改写完成"
            }
        );
        for requests in [&h.requests, &h.decision_requests, &h.fact_requests] {
            for req in requests.lock().unwrap().iter() {
                for hidden in [
                    "omt_plan",
                    "omt_other",
                    "om_unrelated",
                    "另一个话题里的方案",
                ] {
                    assert!(!req.to_string().contains(hidden), "{hidden}");
                }
            }
        }
        assert_eq!((h.count(), h.writes()), (2, 0));
        approve(&mut v, &next["approvalId"]);
        assert_eq!(h.writes(), 1);
        let sent = h.sent.lock().unwrap();
        assert_eq!(sent[0]["threadId"], "omt_plan");
        assert_eq!(sent[0]["parentId"], "om_child");
        assert_eq!(sent[0]["text"], next["arguments"]["text"]);
    }
}

#[test]
fn only_the_confirmed_and_verified_retest_promise_can_become_work() {
    let (_dir, h, mut v) = setup();
    h.push(answer("收到，辛苦验证～"));
    h.feed(
        &mut v,
        merged(
            incoming(GROUP, "om_retest", "线上验证也没问题了"),
            &json!({"mentionOpenIds":[OWNER]}),
        ),
    );
    let old = approval(&v);
    let text = "辛苦验证，这个问题我下周安排复测。";
    h.push(answer(text));
    call(
        &mut v,
        "approvals.decide",
        rewrite(&old, "辛苦验证。", "补充我下周安排复测"),
    );
    v.agent_tick().unwrap();
    extraction_tests::flush(&mut v, &h);
    assert_eq!((h.count(), h.writes()), (2, 0));
    assert!(items(&call(&mut v, "tasks.work", json!({}))["tasks"]).is_empty());
    let next = approval(&v);
    approve(&mut v, &next["approvalId"]);
    h.push(answer(&json!({"tasks":[{"owner":2,"context":[1],"title":"安排复测","object":"复测","date":null,"existing":null}]}).to_string()));
    extraction_tests::flush(&mut v, &h);
    let work = call(&mut v, "tasks.work", json!({}))["tasks"].clone();
    assert_eq!(items(&work).len(), 1, "{work}");
    assert_eq!(work[0]["instruction"], text);
    assert_eq!(work[0]["dueDay"], V::Null);
    assert_eq!((h.count(), h.writes()), (3, 1));
    let prompt = h.requests.lock().unwrap()[2].clone();
    assert!(!prompt.to_string().contains("补充我下周安排复测"));
    assert!(prompt.to_string().contains(text));
}

#[test]
fn pending_rewrite_has_only_a_progress_flag_on_every_task_surface() {
    let (_dir, h, mut v) = setup();
    h.push(answer("初稿"));
    h.feed(&mut v, incoming(PERSON, "om_turn", "需要回复"));
    let original = approval(&v);
    call(
        &mut v,
        "approvals.decide",
        rewrite(&original, "本人刚编辑的稿子", "写给起草模型的私人要求"),
    );
    let detail = call(&mut v, "tasks.get", json!({"taskId":original["taskId"]}));
    let page = call(&mut v, "tasks.list", json!({}));
    for t in [first(&v), detail, page["tasks"][0].clone()] {
        assert!(t.get("rewrite").is_none());
        assert_eq!(t["rewriting"], true);
        assert!(!t.to_string().contains("本人刚编辑的稿子"));
        assert!(!t.to_string().contains("写给起草模型的私人要求"));
    }
}

#[test]
fn interrupted_rewrite_recovers_the_edit_after_restart_without_replaying_the_model() {
    for changed in [false, true] {
        let (dir, h, mut v) = setup();
        h.push(answer("最初的模型稿"));
        h.feed(&mut v, incoming(PERSON, "om_restart", "收到吗"));
        let old = approval(&v);
        call(
            &mut v,
            "approvals.decide",
            rewrite(&old, "我改过的稿子", "更口语化"),
        );
        let mut t = v.agent_task(s(&old["taskId"])).unwrap();
        t["status"] = json!("running");
        push(
            &mut t["steps"],
            json!({"name":"model","status":"running","startedAtMs":h.now()}),
        )
        .unwrap();
        v.save_task(&t).unwrap();
        if changed {
            message_db(&dir,&v).execute("UPDATE messages SET message_json=json_set(message_json,'$.text','已撤销') WHERE message_id='om_restart'",[]).unwrap();
        }
        drop(v);
        let mut v = restore(&dir, &h);
        v.agent_tick().unwrap();
        if changed {
            assert!(items(&v.agent_snapshot().unwrap()["approvals"]).is_empty());
            assert_eq!(first(&v)["ownerReview"], "draft_failed");
        } else {
            let a = approval(&v);
            assert_ne!(a["approvalId"], old["approvalId"]);
            assert_eq!(a["arguments"]["text"], "我改过的稿子");
            assert_eq!(a["rewriteFailed"], true);
        }
        assert_eq!((h.count(), h.writes()), (1, 0));
    }
}

fn rewrite(a: &V, body: &str, instruction: &str) -> V {
    json!({"approvalId":a["approvalId"],"decision":"rewrite","replyText":body,"instruction":instruction})
}

#[test]
fn an_older_quote_and_mentions_use_the_speakers_aliases_in_a_bounded_window() {
    let (_root, h, mut v) = setup();
    let mut quoted = incoming(GROUP, "om_quoted", "我和另一位同事之前聊过这个。");
    quoted["sender"]["id"] = json!("ou_third");
    quoted["threadId"] = json!("omt_original");
    h.feed(&mut v, quoted);
    for i in 0..6 {
        h.feed(
            &mut v,
            merged(
                incoming(GROUP, &format!("om_noise{i}"), "同一话题的其他发言"),
                &json!({"threadId":"omt_original"}),
            ),
        );
    }
    h.feed(&mut v, incoming(GROUP, "om_plain", "未进入话题的消息"));
    h.feed(
        &mut v,
        merged(
            incoming(GROUP, "om_unrelated", "另一个话题的讨论"),
            &json!({"threadId":"omt_other"}),
        ),
    );
    h.push(answer("原来已经这么久了。"));
    let current = merged(
        incoming(
            GROUP,
            "om_ref",
            "@_user_10 @_user_1 我俩上次聊天还是 23 年。",
        ),
        &json!({"parentId":"om_quoted","threadId":"omt_original",
            "mentionOpenIds":[OWNER,"ou_third"],"mentionRefs":[
                {"key":"@_user_1","openId":OWNER,"name":"fixture-self"},
                {"key":"@_user_10","openId":"ou_third","name":"fixture-third"}]}),
    );
    h.feed(&mut v, current);
    let req = h.requests.lock().unwrap()[0].clone();
    let data = parse(s(&req["messages"][1]["content"])).unwrap();
    let rows = items(&data["messages"]);
    assert_eq!(rows.len(), 5);
    assert_eq!(rows[0]["messageId"], "om_quoted");
    assert_eq!(rows[0]["current"], false);
    assert_eq!(rows[0]["speaker"], "peer1");
    assert_eq!(rows[4]["speaker"], "peer2");
    assert_eq!(rows[4]["replyTo"], rows[0]["messageId"]);
    assert_eq!(rows[4]["topic"], rows[0]["topic"]);
    assert_eq!(rows[4]["topic"], 1);
    assert_eq!(rows[4]["mentions"], json!(["me", "peer1"]));
    assert!(s(&rows[4]["text"]).starts_with("@peer1 @me "));
    for private in [
        OWNER,
        PEER,
        "fixture-third",
        "ou_third",
        "omt_original",
        "om_plain",
        "om_unrelated",
        "另一个话题的讨论",
        "未进入话题的消息",
        "om_noise0",
    ] {
        assert!(!data.to_string().contains(private), "{private}");
    }
    assert!(
        s(&req["messages"][0]["content"]).contains("私聊中的「我俩」「我们」也可能指对方和第三人")
    );
    assert_eq!(approval(&v)["arguments"]["parentMessageId"], "om_ref");
    assert_eq!((h.count(), h.writes()), (1, 0));
}

#[test]
fn fetched_quote_is_anonymized_background_and_never_becomes_an_incoming_target() {
    for kind in ["text", "post", "interactive"] {
        let (_root, h, mut v) = setup();
        let mut parent = json!({"messageId":"om_direct","msgType":kind,"chatId":PERSON,
            "sender":{"type":"user","id":OWNER},"createTimeMs":h.now()+1000,
            "mentionRefs":[{"key":"@_user_1","openId":PEER,"name":"不可泄漏姓名"}],
            "mentionOpenIds":[PEER],"parentId":"om_not_requested","imageKeys":["img_never"]});
        parent[if kind == "text" { "text" } else { "richText" }] =
            json!("@_user_1 请确认采购单的业务主体");
        h.direct_reads
            .lock()
            .unwrap()
            .insert("om_direct".into(), ok(json!({"message":parent})));
        h.push(answer("知道了，我按这个主体核对。"));
        h.feed(
            &mut v,
            merged(
                incoming(PERSON, "om_target", "是上海的"),
                &json!({"parentId":"om_direct","rootId":"om_unrelated"}),
            ),
        );
        let request = h.requests.lock().unwrap()[0].clone();
        let data = parse(s(&request["messages"][1]["content"])).unwrap();
        let rows = items(&data["messages"]);
        assert_eq!(rows.len(), 2, "{data}");
        assert_eq!(rows[0]["text"], "@peer1 请确认采购单的业务主体");
        assert_eq!(rows[0]["current"], false);
        assert_eq!(rows[0]["speaker"], "me");
        assert_eq!(rows[1]["replyTo"], "om_direct");
        assert_eq!(rows[1]["current"], true);
        assert!(rows[1].get("quoteUnavailable").is_none());
        for private in [
            OWNER,
            PEER,
            "不可泄漏姓名",
            "om_unrelated",
            "img_never",
            "om_not_requested",
        ] {
            assert!(!data.to_string().contains(private));
        }
        assert_eq!(approval(&v)["arguments"]["parentMessageId"], "om_target");
        assert_eq!(v.list_messages(PERSON, None).unwrap().len(), 1);
        assert!(h.image_reads.lock().unwrap().is_empty());
        assert_eq!((h.count(), h.writes()), (1, 0));
    }
}

#[test]
fn outside_grant_quotes_do_not_identify_a_person_and_a_correction_is_local_to_one_rewrite() {
    let (_root, h, mut v) = setup();
    let outside = merged(
        incoming(PERSON, "om_outside_grant", "旧授权里的内容"),
        &json!({"createTimeMs":h.now()}),
    );
    h.direct_reads
        .lock()
        .unwrap()
        .insert("om_outside_grant".into(), ok(json!({"message":outside})));
    h.push(answer("咱俩确实好久没聊了。"));
    h.feed(
        &mut v,
        merged(
            incoming(PERSON, "om_last", "我俩上一次聊天记录还是 23 年呢"),
            &json!({"parentId":"om_outside_grant"}),
        ),
    );
    let old = approval(&v);
    let correction = "她说的是她和另一位同事，别写成我和她。";
    let revised = "原来你们上次聊天已经是 23 年了呀。";
    h.push(tool(
        "messages_reply",
        json!({"chatId":PERSON,"text":revised,"sourceDocumentIds":[],"parentMessageId":"om_last"}),
    ));
    call(
        &mut v,
        "approvals.decide",
        rewrite(&old, s(&old["arguments"]["text"]), correction),
    );
    let queued = first(&v);
    assert_eq!(queued["rewriting"], true);
    assert!(!queued.to_string().contains(correction));
    v.agent_tick().unwrap();
    let a = approval(&v);
    assert_eq!(a["arguments"]["text"], revised);
    let req = h.requests.lock().unwrap()[1].clone();
    let data = parse(s(&req["messages"][1]["content"])).unwrap();
    assert_eq!(data["messages"][0]["quoteUnavailable"], true);
    assert!(!data.to_string().contains("om_outside_grant"));
    assert!(!data.to_string().contains("旧授权里的内容"));
    assert_eq!(data["ownerNote"], correction);
    assert!(
        !v.a_context(s(&a["taskId"]))
            .unwrap()
            .to_string()
            .contains(correction)
    );
    assert!(
        !v.agent_task(s(&a["taskId"]))
            .unwrap()
            .to_string()
            .contains(correction)
    );
    let t = first(&v);
    h.push(answer("原来是这样啊。"));
    call(
        &mut v,
        "tasks.inbox",
        json!({"taskId":t["taskId"],"version":t["informationVersion"],"action":"redraft","note":""}),
    );
    v.agent_tick().unwrap();
    let req = h.requests.lock().unwrap()[2].clone();
    assert!(!req.to_string().contains(correction));
    assert!(!req.to_string().contains("previousDraft"));
    assert!(approval(&v).get("previousDraft").is_none());
    assert_eq!((h.count(), h.writes()), (3, 0));
}

#[test]
fn a_changed_source_before_or_during_rewrite_cannot_restore_an_obsolete_draft() {
    for during in [false, true] {
        let (root, h, mut v) = setup();
        h.push(answer("好。"));
        h.feed(&mut v, incoming(PERSON, "om_check", "旧消息"));
        let initial = approval(&v);
        call(
            &mut v,
            "approvals.decide",
            rewrite(&initial, "准备调整的草稿", "再问一下"),
        );
        let db = message_db(&root, &v);
        let change = move || {
            assert_eq!(db.execute("UPDATE messages SET message_json=json_set(message_json,'$.text','撤销安排') WHERE message_id='om_check'",[]).unwrap(),1);
        };
        if during {
            *h.before_model_return.lock().unwrap() = Some(Box::new(change));
            h.push(answer("请问什么时候？"));
        } else {
            change();
        }
        v.agent_tick().unwrap();
        assert_eq!(first(&v)["ownerReview"], "draft_failed");
        assert!(
            v.agent_task(s(&initial["taskId"]))
                .unwrap()
                .get("rewrite")
                .is_none()
        );
        assert!(items(&v.agent_snapshot().unwrap()["approvals"]).is_empty());
        assert_eq!((h.count(), h.writes()), (1 + usize::from(during), 0));
    }
}

#[test]
fn even_an_auto_rule_requires_confirmation_after_rewrite_and_recheck() {
    let (dir, h, mut v) = setup();
    call(
        &mut v,
        "agent.replies",
        json!({"scope":"both","delivery":"auto"}),
    );
    h.push(answer(r#"{"decision":"这周复测吗？"}"#));
    h.feed(&mut v, incoming(PERSON, "om_check", "什么时候复测？"));
    let ask = first(&v);
    h.push(answer("我再确认。"));
    call(
        &mut v,
        "tasks.inbox",
        json!({"taskId":ask["taskId"],"version":ask["informationVersion"],"action":"answer","note":"先不用承诺日期"}),
    );
    v.agent_tick().unwrap();
    let old = approval(&v);
    let revised = "我下周安排复测。";
    h.push(answer(revised));
    call(
        &mut v,
        "approvals.decide",
        rewrite(&old, "我先看下。", "我下周安排复测"),
    );
    v.agent_tick().unwrap();
    let new = approval(&v);
    let req = h.requests.lock().unwrap()[2].clone();
    let data = parse(s(&req["messages"][1]["content"])).unwrap();
    assert_eq!(data["priorOwnerNote"], "先不用承诺日期");
    assert_eq!(data["ownerNote"], "我下周安排复测");
    assert_eq!(new["arguments"]["text"], revised);
    assert_eq!(new["previousDraft"], "我先看下。");
    drop(v);
    let mut v = restore(&dir, &h);
    h.advance(601_000);
    call(
        &mut v,
        "approvals.decide",
        json!({"approvalId":new["approvalId"],"decision":"recheck"}),
    );
    let checked = approval(&v);
    assert_ne!(checked["approvalId"], new["approvalId"]);
    assert_eq!(checked["previousDraft"], new["previousDraft"]);
    assert_eq!((h.count(), h.writes()), (3, 0));
    call(
        &mut v,
        "approvals.decide",
        json!({"approvalId":checked["approvalId"],"decision":"approve","replyText":checked["previousDraft"],"review":false}),
    );
    v.agent_tick().unwrap();
    assert_eq!((h.count(), h.writes()), (3, 1));
    assert_eq!(h.sent.lock().unwrap()[0]["text"], "我先看下。");
    assert!(
        v.approvals(&v.active_key().unwrap())
            .unwrap()
            .iter()
            .all(|a| a.get("previousDraft").is_none())
    );
}

#[test]
fn deleting_bodies_removes_the_pending_request_and_the_undo_copy() {
    for completed in [false, true] {
        let (_dir, h, mut v) = setup();
        h.push(answer("旧稿"));
        h.feed(&mut v, incoming(PERSON, "om_clean", "你好"));
        let old = approval(&v);
        call(
            &mut v,
            "approvals.decide",
            rewrite(&old, "只用于撤销的原稿", "只用于本次的要求"),
        );
        if completed {
            h.push(answer("新稿"));
            v.agent_tick().unwrap();
            assert_eq!(approval(&v)["previousDraft"], "只用于撤销的原稿");
        }
        call(&mut v, "data.deleteBodies", json!({}));
        let stored = json!([
            v.agent_task(s(&old["taskId"])).unwrap(),
            v.a_context(s(&old["taskId"])).unwrap(),
            v.approvals(&v.active_key().unwrap()).unwrap()
        ])
        .to_string();
        assert!(!stored.contains("只用于"));
        assert!(!stored.contains("previousDraft"));
        assert_eq!(h.writes(), 0);
    }
}

#[test]
fn rewrite_binds_the_visible_edit_to_one_group_reply_and_always_requires_fresh_approval() {
    let (_root, h, mut v) = setup();
    h.push(answer("收到，辛苦验证～"));
    h.feed(
        &mut v,
        merged(
            incoming(GROUP, "om_online", "线上验证也没问题了"),
            &json!({"mentionOpenIds":[OWNER,"ou_teammate"]}),
        ),
    );
    let original = approval(&v);
    let edit = "辛苦你们验证了！";
    let note = "再说明这次修复我下周安排复测";
    let revised = "辛苦你们验证了！这次修复我下周安排复测。";
    h.push(answer(revised));
    call(&mut v, "approvals.decide", rewrite(&original, edit, note));
    assert!(items(&v.agent_snapshot().unwrap()["approvals"]).is_empty());
    assert_eq!(
        request(&mut v, "approvals.decide", rewrite(&original, edit, note))["ok"],
        false
    );
    v.agent_tick().unwrap();
    let a = approval(&v);
    assert_ne!(a["approvalId"], original["approvalId"]);
    assert_eq!(a["arguments"]["text"], revised);
    assert_eq!(a["arguments"]["parentMessageId"], "om_online");
    assert_eq!(a["previousDraft"], edit);
    assert_eq!(a["taskId"], original["taskId"]);
    let req = h.requests.lock().unwrap()[1].clone();
    let data = parse(s(&req["messages"][1]["content"])).unwrap();
    assert_eq!(data["previousDraft"], edit);
    assert_eq!(data["ownerNote"], note);
    assert_eq!(data["messages"][0]["mentions"], json!(["me", "peer2"]));
    assert!(!data.to_string().contains("ou_teammate"));
    assert_eq!(items(&req["tools"]).len(), 1);
    assert_eq!(req["tools"][0]["name"], "messages_reply");
    assert_eq!(
        request(
            &mut v,
            "approvals.decide",
            json!({"approvalId":original["approvalId"],"decision":"approve"})
        )["ok"],
        false
    );
    assert_eq!((h.count(), h.writes()), (2, 0));
    approve(&mut v, &a["approvalId"]);
    assert_eq!((h.count(), h.writes()), (2, 1));
}

#[test]
fn a_question_during_rewrite_keeps_the_private_edit_until_the_owner_answers() {
    for from_check in [true, false] {
        let (_root, h, mut v) = setup();
        h.push(answer("先确认一下。"));
        h.feed(&mut v, incoming(PERSON, "om_input", "这个方向怎么看？"));
        let a = approval(&v);
        let question =
            answer(r#"{"decision":"你打算怎么回应？","suggestions":["先沟通","暂不表态"]}"#);
        if from_check {
            h.decide(question);
        } else {
            h.push(question);
        }
        call(
            &mut v,
            "approvals.decide",
            rewrite(&a, "我还没看完。", "换种语气"),
        );
        v.agent_tick().unwrap();
        let t = first(&v);
        assert_eq!(t["question"], "你打算怎么回应？");
        assert_eq!(t["status"], "waiting_owner");
        assert!(!t.to_string().contains("换种语气"));
        assert!(items(&v.agent_snapshot().unwrap()["approvals"]).is_empty());
        assert_eq!(
            request(
                &mut v,
                "approvals.decide",
                json!({"approvalId":a["approvalId"],"decision":"approve"})
            )["ok"],
            false
        );
        assert_eq!(h.count(), if from_check { 1 } else { 2 });
        assert_eq!(h.writes(), 0);
        h.decide(answer(r#"{"basis":"answered","facts":[]}"#));
        h.push(answer("我还没看完，先不表态。"));
        call(
            &mut v,
            "tasks.inbox",
            json!({"taskId":t["taskId"],"version":t["informationVersion"],"action":"answer","note":"暂不表态"}),
        );
        v.agent_tick().unwrap();
        let edited = approval(&v);
        assert_eq!(edited["previousDraft"], "我还没看完。");
        assert_eq!(edited["arguments"]["text"], "我还没看完，先不表态。");
        let req = h.requests.lock().unwrap().last().unwrap().clone();
        let input = parse(s(&req["messages"][1]["content"])).unwrap();
        assert_eq!(input["ownerNote"], "暂不表态");
        assert_eq!(input["rewriteInstruction"], "换种语气");
        assert_eq!(input["previousDraft"], "我还没看完。");
        assert_eq!(h.writes(), 0);
    }
}

#[test]
fn invalid_or_retargeted_rewrites_restore_the_unsent_text_without_an_external_action() {
    for bad in [
        answer(r#"{"decision":"问一下？","unexpected":true}"#),
        answer(r#"{"skip":true}"#),
        tool(
            "messages_reply",
            json!({"text":"wrong","parentMessageId":"om_other","chatId":PERSON,"sourceDocumentIds":[]}),
        ),
        tool(
            "messages_reply",
            json!({"text":"wrong","parentMessageId":"om_input","chatId":GROUP,"sourceDocumentIds":[]}),
        ),
        tool("calendar_create", json!({})),
        json!({"ok":false,"kind":"network"}),
    ] {
        let (_root, h, mut v) = setup();
        h.push(answer("咱俩很久没聊了。"));
        h.feed(&mut v, incoming(PERSON, "om_input", "我俩上次聊天是 23 年"));
        let a = approval(&v);
        h.push(bad);
        call(
            &mut v,
            "approvals.decide",
            rewrite(&a, "都这么久了啊。", "她指的是她和另一位同事。"),
        );
        v.agent_tick().unwrap();
        let next = approval(&v);
        assert_ne!(a["approvalId"], next["approvalId"]);
        assert_eq!(next["rewriteFailed"], true);
        assert_eq!(next["arguments"]["text"], "都这么久了啊。");
        assert_eq!(next["arguments"]["chatId"], PERSON);
        assert_eq!(next["arguments"]["parentMessageId"], "om_input");
        assert_eq!((h.count(), h.writes()), (2, 0));
    }
}

#[test]
fn rewrite_requires_an_unexpired_matching_approval_and_bounded_separate_instructions() {
    let (_root, h, mut v) = setup();
    h.push(answer("好"));
    h.feed(&mut v, incoming(PERSON, "om_input", "确认了吗？"));
    let a = approval(&v);
    let valid = rewrite(&a, "好", "更自然");
    for bad in [
        json!({"instruction":""}),
        json!({"instruction":"你".repeat(334)}),
        json!({"replyText":" "}),
        json!({"replyText":"x".repeat(4001)}),
        json!({"decision":"approve"}),
        json!({"review":false}),
        json!({"chatId":PERSON}),
    ] {
        assert_eq!(
            request(&mut v, "approvals.decide", merged(valid.clone(), &bad))["ok"],
            false
        );
    }
    h.advance(601_000);
    assert_eq!(request(&mut v, "approvals.decide", valid)["ok"], false);
    assert_eq!((h.count(), h.writes()), (1, 0));
}
