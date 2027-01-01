use super::*;

fn group_turn(v: &mut Service, h: &Mock, followups: bool) {
    let mut messages = vec![
        incoming(GROUP, "om_job", "供应商发票重复，报销单被退回。"),
        merged(
            incoming(
                GROUP,
                "om_owner",
                "先查草稿占用，释放后在原报销单重新提交并核对状态。",
            ),
            &json!({"sender":{"type":"user","id":OWNER},"parentId":"om_job"}),
        ),
        incoming(GROUP, "om_lunch", "旁边的人在说午饭，不能当反馈"),
        merged(
            incoming(GROUP, "om_stranger", "其他人的私事"),
            &json!({"sender":{"type":"user","id":"ou_stranger"},"parentId":"om_owner"}),
        ),
        merged(
            incoming(GROUP, "om_gone", "撤回的错误结论"),
            &json!({"parentId":"om_owner","deleted":true}),
        ),
        merged(
            incoming(GROUP, "om_ack", "收到，谢谢！"),
            &json!({"parentId":"om_owner"}),
        ),
    ];
    if followups {
        for (id, text) in [
            ("om_fail", "还提示重复"),
            ("om_middle", "我再试一下"),
            ("om_done", "释放草稿后原单审核通过"),
        ] {
            messages.push(merged(
                incoming(GROUP, id, text),
                &json!({"parentId":"om_owner"}),
            ));
        }
    }
    h.advance(31000);
    for (i, m) in messages.iter_mut().enumerate() {
        m["createTimeMs"] = json!(h.now() - 1000 + i as i64 * 100);
    }
    h.incoming.lock().unwrap().extend(messages);
    let grant = v.grants().unwrap()[0]["grantId"].clone();
    v.read_window(s(&grant), GROUP).unwrap();
}

fn case_answer() -> String {
    json!({"notes":[{"category":"knowledge","indices":[0],"conflict":false,"case":{
        "problem":"供应商发票重复导致报销单退回","conditions":"重复占用来自草稿",
        "action":"查草稿占用，释放后改原单，核验审核状态","result":"提问者反馈原单审核通过"}}]})
    .to_string()
}

#[test]
fn learned_business_case_uses_actual_owner_action_and_only_the_askers_direct_feedback() {
    let (_dir, h, mut v) = setup();
    enable(&mut v);
    group_turn(&mut v, &h, true);
    assert_eq!(v.learning_view().unwrap()["ready"], 1);
    next(&mut v, &h, &case_answer());
    let request = h.requests.lock().unwrap()[0].clone();
    let body = s(&request["messages"][1]["content"]);
    let rows = parse(body).unwrap();
    assert_eq!(rows[0]["incoming"], "供应商发票重复，报销单被退回。");
    assert!(s(&rows[0]["actual"]).contains("查草稿占用"));
    assert_eq!(
        rows[0]["feedback"],
        json!([{"text":"还提示重复","truncated":false},{"text":"释放草稿后原单审核通过","truncated":false}])
    );
    for banned in [
        "其他人的私事",
        "撤回的错误结论",
        "午饭",
        "我再试一下",
        "谢谢",
        "om_",
        "ou_",
        "oc_",
    ] {
        assert!(!body.contains(banned), "{banned}");
    }
    let account = v.active_key().unwrap();
    let note = &v.proposals(&account, None).unwrap()[0];
    assert_eq!(note["pending"], true);
    assert_eq!(note["category"], "knowledge");
    assert_eq!(note["kind"], "fact");
    assert_eq!(note["source"]["messageIds"], json!(["om_owner"]));
    assert!(v.memories(&account).unwrap().is_empty());
    assert!(s(&note["text"]).contains("适用条件　重复占用来自草稿"));
    assert!(s(&note["text"]).contains("结果　提问者反馈原单审核通过"));
    let query = json!({"section":"source","memoryId":note["memoryId"]});
    let source = call(&mut v, "memory.list", query);
    let lines = items(&source["messages"]);
    assert_eq!(lines.len(), 4, "{source}");
    assert_eq!(lines[1]["sender"], "我");
    assert_eq!(lines[2]["text"], "还提示重复");
    assert_eq!(lines[3]["text"], "释放草稿后原单审核通过");
    call(
        &mut v,
        "memory.manage",
        json!({"action":"confirm","memoryId":note["memoryId"]}),
    );
    let saved = &v.memories(&account).unwrap()[0];
    assert!(saved["source"].get("feedback").is_none());
    assert_eq!(saved["allowedChatIds"], json!([GROUP]));
    h.expect_extraction();
    extraction_tests::flush(&mut v, &h);
    h.push(answer("先在草稿中查这张发票是否已被占用。"));
    h.feed(
        &mut v,
        merged(
            incoming(GROUP, "om_again", "供应商发票重复，又被退回了怎么办？"),
            &json!({"mentionOpenIds":[OWNER]}),
        ),
    );
    let last = h.requests.lock().unwrap().last().unwrap().clone();
    let draft = parse(s(&last["messages"][1]["content"])).unwrap();
    assert_eq!(draft["references"][0]["text"], saved["text"], "{draft}");
    assert!(s(&last["messages"][0]["content"]).contains("适用条件不符就舍弃"));
    assert_eq!(approval(&v)["arguments"]["parentMessageId"], "om_again");
    assert_eq!(h.writes(), 0);
}

#[test]
fn a_proposed_solution_without_feedback_cannot_be_recorded_as_verified() {
    let (_dir, h, mut v) = setup();
    enable(&mut v);
    group_turn(&mut v, &h, false);
    next(&mut v, &h, &case_answer());
    let note = &v.proposals(&v.active_key().unwrap(), None).unwrap()[0];
    assert!(s(&note["text"]).ends_with("结果　尚无后续验证"));
    assert!(!note.to_string().contains("审核通过"));
    assert!(note["source"].get("feedback").is_none());
}

#[test]
fn private_review_rechecks_its_source_and_rejects_legacy_or_added_model_fields() {
    for (change_source, reply) in [
        (false, json!({"style":"简洁","experience":"先核对范围"})),
        (
            false,
            json!({"preference":"简洁","knowledge":"先核对范围","scope":"global"}),
        ),
        (true, json!({"preference":"简洁","knowledge":"先核对范围"})),
    ] {
        let (root, h, mut v) = setup();
        h.push(answer("稍后答复。"));
        h.feed(&mut v, incoming(PERSON, "om_query", "如何核对？"));
        let a = approval(&v);
        if change_source {
            let db = message_db(&root, &v);
            *h.before_model_return.lock().unwrap() = Some(Box::new(move || {
                assert_eq!(db.execute("UPDATE messages SET message_json=json_set(message_json,'$.text','另一项问题') WHERE message_id='om_query'",[]).unwrap(),1);
            }));
        }
        h.push(answer(&reply.to_string()));
        call(
            &mut v,
            "approvals.decide",
            json!({"approvalId":a["approvalId"],"decision":"approve","replyText":"先核对范围。","review":true}),
        );
        v.agent_tick().unwrap();
        v.agent_tick().unwrap();
        assert_eq!((h.count(), h.writes()), (2, 1));
        assert_eq!(
            h.requests.lock().unwrap()[1]["messages"][0]["content"],
            REPLY_REVIEW_PROMPT
        );
        let account = v.active_key().unwrap();
        assert!(v.memories(&account).unwrap().is_empty());
        assert!(v.proposals(&account, None).unwrap().is_empty());
    }
}

#[test]
fn confirming_without_an_override_rechecks_the_original_chat_list_and_never_grants_global() {
    for (ids, expected) in [
        (Some(json!([])), Some(json!([]))),
        (Some(json!([GROUP])), Some(json!([GROUP]))),
        (None, Some(json!([PERSON]))),
        (Some(json!(["oc_not_selected"])), None),
    ] {
        let (_dir, h, mut v) = setup();
        let account = v.active_key().unwrap();
        assert!(
            v.learning_propose(&note(&v, "先给结论", "preference", &["om_reply"]))
                .unwrap()
        );
        let mut pending = v.proposals(&account, None).unwrap().remove(0);
        pending["scope"] = json!("global");
        if let Some(ids) = ids {
            pending["allowedChatIds"] = ids;
        } else {
            remove(&mut pending, &["allowedChatIds"]);
        }
        v.save_proposal(&pending).unwrap();
        let response = request(
            &mut v,
            "memory.manage",
            json!({"memoryId":pending["memoryId"],"action":"confirm"}),
        );
        let saved = v.memories(&account).unwrap();
        if let Some(ids) = expected {
            assert_eq!(response["ok"], true, "{response}");
            assert_eq!(saved[0]["scope"], "chat");
            assert_eq!(saved[0]["allowedChatIds"], ids);
            assert!(v.proposals(&account, None).unwrap().is_empty());
        } else {
            assert_eq!(response["ok"], false);
            assert!(saved.is_empty());
            assert_eq!(v.proposals(&account, None).unwrap(), [pending]);
        }
        assert_eq!((h.count(), h.writes()), (0, 0));
    }
}

#[test]
fn repeated_wording_combines_evidence_only_within_one_memory_category() {
    let (_dir, h, v) = setup();
    let account = v.active_key().unwrap();
    for (category, id) in [
        ("knowledge", "om_request"),
        ("preference", "om_own"),
        ("knowledge", "om_feedback"),
    ] {
        assert!(
            v.learning_propose(&note(&v, "先核实交付时间", category, &[id]))
                .unwrap()
        );
    }
    let proposals = v.proposals(&account, None).unwrap();
    assert_eq!(proposals.len(), 2);
    for (category, ids) in [
        ("knowledge", json!(["om_request", "om_feedback"])),
        ("preference", json!(["om_own"])),
    ] {
        let row = proposals
            .iter()
            .find(|p| p["category"] == category)
            .unwrap();
        assert_eq!(row["source"]["messageIds"], ids);
        assert_eq!(row["allowedChatIds"], json!([PERSON]));
        assert_eq!(row["observations"], items(&ids).len());
    }
    assert_eq!((h.count(), h.writes()), (0, 0));
}

#[test]
fn retired_model_categories_or_a_case_disguised_as_a_preference_leave_the_batch_intact() {
    let (_dir, h, mut v) = setup();
    enable(&mut v);
    group_turn(&mut v, &h, true);
    let account = v.active_key().unwrap();
    for category in ["experience", "habit", "style", "preference"] {
        let mut invalid = parse(&case_answer()).unwrap()["notes"][0].clone();
        invalid["category"] = json!(category);
        if category != "preference" {
            invalid.as_object_mut().unwrap().remove("case");
            invalid["text"] = json!("不应写入");
        }
        let batch = json!({"notes":[
            {"category":"preference","text":"简要回答","indices":[0],"conflict":false},
            invalid
        ]});
        next(&mut v, &h, &batch.to_string());
        assert_eq!(v.learning_view().unwrap()["ready"], 1);
        assert!(v.proposals(&account, None).unwrap().is_empty());
    }
    next(&mut v, &h, &case_answer());
    assert_eq!(v.learning_view().unwrap()["ready"], 0);
    assert_eq!(v.proposals(&account, None).unwrap().len(), 1);
    assert_eq!((h.count(), h.writes()), (5, 0));
}

#[test]
fn mentioned_acknowledgements_cannot_validate_a_case_or_hide_substantive_feedback() {
    for (body, substantive) in [
        ("@_user_1 收到，谢谢！", false),
        ("收到。<at user_id=\"ou_owner\">本人</at>", false),
        ("@_user_1 收到，释放后原单审核通过。", true),
    ] {
        let (_dir, h, mut v) = setup();
        enable(&mut v);
        group_turn(&mut v, &h, false);
        h.advance(31000);
        h.incoming.lock().unwrap().push(merged(
            incoming(GROUP, "om_mentioned", body),
            &json!({"parentId":"om_owner","createTimeMs":h.now()-100,"mentionOpenIds":[OWNER]}),
        ));
        let grant = v.grants().unwrap()[0]["grantId"].clone();
        v.read_window(s(&grant), GROUP).unwrap();
        next(&mut v, &h, &case_answer());
        let req = h.requests.lock().unwrap()[0].clone();
        let sample = &parse(s(&req["messages"][1]["content"])).unwrap()[0];
        let note = &v.proposals(&v.active_key().unwrap(), None).unwrap()[0];
        if substantive {
            assert_eq!(
                sample["feedback"][0]["text"],
                "@群成员 收到，释放后原单审核通过。"
            );
            assert_eq!(note["source"]["feedback"]["rows"][0]["id"], "om_mentioned");
        } else {
            assert!(sample.get("feedback").is_none(), "{sample}");
            assert!(s(&note["text"]).ends_with("结果　尚无后续验证"));
            assert!(note["source"].get("feedback").is_none());
        }
    }
}

#[test]
fn removed_feedback_invalidates_the_queued_learning_request_before_inference() {
    let (dir, h, mut v) = setup();
    enable(&mut v);
    group_turn(&mut v, &h, true);
    call(&mut v, "agent.learnNow", json!({"modelFingerprint":fp()}));
    let db = message_db(&dir, &v);
    assert_eq!(db.execute("UPDATE messages SET message_json=json_set(message_json,'$.deleted',json('true')) WHERE message_id='om_done'",[]).unwrap(),1);
    v.agent_tick().unwrap();
    assert_eq!((h.count(), h.writes()), (0, 0));
    assert_eq!(v.learning_view().unwrap()["ready"], 1);
    assert!(
        v.proposals(&v.active_key().unwrap(), None)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn review_uses_only_feedback_available_at_consent_and_still_matching_its_digest() {
    let (dir, h, mut v) = setup();
    enable(&mut v);
    group_turn(&mut v, &h, true);
    call(&mut v, "agent.learnNow", json!({"modelFingerprint":fp()}));
    let grant = v.grants().unwrap()[0]["grantId"].clone();
    h.advance(31000);
    // A delayed page may even contain a message older than the approved slot.
    h.incoming.lock().unwrap().push(merged(
        incoming(GROUP, "om_late", "后到的反馈"),
        &json!({"parentId":"om_owner","createTimeMs":h.now()-31050}),
    ));
    v.read_window(s(&grant), GROUP).unwrap();
    assert!(
        v.list_messages(GROUP, None)
            .unwrap()
            .iter()
            .any(|m| m["messageId"] == "om_late")
    );
    h.push(answer(&case_answer()));
    v.agent_tick().unwrap();
    assert_eq!(h.count(), 1);
    let req = &h.requests.lock().unwrap()[0]["messages"][1]["content"];
    assert!(s(req).contains("释放草稿后原单审核通过"));
    assert!(!s(req).contains("后到的反馈"));
    let note = &v.proposals(&v.active_key().unwrap(), None).unwrap()[0];
    let db = message_db(&dir, &v);
    assert_eq!(db.execute("UPDATE messages SET message_json=json_set(message_json,'$.text','改过的反馈') WHERE message_id='om_done'",[]).unwrap(),1);
    let source = call(
        &mut v,
        "memory.list",
        json!({"section":"source","memoryId":note["memoryId"]}),
    );
    assert_eq!(items(&source["messages"]).len(), 3, "{source}");
    assert_eq!(source["messages"][2]["text"], "还提示重复");
    for text in ["改过的反馈", "后到的反馈", "审核通过", "我再试一下"] {
        assert!(!source.to_string().contains(text));
    }
}

#[test]
fn a_verified_send_does_not_allow_learning_a_changed_request_or_withdrawn_reply() {
    for (id, field, value) in [
        ("om_ask", "$.deleted", "true"),
        ("om_ask", "$.text", "\"另一项业务\""),
        ("om_sent_0", "$.bodyDeleted", "true"),
    ] {
        let (dir, h, mut v) = setup();
        enable(&mut v);
        h.push(answer("新建一张报销单。"));
        h.feed(&mut v, incoming(PERSON, "om_ask", "报销退回如何修改？"));
        let a = approval(&v);
        call(
            &mut v,
            "approvals.decide",
            json!({"approvalId":a["approvalId"],"decision":"approve","review":true,"replyText":"改原单再提交。"}),
        );
        v.agent_tick().unwrap();
        let echo = h.sent.lock().unwrap()[0].clone();
        h.advance(31000);
        h.incoming.lock().unwrap().push(echo);
        let grant = v.grants().unwrap()[0]["grantId"].clone();
        v.read_window(s(&grant), PERSON).unwrap();
        assert_eq!(v.learning_view().unwrap()["ready"], 1);
        call(&mut v, "agent.learnNow", json!({"modelFingerprint":fp()}));
        let db = message_db(&dir, &v);
        assert_eq!(db.execute("UPDATE messages SET message_json=json_set(message_json,?2,json(?3)) WHERE message_id=?1",params![id,field,value]).unwrap(),1);
        v.agent_tick().unwrap();
        assert_eq!(v.learning_view().unwrap()["ready"], 0, "{id} {field}");
        assert_eq!((h.count(), h.writes()), (1, 1));
        assert!(
            v.proposals(&v.active_key().unwrap(), None)
                .unwrap()
                .is_empty()
        );
    }
}

#[test]
fn verified_owner_edit_can_use_a_direct_followup_before_the_echo_arrives() {
    let (_dir, h, mut v) = setup();
    enable(&mut v);
    h.push(answer("新建单据。"));
    h.feed(&mut v, incoming(PERSON, "om_ask", "报销单发票重复被退回"));
    let a = approval(&v);
    call(
        &mut v,
        "approvals.decide",
        json!({"approvalId":a["approvalId"],"decision":"approve","review":true,"replyText":"先查草稿占用，再重新提交原单。"}),
    );
    v.agent_tick().unwrap();
    assert_eq!(h.writes(), 1);
    h.advance(31000);
    h.incoming.lock().unwrap().push(merged(
        incoming(PERSON, "om_response", "释放草稿后原单审核通过"),
        &json!({"parentId":"om_sent_0","createTimeMs":h.now()-100}),
    ));
    let grant = v.grants().unwrap()[0]["grantId"].clone();
    v.read_window(s(&grant), PERSON).unwrap();
    next(&mut v, &h, &case_answer());
    let request = h.requests.lock().unwrap()[1].clone();
    let data = parse(s(&request["messages"][1]["content"])).unwrap();
    assert_eq!(items(&data).len(), 1, "{data}");
    assert_eq!(data[0]["actual"], "先查草稿占用，再重新提交原单。");
    assert_eq!(data[0]["draft"], "新建单据。");
    assert_eq!(
        data[0]["feedback"][0]["text"], "释放草稿后原单审核通过",
        "{data}"
    );
    let note = &v.proposals(&v.active_key().unwrap(), None).unwrap()[0];
    let source = call(
        &mut v,
        "memory.list",
        json!({"section":"source","memoryId":note["memoryId"]}),
    );
    assert_eq!(items(&source["messages"]).len(), 3, "{source}");
    assert_eq!(source["messages"][1]["sender"], "我");
    assert_eq!(
        source["messages"][2]["text"],
        data[0]["feedback"][0]["text"]
    );
    assert!(!source.to_string().contains("新建单据"));
}

#[test]
fn a_quoted_request_outside_the_page_is_usable_without_becoming_a_second_sample() {
    let (_dir, h, mut v) = setup();
    enable(&mut v);
    let parent = merged(
        incoming(GROUP, "om_cached", "报销单发票重复退回"),
        &json!({"createTimeMs":h.now()+1000}),
    );
    h.direct_reads
        .lock()
        .unwrap()
        .insert("om_cached".into(), ok(json!({"message":parent})));
    h.feed(
        &mut v,
        merged(
            mine("om_owner", "先查草稿占用"),
            &json!({"chatId":GROUP,"parentId":"om_cached"}),
        ),
    );
    assert_eq!(v.list_messages(GROUP, None).unwrap().len(), 1);
    next(&mut v, &h, &case_answer());
    let req = h.requests.lock().unwrap()[0].clone();
    let data = parse(s(&req["messages"][1]["content"])).unwrap();
    assert_eq!(
        data,
        json!([{"index":0,"incoming":"报销单发票重复退回","actual":"先查草稿占用"}])
    );
    let note = &v.proposals(&v.active_key().unwrap(), None).unwrap()[0];
    let source = call(
        &mut v,
        "memory.list",
        json!({"section":"source","memoryId":note["memoryId"]}),
    );
    assert_eq!(source["messages"][0]["text"], "报销单发票重复退回");
}

#[test]
fn case_selection_can_include_only_the_cached_rich_text_without_adding_the_reply_or_media() {
    let (dir, h, mut v) = setup();
    let parent = json!({"messageId":"om_cached","chatId":GROUP,"sender":{"type":"user","id":PEER},
        "msgType":"post","richText":"ERP 导入前，先核对业务主体。","imageKeys":["img_secret"],"createTimeMs":h.now()+1000});
    h.direct_reads
        .lock()
        .unwrap()
        .insert("om_cached".into(), ok(json!({"message":parent})));
    h.feed(
        &mut v,
        merged(
            incoming(GROUP, "om_link", "不要发送这条回复"),
            &json!({"parentId":"om_cached"}),
        ),
    );
    let lookup = json!({"chatId":GROUP,"summary":{"mode":"search","query":"erp 主体"}});
    let found = call(&mut v, "data.messages", lookup.clone());
    assert_eq!(found["total"], 1, "{found}");
    let page = call(
        &mut v,
        "data.messages",
        json!({"chatId":GROUP,"summary":{"mode":"topic","anchorId":"om_cached"}}),
    );
    assert_eq!(page["total"], 2);
    assert_eq!(page["messages"][0]["text"], parent["richText"]);
    let only_child = chosen(&page, &[1]);
    let child = v.conversation_payload(&only_child["selection"]).unwrap();
    assert_eq!(items(&child["messages"]).len(), 1);
    assert!(!child.to_string().contains("业务主体"));
    let chosen = chosen(&page, &[0]);
    h.push(knowledge_summary(&json!({"problem":"ERP 导入","conditions":"导入前","action":"按原文要求核对业务主体","result":"未说明"}), &[0]));
    call(&mut v, "agent.learnNow", chosen.clone());
    v.agent_tick().unwrap();
    let req = h.requests.lock().unwrap()[0].clone();
    let data = parse(s(&req["messages"][1]["content"])).unwrap();
    assert_eq!(items(&data["messages"]).len(), 1);
    assert_eq!(data["messages"][0]["text"], parent["richText"]);
    for bad in ["这条回复", "om_cached", "img_secret", PEER] {
        assert!(!data.to_string().contains(bad));
    }
    let note = &v.proposals(&v.active_key().unwrap(), None).unwrap()[0];
    let query = json!({"section":"source","memoryId":note["memoryId"]});
    let review = call(&mut v, "memory.list", query.clone());
    assert_eq!(items(&review["messages"]).len(), 1);
    assert_eq!(review["messages"][0]["text"], parent["richText"]);
    let db = message_db(&dir, &v);
    db.execute("UPDATE messages SET message_json=json_set(message_json,'$.deleted',json('true')) WHERE message_id='om_link'",[]).unwrap();
    assert_eq!(call(&mut v, "data.messages", lookup)["total"], 0);
    assert!(v.conversation_payload(&chosen["selection"]).is_err());
    assert!(items(&call(&mut v, "memory.list", query)["messages"]).is_empty());
    assert!(h.image_reads.lock().unwrap().is_empty());
    assert_eq!((h.count(), h.writes()), (1, 0));
}

#[test]
fn interleaved_group_requests_without_a_clear_recipient_are_only_preference_evidence() {
    for addressed in [false, true] {
        let (_dir, h, mut v) = setup();
        enable(&mut v);
        h.feed(&mut v, incoming(GROUP, "om_peer", "报销单发票重复被退回"));
        h.feed(
            &mut v,
            merged(
                incoming(GROUP, "om_other", "打印机没有响应"),
                &json!({"sender":{"type":"user","id":"ou_other"}}),
            ),
        );
        let mut reply = merged(mine("om_owner", "查一下草稿占用"), &json!({"chatId":GROUP}));
        if addressed {
            reply["mentionOpenIds"] = json!([PEER]);
        }
        h.feed(&mut v, reply);
        next(&mut v, &h, &case_answer());
        let req = h.requests.lock().unwrap()[0].clone();
        let data = parse(s(&req["messages"][1]["content"])).unwrap();
        assert!(!data.to_string().contains("打印机"));
        let proposals = v.proposals(&v.active_key().unwrap(), None).unwrap();
        if addressed {
            assert_eq!(data[0]["incoming"], "报销单发票重复被退回", "{data}");
            assert_eq!(proposals.len(), 1);
        } else {
            assert_eq!(data[0]["preferenceOnly"], true);
            assert!(data[0].get("incoming").is_none());
            assert!(proposals.is_empty());
        }
    }
}

#[test]
fn legacy_group_sample_rechecks_the_recipient_before_learning() {
    let (dir, h, mut v) = setup();
    enable(&mut v);
    h.feed(&mut v, incoming(GROUP, "om_peer", "报销单发票重复被退回"));
    h.feed(
        &mut v,
        merged(
            incoming(GROUP, "om_other", "打印机没有响应"),
            &json!({"sender":{"type":"user","id":"ou_other"}}),
        ),
    );
    h.feed(
        &mut v,
        merged(mine("om_owner", "查一下草稿占用"), &json!({"chatId":GROUP})),
    );
    // v1.2.8 picked the last speaker even when multiple people had asked.
    assert_eq!(v.db.execute(
        "UPDATE agent_samples SET related='om_other' WHERE ref='om_owner' AND source='manual' AND status='ready'",
        [],
    ).unwrap(), 1);
    drop(v);
    let mut v = restore(&dir, &h);
    assert_eq!(v.agent_snapshot().unwrap()["learning"]["ready"], 1);
    next(&mut v, &h, &case_answer());
    let req = h.requests.lock().unwrap()[0].clone();
    let data = parse(s(&req["messages"][1]["content"])).unwrap();
    assert_eq!(
        data,
        json!([{"index":0,"actual":"查一下草稿占用","preferenceOnly":true}])
    );
    assert!(
        v.proposals(&v.active_key().unwrap(), None)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn an_unverified_reply_edge_blocks_learning_without_discarding_a_recoverable_edit() {
    let (dir, h, mut v) = setup();
    enable(&mut v);
    h.push(answer("新建单据。"));
    h.feed(&mut v, incoming(PERSON, "om_ask", "报销单发票重复被退回"));
    let a = approval(&v);
    call(
        &mut v,
        "approvals.decide",
        json!({"approvalId":a["approvalId"],"decision":"approve","review":true,"replyText":"改原单再提交。"}),
    );
    v.agent_tick().unwrap();
    assert_eq!(v.learning_view().unwrap()["ready"], 1);
    // An old digest without a parent ID is indistinguishable from a
    // current approval whose source has since gained a reply edge.
    let db = message_db(&dir, &v);
    assert_eq!(db.execute("UPDATE messages SET message_json=json_set(message_json,'$.parentId','om_parent') WHERE message_id='om_ask'",[]).unwrap(),1);
    drop(v);
    let mut v = restore(&dir, &h);
    assert!(sample_texts(&mut v).is_empty());
    assert_eq!(db.execute("UPDATE messages SET message_json=json_remove(message_json,'$.parentId') WHERE message_id='om_ask'",[]).unwrap(),1);
    assert_eq!(sample_texts(&mut v), [json!("改原单再提交。")]);
    assert_eq!((h.count(), h.writes()), (1, 1));
}

#[test]
fn historical_keyword_search_and_multihop_case_selection_never_infer_or_select_other_topics() {
    let (_dir, h, mut v) = setup();
    group_turn(&mut v, &h, true);
    let lookup = |v: &mut Service, filter: V| {
        call(v, "data.messages", json!({"chatId":GROUP,"summary":filter}))
    };
    let found = lookup(&mut v, json!({"mode":"search","query":"供应商 退回"}));
    assert_eq!(found["total"], 1);
    assert_eq!(found["messages"][0]["messageId"], "om_job");
    let thread = lookup(&mut v, json!({"mode":"topic","anchorId":"om_job"}));
    assert!(
        items(&thread["messages"])
            .iter()
            .any(|m| m["messageId"] == "om_done")
    );
    assert!(!thread.to_string().contains("午饭"));
    assert!(!thread.to_string().contains("撤回的错误结论"));
    assert!(
        items(&lookup(&mut v, json!({"mode":"search","query":"不存在"}))["messages"]).is_empty()
    );
    for filter in [
        json!({"mode":"search","query":" "}),
        json!({"mode":"search","query":"a".repeat(161)}),
        json!({"mode":"search","query":"退回","chatId":PERSON}),
    ] {
        assert_eq!(
            request(
                &mut v,
                "data.messages",
                json!({"chatId":GROUP,"summary":filter})
            )["ok"],
            false
        );
    }
    assert_eq!((h.count(), h.writes()), (0, 0));
    assert_eq!(v.learning_view().unwrap()["ready"], 0);
}

#[test]
fn conversation_summary_keeps_the_period_when_search_opens_a_thread() {
    let (_dir, h, mut v) = setup();
    group_turn(&mut v, &h, true);
    let start = h.now() - 1000;
    let end = start + 100;
    let preview = |v: &mut Service, filter: V| {
        call(v, "data.messages", json!({"chatId":GROUP,"summary":filter}))
    };
    let search = json!({"mode":"search","query":"草稿","fromMs":start,"toMs":end});
    let found = preview(&mut v, search.clone());
    assert_eq!(found["total"], 1);
    assert_eq!(found["messages"][0]["messageId"], "om_owner");
    let open = json!({"mode":"topic","anchorId":"om_owner","fromMs":start,"toMs":end});
    let thread = preview(&mut v, open.clone());
    assert_eq!(thread["total"], 2);
    assert_eq!(thread["messages"][0]["messageId"], "om_job");
    assert_eq!(thread["messages"][1]["messageId"], "om_owner");
    assert!(!thread.to_string().contains("审核通过"));
    assert_eq!(
        preview(&mut v, json!({"mode":"search","query":"草稿"}))["total"],
        2
    );
    for invalid in [
        json!({"mode":"search","query":"草稿","fromMs":start}),
        json!({"mode":"topic","fromMs":start,"toMs":end}),
        merged(search.clone(), &json!({"toMs":start-1})),
        merged(search, &json!({"extra":"ignore"})),
        merged(open.clone(), &json!({"anchorId":"om_done"})),
        merged(open, &json!({"toMs":null})),
    ] {
        assert_eq!(
            request(
                &mut v,
                "data.messages",
                json!({"chatId":GROUP,"summary":invalid})
            )["ok"],
            false
        );
    }
    assert_eq!((h.count(), h.writes()), (0, 0));
}

#[test]
fn conversation_summary_uses_five_neighbours_only_when_the_anchor_has_no_thread() {
    let (_dir, h, mut v) = setup();
    h.advance(31000);
    for i in 0..15 {
        let m = incoming(GROUP, &format!("om_{i}"), "没有引用的消息");
        h.incoming
            .lock()
            .unwrap()
            .push(merged(m, &json!({"createTimeMs":h.now()-2000+i*100})));
    }
    let grant = v.grants().unwrap()[0]["grantId"].clone();
    v.read_window(s(&grant), GROUP).unwrap();
    let preview = |v: &mut Service, filter: V| {
        call(v, "data.messages", json!({"chatId":GROUP,"summary":filter}))
    };
    let anchored = preview(&mut v, json!({"mode":"topic","anchorId":"om_7"}));
    let previous = preview(&mut v, json!({"mode":"context","anchorId":"om_7"}));
    assert_eq!(anchored, previous);
    assert_eq!(anchored["total"], 11);
    assert_eq!(anchored["messages"][0]["messageId"], "om_2");
    assert_eq!(anchored["messages"][10]["messageId"], "om_12");
    assert_eq!(preview(&mut v, json!({"mode":"topic"}))["total"], 15);
    assert_eq!((h.count(), h.writes()), (0, 0));
}

#[test]
fn conversation_summary_uses_one_knowledge_format_and_allows_owner_reclassification() {
    for (source, answer_body) in [
        (
            "报销退回，释放发票的草稿占用后通过。",
            json!({"problem":"报销退回","conditions":"发票被草稿占用","action":"释放草稿占用","result":"已通过"}),
        ),
        (
            "今后报销申请提交前请核对占用。仅预览时除外。",
            json!({"problem":"报销申请","conditions":"提交前，预览除外","action":"按会话约定核对占用","result":"未说明"}),
        ),
    ] {
        let (_dir, h, mut v) = setup();
        h.feed(&mut v, incoming(GROUP, "om_source", source));
        let page = call(
            &mut v,
            "data.messages",
            json!({"chatId":GROUP,"summary":{"mode":"topic"}}),
        );
        let selection = chosen(&page, &[0]);
        h.push(knowledge_summary(&answer_body, &[0]));
        call(&mut v, "agent.learnNow", selection.clone());
        v.agent_tick().unwrap();
        let payload = parse(s(&h.requests.lock().unwrap()[0]["messages"][1]["content"])).unwrap();
        assert!(matches_summary_prompt(&selection["selection"], &payload));
        assert!(payload.get("category").is_none());
        assert_eq!(payload["messages"][0]["index"], 0);
        assert_eq!(items(&payload["messages"]).len(), 1);
        let account = v.active_key().unwrap();
        assert!(v.memories(&account).unwrap().is_empty());
        let notes = v.proposals(&account, None).unwrap();
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0]["category"], "knowledge");
        assert_eq!(notes[0]["kind"], "fact");
        assert_eq!(notes[0]["scope"], "chat");
        assert_eq!(notes[0]["allowedChatIds"], json!([GROUP]));
        for key in ["problem", "conditions", "action", "result"] {
            assert!(s(&notes[0]["text"]).contains(s(&answer_body[key])));
        }
        assert_eq!(notes[0]["pending"], true);
        assert_eq!(notes[0]["source"]["messageIds"], json!(["om_source"]));
        call(
            &mut v,
            "memory.manage",
            json!({"action":"confirm","memoryId":notes[0]["memoryId"],
            "text":"我习惯报销前检查草稿占用。","category":"preference","scope":"chat","allowedChatIds":[GROUP]}),
        );
        let saved = v.memories(&account).unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0]["category"], "preference");
        assert_eq!(saved[0]["kind"], "owner_preference");
        assert_eq!(saved[0]["allowedChatIds"], json!([GROUP]));
        assert!(v.proposals(&account, None).unwrap().is_empty());
        assert_eq!((h.count(), h.writes()), (1, 0));
    }
}

#[test]
fn conversation_summary_rejects_caller_imposed_categories() {
    let (_dir, h, mut v) = setup();
    h.feed(&mut v, incoming(GROUP, "om_source", "对方的偏好"));
    let page = call(
        &mut v,
        "data.messages",
        json!({"chatId":GROUP,"summary":{"mode":"topic"}}),
    );
    let req = chosen(&page, &[0]);
    let data = v.conversation_payload(&req["selection"]).unwrap();
    assert!(matches_summary_prompt(&req["selection"], &data));
    for category in [
        "auto",
        "experience",
        "habit",
        "style",
        "preference",
        "knowledge",
    ] {
        let mut bad = req.clone();
        bad["selection"]["category"] = json!(category);
        let injected = merged(data.clone(), &json!({"category":category}));
        assert!(!matches_summary_prompt(&req["selection"], &injected));
        assert!(!matches_summary_prompt(&bad["selection"], &data));
        assert!(!matches_summary_prompt(&bad["selection"], &injected));
        assert!(v.conversation_payload(&bad["selection"]).is_err());
        assert_eq!(request(&mut v, "agent.learnNow", bad)["ok"], false);
    }
    assert_eq!((h.count(), h.writes()), (0, 0));
}

#[test]
fn conversation_summary_rejects_invalid_knowledge_cases_and_nested_categories() {
    for reply in [
        json!({"problem":"一次处理","rule":"变成规则","action":"处理","result":"结果"}),
        json!({"problem":"问题","conditions":"条件","action":"做法","result":"结果","category":"preference"}),
        json!({"rule":"规则","conditions":"条件","exceptions":"例外","evidence":"依据"}),
        json!({"problem":"问题","cause":"原因","action":"行动","result":"结果"}),
        json!({"problem":"问题","conditions":"条件","action":"做法\n结果　已验证","result":"未说明"}),
        json!({"problem":"问题","conditions":"条件","action":"做法","result":""}),
    ] {
        let (_dir, h, mut v) = setup();
        h.feed(&mut v, incoming(GROUP, "om_source", "原文"));
        let page = call(
            &mut v,
            "data.messages",
            json!({"chatId":GROUP,"summary":{"mode":"topic"}}),
        );
        let selection = chosen(&page, &[0]);
        h.push(knowledge_summary(&reply, &[0]));
        call(&mut v, "agent.learnNow", selection);
        v.agent_tick().unwrap();
        let state = v.agent_snapshot().unwrap();
        let result = &state["learning"]["conversation"];
        assert_eq!(result["status"], "waiting_owner", "{reply}");
        assert_eq!(
            result["reason"],
            "模型未返回可核对的记忆建议，请调整选择后重试。"
        );
        assert_eq!(result["proposals"], json!([]));
        assert_eq!(state["learning"]["running"], false);
        let account = v.active_key().unwrap();
        assert!(v.memories(&account).unwrap().is_empty());
        assert!(v.proposals(&account, None).unwrap().is_empty());
        assert_eq!((h.count(), h.writes()), (1, 0));
    }
}
