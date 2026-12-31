//! Direct owner replies, private edit review and explicitly confirmed memory.
//! Use the same public request/worker boundary as the production inbox.
use super::*;
#[path = "learning_experience_tests.rs"]
mod experience_tests;
#[path = "learning_knowledge_tests.rs"]
mod knowledge_tests;
#[path = "learning_image_tests.rs"]
mod learning_image_tests;
#[path = "learning_migration_tests.rs"]
mod migration_tests;
#[path = "learning_organization_tests.rs"]
mod organization_tests;
#[path = "learning_summary_tests.rs"]
mod summary_tests;

fn config(enabled: bool, scheduled: bool) -> V {
    json!({"enabled":enabled,"scheduled":scheduled,"hour":22,"weekDay":0,"modelFingerprint":enabled.then(fp)})
}
fn enable(v: &mut Service) {
    call(v, "agent.learning", config(true, false));
}
fn mine(id: &str, text: &str) -> V {
    let mut m = incoming(PERSON, id, text);
    m["sender"]["id"] = json!(OWNER);
    m
}
fn sample_texts(v: &mut Service) -> Vec<V> {
    let page = call(v, "memory.list", json!({"section":"samples"}));
    items(&page["samples"])
        .iter()
        .map(|m| m["text"].clone())
        .collect()
}
fn chosen(preview: &V, indices: &[usize]) -> V {
    let samples: Vec<_> = indices
        .iter()
        .map(|i| {
            let m = &preview["messages"][*i];
            json!({"id":m["messageId"],"hash":m["hash"]})
        })
        .collect();
    json!({"modelFingerprint":preview["modelFingerprint"],"selection":{"id":"selected-turn","chatId":preview["chatId"],"grantId":preview["grantId"],"scope":preview["scope"],"samples":samples}})
}
fn knowledge_summary(case: &V, indices: &[usize]) -> V {
    answer(&json!({"notes":[{"category":"knowledge","case":case,"indices":indices}]}).to_string())
}
#[test]
fn manual_takeover_preserves_summary_selection_local_commitments_and_learning() {
    let (_root, h, mut v) = setup();
    enable(&mut v);
    h.push(answer("旧草稿"));
    h.feed(&mut v, incoming(PERSON, "om_ask", "明天有日报吗？"));
    let preview = call(
        &mut v,
        "data.messages",
        json!({"chatId":PERSON,"summary":{"mode":"topic"}}),
    );
    let selection = chosen(&preview, &[0]);
    call(
        &mut v,
        "agent.takeover",
        json!({"chatId":PERSON,"takenOver":true}),
    );
    h.feed(&mut v, mine("om_mine", "我明天整理日报"));
    assert_eq!(h.count(), 1);
    h.push(extraction_tests::daily(2));
    extraction_tests::flush(&mut v, &h);
    assert_eq!(h.count(), 2);
    let work = call(&mut v, "tasks.work", json!({}));
    assert_eq!(work["tasks"][0]["title"], "整理日报");
    assert_eq!(sample_texts(&mut v), [json!("我明天整理日报")]);
    h.push(knowledge_summary(
        &json!({"problem":"日报未完成","conditions":"尚未整理","action":"核对时间","result":"等待确认"}),
        &[0],
    ));
    call(&mut v, "agent.learnNow", selection);
    v.agent_tick().unwrap();
    assert_eq!(
        v.agent_snapshot().unwrap()["learning"]["conversation"]["status"],
        "completed"
    );
    assert_eq!(v.learning_view().unwrap()["ready"], 1);
    call(&mut v, "agent.learning", config(true, true));
    h.push(answer(r#"{"notes":[]}"#));
    h.advance(DAY + HOUR);
    v.agent_tick().unwrap();
    assert_eq!(v.learning_view().unwrap()["ready"], 0);
    h.feed(&mut v, incoming(PERSON, "om_next", "新的私聊"));
    assert_eq!(
        v.policy(&v.active_key().unwrap(), PERSON).unwrap()["takenOver"],
        true
    );
    assert!(items(&v.agent_snapshot().unwrap()["approvals"]).is_empty());
    assert_eq!((h.count(), h.writes()), (4, 0)); // includes the default task recognition
}

#[test]
fn conversation_summary_is_scoped_editable_and_leaves_other_work_untouched() {
    let (_root, h, mut v) = setup();
    h.push(answer("待审核的回复"));
    h.feed(&mut v, incoming(PERSON, "om_pending", "能处理一下吗？"));
    let original = approval(&v);
    let direct = call(
        &mut v,
        "data.messages",
        json!({"chatId":PERSON,"summary":{"mode":"topic"}}),
    );
    assert_eq!(direct["total"], 1);
    h.feed(&mut v, incoming(GROUP, "om_one", "重启后任务队列卡住"));
    let start = h.now();
    h.feed(&mut v, incoming(GROUP, "om_private", "跳过的无关消息"));
    h.feed(&mut v, incoming(GROUP, "om_two", "修复了重复锁，已恢复。"));
    let range = call(
        &mut v,
        "data.messages",
        json!({"chatId":GROUP,"summary":{"mode":"range","fromMs":start,"toMs":h.now()}}),
    );
    assert_eq!(range["total"], 2);
    let page = call(
        &mut v,
        "data.messages",
        json!({"chatId":GROUP,"summary":{"mode":"context","anchorId":"om_one"}}),
    );
    assert_eq!(page["total"], 3);
    let choice = chosen(&page, &[0, 2]);
    h.feed(&mut v, incoming(GROUP, "om_late", "后来才到的消息"));
    h.push(knowledge_summary(
        &json!({"problem":"任务卡住","conditions":"重复锁","action":"修复锁","result":"恢复"}),
        &[0, 1],
    ));
    call(&mut v, "agent.learnNow", choice.clone());
    v.agent_tick().unwrap();
    assert_eq!(h.count(), 2);
    let messages = h.requests.lock().unwrap().last().unwrap()["messages"].clone();
    let instruction = s(&messages[0]["content"]);
    assert!(instruction.contains("knowledge（知识库）"));
    assert!(instruction.contains("preference（个人偏好）"));
    assert!(instruction.contains("本人") && instruction.contains("indices"));
    let query = messages[1]["content"].clone();
    let data = parse(s(&query)).unwrap();
    assert!(matches_summary_prompt(&choice["selection"], &data));
    assert_eq!(data, json!({"messages":data["messages"]}));
    for (i, row) in items(&data["messages"]).iter().enumerate() {
        assert_eq!(
            row,
            &json!({"index":i,"speaker":row["speaker"],"time":row["time"],"text":row["text"]})
        );
    }
    assert!(s(&query).contains("卡住") && s(&query).contains("重复锁"));
    for forbidden in [
        PEER,
        PERSON,
        GROUP,
        "om_one",
        "无关消息",
        "后来才到",
        "能处理",
        "待审核",
    ] {
        assert!(!s(&query).contains(forbidden));
    }
    let snapshot = v.snapshot().unwrap();
    let cfg = &snapshot["agent"]["learning"];
    assert_eq!(cfg["conversation"]["status"], "completed", "{cfg}");
    assert_eq!(cfg["enabled"], false);
    assert_eq!(cfg["ready"], 0);
    assert_eq!(snapshot["data"]["memoryCount"], 0);
    let proposals = &cfg["conversation"]["proposals"];
    let id = &proposals[0]["memoryId"];
    assert_eq!(
        proposals,
        &json!([{"memoryId":id,"category":"knowledge","indices":[0,1]}])
    );
    let proposal = call(
        &mut v,
        "memory.list",
        json!({"section":"proposal","memoryId":id}),
    );
    assert_eq!(proposal["category"], "knowledge");
    assert_eq!(
        proposal["source"]["messageIds"],
        json!(["om_one", "om_two"])
    );
    assert_eq!(proposal["allowedChatIds"], json!([GROUP]));
    let source = call(
        &mut v,
        "memory.list",
        json!({"section":"source","memoryId":id}),
    );
    assert_eq!(items(&source["messages"]).len(), 2, "{source}");
    let saved = call(
        &mut v,
        "memory.manage",
        json!({"action":"confirm","memoryId":id,"text":"队列卡住时先核对重复锁","category":"knowledge","scope":"chat","allowedChatIds":[GROUP]}),
    );
    assert_eq!(
        saved["agent"]["memories"][0]["text"],
        "队列卡住时先核对重复锁"
    );
    assert_eq!(
        saved["agent"]["memories"][0]["allowedChatIds"],
        json!([GROUP])
    );
    assert_eq!(approval(&v)["approvalId"], original["approvalId"]);
    assert_eq!(h.writes(), 0);
}
#[test]
fn conversation_summary_respects_a_chat_opt_out_even_after_regrant() {
    let (_root, h, mut v) = setup();
    let grant = v.grants().unwrap()[0]["grantId"].clone();
    call(
        &mut v,
        "chats.update",
        json!({"chatId":GROUP,"selected":true,"paused":false,"marker":false,
        "decision":"allowed","actions":{},"expiresAtMs":null,"readMode":"inherit","processing":"off"}),
    );
    call(&mut v, "reading.revoke", json!({"grantId":grant}));
    call(
        &mut v,
        "reading.inbox",
        json!({"confirm":true,"drafts":false,"modelFingerprint":null}),
    );
    h.feed(&mut v, incoming(GROUP, "om_blocked", "不应发往模型的内容"));
    let response = request(
        &mut v,
        "data.messages",
        json!({"chatId":GROUP,"summary":{"mode":"topic"}}),
    );
    assert_eq!(response["error"]["kind"], "permission");
    assert_eq!(h.count(), 0);
    assert_eq!(h.writes(), 0);
}
#[test]
fn conversation_summary_read_only_regrant_does_not_require_old_drafts() {
    let (_root, h, mut v) = setup();
    let grant = v.grants().unwrap()[0]["grantId"].clone();
    call(&mut v, "agent.configure", json!({"enabled":false}));
    call(&mut v, "reading.revoke", json!({"grantId":grant}));
    call(
        &mut v,
        "reading.inbox",
        json!({"confirm":true,"drafts":false,"modelFingerprint":null}),
    );
    h.feed(
        &mut v,
        incoming(GROUP, "om_rule", "设备入库前需要登记，借用设备除外。"),
    );
    let page = call(
        &mut v,
        "data.messages",
        json!({"chatId":GROUP,"summary":{"mode":"topic"}}),
    );
    assert_eq!(page["total"], 1);
    let choice = chosen(&page, &[0]);
    h.push(knowledge_summary(&json!({"problem":"设备入库","conditions":"入库前，借用设备除外","action":"群内说明要求登记","result":"未说明"}), &[0]));
    call(&mut v, "agent.learnNow", choice);
    v.agent_tick().unwrap();
    let snapshot = v.agent_snapshot().unwrap();
    assert_eq!(snapshot["enabled"], false);
    assert_eq!(snapshot["learning"]["enabled"], false);
    let result = &snapshot["learning"]["conversation"];
    assert_eq!(result["status"], "completed");
    let note = call(
        &mut v,
        "memory.list",
        json!({"section":"proposal","memoryId":result["proposals"][0]["memoryId"]}),
    );
    assert_eq!(note["category"], "knowledge");
    assert!(s(&note["text"]).contains("借用设备"));
    assert_eq!(note["pending"], true);
    assert_eq!(h.count(), 1);
    assert_eq!(h.writes(), 0);
}
#[test]
fn conversation_summary_excludes_the_previous_grant_even_in_the_same_second() {
    let (_root, h, mut v) = setup();
    h.advance(100);
    h.feed(&mut v, incoming(GROUP, "om_before", "旧授权期间的消息"));
    let summary = json!({"chatId":GROUP,"summary":{"mode":"topic"}});
    let page = call(&mut v, "data.messages", summary.clone());
    assert_eq!(page["total"], 1);
    assert_eq!(
        n(&page["messages"][0]["createTimeMs"]) / 1000,
        h.now() / 1000
    );
    call(&mut v, "reading.revoke", json!({"grantId":page["grantId"]}));
    call(
        &mut v,
        "reading.inbox",
        json!({"confirm":true,"drafts":true,"modelFingerprint":fp()}),
    );
    v.agent_tick().unwrap();
    h.advance(900);
    h.feed(&mut v, incoming(GROUP, "om_after", "新授权期间的消息"));
    let current = call(&mut v, "data.messages", summary);
    assert_ne!(current["grantId"], page["grantId"]);
    assert_eq!(current["total"], 1);
    assert_eq!(current["messages"][0]["messageId"], "om_after");
    let mut changed = chosen(&current, &[0]);
    changed["selection"]["samples"] = chosen(&page, &[0])["selection"]["samples"].clone();
    assert_eq!(request(&mut v, "agent.learnNow", changed)["ok"], false);
    assert_eq!(h.count(), 0);
}
#[test]
fn conversation_summary_rechecks_sources_privacy_and_revocation_before_inference() {
    for revoke in [false, true] {
        let (root, h, mut v) = setup();
        h.feed(&mut v, incoming(GROUP, "om_letter", "要总结的内容"));
        let mut image = incoming(GROUP, "om_picture", "[图片]");
        image["msgType"] = json!("image");
        h.feed(&mut v, image);
        let page = call(
            &mut v,
            "data.messages",
            json!({"chatId":GROUP,"summary":{"mode":"topic"}}),
        );
        assert_eq!(page["total"], 1);
        let valid = chosen(&page, &[0]);
        for key in ["chatId", "category", "grantId", "scope"] {
            let mut bad = valid.clone();
            bad["selection"][key] = match key {
                "chatId" => json!(PERSON),
                "scope" => json!(fp()),
                _ => json!("preference"),
            };
            assert_eq!(request(&mut v, "agent.learnNow", bad)["ok"], false);
        }
        for bad in [
            chosen(&page, &[]),
            chosen(&page, &[0, 0]),
            merged(valid.clone(), &json!({"confirmation":fp()})),
        ] {
            assert_eq!(request(&mut v, "agent.learnNow", bad)["ok"], false);
        }
        let mut changed = valid.clone();
        changed["selection"]["samples"][0]["hash"] = json!(fp());
        assert_eq!(request(&mut v, "agent.learnNow", changed)["ok"], false);
        call(&mut v, "agent.learnNow", valid);
        if revoke {
            call(&mut v, "reading.revoke", json!({"grantId":page["grantId"]}));
        } else {
            let db = message_db(&root, &v);
            assert_eq!(db.execute("UPDATE messages SET message_json=json_set(message_json,'$.deleted',json('true')) WHERE message_id='om_letter'",[]).unwrap(),1);
        }
        let _ = v.agent_tick();
        assert_eq!(h.count(), 0);
        assert_eq!(v.snapshot().unwrap()["data"]["proposalCount"], 0);
        assert_eq!(h.writes(), 0);
    }
}
fn next(v: &mut Service, h: &Mock, body: &str) {
    h.push(answer(body));
    call(v, "agent.learnNow", json!({"modelFingerprint":fp()}));
    v.agent_tick().unwrap()
}

fn contextual_learning_reply(v: &mut Service, h: &Mock, question: &str, reply: &str) {
    enable(v);
    h.push(answer("未发送的草稿"));
    h.feed(v, incoming(PERSON, "om_question", question));
    let mut owner = mine("om_owner", reply);
    owner["parentId"] = json!("om_question");
    h.feed(v, owner);
    h.expect_extraction();
    extraction_tests::flush(v, h);
    assert_eq!(sample_texts(v), [json!(reply)]);
}

#[test]
fn immediate_and_scheduled_learning_review_both_categories_from_one_reply_independently() {
    let question = "报销提交前要核对什么？";
    let rule = "报销提交前要核对发票占用。";
    let preference = "我习惯先给结论，再列步骤。";
    let reply = format!("{rule}{preference}");
    let notes = [("knowledge", rule), ("preference", preference)].map(
        |(category, text)| json!({"category":category,"text":text,"indices":[0],"conflict":false}),
    );
    let response = json!({"notes":notes}).to_string();
    for (scheduled, keep) in [(false, "knowledge"), (true, "preference")] {
        let (_dir, h, mut v) = setup();
        let account = v.active_key().unwrap();
        contextual_learning_reply(&mut v, &h, question, &reply);
        let before = h.count();
        if scheduled {
            call(&mut v, "agent.learning", config(true, true));
            h.advance(DAY + HOUR);
            h.push(answer(&response));
            v.agent_tick().unwrap();
        } else {
            next(&mut v, &h, &response);
        }
        let messages = h.requests.lock().unwrap()[before]["messages"].clone();
        let instruction = s(&messages[0]["content"]);
        assert!(instruction.contains("同一条样本可以同时提炼知识库和个人偏好"));
        assert!(instruction.contains("每批两类合计最多六条"));
        let samples = parse(s(&messages[1]["content"])).unwrap();
        assert_eq!(items(&samples).len(), 1);
        assert_eq!(samples[0]["index"], 0);
        assert_eq!(samples[0]["incoming"], question);
        assert_eq!(samples[0]["actual"], reply);
        assert_eq!(v.learning_view().unwrap()["last"]["count"], 1);
        assert!(sample_texts(&mut v).is_empty());
        let proposals = v.proposals(&account, None).unwrap();
        assert_eq!(proposals.len(), 2);
        assert_ne!(proposals[0]["memoryId"], proposals[1]["memoryId"]);
        assert!(v.memories(&account).unwrap().is_empty());
        for note in &proposals {
            let expected = notes
                .iter()
                .find(|n| n["category"] == note["category"])
                .unwrap();
            assert_eq!(note["text"], expected["text"]);
            assert_eq!(note["pending"], true);
            assert_eq!(note["scope"], "chat");
            assert_eq!(note["allowedChatIds"], json!([PERSON]));
            assert_eq!(note["source"]["messageIds"], json!(["om_owner"]));
            let source = call(
                &mut v,
                "memory.list",
                json!({"section":"source","memoryId":note["memoryId"]}),
            );
            assert_eq!(source["messages"][0]["text"], question);
            assert_eq!(source["messages"][1]["text"], reply);
        }
        let confirmed = proposals.iter().find(|m| m["category"] == keep).unwrap();
        let dismissed = proposals.iter().find(|m| m["category"] != keep).unwrap();
        call(
            &mut v,
            "memory.manage",
            json!({"action":"confirm","memoryId":confirmed["memoryId"]}),
        );
        assert_eq!(v.proposals(&account, None).unwrap(), [dismissed.clone()]);
        call(
            &mut v,
            "memory.manage",
            json!({"action":"dismiss","memoryId":dismissed["memoryId"]}),
        );
        assert!(v.proposals(&account, None).unwrap().is_empty());
        let saved = v.memories(&account).unwrap();
        assert_eq!(saved.len(), 1);
        let mut expected_source = confirmed["source"].clone();
        let citations = expected_source
            .as_object_mut()
            .unwrap()
            .remove("citations")
            .unwrap();
        assert_eq!(citations[0]["ref"], "om_owner");
        assert!(citations[0]["hash"].is_string());
        assert_eq!(saved[0]["source"], expected_source);
        for field in ["memoryId", "category", "scope", "allowedChatIds"] {
            assert_eq!(saved[0][field], confirmed[field]);
        }
        assert_eq!((h.count(), h.writes()), (before + 1, 0));
    }
}

#[test]
fn learning_counts_both_categories_towards_the_same_six_note_limit() {
    let (_dir, h, mut v) = setup();
    let account = v.active_key().unwrap();
    let rules = ["核对发票", "检查金额", "登记主体", "复核税率"];
    let preferences = ["先给结论", "分条列出", "措辞简短"];
    let mut notes = vec![];
    for (category, texts) in [
        ("knowledge", rules.as_slice()),
        ("preference", preferences.as_slice()),
    ] {
        for text in texts {
            notes.push(json!({"category":category,"text":text,"indices":[0],"conflict":false}));
        }
    }
    let reply = format!(
        "报销前须{}。我习惯{}。",
        rules.join("、"),
        preferences.join("、")
    );
    contextual_learning_reply(&mut v, &h, "报销该怎么处理？", &reply);
    next(&mut v, &h, &json!({"notes":notes}).to_string());
    assert!(s(&v.agent_snapshot().unwrap()["learning"]["error"]).contains("超过 6 条"));
    assert!(v.proposals(&account, None).unwrap().is_empty());
    assert_eq!(sample_texts(&mut v), [json!(reply)]);
    next(&mut v, &h, &json!({"notes":&notes[..6]}).to_string());
    assert_eq!(v.proposals(&account, None).unwrap().len(), 6);
    assert!(sample_texts(&mut v).is_empty());
    assert_eq!(h.writes(), 0);
}

#[test]
fn retention_keeps_one_link_to_a_selected_cached_quote_only_until_review() {
    for action in ["dismiss", "confirm"] {
        let (dir, h, mut v) = setup();
        let parent = merged(
            incoming(GROUP, "om_cached", "导入前核对业务主体"),
            &json!({"createTimeMs":h.now()+1000}),
        );
        h.direct_reads
            .lock()
            .unwrap()
            .insert("om_cached".into(), ok(json!({"message":parent})));
        let links: &[&str] = if action == "dismiss" {
            &["om_link"]
        } else {
            &["om_link", "om_another", "om_recalled"]
        };
        for &id in links {
            h.feed(
                &mut v,
                merged(
                    incoming(GROUP, id, "不要发送这条回复"),
                    &json!({"parentId":"om_cached","deleted":id=="om_recalled"}),
                ),
            );
        }
        let page = call(
            &mut v,
            "data.messages",
            json!({"chatId":GROUP,"summary":{"mode":"search","query":"业务主体"}}),
        );
        assert_eq!(page["messages"][0]["messageId"], "om_cached");
        let selection = chosen(&page, &[0]);
        h.push(knowledge_summary(&json!({"problem":"核对业务主体","conditions":"导入前","action":"按原文核对","result":"未说明"}), &[0]));
        call(&mut v, "agent.learnNow", selection);
        v.agent_tick().unwrap();
        let req = h.requests.lock().unwrap()[0].clone();
        let data = parse(s(&req["messages"][1]["content"])).unwrap();
        assert_eq!(items(&data["messages"]).len(), 1);
        assert_eq!(data["messages"][0]["text"], parent["text"]);
        assert!(!req.to_string().contains("不要发送这条回复"));
        let note = &v.proposals(&v.active_key().unwrap(), None).unwrap()[0];
        assert_eq!(note["source"]["messageIds"], json!(["om_cached"]));
        let id = &note["memoryId"];
        h.advance(8 * DAY);
        v.retention_tick().unwrap();
        let review = call(
            &mut v,
            "memory.list",
            json!({"section":"source","memoryId":id}),
        );
        assert_eq!(items(&review["messages"]).len(), 1, "{review}");
        assert_eq!(review["messages"][0]["text"], parent["text"]);
        assert_eq!(v.list_messages(GROUP, None).unwrap().len(), 1);
        call(
            &mut v,
            "memory.manage",
            json!({"action":action,"memoryId":id}),
        );
        h.advance(HOUR);
        v.retention_tick().unwrap();
        assert!(v.list_messages(GROUP, None).unwrap().is_empty());
        assert!(
            !message_db(&dir, &v)
                .exists("SELECT 1 FROM message_quotes", [])
                .unwrap()
        );
        assert_eq!((h.count(), h.writes()), (1, 0));
    }
}

#[test]
fn retention_keeps_both_sides_until_learning_and_review_finish() {
    for edit in [false, true] {
        let (dir, h, mut v) = setup();
        enable(&mut v);
        h.push(answer("旧草稿"));
        h.feed(&mut v, incoming(PERSON, "om_ask", "计划什么时候交付？"));
        if edit {
            let a = approval(&v);
            call(
                &mut v,
                "approvals.decide",
                json!({"approvalId":a["approvalId"],"decision":"approve","review":true,"replyText":"先确认实际范围。"}),
            );
            v.agent_tick().unwrap();
            let echo = h.sent.lock().unwrap()[0].clone();
            h.expect_extraction();
            h.feed(&mut v, echo);
        } else {
            h.feed(&mut v, mine("om_owner", "先确认实际范围。"));
            h.expect_extraction();
            extraction_tests::flush(&mut v, &h);
        }
        h.advance(8 * DAY);
        v.retention_tick().unwrap();
        assert_eq!(sample_texts(&mut v), [json!("先确认实际范围。")]);
        assert_eq!(v.list_messages(PERSON, None).unwrap().len(), 2);
        next(
            &mut v,
            &h,
            r#"{"notes":[{"category":"knowledge","text":"核对范围","indices":[0],"conflict":false}]}"#,
        );
        assert_eq!(v.learning_view().unwrap()["ready"], 0);
        let id = v.proposals(&v.active_key().unwrap(), None).unwrap()[0]["memoryId"].clone();
        drop(v);
        let mut v = restore(&dir, &h);
        v.retention_tick().unwrap();
        let source = call(
            &mut v,
            "memory.list",
            json!({"section":"source","memoryId":id}),
        );
        assert_eq!(source["messages"][0]["text"], "计划什么时候交付？");
        assert_eq!(source["messages"][1]["text"], "先确认实际范围。");
        call(
            &mut v,
            "memory.manage",
            json!({"action":"confirm","memoryId":id,"text":"核对范围","category":"knowledge","scope":"chat","allowedChatIds":[PERSON]}),
        );
        h.advance(HOUR);
        v.retention_tick().unwrap();
        assert!(v.list_messages(PERSON, None).unwrap().is_empty());
        assert_eq!(
            v.agent_snapshot().unwrap()["memories"][0]["text"],
            "核对范围"
        );
        assert!(!v.db.exists("SELECT 1 FROM agent_samples", []).unwrap());
        assert!(!v.db.exists("SELECT 1 FROM agent_approvals", []).unwrap());
        if edit {
            let db = message_db(&dir, &v);
            assert!(!v.db.exists("SELECT 1 FROM agent_operations WHERE json_type(arguments_json,'$.text') IS NOT NULL",[]).unwrap());
            assert!(
                db.exists(
                    "SELECT 1 FROM operations WHERE status='verified'
                AND json_extract(operation_json,'$.bodyDeleted')=1
                AND json_extract(operation_json,'$.text') IS NULL
                AND json_extract(operation_json,'$.authorization.text') IS NULL
                AND length(json_extract(operation_json,'$.contentSha256'))=64",
                    []
                )
                .unwrap()
            );
        }
        assert_eq!(h.writes(), usize::from(edit));
    }
}
fn note(v: &Service, text: &str, category: &str, ids: &[&str]) -> V {
    json!({"accountKey":v.active_key().unwrap(),"chatId":PERSON,"text":text,"category":category,"source":{"type":"scheduled","messageIds":ids}})
}

#[test]
fn idle_inbox_progress_does_not_invalidate_pending_owner_actions() {
    for (method, params) in [
        ("memory.organize", json!({})),
        (
            "preferences.save",
            json!({"appearance":"dark","defaultMarker":true}),
        ),
        ("agent.configure", json!({"enabled":false})),
        (
            "memory.manage",
            json!({"action":"confirm","memoryId":"p","scope":"chat","allowedChatIds":[PERSON]}),
        ),
    ] {
        let (_dir, h, mut v) = setup();
        let proposal = merged(
            note(&v, "简短回答", "preference", &["om_one"]),
            &json!({"memoryId":"p","pending":true,"updatedAtMs":NOW}),
        );
        v.save_proposal(&proposal).unwrap();
        let view = v.snapshot().unwrap();
        let params = if method == "memory.organize" {
            organization_params(&v)
        } else {
            params
        };
        let request = json!({"requestId":v.id(),"method":method,"params":params,
            "expectedRevision":view["revision"]});
        let grant = s(&view["readGrants"][0]["grantId"]);
        h.advance(31_000);
        v.read_window(grant, PERSON).unwrap();
        assert!(v.revision().unwrap() > n(&view["revision"]));
        let reply = v.handle(&request, false);
        assert_eq!(reply["ok"], true, "{method}: {}", reply["error"]);
        assert_eq!(v.handle(&request, false)["duplicate"], true);
        if method == "memory.manage" {
            assert_eq!(reply["data"]["data"]["proposalCount"], 0);
            assert_eq!(reply["data"]["data"]["memoryCount"], 1);
            assert_eq!(reply["data"]["agent"]["memories"][0]["text"], "简短回答");
        }
        assert_eq!(h.writes(), 0);
    }
}

#[test]
fn memory_scope_survives_idle_collection_with_one_receipt_per_click() {
    let (_root, h, mut v) = setup();
    let saved = call(
        &mut v,
        "memory.save",
        json!({"chatId":PERSON,"category":"preference","text":"先说结论","expiresAtMs":null,"allowedChatIds":[PERSON]}),
    );
    let id = &saved["agent"]["memories"][0]["memoryId"];
    let grant = s(&saved["readGrants"][0]["grantId"]);
    for (action, scope, disabled) in [
        ("global", "global", false),
        ("chat", "chat", false),
        ("disable", "chat", true),
        ("enable", "chat", false),
    ] {
        let shown = v.snapshot().unwrap();
        let r = json!({"requestId":v.id(),"method":"memory.manage","expectedRevision":shown["revision"],
            "params":{"action":action,"memoryId":id,"memoryVersion":shown["data"]["memoryVersion"]}});
        for _ in 0..2 {
            h.advance(31_000);
            v.read_window(grant, PERSON).unwrap();
        }
        assert!(v.revision().unwrap() > n(&shown["revision"]));
        let result = v.handle(&r, false);
        assert_eq!(result["ok"], true, "{action}: {}", result["error"]);
        let stored = &result["data"]["agent"]["memories"][0];
        assert_eq!(stored["scope"], scope);
        assert_eq!(stored["allowedChatIds"], json!([PERSON]));
        assert_eq!(yes(&stored["disabled"]), disabled);
        let after = v.revision().unwrap();
        assert_eq!(v.handle(&r, false)["duplicate"], true);
        assert_eq!(v.revision().unwrap(), after);
    }
    assert_eq!((h.count(), h.writes()), (0, 0));
}

#[test]
fn diagnostic_retry_merges_a_refused_memory_click_without_duplicating_the_write() {
    let (_dir, _h, mut v) = setup();
    let saved = call(
        &mut v,
        "memory.save",
        json!({"chatId":PERSON,"category":"preference","text":"仅测试的记忆内容","expiresAtMs":null,"allowedChatIds":[PERSON]}),
    );
    let id = &saved["agent"]["memories"][0]["memoryId"];
    let mut r = json!({"requestId":"initial","method":"memory.manage","params":{"action":"global","memoryVersion":"old","memoryId":id},"expectedRevision":v.revision().unwrap()});
    assert_eq!(v.handle(&r, false)["error"]["code"], "memory_changed");
    let first = call(&mut v, "diagnostics.list", json!({}));
    let preview = items(&first["records"])
        .iter()
        .find(|e| e["code"] == "memory_changed")
        .unwrap();
    r["params"]["memoryVersion"] = saved["data"]["memoryVersion"].clone();
    r["requestId"] = json!("initial.retry");
    assert_eq!(v.handle(&r, false)["ok"], true);
    assert_eq!(v.handle(&r, false)["duplicate"], true);
    let logs = call(&mut v, "diagnostics.list", json!({}));
    let matched: Vec<_> = items(&logs["records"])
        .iter()
        .filter(|e| e["task"] == "更新记忆")
        .collect();
    assert_eq!(matched.len(), 1);
    assert_eq!(matched[0]["code"], "recovered");
    assert_ne!(matched[0]["id"], preview["id"]);
    assert!(
        v.diagnostics_handle(
            "diagnostics.export",
            &json!({"id":preview["id"],"confirm":true})
        )
        .is_err()
    );
    let summary = s(&matched[0]["summary"]);
    assert!(summary.contains("在全部会话中使用"));
    assert!(summary.contains("memory_changed") && summary.contains("自动重试  1 次"));
    assert!(!logs.to_string().contains("仅测试的记忆内容"));
    assert!(!logs.to_string().contains(s(id)));
    assert!(!logs.to_string().contains(PERSON));
}
#[test]
fn saved_memory_version_fails_closed_before_claim_even_if_the_caller_has_a_new_revision() {
    let (_root, h, mut v) = setup();
    let first = call(
        &mut v,
        "memory.save",
        json!({"chatId":PERSON,"category":"preference",
        "text":"仅在本群使用","expiresAtMs":null,"allowedChatIds":[PERSON]}),
    );
    let id = &first["agent"]["memories"][0]["memoryId"];
    let stale =
        json!({"memoryId":id,"action":"global","memoryVersion":first["data"]["memoryVersion"]});
    let changed = call(
        &mut v,
        "memory.save",
        json!({"memoryId":id,"chatId":PERSON,"category":"preference",
        "text":"更新后的内容","expiresAtMs":null,"allowedChatIds":[]}),
    );
    let rev = changed["revision"].clone();
    let r =
        json!({"requestId":v.id(),"method":"memory.manage","params":stale,"expectedRevision":rev});
    let result = v.handle(&r, false);
    assert_eq!(result["error"]["code"], "memory_changed");
    assert_eq!(result["revision"], rev);
    assert!(
        !v.db
            .exists(
                "SELECT 1 FROM requests WHERE request_id=?",
                [s(&r["requestId"])]
            )
            .unwrap()
    );
    for action in ["dismiss", "confirm"] {
        let invalid = request(
            &mut v,
            "memory.manage",
            merged(stale.clone(), &json!({"action":action})),
        );
        assert_eq!(invalid["error"]["kind"], "validation");
        assert!(invalid["error"].get("code").is_none());
    }
    let mut denied = r.clone();
    denied["params"]["memoryVersion"] = changed["data"]["memoryVersion"].clone();
    denied["params"]["memoryId"] = json!("missing");
    let result = v.handle(&denied, false);
    assert_eq!(result["error"]["kind"], "permission");
    assert!(result["error"].get("code").is_none());
    let replay = v.handle(&r, false);
    assert_eq!(replay["error"]["kind"], "conflict");
    assert!(replay["error"].get("code").is_none());
    assert_eq!(
        v.snapshot().unwrap()["agent"]["memories"][0]["scope"],
        "chat"
    );
    assert_eq!((h.count(), h.writes()), (0, 0));
}

#[test]
fn stale_approvals_grants_and_resumptions_are_not_rebased_on_inbox_progress() {
    let (_dir, h, mut v) = setup();
    let view = v.snapshot().unwrap();
    h.advance(31_000);
    v.read_window(s(&view["readGrants"][0]["grantId"]), PERSON)
        .unwrap();
    let now = v.revision().unwrap();
    let seen = n(&view["revision"]);
    assert!(now > seen);
    for (method, params, expected) in [
        ("approvals.decide", json!({}), seen),
        ("reading.grant", json!({}), seen),
        ("chats.update", json!({"decision":"allowed"}), seen),
        ("agent.configure", json!({"enabled":true}), seen),
        ("agent.focusManage", json!({"action":"retry"}), seen),
        ("tasks.control", json!({"action":"resume"}), seen),
        ("runtime.pause", json!({"paused":false}), seen),
        ("agent.policy.save", json!({}), seen),
        ("memory.manage", json!({"action":"enable"}), seen),
        ("memory.delete", json!({}), seen),
        ("data.eraseAll", json!({}), seen),
        ("native.bump", json!({}), seen),
        ("preferences.save", json!({}), seen - 1),
        ("preferences.save", json!({}), now + 1),
    ] {
        let request =
            json!({"requestId":v.id(),"method":method,"params":params,"expectedRevision":expected});
        let reply = v.handle(&request, method == "native.bump");
        assert_eq!(reply["error"]["kind"], "conflict", "{method}: {reply}");
        assert_eq!(v.revision().unwrap(), now);
    }
}

#[test]
fn stale_memory_deletion_is_unclaimed_and_a_fresh_confirmation_survives_restart() {
    let (dir, h, mut v) = setup();
    call(
        &mut v,
        "memory.save",
        json!({"chatId":PERSON,"category":"knowledge","text":"测试会话的交付时间","expiresAtMs":null,"allowedChatIds":[PERSON]}),
    );
    let shown = v.snapshot().unwrap();
    let id = &shown["agent"]["memories"][0]["memoryId"];
    let mut deletion = json!({"requestId":v.id(),"method":"memory.delete",
        "params":{"memoryId":id},"expectedRevision":shown["revision"]});
    h.advance(31_000);
    v.read_window(s(&shown["readGrants"][0]["grantId"]), PERSON)
        .unwrap();
    let stale = v.handle(&deletion, false);
    assert_eq!(stale["error"]["kind"], "conflict");
    assert_eq!(stale["error"]["message"], "状态已变化，请刷新后再确认。");
    assert!(
        !v.db
            .exists(
                "SELECT 1 FROM requests WHERE request_id=?",
                [s(&deletion["requestId"])]
            )
            .unwrap()
    );

    let fresh = v.snapshot().unwrap();
    assert_eq!(fresh["revision"], stale["revision"]);
    assert_eq!(
        fresh["data"]["memoryVersion"],
        shown["data"]["memoryVersion"]
    );
    assert_eq!(fresh["agent"]["memories"], shown["agent"]["memories"]);
    deletion["requestId"] = json!(v.id());
    deletion["expectedRevision"] = fresh["revision"].clone();
    let result = v.handle(&deletion, false);
    assert_eq!(result["ok"], true, "{result}");
    assert_eq!(result["data"]["data"]["memoryCount"], 0);
    assert_ne!(
        result["data"]["data"]["memoryVersion"],
        fresh["data"]["memoryVersion"]
    );
    drop(v);

    let mut v = restore(&dir, &h);
    assert!(
        v.db.exists(
            "SELECT 1 FROM agent_memories WHERE memory_id=? AND deleted=1 AND memory_json='{}'",
            [s(id)]
        )
        .unwrap()
    );
    assert_eq!(v.snapshot().unwrap()["agent"]["memories"], json!([]));
    assert_eq!(call(&mut v, "memory.list", json!({}))["total"], 0);
}

#[test]
fn proposal_pages_track_content_even_if_count_id_and_timestamp_are_unchanged() {
    let (_dir, h, mut v) = setup();
    let mut proposal = merged(
        note(&v, "简短回答", "preference", &["om_one"]),
        &json!({"memoryId":"p","pending":true,"updatedAtMs":NOW}),
    );
    v.save_proposal(&proposal).unwrap();
    let view = v.snapshot().unwrap();
    let version = &view["data"]["proposalVersion"];
    assert!(version.is_string());
    h.advance(31_000);
    v.read_window(s(&view["readGrants"][0]["grantId"]), PERSON)
        .unwrap();
    assert_eq!(v.snapshot().unwrap()["data"]["proposalVersion"], *version);
    let page = call(&mut v, "memory.list", json!({"section":"proposals"}));
    assert_eq!(page["version"], *version);
    proposal["source"]["messageIds"] = json!(["om_one", "om_new"]);
    v.save_proposal(&proposal).unwrap();
    v.changed().unwrap();
    let updated = v.snapshot().unwrap();
    assert_ne!(updated["data"]["proposalVersion"], *version);
    assert_eq!(updated["data"]["proposalCount"], 1);
    let stale = json!({"requestId":v.id(),"method":"memory.manage",
        "params":{"action":"confirm","memoryId":"p"},"expectedRevision":view["revision"]});
    assert_eq!(v.handle(&stale, false)["error"]["kind"], "conflict");
    assert_eq!(v.snapshot().unwrap()["data"]["memoryCount"], 0);
}

#[test]
fn memory_pages_use_snapshot_order_and_exclude_disabled_proposals_before_paging() {
    let (_dir, _host, mut v) = setup();
    for i in 0..103 {
        let mut item = note(&v, "测试记忆", "knowledge", &[]);
        extend(
            &mut item,
            json!({"memoryId":format!("m{i}"),"trust":"owner"}),
        );
        v.save_memory(&item).unwrap();
        extend(
            &mut item,
            json!({"memoryId":format!("p{i}"),"pending":true,"disabled":i==1}),
        );
        v.save_proposal(&item).unwrap();
    }
    let saved = call(&mut v, "memory.list", json!({"offset":100,"limit":100}));
    assert_eq!(saved["total"], 103);
    assert_eq!(items(&saved["memories"]).len(), 3);
    assert_eq!(saved["memories"][2]["memoryId"], "m0");
    let pending = call(
        &mut v,
        "memory.list",
        json!({"section":"proposals","offset":100,"limit":100}),
    );
    assert_eq!(pending["total"], 102);
    assert_eq!(items(&pending["memories"]).len(), 2);
    assert_eq!(pending["memories"][0]["memoryId"], "p101");
}

#[test]
fn migration_rescreens_legacy_candidates_and_splits_previously_implicit_reviews_once() {
    let (dir, h, mut v) = setup();
    enable(&mut v);
    let a = v.active_key().unwrap();
    for key in ["old", "read", "discarded", "echo"] {
        if key != "old" {
            h.expect_extraction();
        }
        h.feed(&mut v, mine(&format!("om_{key}"), key))
    }
    v.db.execute_batch("UPDATE agent_samples SET status=CASE ref WHEN 'om_read' THEN 'processed' WHEN 'om_discarded' THEN 'discarded' ELSE 'candidate' END;").unwrap();
    v.db.execute("INSERT INTO agent_operations VALUES('old','t',?,?,'auto:1','messages_reply','hash','{}','verified','{\"data\":{\"platformMessageId\":\"om_echo\"}}','p',1,?,?)",params![a,PERSON,NOW,NOW]).unwrap();
    let owner = json!({"accountKey":a,"chatId":PERSON,"memoryId":"owner","kind":"fact","trust":"owner","text":"由本人确认","allowedChatIds":[PERSON],"expiresAtMs":null,"source":{"type":"owner","messageIds":[]},"createdAtMs":NOW,"updatedAtMs":NOW});
    v.save_memory(&owner).unwrap();
    let old = merged(
        owner.clone(),
        &json!({"memoryId":"legacy","trust":"third_party","kind":"owner_preference","pending":false,"text":"表达习惯 · 先讲重点。\n处理经验 · 核实进度。","source":{"type":"reply_review","messageIds":["om_1"]}}),
    );
    v.db.execute(
        "INSERT INTO agent_memories VALUES('legacy',?,?,?,0)",
        params![a, PERSON, old.to_string()],
    )
    .unwrap();
    let cfg = v.learning_config(&a).unwrap();
    v.aset(
        &format!("learning:{a}"),
        &merged(cfg.clone(), &json!({"monthDay":12,"limit":1})),
    )
    .unwrap();
    v.aset(
        &format!("maintenance:{a}"),
        &json!({"weekly":123,"monthly":456}),
    )
    .unwrap();
    let mut previous = None;
    for _ in 0..2 {
        drop(v);
        v = restore(&dir, &h);
        assert_eq!(sample_texts(&mut v), [json!("old")]);
        assert_eq!(v.learning_view().unwrap()["ready"], 1);
        assert!(
            !v.db
                .exists("SELECT 1 FROM agent_samples WHERE status='candidate'", [])
                .unwrap()
        );
        assert_eq!(v.learning_config(&a).unwrap(), cfg);
        assert_eq!(
            v.aget(&format!("maintenance:{a}"), V::Null).unwrap(),
            json!({"weekly":123})
        );
        assert_eq!(
            v.memories(&a).unwrap(),
            [merged(owner.clone(), &json!({"category":"knowledge"}))]
        );
        let notes = v.proposals(&a, None).unwrap();
        assert_eq!(notes.len(), 2);
        assert_eq!(notes[0]["text"], "先讲重点。");
        assert_eq!(notes[0]["category"], "preference");
        assert_eq!(notes[1]["text"], "核实进度。");
        assert_eq!(notes[1]["category"], "knowledge");
        assert!(
            notes
                .iter()
                .all(|x| x["pending"] == true && x["trust"] == "third_party")
        );
        if let Some(prior) = previous {
            assert_eq!(notes, prior)
        }
        previous = Some(notes);
        assert_eq!(h.count(), 3);
    }
    next(&mut v, &h, r#"{"notes":[]}"#);
    assert_eq!(
        parse(s(&h.requests.lock().unwrap()[3]["messages"][1]["content"])).unwrap(),
        json!({"samples":[{"actual":"old","preferenceOnly":true,"index":0}],
               "existing":[{"category":"knowledge","text":"由本人确认"}]})
    );
    assert!(sample_texts(&mut v).is_empty());
    assert_eq!(h.writes(), 0);
}

#[test]
fn pending_send_echo_is_held_until_a_verified_receipt_binds_the_exact_message() {
    let (_dir, h, mut v) = setup();
    enable(&mut v);
    let a = v.active_key().unwrap();
    v.db.execute("INSERT INTO agent_operations VALUES('op','t',?,?,'auto:1','messages_reply','hash',?,'executing',NULL,'p',1,?,?)",params![a,PERSON,json!({"chatId":PERSON,"text":"待核验。"}).to_string(),NOW,NOW]).unwrap();
    h.feed(&mut v, mine("om_maybe", "待核验。\n\n（由 Vesivo 代回复）"));
    h.feed(&mut v, mine("om_mine", "本人直接回复。"));
    for status in ["executing", "unknown", "accepted"] {
        v.finish_operation("op", status, &V::Null).unwrap();
        assert_eq!(sample_texts(&mut v), [json!("本人直接回复。")]);
        assert_eq!(v.learning_view().unwrap()["ready"], 1);
    }
    for receipt in [
        json!({"data":{"platformMessageId":"om_maybe"}}),
        json!({"evidence":{"platformMessageId":"om_maybe"}}),
        json!({"platformMessageId":"om_maybe"}),
    ] {
        v.finish_operation("op", "verified", &receipt).unwrap();
        assert_eq!(sample_texts(&mut v), [json!("本人直接回复。")]);
    }
    v.finish_operation(
        "op",
        "verified",
        &json!({"data":{"platformMessageId":"om_other"}}),
    )
    .unwrap();
    assert_eq!(
        sample_texts(&mut v),
        [json!("待核验。"), json!("本人直接回复。")]
    );
    assert_eq!((h.writes(), h.count()), (0, 0));
}

#[test]
fn pending_source_uses_the_related_turn_and_respects_revocation() {
    let (_dir, h, mut v) = setup();
    enable(&mut v);
    h.push(answer("未发送的草稿。"));
    h.feed(&mut v, incoming(PERSON, "om_ask", "何时交付？"));
    let at = h.now() - 100;
    h.feed(&mut v, mine("om_reply", "先确认范围。"));
    next(
        &mut v,
        &h,
        r#"{"notes":[{"category":"knowledge","text":"先核实范围","indices":[0],"conflict":false}]}"#,
    );
    let page = call(&mut v, "memory.list", json!({"section":"proposals"}));
    let proposal = &page["memories"][0];
    assert!(!page.to_string().contains("何时交付"));
    let query = json!({"section":"source","memoryId":proposal["memoryId"]});
    h.expect_extraction();
    h.feed(&mut v, mine("om_later", "无关的回复"));
    let source = call(&mut v, "memory.list", query.clone());
    assert_eq!(source["updatedAtMs"], proposal["updatedAtMs"]);
    assert_eq!(source["chatId"], PERSON);
    assert_eq!(
        source["messages"],
        json!([
            {"sender":"合成联系人","text":"何时交付？","createTimeMs":at,"truncated":false},
            {"sender":"我","text":"先确认范围。","createTimeMs":at+31000,"truncated":false}
        ])
    );
    let grant = v.grants().unwrap()[0]["grantId"].clone();
    call(&mut v, "reading.revoke", json!({"grantId":grant}));
    let after = call(&mut v, "memory.list", query);
    assert!(items(&after["messages"]).is_empty());
}

#[test]
fn pending_group_source_is_scoped_bounded_and_never_takes_message_ids_from_the_ui() {
    let (_dir, h, mut v) = setup();
    h.feed(&mut v, incoming(GROUP, "om_group", &"中".repeat(650)));
    h.push(answer("初稿。"));
    h.feed(&mut v, incoming(PERSON, "om_private", "来自私聊"));
    let account = v.active_key().unwrap();
    v.learning_propose(&json!({"accountKey":account,"chatId":GROUP,"category":"knowledge","text":"群内约定","source":{"type":"message","messageIds":["om_group","om_private"]}})).unwrap();
    let id = v.proposals(&account, None).unwrap()[0]["memoryId"].clone();
    let query = json!({"section":"source","memoryId":id});
    let source = call(&mut v, "memory.list", query.clone());
    assert_eq!(items(&source["messages"]).len(), 1);
    let line = &source["messages"][0];
    assert_eq!(line["sender"], "合成联系人");
    assert_eq!(line["text"], "中".repeat(600));
    assert_eq!(line["truncated"], true);
    let injected = merged(query.clone(), &json!({"messageIds":["om_private"]}));
    assert_eq!(request(&mut v, "memory.list", injected)["ok"], false);
    call(&mut v, "data.deleteBodies", json!({}));
    assert!(items(&call(&mut v, "memory.list", query)["messages"]).is_empty());
}

#[test]
fn a_group_edit_with_stale_topic_evidence_does_not_block_other_samples_or_snapshots() {
    let (dir, h, mut v) = setup();
    enable(&mut v);
    h.incoming.lock().unwrap().push(merged(
        incoming(GROUP, "om_other", "另一条有效回复。"),
        &json!({"threadId":"omt_other","sender":{"type":"user","id":OWNER},
            "createTimeMs":h.now()+1000}),
    ));
    h.push(answer("今天完成。"));
    h.feed(
        &mut v,
        merged(
            incoming(GROUP, "om_ask", "什么时候？"),
            &json!({"mentionOpenIds":[OWNER]}),
        ),
    );
    let a = approval(&v);
    call(
        &mut v,
        "approvals.decide",
        json!({"approvalId":a["approvalId"],"decision":"approve","review":true,"replyText":"先核实范围。"}),
    );
    v.agent_tick().unwrap();
    assert_eq!(
        sample_texts(&mut v),
        [json!("另一条有效回复。"), json!("先核实范围。")]
    );
    // A regular group message became a thread root after the original send.
    let db = message_db(&dir, &v);
    assert_eq!(
        db.execute(
            "UPDATE messages SET message_json=json_set(message_json,'$.threadId','omt_new')
             WHERE message_id='om_ask'",
            [],
        )
        .unwrap(),
        1
    );
    assert_eq!(v.snapshot().unwrap()["agent"]["learning"]["ready"], 1);
    assert_eq!(sample_texts(&mut v), [json!("另一条有效回复。")]);
    assert_eq!((h.count(), h.writes()), (1, 1));
}

#[test]
fn verified_edit_is_collected_once_and_draft_marker_is_removed() {
    let (dir, h, mut v) = setup();
    enable(&mut v);
    h.push(answer("今天完成。\n\n（由 Vesivo 代回复）"));
    h.feed(&mut v, incoming(PERSON, "om_ask", "什么时候？"));
    let a = approval(&v);
    call(
        &mut v,
        "approvals.decide",
        json!({"approvalId":a["approvalId"],"decision":"approve","review":true,"replyText":"先核实范围。\n\n（由 Vesivo 代回复）"}),
    );
    v.agent_tick().unwrap();
    assert_eq!(h.writes(), 1);
    assert_eq!(sample_texts(&mut v), [json!("先核实范围。")]);
    assert_eq!(h.sent.lock().unwrap()[0]["text"], "先核实范围。");
    h.feed(&mut v, mine("om_sent_0", "先核实范围。"));
    assert_eq!(sample_texts(&mut v), [json!("先核实范围。")]);
    next(
        &mut v,
        &h,
        r#"{"notes":[{"category":"knowledge","text":"先核实范围","indices":[0],"conflict":false}]}"#,
    );
    let id = v.proposals(&v.active_key().unwrap(), None).unwrap()[0]["memoryId"].clone();
    let query = json!({"section":"source","memoryId":id});
    let source = call(&mut v, "memory.list", query.clone());
    assert_eq!(source["messages"][0]["text"], "什么时候？");
    assert_eq!(source["messages"][1]["text"], "先核实范围。");
    assert!(source["messages"][1]["createTimeMs"].is_number());
    assert!(!source.to_string().contains("今天完成"));
    let db = message_db(&dir, &v);
    db.execute(
        "UPDATE messages SET message_json=json_set(message_json,'$.bodyDeleted',json('true'))",
        [],
    )
    .unwrap();
    let cleared = call(&mut v, "memory.list", query);
    assert_eq!(cleared["reason"], "cleared");
    assert_eq!(cleared["messages"], json!([]));
    assert!(!cleared.to_string().contains("先核实范围"));
    assert_eq!(h.count(), 2);
    assert_eq!(
        parse(s(&h.requests.lock().unwrap()[1]["messages"][1]["content"])).unwrap(),
        json!([{"actual":"先核实范围。","draft":"今天完成。","incoming":"什么时候？","index":0}])
    );
    assert_eq!(v.learning_view().unwrap()["ready"], 0);
    assert_eq!(v.learning_view().unwrap()["last"]["count"], 1);
}

#[test]
fn owner_reusing_the_same_short_text_in_a_later_turn_is_not_the_earlier_draft() {
    let (_dir, h, mut v) = setup();
    enable(&mut v);
    h.push(answer("好的"));
    h.feed(&mut v, incoming(PERSON, "om_ask", "确认吗？"));
    let mut reply = mine("om_copy", "好的");
    reply["parentId"] = json!("om_ask");
    h.feed(&mut v, reply);
    assert_eq!(v.learning_view().unwrap()["ready"], 0);
    h.advance(1_810_000);
    h.expect_extraction();
    h.feed(&mut v, mine("om_later", "好的"));
    assert_eq!(sample_texts(&mut v), [json!("好的")]);
    next(
        &mut v,
        &h,
        r#"{"notes":[{"category":"knowledge","text":"不应入库","indices":[0],"conflict":false},{"category":"preference","text":"短句","indices":[0],"conflict":true}]}"#,
    );
    let notes = v.proposals(&v.active_key().unwrap(), None).unwrap();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0]["category"], "preference");
    assert_eq!(notes[0]["conflict"], true);
    assert_eq!(notes[0]["source"]["messageIds"], json!(["om_later"]));
    assert_eq!(h.writes(), 0);
}

#[test]
fn queued_manual_learning_survives_only_the_same_visible_batch_during_collection() {
    for change in ["none", "added", "replaced", "permission", "setting"] {
        let (_dir, h, mut v) = setup();
        enable(&mut v);
        h.feed(&mut v, mine("om_one", "本人回复"));
        let view = v.snapshot().unwrap();
        let r = json!({"requestId":v.id(),"method":"agent.learnNow",
            "params":{"modelFingerprint":fp()},"expectedRevision":view["revision"]});
        let grant = v.grants().unwrap()[0]["grantId"].clone();
        let extracts = matches!(change, "added" | "replaced");
        if extracts {
            h.expect_extraction();
        }
        match change {
            "none" => {
                h.advance(31_000);
                v.read_window(s(&grant), PERSON).unwrap();
            }
            "added" => h.feed(&mut v, mine("om_two", "新增回复")),
            "replaced" => {
                v.db.execute(
                    "UPDATE agent_samples SET status='discarded' WHERE ref='om_one'",
                    [],
                )
                .unwrap();
                h.feed(&mut v, mine("om_two", "不同的一条回复"));
                assert_eq!(v.learning_view().unwrap()["manualCount"], 1);
            }
            "permission" => {
                call(&mut v, "reading.revoke", json!({"grantId":grant}));
            }
            "setting" => {
                call(&mut v, "agent.learning", config(true, true));
            }
            _ => unreachable!(),
        }
        assert!(v.revision().unwrap() > n(&view["revision"]));
        let reply = v.handle(&r, false);
        if change != "none" {
            assert_eq!(reply["error"]["kind"], "conflict", "{change}");
            assert!(v.agent.manual_batches.is_empty());
        } else {
            assert_eq!(reply["ok"], true, "{reply}");
            assert_eq!(v.handle(&r, false)["duplicate"], true);
            h.push(answer(r#"{"notes":[]}"#));
            v.agent_tick().unwrap();
        }
        assert_eq!(
            h.count(),
            usize::from(change == "none") + usize::from(extracts)
        );
        assert_eq!(h.writes(), 0);
    }
}

#[test]
fn one_time_consent_is_bound_to_samples_and_epoch_and_never_enables_processing() {
    let (_dir, h, mut v) = setup();
    enable(&mut v);
    call(&mut v, "agent.configure", json!({"enabled":false}));
    // An active inbox grant alone permits reference collection, never inference.
    v.db.execute("DELETE FROM agent_policies WHERE chat_id=?", [PERSON])
        .unwrap();
    h.feed(&mut v, mine("om_a", "只采集本人回复"));
    let before = v.learning_view().unwrap();
    assert_eq!(before["manualCount"], 1);
    assert!(stable_id(&before["confirmation"]));
    assert_eq!(
        request(&mut v, "agent.learnNow", json!({"modelFingerprint":fp()}))["ok"],
        false
    );
    h.feed(&mut v, mine("om_b", "下一条"));
    assert_eq!(
        request(
            &mut v,
            "agent.learnNow",
            json!({"modelFingerprint":fp(),"confirmation":before["confirmation"]})
        )["ok"],
        false
    );
    let current = v.learning_view().unwrap();
    assert_eq!(current["manualCount"], 2);
    assert_ne!(current["confirmation"], before["confirmation"]);
    call(
        &mut v,
        "agent.learnNow",
        json!({"modelFingerprint":fp(),"confirmation":current["confirmation"]}),
    );
    assert_eq!(
        request(
            &mut v,
            "agent.learnNow",
            json!({"modelFingerprint":fp(),"confirmation":current["confirmation"]})
        )["ok"],
        false
    );
    let receipt = v.agent_snapshot().unwrap()["learning"]["manualRequest"].clone();
    let batch = v.agent.manual_batches.front().unwrap();
    assert_eq!(
        receipt,
        json!({
            "key":batch["key"],"accountKey":v.active_key().unwrap(),"chatId":PERSON,
            "grantId":v.grants().unwrap()[0]["grantId"],"binding":current["confirmation"],
            "samplesSha256":digest(&batch["learning"]["samples"])
        })
    );
    assert!(s(&receipt["key"]).starts_with("learning:manual:"));
    v.epoch += 1;
    v.agent_tick().unwrap();
    assert_eq!(h.count(), 0);
    assert!(
        v.agent_snapshot().unwrap()["learning"]
            .get("manualRequest")
            .is_none()
    );
    let fresh = v.learning_view().unwrap();
    assert_ne!(fresh["confirmation"], current["confirmation"]);
    h.push(answer(r#"{"notes":[]}"#));
    call(
        &mut v,
        "agent.learnNow",
        json!({"modelFingerprint":fp(),"confirmation":fresh["confirmation"]}),
    );
    v.agent_tick().unwrap();
    assert_eq!(v.learning_view().unwrap()["ready"], 0);
    assert_eq!(v.agent_snapshot().unwrap()["enabled"], false);
    assert!(
        v.policy(&v.active_key().unwrap(), PERSON)
            .unwrap()
            .is_null()
    );
    assert_eq!((h.writes(), h.count()), (0, 1));
}

#[test]
fn invalid_evidence_is_reported_without_model_text_and_retry_preserves_batch_numbering() {
    let (_dir, h, mut v) = setup();
    enable(&mut v);
    h.feed(&mut v, mine("om_a", "第一条回复"));
    h.expect_extraction();
    h.feed(&mut v, mine("om_b", "第二条回复"));
    let body = r#"{"notes":[{"category":"preference","text":"不可泄漏的原文","indices":[2],"conflict":false}]}"#;
    next(&mut v, &h, body);
    let view = v.agent_snapshot().unwrap();
    let reason = s(&view["learning"]["error"]);
    assert!(
        reason.contains("编号") && reason.contains("2 条样本已保留"),
        "{reason}"
    );
    assert!(!reason.contains("不可泄漏"));
    let logs = call(&mut v, "diagnostics.list", json!({}));
    let entries: Vec<_> = items(&logs["records"])
        .iter()
        .filter(|e| e["task"] == "立即学习")
        .collect();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["code"], "invalid_summary");
    assert!(s(&entries[0]["summary"]).contains("更新本机记录  未执行"));
    assert!(!logs.to_string().contains("不可泄漏"));
    assert!(!logs.to_string().contains("第二条回复"));
    assert_eq!(view["learning"]["ready"], 2);
    let payload = parse(s(&h.requests.lock().unwrap()[1]["messages"][1]["content"])).unwrap();
    assert_eq!(payload[0]["index"], 0);
    assert_eq!(payload[1]["index"], 1);
    for bad in [
        "说明\n```json\n{\"notes\":[]}\n```",
        "{\"notes\":[]}\n{\"notes\":[]}",
        "\u{200b}",
    ] {
        next(&mut v, &h, bad);
        let result = v.agent_snapshot().unwrap();
        assert!(s(&result["learning"]["error"]).contains("JSON"));
        assert_eq!(result["learning"]["ready"], 2);
    }
    next(
        &mut v,
        &h,
        "```json\r\n{\"notes\":[{\"category\":\"preference\",\"text\":\"简明扼要\",\"indices\":[1],\"conflict\":false}]}\r\n```",
    );
    let view = v.agent_snapshot().unwrap();
    assert_eq!(view["learning"]["ready"], 0);
    assert!(view["learning"]["error"].is_null());
    assert_eq!(
        v.proposals(&v.active_key().unwrap(), None).unwrap()[0]["source"]["messageIds"],
        json!(["om_b"])
    );
    assert_eq!((h.count(), h.writes()), (6, 0));
}

#[test]
fn malformed_model_output_keeps_all_samples_and_cannot_leave_partial_notes_or_invoke_tools() {
    let (_dir, h, mut v) = setup();
    enable(&mut v);
    h.feed(&mut v, mine("om_x", "实际回复"));
    for reply in [
        answer(
            r#"{"notes":[{"category":"preference","text":"有效","indices":[0],"conflict":false},{"category":"preference","text":"无效","indices":[1],"conflict":false}]}"#,
        ),
        answer(
            r#"{"notes":[{"category":"preference","text":"无效","indices":[],"conflict":false}]}"#,
        ),
        answer(r#"{"notes":[{"category":"preference","text":"无效","indices":[0],"conflict":0}]}"#),
        answer(r#"{"notes":[{"category":"fake","text":"无效","indices":[0],"conflict":false}]}"#),
        tool("messages_reply", json!({"text":"不得发送"})),
        answer("[{}]"),
        answer("bad"),
    ] {
        h.push(reply);
        call(&mut v, "agent.learnNow", json!({"modelFingerprint":fp()}));
        v.agent_tick().unwrap();
        assert_eq!(first(&v)["status"], "waiting_owner");
        assert_eq!(sample_texts(&mut v), [json!("实际回复")]);
        assert!(
            v.proposals(&v.active_key().unwrap(), None)
                .unwrap()
                .is_empty()
        );
        assert!(v.learning_view().unwrap()["last"].is_null());
        assert_eq!(h.writes(), 0);
    }
    next(&mut v, &h, r#"{"notes":[]}"#);
    assert_eq!(v.learning_view().unwrap()["ready"], 0);
    assert_eq!(h.count(), 8);
}

#[test]
fn disabling_or_revoking_learning_discards_outstanding_consent_and_prevents_replay() {
    for action in ["disable", "revoke", "delete", "change"] {
        let (dir, h, mut v) = setup();
        for p in [
            merged(config(true, false), &json!({"scheduled":"yes"})),
            merged(config(true, false), &json!({"weekly":"no"})),
            merged(config(true, false), &json!({"weeklyHour":24})),
            merged(config(true, false), &json!({"hour":24})),
            merged(config(true, false), &json!({"weekDay":7})),
            merged(config(true, false), &json!({"modelFingerprint":"old"})),
            merged(config(false, false), &json!({"modelFingerprint":fp()})),
            merged(config(true, false), &json!({"monthDay":2})),
        ] {
            assert_eq!(request(&mut v, "agent.learning", p)["ok"], false);
        }
        enable(&mut v);
        h.feed(&mut v, mine("om_1", "已收集。"));
        let before = v.learning_view().unwrap();
        assert_eq!(before["ready"], 1);
        call(&mut v, "agent.learnNow", json!({"modelFingerprint":fp()}));
        assert_eq!(v.agent_snapshot().unwrap()["learning"]["running"], true);
        match action {
            "change" => {
                enable(&mut v);
                let after = v.learning_view().unwrap();
                assert_eq!(after["since"], before["since"]);
                assert_ne!(after["generation"], before["generation"]);
                assert_eq!(after["ready"], 1);
            }
            "disable" => {
                call(&mut v, "agent.learning", config(false, false));
                h.advance(1);
                enable(&mut v);
                assert_eq!(v.learning_view().unwrap()["since"], h.now());
                assert!(
                    v.db.exists(
                        "SELECT 1 FROM agent_samples WHERE status='discarded' AND ref='om_1'",
                        []
                    )
                    .unwrap()
                );
            }
            "revoke" => {
                let id = v.grants().unwrap()[0]["grantId"].clone();
                call(&mut v, "reading.revoke", json!({"grantId":id}));
            }
            "delete" => {
                call(&mut v, "data.deleteBodies", json!({}));
                assert!(!v.db.exists("SELECT 1 FROM agent_samples", []).unwrap());
            }
            _ => unreachable!(),
        }
        v.agent_tick().unwrap();
        assert_eq!(
            v.learning_view().unwrap()["ready"],
            usize::from(action == "change")
        );
        drop(v);
        let mut v = restore(&dir, &h);
        v.agent_tick().unwrap();
        assert_eq!(
            v.learning_view().unwrap()["ready"],
            usize::from(action == "change")
        );
        assert_eq!((h.count(), h.writes()), (0, 0));
    }
}

#[test]
fn scheduled_learning_has_a_bounded_batch_and_failed_head_waits_until_next_civil_slot() {
    let (_dir, h, mut v) = setup();
    enable(&mut v);
    for i in 0..62 {
        if i > 0 {
            h.expect_extraction();
        }
        h.feed(&mut v, mine(&format!("om_{i}"), &format!("实际回复 {i}")));
    }
    assert_eq!(v.learning_view().unwrap()["manualCount"], 62);
    let page = call(
        &mut v,
        "memory.list",
        json!({"section":"samples","limit":2,"offset":9}),
    );
    assert_eq!(page["total"], 62);
    assert_eq!(page["samples"][0]["text"], "实际回复 9");
    assert_eq!(page["samples"][1]["text"], "实际回复 10");
    assert!(v.learning_next(false).unwrap().is_null());
    call(&mut v, "agent.learning", config(true, true));
    h.advance(DAY + HOUR);
    h.expect_extraction();
    h.push(answer("bad response"));
    v.agent_tick().unwrap();
    let failed = first(&v);
    assert_eq!(failed["status"], "waiting_owner");
    assert_eq!(items(&failed["learning"]["samples"]).len(), 31);
    assert!(s(&failed["businessKey"]).starts_with("learning:"));
    assert_eq!(v.learning_view().unwrap()["ready"], 62);
    assert!(v.learning_next(false).unwrap().is_null());
    v.agent_tick().unwrap();
    assert_eq!(h.count(), 62 + 1);
    h.advance(DAY + HOUR);
    h.push(answer(r#"{"notes":[]}"#));
    v.agent_tick().unwrap();
    assert_eq!(v.learning_view().unwrap()["ready"], 31);
    assert_ne!(first(&v)["businessKey"], failed["businessKey"]);
    h.push(answer(r#"{"notes":[]}"#));
    v.agent_tick().unwrap();
    assert_eq!(v.learning_view().unwrap()["ready"], 0);
    assert_eq!(v.learning_view().unwrap()["last"]["count"], 31);
    assert_eq!((h.count(), h.writes()), (62 + 3, 0));
}

#[test]
fn learning_task_results_cannot_substitute_for_the_owners_own_words() {
    let (_dir, h, mut v) = setup();
    enable(&mut v);
    let account = v.active_key().unwrap();
    let policy = v.policy(&account, PERSON).unwrap();
    let mut task = v
        .new_task(&json!({
            "chatId":PERSON,"title":"检查导入","businessKey":"owner:import",
            "source":{"type":"owner_gui","messageIds":[]}
        }))
        .unwrap();
    task["status"] = json!("completed");
    task["result"] = json!({"summary":"修正列名后导入成功"});
    v.save_task(&task).unwrap();
    v.learning_add(&policy, "outcome", s(&task["taskId"]), NOW, None)
        .unwrap();
    next(
        &mut v,
        &h,
        &json!({"notes":[
            {"category":"knowledge","text":"本次修正列名后导入成功","indices":[0],"conflict":false},
            {"category":"preference","text":"本人偏好手动改列名","indices":[0],"conflict":false}
        ]})
        .to_string(),
    );
    let pending = v.proposals(&account, None).unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0]["category"], "knowledge");
    assert_eq!(pending[0]["allowedChatIds"], json!([PERSON]));
    assert!(v.memories(&account).unwrap().is_empty());
    assert_eq!((h.count(), h.writes()), (1, 0));
}

#[test]
fn confirmed_task_outcome_must_still_be_live_complete_and_within_scope() {
    let (_dir, h, mut v) = setup();
    enable(&mut v);
    let a = v.active_key().unwrap();
    let p = v.policy(&a, PERSON).unwrap();
    let mut task=v.new_task(&json!({"chatId":PERSON,"title":"验收","businessKey":"owner:test","source":{"type":"owner_gui","messageIds":[]}})).unwrap();
    let id = s(&task["taskId"]).to_owned();
    v.learning_add(&p, "outcome", &id, NOW, None).unwrap();
    assert_eq!(v.learning_view().unwrap()["outcomes"], 0);
    task["status"] = json!("completed");
    task["lastProgress"] = json!("核对中");
    task["result"] = json!({"summary":"已确认"});
    v.save_task(&task).unwrap();
    v.learning_add(&p, "outcome", &id, NOW, None).unwrap();
    assert_eq!(v.learning_view().unwrap()["outcomes"], 0);
    assert!(sample_texts(&mut v).is_empty());
    task["result"] = json!({"summary":"已用两张对账单核对导出金额"});
    v.save_task(&task).unwrap();
    assert_eq!(v.learning_view().unwrap()["outcomes"], 1);
    assert_eq!(sample_texts(&mut v), [json!("已用两张对账单核对导出金额")]);
    let mut job = v.learning_next(true).unwrap();
    job["accountKey"] = json!(a);
    assert_eq!(
        v.learning_examples(&job, &p).unwrap()[0]["sample"],
        json!({"task":"验收","progress":"核对中","outcome":"已用两张对账单核对导出金额"})
    );
    task["bodyDeleted"] = json!(true);
    v.save_task(&task).unwrap();
    assert!(items(&v.learning_examples(&job, &p).unwrap()).is_empty());
    assert!(sample_texts(&mut v).is_empty());
    assert_eq!((h.count(), h.writes()), (0, 0));
}

#[test]
fn legacy_knowledge_prose_stays_removed_after_restart_and_new_citations() {
    let body = "报销系统由供应商维护。";
    let legacy = format!("规则　报销系统\n{body}");
    let mut reappeared = Vec::new();
    for action in ["dismiss", "edit", "delete", "clear"] {
        let (root, h, mut v) = setup();
        let a = v.active_key().unwrap();
        let old = merged(
            note(&v, &legacy, "knowledge", &["om_old"]),
            &json!({"knowledgeType":"rule","verification":"pending"}),
        );
        assert!(v.learning_propose(&old).unwrap());
        let id = v.proposals(&a, None).unwrap()[0]["memoryId"].clone();
        let mut decision = json!({"memoryId":id,"action":"confirm"});
        match action {
            "dismiss" => decision["action"] = json!("dismiss"),
            "edit" => extend(
                &mut decision,
                json!({"category":"knowledge","text":"新的负责人由财务部指定。"}),
            ),
            _ => {}
        }
        call(&mut v, "memory.manage", decision);
        if action == "delete" {
            call(&mut v, "memory.delete", json!({"memoryId":id}));
        } else if action == "clear" {
            call(&mut v, "data.deleteBodies", json!({}));
        }
        drop(v);
        let v = restore(&root, &h);
        let propose = |text: &str| {
            v.learning_propose(&note(&v, text, "knowledge", &["om_new"]))
                .unwrap()
        };
        assert!(!propose(&legacy));
        if propose(body) {
            reappeared.push(action);
        }
        assert!(propose("海外项目\n报销系统由供应商维护。"));
        assert!(
            v.learning_propose(&merged(
                note(&v, body, "knowledge", &["om_group"]),
                &json!({"chatId":GROUP}),
            ))
            .unwrap()
        );
        assert_eq!((h.count(), h.writes()), (0, 0));
    }
    assert!(reappeared.is_empty(), "{reappeared:?}");
}

#[test]
fn legacy_knowledge_prose_does_not_discard_manual_or_conditional_titles() {
    for (source, title) in [("owner_gui", "报销系统"), ("scheduled", "仅限海外项目")] {
        let (_dir, _h, mut v) = setup();
        let body = "报销系统由供应商维护。";
        let row = merged(
            confirmed_row(&v, "old", &format!("规则　{title}\n{body}")),
            &json!({"category":"knowledge","kind":"fact","knowledgeType":"rule",
                "source":{"type":source,"messageIds":[]}}),
        );
        v.save_memory(&row).unwrap();
        call(&mut v, "memory.delete", json!({"memoryId":"old"}));
        assert!(
            v.learning_propose(&note(&v, body, "knowledge", &["om_new"]))
                .unwrap()
        );
    }
}

#[test]
fn legacy_knowledge_prose_stays_suppressed_across_merge_and_deletion() {
    let (_dir, h, mut v) = setup();
    let body = "报销系统由供应商维护。";
    let legacy = format!("规则　报销系统\n{body}");
    for (id, text) in [("old", legacy.as_str()), ("other", "先核对保修范围。")] {
        let row = merged(
            confirmed_row(&v, id, text),
            &json!({"category":"knowledge","kind":"fact","knowledgeType":"rule"}),
        );
        v.save_memory(&row).unwrap();
    }
    let scan = scan_with(&mut v, &h, &["complement"]);
    let out = call(
        &mut v,
        "memory.resolve",
        json!({"groupId":scan["agent"]["memorySuggestions"][0]["groupId"],"action":"merge",
            "text":"维护报销系统前先与供应商核对保修范围。"}),
    );
    let id = &out["agent"]["memories"][0]["memoryId"];
    for deleted in [false, true] {
        if deleted {
            call(&mut v, "memory.delete", json!({"memoryId":id}));
        }
        for text in [legacy.as_str(), body] {
            assert!(
                !v.learning_propose(&note(&v, text, "knowledge", &["om_new"]))
                    .unwrap(),
                "{deleted}: {text}"
            );
        }
    }
}

#[test]
fn proposal_merge_confirmation_scope_and_deletion_respect_source_and_text_tombstones() {
    let (dir, h, mut v) = setup();
    let a = v.active_key().unwrap();
    let original = note(&v, "OK，简洁。", "preference", &["om_1"]);
    assert!(v.learning_propose(&original).unwrap());
    let repeat = merged(
        note(&v, " ok 简洁 ", "preference", &["om_1", "om_2"]),
        &json!({"conflict":true}),
    );
    assert!(v.learning_propose(&repeat).unwrap());
    let notes = v.proposals(&a, None).unwrap();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0]["observations"], 2);
    assert_eq!(notes[0]["conflict"], true);
    assert_eq!(notes[0]["source"]["messageIds"], json!(["om_1", "om_2"]));
    assert!(v.memories(&a).unwrap().is_empty());
    let id = &notes[0]["memoryId"];
    for action in [
        json!({"action":"global"}),
        json!({"action":"confirm","category":"preference"}),
        json!({"action":"disable","text":"fake"}),
    ] {
        assert_eq!(
            request(
                &mut v,
                "memory.manage",
                merged(action, &json!({"memoryId":id}))
            )["ok"],
            false
        );
    }
    call(
        &mut v,
        "memory.manage",
        json!({"memoryId":id,"action":"confirm","text":"先给结论。","category":"preference"}),
    );
    assert_eq!(
        request(
            &mut v,
            "memory.manage",
            json!({"memoryId":id,"action":"confirm"})
        )["ok"],
        false
    );
    let applied =
        |v: &Service, chat: &str| learning::applicable(v.memories(&a).unwrap(), chat, v.now());
    assert_eq!(applied(&v, PERSON)[0]["text"], "先给结论。");
    assert_eq!(applied(&v, PERSON)[0]["conflict"], false);
    assert!(applied(&v, GROUP).is_empty());
    assert!(!v.learning_propose(&original).unwrap());
    assert!(
        !v.learning_propose(&note(&v, "先给结论", "preference", &["om_3"]))
            .unwrap()
    );
    for (op, count) in [("global", 1), ("disable", 0), ("enable", 1), ("chat", 0)] {
        call(&mut v, "memory.manage", json!({"memoryId":id,"action":op}));
        assert_eq!(applied(&v, GROUP).len(), count);
    }
    assert!(
        v.learning_propose(&note(&v, "暂不采用", "knowledge", &["om_1"]))
            .unwrap()
    );
    let other = v.proposals(&a, None).unwrap()[0].clone();
    call(
        &mut v,
        "memory.manage",
        json!({"memoryId":other["memoryId"],"action":"dismiss"}),
    );
    assert!(
        !v.learning_propose(&note(&v, "暂不采用", "knowledge", &["om_other"]))
            .unwrap()
    );
    assert!(
        v.learning_propose(&note(&v, "另一结论", "knowledge", &["om_1"]))
            .unwrap()
    );
    let fact = v.proposals(&a, None).unwrap()[0].clone();
    call(
        &mut v,
        "memory.manage",
        json!({"memoryId":fact["memoryId"],"action":"confirm"}),
    );
    assert!(applied(&v, GROUP).is_empty());
    call(
        &mut v,
        "memory.manage",
        json!({"memoryId":fact["memoryId"],"action":"global"}),
    );
    assert_eq!(applied(&v, GROUP)[0]["memoryId"], fact["memoryId"]);
    call(
        &mut v,
        "memory.manage",
        json!({"memoryId":fact["memoryId"],"action":"chat"}),
    );
    assert!(applied(&v, GROUP).is_empty());
    call(&mut v, "memory.delete", json!({"memoryId":id}));
    drop(v);
    let v = restore(&dir, &h);
    assert!(
        !v.learning_propose(&note(&v, "改写同一来源", "knowledge", &["om_2"]))
            .unwrap()
    );
    assert!(
        !v.learning_propose(&note(&v, "先给结论。", "preference", &["om_new"]))
            .unwrap()
    );
    assert!(
        v.learning_propose(&note(&v, "新来源", "knowledge", &["om_new"]))
            .unwrap()
    );
    assert_eq!(
        v.memories(&a).unwrap(),
        [merged(
            fact,
            &json!({"pending":false,"trust":"owner","conflict":false})
        )]
    );
    assert_eq!((h.count(), h.writes()), (0, 0));
}

#[test]
fn daily_learning_and_weekly_organization_have_independent_slots_and_keep_manual_samples() {
    let (_dir, h, mut v) = setup();
    enable(&mut v);
    assert_eq!(v.learning_view().unwrap()["weekly"], false);
    h.feed(&mut v, mine("om_week", "我先核对结论"));
    h.expect_extraction();
    let account = v.active_key().unwrap();
    let key = format!("maintenance:{account}");
    let mut cfg = config(true, false);
    extend(
        &mut cfg,
        json!({"weekly":true,"weeklyHour":9,"hour":22,"weekDay":1}),
    );
    call(&mut v, "agent.learning", cfg.clone());
    h.advance(8 * DAY);
    v.agent_tick().unwrap();
    let (daily, _) = crate::learning::slots(h.now(), 22, 1).unwrap();
    let (_, weekly) = crate::learning::slots(h.now(), 9, 1).unwrap();
    assert_eq!(v.aget(&key, V::Null).unwrap()["weekly"], weekly);
    assert_eq!(v.learning_view().unwrap()["ready"], 1);
    assert_eq!(h.count(), 1);
    assert!(v.agent.next.is_some());
    extend(&mut cfg, json!({"scheduled":true,"weekly":false}));
    call(&mut v, "agent.learning", cfg.clone());
    assert_eq!(v.learning_next(false).unwrap()["learning"]["slot"], daily);
    h.advance(8 * DAY);
    assert!(v.learning_next(false).unwrap()["learning"].is_object());
    assert_eq!(v.aget(&key, V::Null).unwrap()["weekly"], weekly);
    cfg["scheduled"] = json!(false);
    call(&mut v, "agent.learning", cfg);
    assert!(v.learning_next(false).unwrap().is_null());
    assert_eq!(v.learning_view().unwrap()["weeklyHour"], 9);
    next(&mut v, &h, r#"{"notes":[]}"#);
    assert_eq!(v.learning_view().unwrap()["ready"], 0);
    assert_eq!((h.count(), h.writes()), (2, 0));
}

fn confirmed_row(v: &Service, id: &str, body: &str) -> V {
    merged(
        note(v, body, "preference", &[&format!("om_{id}")]),
        &json!({
            "memoryId":id, "kind":"owner_preference", "trust":"owner",
            "pending":false, "scope":"chat", "allowedChatIds":[PERSON],
            "createdAtMs":NOW-DAY,"updatedAtMs":NOW,"expiresAtMs":null
        }),
    )
}
fn seed_pair(v: &Service, left: &str, right: &str) {
    v.save_memory(&confirmed_row(v, "first", left)).unwrap();
    v.save_memory(&confirmed_row(v, "second", right)).unwrap();
}

fn organization_params(v: &Service) -> V {
    json!({"modelFingerprint":fp(),"memoryVersion":*v.memory_version.borrow()})
}

fn model_pair(kind: &str) -> V {
    let mut group = json!({"indices":[0,1],"kind":kind,"title":"核对主题"});
    if kind != "conflict" {
        group["suggestedText"] = json!("先说明处理结果，再补充依据。");
    }
    answer(&json!({"groups":[group]}).to_string())
}

fn start_scan(v: &mut Service) -> V {
    let p = organization_params(v);
    let data = call(v, "memory.organize", p);
    assert_eq!(
        data["memoryOrganization"],
        data["agent"]["memoryOrganization"]
    );
    data
}

fn scan_with(v: &mut Service, h: &Mock, kinds: &[&str]) -> V {
    let started = start_scan(v);
    assert_eq!(started["memoryOrganization"]["batchCount"], kinds.len());
    assert_eq!(started["memoryOrganization"]["running"], !kinds.is_empty());
    for kind in kinds {
        h.push(model_pair(kind));
        v.agent_tick().unwrap();
    }
    let result = v.snapshot().unwrap();
    let status = &result["agent"]["memoryOrganization"];
    assert_eq!(status["runId"], started["memoryOrganization"]["runId"]);
    assert_eq!(status["running"], false);
    assert!(status["error"].is_null(), "{status}");
    assert_eq!(
        started["data"]["memoryVersion"],
        result["data"]["memoryVersion"]
    );
    assert_eq!(
        started["data"]["proposalVersion"],
        result["data"]["proposalVersion"]
    );
    result
}

#[test]
fn organization_is_durable_and_one_click_can_only_change_one_confirmed_pair() {
    let (dir, h, mut v) = setup();
    let account = v.active_key().unwrap();
    seed_pair(&v, "先讲结论，然后解释原因。", "先给结论，再说明理由。");
    for (id, text) in [
        ("wed", "周三 15:00 开评审会。"),
        ("thu", "周四 15:00 开评审会。"),
    ] {
        let row = merged(
            confirmed_row(&v, id, text),
            &json!({"category":"knowledge","kind":"fact"}),
        );
        v.save_memory(&row).unwrap();
    }
    let pending = merged(
        note(&v, "先给结论，再说明理由。", "preference", &["om_p"]),
        &json!({"memoryId":"pending","pending":true,"kind":"owner_preference"}),
    );
    v.save_proposal(&pending).unwrap();
    let before = v.memories(&account).unwrap();
    let scan = scan_with(&mut v, &h, &["conflict", "duplicate"]);
    assert_eq!(scan["agent"]["memoryOrganization"]["groups"], 2);
    let pairs = &scan["agent"]["memorySuggestions"];
    assert_eq!(pairs[0]["kind"], "duplicate");
    assert_eq!(pairs[1]["kind"], "conflict");
    assert_eq!(v.memories(&account).unwrap(), before);
    assert!(
        !v.aget(&format!("organization:{account}"), V::Null)
            .unwrap()
            .to_string()
            .contains("结论")
    );
    drop(v);
    let mut v = restore(&dir, &h);
    assert_eq!(v.agent_snapshot().unwrap()["memorySuggestions"], *pairs);
    let repeated = scan_with(&mut v, &h, &["conflict", "duplicate"]);
    assert_eq!(repeated["agent"]["memorySuggestions"], *pairs);
    let merge = json!({"action":"merge","groupId":pairs[0]["groupId"],"text":"  先给出结论，再明确说明原因。  "});
    let r = json!({"requestId":v.id(),"method":"memory.resolve","params":merge,"expectedRevision":v.revision().unwrap()});
    let applied = v.handle(&r, false);
    assert_eq!(applied["ok"], true, "{applied}");
    assert_eq!(
        applied["data"]["agent"]["memorySuggestions"],
        json!([pairs[1]])
    );
    assert_eq!(v.handle(&r, false)["duplicate"], true);
    let saved = v.memories(&account).unwrap();
    assert_eq!(saved.len(), 3);
    let merged = saved.iter().find(|m| m["memoryId"] == "second").unwrap();
    assert_eq!(merged["text"], "先给出结论，再明确说明原因。");
    assert_eq!(
        merged["source"]["messageIds"],
        json!(["om_second", "om_first"])
    );
    assert_eq!(merged["source"]["origins"].as_array().unwrap().len(), 2);
    assert_eq!(merged["source"]["origins"][1]["updatedAtMs"], NOW);
    assert_eq!(merged["allowedChatIds"], json!([PERSON]));
    assert_eq!(&saved[..2], &before[..2]);
    assert_eq!(
        request(&mut v, "memory.resolve", merge)["error"]["kind"],
        "conflict"
    );
    let undo = json!({"action":"undo","changeId":applied["data"]["memoryResolution"]["changeId"]});
    let restored = call(&mut v, "memory.resolve", undo.clone());
    assert_eq!(restored["agent"]["memorySuggestions"], *pairs);
    assert_eq!(v.memories(&account).unwrap(), before);
    assert_eq!(request(&mut v, "memory.resolve", undo)["ok"], false);
    assert_eq!(v.proposals(&account, None).unwrap(), [pending]);
    assert_eq!((h.count(), h.writes()), (4, 0));
}

#[test]
fn organization_uses_the_whole_library_and_preserves_inferred_categories_and_scope() {
    let (dir, h, v) = setup();
    let a = v.active_key().unwrap();
    let mut old = confirmed_row(&v, "old", "先明确问题范围，再制定处理方案。");
    remove(&mut old, &["category", "scope"]);
    old["source"]["type"] = json!("reply_review");
    old["allowedChatIds"] = json!([PERSON, GROUP]);
    v.save_memory(&old).unwrap();
    for i in 0..100 {
        let mut row = confirmed_row(&v, &format!("other-{i}"), "例行说明。");
        row["allowedChatIds"] = json!([format!("oc_scope_{i}")]);
        v.save_memory(&row).unwrap();
    }
    let mut new = old.clone();
    new["memoryId"] = json!("new");
    new["allowedChatIds"] = json!([GROUP, PERSON]);
    v.save_memory(&new).unwrap();
    drop(v);
    let mut v = restore(&dir, &h);
    let scan = scan_with(&mut v, &h, &["duplicate"]);
    assert_eq!(scan["agent"]["memoryOrganization"]["groups"], 1);
    assert_eq!(items(&scan["agent"]["memories"]).len(), 100);
    assert!(
        !items(&scan["agent"]["memories"])
            .iter()
            .any(|m| m["memoryId"] == "old")
    );
    let group = &scan["agent"]["memorySuggestions"][0];
    assert_eq!(group["memoryIds"], json!(["new", "old"]));
    let out = call(
        &mut v,
        "memory.resolve",
        json!({"action":"merge","groupId":group["groupId"],"text":"先了解问题范围，再确定应对方法。"}),
    );
    let combined = &out["agent"]["memories"][0];
    assert_eq!(combined["category"], "knowledge");
    assert_eq!(combined["allowedChatIds"], json!([GROUP, PERSON]));
    assert_eq!(v.memories(&a).unwrap().len(), 101);
    assert!(
        !v.learning_propose(&note(&v, s(&old["text"]), "knowledge", &["om_later"]))
            .unwrap()
    );
    assert!(v.proposals(&a, None).unwrap().is_empty());
}

#[test]
fn organization_undo_checks_merged_rows_even_if_the_queue_did_not_change() {
    let (_dir, h, mut v) = setup();
    let account = v.active_key().unwrap();
    seed_pair(&v, "先给结论。", "先讲结论。");
    let scan = scan_with(&mut v, &h, &["duplicate"]);
    let group = &scan["agent"]["memorySuggestions"][0];
    let out = call(
        &mut v,
        "memory.resolve",
        json!({"groupId":group["groupId"],"action":"merge","text":"回复时，先说明结论。"}),
    );
    v.db.execute("UPDATE agent_memories SET memory_json=json_set(memory_json,'$.text','后来的改动') WHERE memory_id='second'",[]).unwrap();
    let undo = json!({"action":"undo","changeId":out["memoryResolution"]["changeId"]});
    assert_eq!(
        request(&mut v, "memory.resolve", undo)["error"]["kind"],
        "conflict"
    );
    let rows = v.memories(&account).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["text"], "后来的改动");
}

#[test]
fn organization_conflict_requires_a_member_choice_keep_and_undo_never_rewrite_either() {
    let (dir, h, mut v) = setup();
    let a = v.active_key().unwrap();
    seed_pair(&v, "周三下午开项目例会", "周四下午开项目例会");
    let before = v.memories(&a).unwrap();
    let scan = scan_with(&mut v, &h, &["conflict"]);
    let group = &scan["agent"]["memorySuggestions"][0];
    assert_eq!(group["kind"], "conflict");
    let id = &group["groupId"];
    for p in [
        json!({"groupId":id,"action":"choose","memoryId":"someone-else"}),
        json!({"groupId":id,"action":"merge","text":"另选时间"}),
        json!({"groupId":id,"action":"keep","scope":"global"}),
        json!({"groupId":id,"action":"choose"}),
    ] {
        assert_eq!(request(&mut v, "memory.resolve", p)["ok"], false);
        assert_eq!(v.memories(&a).unwrap(), before);
    }
    let choose = json!({"groupId":id,"action":"choose","memoryId":"first"});
    let result = call(&mut v, "memory.resolve", choose);
    assert!(result["agent"]["memorySuggestions"].is_null());
    let rows = v.memories(&a).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["disabled"], true);
    assert_eq!(rows[1], before[1]);
    assert_eq!(
        crate::learning::applicable(rows, PERSON, NOW),
        [before[1].clone()]
    );
    call(
        &mut v,
        "memory.resolve",
        json!({"action":"undo","changeId":result["memoryResolution"]["changeId"]}),
    );
    assert_eq!(v.memories(&a).unwrap(), before);
    let keep = json!({"groupId":id,"action":"keep"});
    let kept = call(&mut v, "memory.resolve", keep.clone());
    assert_eq!(
        kept["data"]["memoryVersion"],
        v.snapshot().unwrap()["data"]["memoryVersion"]
    );
    assert_eq!(v.memories(&a).unwrap(), before);
    assert_eq!(
        scan_with(&mut v, &h, &[])["agent"]["memoryOrganization"]["groups"],
        0
    );
    call(
        &mut v,
        "memory.resolve",
        json!({"action":"undo","changeId":kept["memoryResolution"]["changeId"]}),
    );
    assert_eq!(v.agent_snapshot().unwrap()["memorySuggestions"][0], *group);
    let kept = call(&mut v, "memory.resolve", keep);
    drop(v);
    let mut v = restore(&dir, &h);
    assert_eq!(
        request(
            &mut v,
            "memory.resolve",
            json!({"action":"undo","changeId":kept["memoryResolution"]["changeId"]})
        )["ok"],
        false
    );
    assert_eq!(
        scan_with(&mut v, &h, &[])["agent"]["memoryOrganization"]["groups"],
        0
    );
    assert_eq!(v.memories(&a).unwrap(), before);
    let mut revised = before[0].clone();
    revised["text"] = json!("周五下午开项目例会");
    v.save_memory(&revised).unwrap();
    let new_scan = scan_with(&mut v, &h, &["conflict"]);
    assert_eq!(new_scan["agent"]["memoryOrganization"]["groups"], 1);
    assert_ne!(new_scan["agent"]["memorySuggestions"][0]["groupId"], *id);
}

#[test]
fn organization_guards_scope_type_expiry_and_the_full_original_including_its_sources() {
    let (_dir, h, mut v) = setup();
    let a = v.active_key().unwrap();
    let first = confirmed_row(&v, "old", "开会前一天，把议题发到群里。");
    v.save_memory(&first).unwrap();
    for (i, delta) in [
        json!({"category":"knowledge","kind":"fact"}),
        json!({"scope":"global"}),
        json!({"allowedChatIds":[]}),
        json!({"allowedChatIds":[GROUP,PERSON]}),
        json!({"disabled":true}),
        json!({"expiresAtMs":NOW}),
        json!({"expiresAtMs":NOW+DAY}),
        json!({"accountKey":"other"}),
    ]
    .into_iter()
    .enumerate()
    {
        let mut m = merged(first.clone(), &delta);
        m["memoryId"] = json!(format!("other-{i}"));
        v.save_memory(&m).unwrap();
    }
    assert_eq!(
        scan_with(&mut v, &h, &[])["agent"]["memoryOrganization"]["groups"],
        0
    );
    let second = confirmed_row(&v, "new", "会前在议题里标出需要大家一起决定的事项。");
    v.save_memory(&second).unwrap();
    let scan = scan_with(&mut v, &h, &["complement"]);
    let g = &scan["agent"]["memorySuggestions"][0];
    assert_eq!(g["kind"], "complement");
    for bad in [
        json!({"action":"choose","groupId":g["groupId"],"memoryId":"new"}),
        json!({"action":"merge","groupId":g["groupId"],"text":" "}),
        json!({"action":"merge","groupId":g["groupId"],"text":"记".repeat(667)}),
    ] {
        assert_eq!(request(&mut v, "memory.resolve", bad)["ok"], false);
    }
    let mut changed = first;
    changed["source"]["messageIds"] = json!(["om_changed"]);
    v.save_memory(&changed).unwrap();
    assert!(v.agent_snapshot().unwrap()["memorySuggestions"].is_null());
    let resolve = json!({"groupId":g["groupId"],"action":"merge","text":"保留两部分内容"});
    assert_eq!(
        request(&mut v, "memory.resolve", resolve)["error"]["kind"],
        "conflict"
    );
    let expiring = NOW + 500;
    for mut m in [second, changed] {
        m["expiresAtMs"] = json!(expiring);
        v.save_memory(&m).unwrap();
    }
    let scan = scan_with(&mut v, &h, &["complement"]);
    let group = &scan["agent"]["memorySuggestions"][0];
    assert_eq!(group["kind"], "complement");
    let before = v.memories(&a).unwrap();
    h.advance(500);
    assert!(v.agent_snapshot().unwrap()["memorySuggestions"].is_null());
    assert_eq!(
        request(
            &mut v,
            "memory.resolve",
            json!({"action":"keep","groupId":group["groupId"]})
        )["error"]["kind"],
        "conflict"
    );
    assert_eq!(v.memories(&a).unwrap(), before);
}

#[test]
fn organization_preserves_distinct_citations_and_cannot_restore_an_owner_deletion() {
    let (_dir, h, mut v) = setup();
    let account = v.active_key().unwrap();
    let text = "回复先给结论。";
    for (id, chat) in [("direct", PERSON), ("group", GROUP)] {
        let mut m = confirmed_row(&v, id, text);
        m["scope"] = json!("global");
        m["allowedChatIds"] = json!([chat]);
        m["chatId"] = json!(chat);
        v.save_memory(&m).unwrap();
    }
    let scan = scan_with(&mut v, &h, &["duplicate"]);
    let out = call(
        &mut v,
        "memory.resolve",
        json!({"groupId":scan["agent"]["memorySuggestions"][0]["groupId"],"action":"merge","text":"回复先说结论，再补充说明。"}),
    );
    let merged = &out["agent"]["memories"][0];
    assert!(merged["allowedChatIds"].as_array().unwrap().is_empty());
    assert_eq!(merged["scope"], "global");
    assert_eq!(merged["source"]["messageIds"], json!(["om_group"]));
    assert_eq!(merged["source"]["origins"][1]["chatId"], PERSON);
    let for_model = crate::learning::applicable(v.memories(&account).unwrap(), PERSON, NOW);
    assert!(for_model[0]["source"].get("origins").is_none());
    assert!(for_model[0]["source"].get("contentDigest").is_none());
    call(&mut v, "memory.delete", json!({"memoryId":"group"}));
    assert_eq!(
        request(
            &mut v,
            "memory.resolve",
            json!({"action":"undo","changeId":out["memoryResolution"]["changeId"]})
        )["ok"],
        false
    );
    assert!(v.memories(&account).unwrap().is_empty());
    for (chat, msg) in [(PERSON, "om_direct"), (GROUP, "om_group")] {
        assert!(v.db.exists("SELECT 1 FROM agent_memory_source_tombstones WHERE account_key=? AND chat_id=? AND message_id=?",params![account,chat,msg]).unwrap());
    }
    assert!(!v.db.exists("SELECT 1 FROM agent_memory_source_tombstones WHERE chat_id=? AND message_id='om_direct'",[GROUP]).unwrap());
    assert!(
        !v.learning_propose(&note(&v, text, "preference", &["om_fresh"]))
            .unwrap()
    );
}

#[test]
fn organization_transaction_rolls_back_a_failed_merge_and_body_cleanup_erases_undo() {
    let (_dir, h, mut v) = setup();
    let a = v.active_key().unwrap();
    seed_pair(&v, "先讲结论", "先说结论");
    let before = v.memories(&a).unwrap();
    let scan = scan_with(&mut v, &h, &["duplicate"]);
    let group = &scan["agent"]["memorySuggestions"][0];
    let params = json!({"action":"merge","text":"直接说结论","groupId":group["groupId"]});
    v.db.execute_batch("CREATE TEMP TRIGGER fail_resolution BEFORE UPDATE ON agent_settings WHEN NEW.key LIKE 'organization:%' BEGIN SELECT RAISE(ABORT, 'fixture'); END;").unwrap();
    assert_eq!(
        request(&mut v, "memory.resolve", params.clone())["ok"],
        false
    );
    assert_eq!(v.memories(&a).unwrap(), before);
    assert_eq!(v.agent_snapshot().unwrap()["memorySuggestions"][0], *group);
    v.db.execute_batch("DROP TRIGGER fail_resolution").unwrap();
    let result = call(&mut v, "memory.resolve", params);
    v.agent_delete_bodies().unwrap();
    assert!(
        !v.db
            .exists(
                "SELECT 1 FROM agent_settings WHERE key LIKE 'organization:%'",
                []
            )
            .unwrap()
    );
    assert_eq!(
        request(
            &mut v,
            "memory.resolve",
            json!({"action":"undo","changeId":result["memoryResolution"]["changeId"]})
        )["ok"],
        false
    );
    assert!(v.memories(&a).unwrap().is_empty());
}

#[test]
fn manual_organization_no_eligible_pairs_costs_no_call_and_never_rewrites_pending_or_expired_rows()
{
    let (_dir, h, mut v) = setup();
    call(&mut v, "agent.learning", config(false, false));
    call(&mut v, "agent.configure", json!({"enabled":false}));
    call(
        &mut v,
        "native.modelChanged",
        json!({"model":{"fingerprint":fp(),"ready":true,"protocol":"openai-responses"}}),
    );
    assert!(v.agent.stopped && !v.agent.requested && v.agent.manual_batches.is_empty());
    let account = v.active_key().unwrap();
    let settings = v.learning_config(&account).unwrap();
    let proposal = merged(
        note(&v, "先核对进度。", "knowledge", &["om_1"]),
        &json!({"memoryId":"original","pending":true,"updatedAtMs":NOW}),
    );
    v.save_proposal(&proposal).unwrap();
    for changes in [
        json!({"memoryId":"dup","text":"先核对 进度","conflict":true,
            "source":{"type":"scheduled","messageIds":["om_2"],"feedback":{"ref":"om_2","at":NOW}}}),
        json!({"memoryId":"dup2","source":{"type":"scheduled","messageIds":["om_2","om_3"]}}),
        json!({"memoryId":"expired","expiresAtMs":NOW}),
        json!({"memoryId":"old","updatedAtMs":NOW-90*DAY-1}),
        json!({"memoryId":"off","disabled":true,"expiresAtMs":NOW}),
        json!({"memoryId":"other-category","category":"preference","kind":"owner_preference","updatedAtMs":NOW-90*DAY}),
        json!({"memoryId":"other-chat","chatId":GROUP}),
        json!({"memoryId":"selected","source":{"type":"conversation_summary","messageIds":["om_a"]}}),
        json!({"memoryId":"other-selection","source":{"type":"conversation_summary","messageIds":["om_b"]}}),
        json!({"memoryId":"elsewhere","accountKey":"another-owner","expiresAtMs":NOW}),
    ] {
        v.save_proposal(&merged(proposal.clone(), &changes))
            .unwrap();
    }
    let owner = merged(
        proposal,
        &json!({"memoryId":"saved","trust":"owner","pending":false,"expiresAtMs":NOW}),
    );
    v.save_memory(&owner).unwrap();
    let proposals = v.proposals(&account, None).unwrap();
    let before = v.snapshot().unwrap();
    let r = json!({"requestId":v.id(),"method":"memory.organize","params":organization_params(&v),
        "expectedRevision":before["revision"]});
    let reply = v.handle(&r, false);
    let after = &reply["data"];
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(after["agent"]["memoryOrganization"]["groups"], 0);
    assert_eq!(after["data"]["proposalCount"], 9);
    assert_eq!(
        before["data"]["proposalVersion"],
        after["data"]["proposalVersion"]
    );
    assert_eq!(
        before["data"]["memoryVersion"],
        after["data"]["memoryVersion"]
    );
    let rows = v.proposals(&account, None).unwrap();
    assert_eq!(rows, proposals);
    assert_eq!(rows[1]["source"]["feedback"]["ref"], "om_2");
    assert_eq!(rows[1]["conflict"], true);
    assert_eq!(rows.iter().filter(|m| yes(&m["disabled"])).count(), 1);
    assert_eq!(v.memories(&account).unwrap(), [owner]);
    assert!(!yes(
        &v.proposals("another-owner", None).unwrap()[0]["disabled"]
    ));
    assert_eq!(v.handle(&r, false)["duplicate"], true);
    let again = scan_with(&mut v, &h, &[]);
    assert_eq!(again["agent"]["memoryOrganization"]["groups"], 0);
    assert_eq!(
        again["data"]["proposalVersion"],
        after["data"]["proposalVersion"]
    );
    assert_eq!(v.proposals(&account, None).unwrap(), rows);
    assert_eq!(v.learning_config(&account).unwrap(), settings);
    assert!(
        v.aget(&format!("maintenance:{account}"), V::Null)
            .unwrap()
            .is_null()
    );
    assert!(v.agent.stopped && !v.agent.requested && v.agent.manual_batches.is_empty());
    assert_eq!((h.count(), h.writes()), (0, 0));
}

#[test]
fn manual_organization_leaves_the_weekly_slot_and_samples_intact() {
    let (_dir, h, mut v) = setup();
    call(
        &mut v,
        "agent.learning",
        merged(config(true, false), &json!({"weekly":true})),
    );
    h.feed(&mut v, mine("om_keep", "我先核对结论"));
    let account = v.active_key().unwrap();
    let key = format!("maintenance:{account}");
    let slot = json!({"weekly":NOW-DAY});
    v.aset(&key, &slot).unwrap();
    h.advance(8 * DAY);
    let before = v.learning_view().unwrap();
    assert_eq!(before["ready"], 1);
    let stale = merged(
        note(&v, "查进度", "knowledge", &["om_p"]),
        &json!({"memoryId":"first","pending":true,"updatedAtMs":NOW,"expiresAtMs":NOW}),
    );
    v.save_proposal(&stale).unwrap();
    let out = scan_with(&mut v, &h, &[]);
    assert_eq!(out["agent"]["memoryOrganization"]["groups"], 0);
    assert_eq!(v.aget(&key, V::Null).unwrap(), slot);
    assert_eq!(v.learning_view().unwrap(), before);
    v.save_proposal(&merged(stale, &json!({"memoryId":"second"})))
        .unwrap();
    assert!(v.learning_next(false).unwrap().is_null());
    let (_, week) = crate::learning::slots(h.now(), 22, 0).unwrap();
    assert_eq!(v.aget(&key, V::Null).unwrap()["weekly"], week);
    assert_eq!(v.snapshot().unwrap()["data"]["proposalCount"], 2);
    assert_eq!(v.learning_view().unwrap()["ready"], 1);
    assert_eq!(h.writes(), 0);
}

#[test]
fn manual_organization_rejects_stale_clicks_and_rolls_back_failed_scan() {
    let (_dir, h, mut v) = setup();
    let account = v.active_key().unwrap();
    for id in ["original", "copy"] {
        let row = merged(
            note(&v, "先说结论", "preference", &[id]),
            &json!({"memoryId":id,"pending":true,"updatedAtMs":NOW}),
        );
        v.save_proposal(&row).unwrap();
    }
    let before = v.proposals(&account, None).unwrap();
    seed_pair(&v, "先说结论", "先讲结论");
    let saved = v.memories(&account).unwrap();
    let r = json!({"requestId":v.id(),"method":"memory.organize","params":organization_params(&v),
        "expectedRevision":v.revision().unwrap()});
    v.changed().unwrap();
    assert_eq!(v.handle(&r, false)["error"]["code"], "stale_revision");
    assert_eq!(v.proposals(&account, None).unwrap(), before);
    v.db.execute_batch(
        "CREATE TEMP TRIGGER fail_scan BEFORE INSERT ON agent_settings WHEN NEW.key LIKE 'organization:%'
         BEGIN SELECT RAISE(ABORT, 'fixture'); END;",
    )
    .unwrap();
    start_scan(&mut v);
    h.push(model_pair("duplicate"));
    v.agent_tick().unwrap();
    assert!(v.agent_snapshot().unwrap()["memoryOrganization"]["error"].is_string());
    assert_eq!(v.proposals(&account, None).unwrap(), before);
    assert_eq!(v.memories(&account).unwrap(), saved);
    assert!(v.snapshot().unwrap()["agent"]["memorySuggestions"].is_null());
    call(
        &mut v,
        "agent.learning",
        merged(config(true, false), &json!({"weekly":true,"weeklyHour":8})),
    );
    h.advance(8 * DAY);
    v.learning_next(false).unwrap();
    h.push(model_pair("duplicate"));
    v.agent_tick().unwrap();
    assert!(v.agent_snapshot().unwrap()["memoryOrganization"]["error"].is_string());
    let mark = v.aget(&format!("maintenance:{account}"), V::Null).unwrap();
    assert!(mark["weekly"].is_null());
    assert!(mark["weeklyAttempt"].is_number());
    v.learning_next(false).unwrap();
    assert!(!v.agent.organization.running());
    assert_eq!(h.count(), 2);
}

#[test]
fn weekly_organization_publishes_only_confirmed_groups_and_leaves_pending_untouched() {
    let (_dir, h, mut v) = setup();
    call(&mut v, "agent.learning", config(true, true));
    let legacy = v.learning_view().unwrap();
    assert_eq!(legacy["weekly"], true);
    assert_eq!(legacy["weeklyHour"], legacy["hour"]);
    call(
        &mut v,
        "agent.learning",
        merged(config(true, false), &json!({"weekly":true,"weeklyHour":8})),
    );
    let a = v.active_key().unwrap();
    let initial = note(&v, "优先查进度。", "knowledge", &["om_1"]);
    assert!(v.learning_propose(&initial).unwrap());
    let prior = v.proposals(&a, None).unwrap()[0].clone();
    v.save_proposal(&merged(prior.clone(),&json!({"memoryId":"other","text":"优先 查进度","source":{"messageIds":["om_2"]},"conflict":true}))).unwrap();
    v.save_proposal(&merged(
        prior.clone(),
        &json!({"memoryId":"stale","text":"保留原文","updatedAtMs":NOW-91*DAY}),
    ))
    .unwrap();
    v.save_proposal(&merged(
        prior.clone(),
        &json!({"memoryId":"expired","text":"有效期已过","expiresAtMs":NOW+1}),
    ))
    .unwrap();
    h.advance(8 * DAY);
    assert_eq!(
        request(
            &mut v,
            "memory.manage",
            json!({"memoryId":"expired","action":"confirm"})
        )["ok"],
        false
    );
    seed_pair(&v, "先说结论。", "先讲结论");
    let confirmed = v.memories(&a).unwrap();
    let pending = v.proposals(&a, None).unwrap();
    let before = v.snapshot().unwrap();
    assert!(v.learning_next(false).unwrap().is_null());
    assert_eq!(
        v.agent_snapshot().unwrap()["memoryOrganization"]["manual"],
        false
    );
    h.push(model_pair("duplicate"));
    v.agent_tick().unwrap();
    let after = v.snapshot().unwrap();
    assert_eq!(
        before["data"]["proposalVersion"],
        after["data"]["proposalVersion"]
    );
    assert_eq!(
        before["data"]["memoryVersion"],
        after["data"]["memoryVersion"]
    );
    assert_eq!(after["agent"]["memorySuggestions"][0]["kind"], "duplicate");
    assert_eq!(v.memories(&a).unwrap(), confirmed);
    assert!(n(&after["revision"]) > n(&before["revision"]));
    let rows = v.proposals(&a, None).unwrap();
    assert_eq!(rows, pending);
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0]["memoryId"], prior["memoryId"]);
    assert_eq!(rows[0]["observations"], 1);
    assert_eq!(rows[1]["conflict"], true);
    assert_eq!(rows[0]["source"]["messageIds"], json!(["om_1"]));
    assert!(rows.iter().all(|x| !yes(&x["disabled"])));
    assert_eq!(
        call(&mut v, "memory.list", json!({"section":"proposals"}))["total"],
        4
    );
    let status = v.aget(&format!("maintenance:{a}"), V::Null).unwrap();
    assert!(n(&status["weekly"]) > NOW);
    assert!(v.learning_next(false).unwrap().is_null());
    assert_eq!(v.revision().unwrap(), n(&after["revision"]));
    assert_eq!(rows, v.proposals(&a, None).unwrap());
    assert_eq!((h.count(), h.writes()), (1, 0));
}

#[test]
fn archived_js_civil_days_and_schedules_across_both_daylight_transitions() {
    // Use a child only when the test runner itself runs in another zone.
    // Avoid mutating process-wide TZ while other test threads are active.
    if std::env::var("TZ").as_deref() != Ok("America/Los_Angeles") {
        let name = std::thread::current().name().unwrap().to_string();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .env("TZ", "America/Los_Angeles")
            .args(["--exact", &name])
            .output()
            .unwrap();
        let log = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && log.contains("1 passed"),
            "{log}\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    let trace = parse(include_str!("oracle.json")).unwrap();
    assert_eq!(items(&trace["civil"]).len(), 12);
    for entry in items(&trace["civil"]) {
        let at = n(&entry["at"]);
        let (slot, weekly) =
            learning::slots(at, n(&entry["hour"]) as u32, n(&entry["weekDay"]) as u32).unwrap();
        assert_eq!(entry["slot"], slot, "{entry}");
        assert_eq!(entry["weekly"], weekly, "{entry}");
        assert_eq!(
            entry["day"],
            DateTime::from_timestamp_millis(at)
                .unwrap()
                .with_timezone(&Local)
                .date_naive()
                .to_string()
        );
        for (key, label) in [("plan", "明天"), ("nextWeek", "下周一")] {
            // Deliver a model-cited date across the same civil-day boundary.
            // The local deadline must use the message time, not inference time.
            let (_dir, h, mut v) = setup_at(false, at - 60_000);
            h.advance(60_500);
            let mut source = mine("om_civil", &format!("我{label}整理日报"));
            source["createTimeMs"] = json!(at);
            h.incoming.lock().unwrap().push(source);
            let grant = v.grants().unwrap()[0]["grantId"].clone();
            v.read_window(s(&grant), PERSON).unwrap();
            v.agent_tick().unwrap();
            h.push(answer(&json!({"tasks":[{
                "owner":1,"context":[],"object":"日报","title":"整理日报","date":label,"existing":null
            }]}).to_string()));
            extraction_tests::flush(&mut v, &h);
            let page = call(&mut v, "tasks.work", json!({}));
            let task = &page["tasks"][0];
            assert_eq!(task["dueDay"], entry[key]["dueDay"], "{entry}");
            assert_eq!(task["title"], entry[key]["title"], "{entry}");
            assert!(task["dueAtMs"].is_null());
            assert_eq!((h.count(), h.writes()), (1, 0));
        }
    }
}

#[test]
fn old_single_reply_prompts_do_not_restore_stale_drafts_or_grant_learning() {
    let (dir, h, mut v) = setup();
    // A manually configured, non-draft-only policy pauses on takeover.
    // The default inbox policy would already have cancelled the draft.
    let p = policy(&v);
    call(&mut v, "agent.policy.save", p);
    h.push(tool(
        "messages_reply",
        json!({
            "chatId":PERSON,"parentMessageId":"om_initial","text":"已有草稿","sourceDocumentIds":[]
        }),
    ));
    h.feed(&mut v, incoming(PERSON, "om_initial", "问题"));
    let a = approval(&v);
    let id = s(&a["taskId"]);
    call(
        &mut v,
        "agent.takeover",
        json!({"chatId":PERSON,"takenOver":true}),
    );
    v.agent_tick().unwrap();
    let old = v.agent_task(id).unwrap();
    assert_eq!(old["pauseSource"], "takeover");
    v.save_task(&merged(
        old,
        &json!({
            "taskId":"old-review","status":"waiting_owner","businessKey":"review:legacy",
            "review":{"candidate":true,"origin":id,"messageId":"om_old"},"pendingCalls":[]
        }),
    ))
    .unwrap();
    for _ in 0..2 {
        drop(v);
        v = restore(&dir, &h);
        let retired = v.agent_task("old-review").unwrap();
        assert_eq!(retired["status"], "cancelled");
        assert!(retired["review"].get("candidate").is_none());
        assert_eq!(v.agent_task(id).unwrap()["status"], "cancelled");
        assert_eq!(
            v.policy(&v.active_key().unwrap(), PERSON).unwrap()["takenOver"],
            true
        );
        assert_eq!(v.a_context(id).unwrap(), json!([]));
        for action in ["pause", "resume"] {
            assert_eq!(
                request(
                    &mut v,
                    "tasks.control",
                    json!({"taskId":"old-review","action":action})
                )["ok"],
                false
            );
        }
        assert_eq!(v.learning_view().unwrap()["enabled"], false);
    }
    call(
        &mut v,
        "agent.takeover",
        json!({"chatId":PERSON,"takenOver":false}),
    );
    v.agent_tick().unwrap();
    assert_eq!((h.count(), h.writes()), (1, 0));
}

#[test]
fn update_finishes_accepted_summary_and_organization_batches_before_restart() {
    for organize in [false, true] {
        let (_dir, h, mut v) = setup();
        v.startup_handled = true;
        let response = if organize {
            seed_pair(&v, "答复尽量简短。", "用短句。");
            assert_eq!(start_scan(&mut v)["memoryOrganization"]["batchCount"], 1);
            r#"{"groups":[]}"#
        } else {
            enable(&mut v);
            h.feed(&mut v, mine("om_learn", "先给结论"));
            call(&mut v, "agent.learnNow", json!({"modelFingerprint":fp()}));
            r#"{"notes":[]}"#
        };
        let count = h.count();
        let prepare =
            json!({"method":"runtime.prepareUpdate","requestId":"native-drain","params":{}});
        assert_eq!(v.handle(&prepare, true)["data"]["ready"], false);
        let other = merged(prepare.clone(), &json!({"requestId":"native-second"}));
        assert_eq!(v.handle(&other, true)["ok"], false);
        assert!(v.update_batches_pending());
        h.push(answer(response));
        v.tick().unwrap();
        assert!(!v.update_batches_pending());
        assert_eq!(h.count(), count + 1);
        assert_eq!(v.handle(&prepare, true)["data"]["ready"], true);
        v.agent.requested = true;
        v.tick().unwrap();
        assert!(v.agent.requested);
        assert_eq!(h.writes(), 0);
        let cancel = json!({"method":"runtime.cancelUpdate","requestId":"native-cancel","params":{"prepareId":"native-drain"}});
        assert_eq!(v.handle(&cancel, true)["data"]["released"], true);
        assert!(!v.paused && v.prepared_update.is_none());
    }
}

#[test]
fn manual_learning_keeps_chats_separate_and_does_not_absorb_late_replies() {
    let (_dir, h, mut v) = setup();
    enable(&mut v);
    h.feed(&mut v, mine("om_first", "先给结论"));
    h.expect_extraction();
    h.feed(
        &mut v,
        merged(mine("om_group", "小组规划"), &json!({"chatId":GROUP})),
    );
    let view = v.learning_view().unwrap();
    assert_eq!(view["manualCount"], 2);
    assert_eq!(view["manualChatIds"], json!([PERSON, GROUP]));
    assert!(view.get("manualChatId").is_none());
    next(&mut v, &h, r#"{"notes":[]}"#);
    assert_eq!(v.agent_snapshot().unwrap()["learning"]["running"], true);
    h.push(answer(r#"{"notes":[]}"#));
    h.feed(&mut v, mine("om_late", "下次学习"));
    assert_eq!(v.agent_snapshot().unwrap()["learning"]["running"], false);
    assert_eq!(sample_texts(&mut v), [json!("下次学习")]);
    assert_eq!(v.learning_view().unwrap()["last"]["count"], 2);
    let requests = h.requests.lock().unwrap();
    assert_eq!(requests.len(), 3);
    for (request, text) in requests[1..].iter().zip(["先给结论", "小组规划"]) {
        let input = parse(s(&request["messages"][1]["content"])).unwrap();
        assert_eq!(
            input,
            json!([{"actual":text,"preferenceOnly":true,"index":0}])
        );
    }
}

#[test]
fn failed_middle_batch_stops_and_retry_does_not_repeat_finished_work() {
    let (_dir, h, mut v) = setup();
    enable(&mut v);
    for i in 0..16 {
        if i > 0 {
            h.expect_extraction();
        }
        h.feed(&mut v, mine(&format!("om_long_{i}"), &"你好".repeat(200)));
    }
    h.expect_extraction();
    h.feed(
        &mut v,
        merged(mine("om_group", "小组规划"), &json!({"chatId":GROUP})),
    );
    let view = v.learning_view().unwrap();
    assert_eq!(items(&view["manualPlan"]).len(), 3);
    next(&mut v, &h, r#"{"notes":[]}"#);
    assert_eq!(v.learning_view().unwrap()["ready"], 9);
    h.push(answer("bad response"));
    v.agent_tick().unwrap();
    v.agent_tick().unwrap();
    assert_eq!(h.count(), 16 + 2);
    let view = v.agent_snapshot().unwrap();
    assert_eq!(view["learning"]["running"], false);
    assert!(s(&view["learning"]["error"]).contains("8 条样本已保留"));
    assert_eq!(v.learning_view().unwrap()["manualCount"], 9);
    next(&mut v, &h, r#"{"notes":[]}"#);
    h.push(answer(r#"{"notes":[]}"#));
    v.agent_tick().unwrap();
    assert_eq!(h.count(), 16 + 4);
    assert_eq!(v.learning_view().unwrap()["ready"], 0);
    assert_eq!(v.learning_view().unwrap()["last"]["count"], 9);
    assert!(v.agent_snapshot().unwrap()["learning"]["error"].is_null());
    assert!(
        v.proposals(&v.active_key().unwrap(), None)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn changed_notification_channel_keeps_separate_proposal_sources() {
    let (_dir, _host, mut v) = setup();
    enable(&mut v);
    let account = v.active_key().unwrap();
    for (channel, source) in [("邮件", "om_1"), ("电话", "om_2")] {
        let text =
            format!("项目进度有变化时先同步当前进度再通过{channel}通知项目组成员核对预计完成时间");
        assert!(
            v.learning_propose(&note(&v, &text, "preference", &[source]))
                .unwrap()
        );
    }
    let rows = v.proposals(&account, None).unwrap();
    assert_eq!(rows.len(), 2);
    for (channel, source) in [("邮件", "om_1"), ("电话", "om_2")] {
        let row = rows
            .iter()
            .find(|row| s(&row["text"]).contains(channel))
            .unwrap();
        assert_eq!(row["source"]["messageIds"], json!([source]));
    }
}

#[test]
fn typed_learning_hints_fit_with_a_full_batch_including_json_escaping() {
    let (_dir, _h, mut v) = setup();
    // Escaped quotes and backslashes cost more in a nested JSON message.
    for i in 0..10 {
        let category = if i % 2 == 0 {
            "knowledge"
        } else {
            "preference"
        };
        let text = format!("{i}{}", "\"\\\n".repeat(40));
        call(
            &mut v,
            "memory.save",
            json!({"chatId":PERSON,"category":category,"text":text,
            "expiresAtMs":null,"allowedChatIds":[PERSON]}),
        );
    }
    let job = json!({"accountKey":v.active_key().unwrap(),"chatId":PERSON});
    let mut messages = v.learning_prompt(&job, &json!([])).unwrap();
    let mut body = parse(s(&messages[1]["content"])).unwrap();
    let existing = body["existing"].take();
    assert!(items(&existing).len() >= 2 && items(&existing).len() < 10);
    assert!(json!(existing.to_string()).to_string().len() <= learning::HINT_BYTES + 4);
    // Reserve the entire sample and hint budgets, even if the last note
    // did not fit. Count the actual envelope, prompt and current tool.
    body["existing"] = json!([]);
    messages[1]["content"] = json!(body.to_string());
    let frame = json!({"messages":messages,"tools":tools(Some("memory_search"))});
    assert!(frame.to_string().len() + learning::SAMPLE_BYTES + learning::HINT_BYTES <= MODEL_BYTES);
}

#[test]
fn learning_preserves_identical_text_in_both_categories_without_sharing_other_chats() {
    let (_dir, h, mut v) = setup();
    enable(&mut v);
    let text = "先核实再同步";
    let save = |v: &mut Service, category: &str, text: &str, ids: V, scope: &str| {
        call(
            v,
            "memory.save",
            json!({"chatId":GROUP,"category":category,"text":text,
            "expiresAtMs":null,"allowedChatIds":ids,"scope":scope}),
        );
    };
    save(&mut v, "knowledge", text, json!([PERSON]), "chat");
    // A shared rule cannot suppress a preference in another chat.
    let preference = note(&v, text, "preference", &["om_new"]);
    assert!(v.learning_propose(&preference).unwrap());
    save(&mut v, "preference", text, json!([]), "global");
    save(&mut v, "knowledge", text, json!([PERSON]), "chat");
    save(
        &mut v,
        "preference",
        "未授权给本会话",
        json!([GROUP]),
        "chat",
    );
    save(&mut v, "knowledge", "仅保存", json!([]), "chat");
    h.feed(&mut v, mine("om_1", "好的"));
    next(&mut v, &h, r#"{"notes":[]}"#);
    let request = h.requests.lock().unwrap()[0].clone();
    let instruction = s(&request["messages"][0]["content"]);
    assert!(instruction.contains("同类内排重"));
    assert!(instruction.contains("knowledge（知识库）"));
    assert!(instruction.contains("preference（个人偏好）"));
    let data = parse(s(&request["messages"][1]["content"])).unwrap();
    assert_eq!(
        data["existing"],
        json!([
            {"category":"knowledge","text":text},
            {"category":"preference","text":text}
        ])
    );
    assert!(!v.learning_propose(&preference).unwrap());
    assert_eq!(h.writes(), 0);
}

#[test]
fn only_scoped_saved_memory_is_hinted_and_rephrased_notes_are_suppressed_or_merged() {
    let (_dir, h, mut v) = setup();
    enable(&mut v);
    let account = v.active_key().unwrap();
    let saved = "偏好简洁回复，先给结论。";
    for (chat, text) in [(GROUP, "其他群的内容"), (PERSON, saved)] {
        call(
            &mut v,
            "memory.save",
            json!({"chatId":chat,"category":"preference","text":text,"expiresAtMs":null,"allowedChatIds":[chat]}),
        );
    }
    h.feed(&mut v, mine("om_1", "好的"));
    next(
        &mut v,
        &h,
        r#"{"notes":[{"category":"preference","text":"喜欢简短回复，先给出结论","conflict":false,"indices":[0]}]}"#,
    );
    let input = parse(s(&h.requests.lock().unwrap()[0]["messages"][1]["content"])).unwrap();
    assert_eq!(
        input["existing"],
        json!([{"category":"preference","text":saved}])
    );
    assert_eq!(input["samples"][0]["actual"], "好的");
    assert_eq!(v.learning_view().unwrap()["ready"], 0);
    assert!(v.proposals(&account, None).unwrap().is_empty());
    let first = note(&v, "核实进度，然后同步风险", "knowledge", &["om_2"]);
    let reworded = note(&v, "核实进度，再同步风险。", "knowledge", &["om_3"]);
    assert!(v.learning_propose(&first).unwrap());
    assert!(v.learning_propose(&reworded).unwrap());
    let pending = v.proposals(&account, None).unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0]["observations"], 2);
    assert!(
        v.learning_propose(&note(
            &v,
            "不喜欢简短回复，先给出结论",
            "preference",
            &["om_4"]
        ))
        .unwrap()
    );
    let other = merged(
        note(&v, saved, "preference", &["om_5"]),
        &json!({"chatId":GROUP}),
    );
    assert!(v.learning_propose(&other).unwrap());
    let id = v.memories(&account).unwrap()[0]["memoryId"].clone();
    call(
        &mut v,
        "memory.manage",
        json!({"memoryId":id,"action":"global"}),
    );
    assert!(!v.learning_propose(&other).unwrap());
    assert_eq!(h.writes(), 0);
}

#[test]
fn confirm_with_scope_is_atomic_and_allows_explicit_global_for_either_category() {
    let (_dir, _host, mut v) = setup();
    let a = v.active_key().unwrap();
    let active = |v: &Service, c: &str| learning::applicable(v.memories(&a).unwrap(), c, v.now());
    v.learning_propose(&note(&v, "核实进度再同步", "knowledge", &["om_scoped"]))
        .unwrap();
    let id = v.proposals(&a, None).unwrap()[0]["memoryId"].clone();
    for invalid in [
        json!({"action":"confirm","scope":"global","allowedChatIds":[PERSON]}),
        json!({"action":"confirm","scope":"global","allowedChatIds":[],"globalKnowledgeApproved":true}),
        json!({"action":"confirm","scope":"chat","allowedChatIds":[PERSON,"oc_not_selected"]}),
        json!({"action":"confirm","scope":"chat","allowedChatIds":[PERSON,PERSON]}),
        json!({"action":"confirm","scope":"unknown","allowedChatIds":[]}),
        json!({"action":"dismiss","scope":"chat","allowedChatIds":[GROUP]}),
        json!({"action":"confirm","scope":"chat"}),
    ] {
        assert_eq!(
            request(
                &mut v,
                "memory.manage",
                merged(invalid, &json!({"memoryId":id}))
            )["ok"],
            false
        );
        assert_eq!(v.proposals(&a, None).unwrap().len(), 1);
        assert!(v.memories(&a).unwrap().is_empty());
    }
    call(
        &mut v,
        "memory.manage",
        json!({"memoryId":id,"action":"confirm","scope":"chat","allowedChatIds":[GROUP]}),
    );
    assert!(v.proposals(&a, None).unwrap().is_empty());
    assert!(active(&v, PERSON).is_empty());
    let saved = &active(&v, GROUP)[0];
    assert_eq!(saved["chatId"], PERSON);
    assert_eq!(saved["source"]["messageIds"], json!(["om_scoped"]));
    assert_eq!(saved["allowedChatIds"], json!([GROUP]));

    v.learning_propose(&note(&v, "回复偏好", "knowledge", &["om_other"]))
        .unwrap();
    let id = v.proposals(&a, None).unwrap()[0]["memoryId"].clone();
    call(
        &mut v,
        "memory.manage",
        json!({"memoryId":id,"action":"confirm","category":"preference","text":"先给结论","scope":"global","allowedChatIds":[]}),
    );
    assert_eq!(active(&v, PERSON)[0]["text"], "先给结论");
    assert_eq!(active(&v, GROUP).len(), 2);
    let rule = "IR 漏洞由供应商负责修复。";
    v.learning_propose(&note(&v, rule, "knowledge", &["om_rule"]))
        .unwrap();
    let id = v.proposals(&a, None).unwrap()[0]["memoryId"].clone();
    call(
        &mut v,
        "memory.manage",
        json!({"memoryId":id,"action":"confirm","scope":"global","allowedChatIds":[]}),
    );
    assert_eq!(active(&v, GROUP).len(), 3);
    assert_eq!(active(&v, PERSON).len(), 2);
    let rows = active(&v, OTHER_GROUP);
    let row = rows.iter().find(|m| m["memoryId"] == id).unwrap();
    assert_eq!(row["globalKnowledgeApproved"], true);
    assert_eq!(row["text"], rule);
    assert_eq!(row["source"]["messageIds"], json!(["om_rule"]));
    assert_eq!(
        learning::model_note(row, rule),
        json!({"category":"knowledge","text":rule})
    );
}

#[test]
fn legacy_categories_are_upgraded_on_disk_but_rejected_on_new_writes() {
    let (_dir, _h, mut v) = setup();
    let account = v.active_key().unwrap();
    v.learning_propose(&note(&v, "先核对依据", "knowledge", &["om_old"]))
        .unwrap();
    let waiting = v.proposals(&account, None).unwrap();
    let id = &waiting[0]["memoryId"];
    for input in [
        json!({"category":"style"}),
        json!({"category":"habit"}),
        json!({"category":"experience"}),
        json!({"kind":"relationship"}),
        json!({"category":"knowledge","kind":"owner_preference"}),
    ] {
        let create = json!({"chatId":PERSON,"text":"先核对依据","allowedChatIds":[PERSON],"expiresAtMs":null});
        assert_eq!(
            request(&mut v, "memory.save", merged(create, &input))["ok"],
            false
        );
        let confirm = json!({"action":"confirm","memoryId":id,"text":"核对依据"});
        assert_eq!(
            request(&mut v, "memory.manage", merged(confirm, &input))["ok"],
            false
        );
    }
    assert!(v.memories(&account).unwrap().is_empty());
    assert_eq!(v.proposals(&account, None).unwrap(), waiting);
}

#[test]
fn add_memory_saves_the_chosen_scope_without_an_edit_round_trip() {
    let (_dir, _host, mut v) = setup();
    let a = v.active_key().unwrap();
    let save = json!({"chatId":PERSON,"category":"preference","text":"预约时给两个时间","expiresAtMs":null,"allowedChatIds":[],"scope":"global"});
    for bad in [
        json!({"category":"unknown"}),
        json!({"category":"knowledge","globalKnowledgeApproved":true}),
        json!({"scope":"typo"}),
        json!({"allowedChatIds":[PERSON]}),
    ] {
        assert_eq!(
            request(&mut v, "memory.save", merged(save.clone(), &bad))["ok"],
            false
        );
        assert!(v.memories(&a).unwrap().is_empty());
    }
    call(&mut v, "memory.save", save.clone());
    assert_eq!(
        learning::applicable(v.memories(&a).unwrap(), GROUP, v.now()).len(),
        1
    );
    let id = v.memories(&a).unwrap()[0]["memoryId"].clone();
    call(
        &mut v,
        "memory.save",
        merged(
            save,
            &json!({"memoryId":id,"scope":"chat","allowedChatIds":[PERSON]}),
        ),
    );
    assert!(learning::applicable(v.memories(&a).unwrap(), GROUP, v.now()).is_empty());
    assert_eq!(
        learning::applicable(v.memories(&a).unwrap(), PERSON, v.now()).len(),
        1
    );
}

#[test]
fn global_knowledge_can_be_drafted_in_another_chat_but_cannot_bleed_into_unrelated_responses() {
    for (text, related) in [
        ("IR 漏洞由谁负责修复？", true),
        ("下周例会安排在哪天？", false),
    ] {
        let (_dir, h, mut v) = setup();
        let rule = "IR 漏洞由供应商负责修复。";
        let args = json!({"chatId":GROUP,"category":"knowledge","text":rule,
            "expiresAtMs":null,"scope":"global","allowedChatIds":[]});
        let result = call(&mut v, "memory.save", args);
        let row = &result["agent"]["memories"][0];
        assert_eq!(row["globalKnowledgeApproved"], true);
        assert_eq!(row["scope"], "global");
        call(
            &mut v,
            "memory.save",
            json!({"chatId":GROUP,"category":"knowledge",
            "text":"Fire 系统权限由管理员分配。","expiresAtMs":null,"scope":"global","allowedChatIds":[]}),
        );
        let found = v
            .task_memories(
                &json!({"accountKey":row["accountKey"],"chatId":PERSON}),
                "IR",
            )
            .unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0]["text"], rule);
        h.push(answer("我核对一下。"));
        h.feed(&mut v, incoming(PERSON, "om_question", text));
        let data = parse(s(&h.requests.lock().unwrap()[0]["messages"][1]["content"])).unwrap();
        assert_eq!(
            items(&data["references"]).len(),
            usize::from(related),
            "{data}"
        );
        if related {
            assert_eq!(
                data["references"][0],
                json!({"category":"knowledge","text":rule})
            );
        }
        assert!(!data.to_string().contains("globalKnowledgeApproved"));
        assert_eq!(h.writes(), 0);
    }
}

#[test]
fn a_scope_edit_keeps_citations_and_reclassification_drops_implicit_global_scope() {
    let (_dir, h, mut v) = setup();
    let a = v.active_key().unwrap();
    let original = merged(
        confirmed_row(&v, "rule", "规则　票据\n发票必须保存原件。"),
        &json!({"category":"knowledge","kind":"fact","knowledgeType":"rule","verification":"verified"}),
    );
    v.save_memory(&original).unwrap();
    let save = selected(
        &original,
        &["memoryId", "category", "text", "chatId", "expiresAtMs"],
    );
    call(
        &mut v,
        "memory.save",
        merged(save.clone(), &json!({"scope":"global","allowedChatIds":[]})),
    );
    let shared = &v.memories(&a).unwrap()[0];
    assert_eq!(shared["globalKnowledgeApproved"], true);
    assert_eq!(shared["source"], original["source"]);
    assert_eq!(shared["verification"], "verified");
    assert_eq!(shared["allowedChatIds"], json!([PERSON]));
    for category in ["preference", "knowledge"] {
        call(
            &mut v,
            "memory.save",
            merged(
                save.clone(),
                &json!({"category":category,"allowedChatIds":[PERSON]}),
            ),
        );
        let scoped = &v.memories(&a).unwrap()[0];
        assert_eq!(scoped["scope"], "chat");
        assert!(scoped.get("globalKnowledgeApproved").is_none());
        assert!(learning::applicable(v.memories(&a).unwrap(), GROUP, NOW).is_empty());
        call(
            &mut v,
            "memory.manage",
            json!({"memoryId":"rule","action":"global"}),
        );
    }
    assert_eq!((h.count(), h.writes()), (0, 0));
}

#[test]
fn editing_a_disabled_memory_keeps_it_disabled_until_explicitly_enabled() {
    let (_dir, _host, mut v) = setup();
    let a = v.active_key().unwrap();
    let save = json!({"chatId":PERSON,"category":"preference","text":"简洁答复","scope":"chat","allowedChatIds":[PERSON],"expiresAtMs":null});
    call(&mut v, "memory.save", save.clone());
    let id = v.memories(&a).unwrap()[0]["memoryId"].clone();
    call(
        &mut v,
        "memory.manage",
        json!({"memoryId":id,"action":"disable"}),
    );
    call(
        &mut v,
        "memory.save",
        merged(
            save,
            &json!({"memoryId":id,"text":"先给结论","scope":"global","allowedChatIds":[]}),
        ),
    );
    let rows = v.memories(&a).unwrap();
    assert_eq!(rows[0]["scope"], "global");
    assert_eq!(rows[0]["disabled"], true);
    assert!(learning::applicable(rows, GROUP, v.now()).is_empty());
    call(
        &mut v,
        "memory.manage",
        json!({"memoryId":id,"action":"enable"}),
    );
    assert_eq!(
        learning::applicable(v.memories(&a).unwrap(), GROUP, v.now())[0]["text"],
        "先给结论"
    );
}

#[test]
fn restore_selected_memory_scope_after_global_use_and_a_text_edit() {
    let (_dir, _host, mut v) = setup();
    let a = v.active_key().unwrap();
    for ids in [json!([GROUP]), json!([PERSON, GROUP]), json!([])] {
        let save = json!({"chatId":PERSON,"category":"preference","text":"先讲重点","scope":"chat","allowedChatIds":ids,"expiresAtMs":null});
        call(&mut v, "memory.save", save.clone());
        let id = v.memories(&a).unwrap()[0]["memoryId"].clone();
        call(
            &mut v,
            "memory.manage",
            json!({"memoryId":id,"action":"global"}),
        );
        call(
            &mut v,
            "memory.save",
            merged(
                save,
                &json!({"memoryId":id,"text":"先讲重点。","scope":"global","allowedChatIds":[]}),
            ),
        );
        assert_eq!(v.memories(&a).unwrap()[0]["scope"], "global");
        call(
            &mut v,
            "memory.manage",
            json!({"memoryId":id,"action":"chat"}),
        );
        let saved = &v.memories(&a).unwrap()[0];
        assert_eq!(saved["scope"], "chat");
        assert_eq!(saved["allowedChatIds"], ids);
    }
}
