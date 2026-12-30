//! Conversation summaries use a single owner-approved selection. Each proposed
//! memory has its own evidence and review, even when both come from one turn.
use super::*;

const QUESTION: &str = "报销时发票被占用怎么办？";
const ORIGINAL: &str = "先释放草稿占用。我习惯先给结论，再列步骤。";
const FEEDBACK: &str = "我释放了草稿占用，原单已通过。";

fn select(v: &mut Service) -> V {
    let page = call(
        v,
        "data.messages",
        json!({"chatId":GROUP,"summary":{"mode":"topic"}}),
    );
    assert_eq!(page["total"], 4);
    chosen(&page, &[0, 2, 3])
}

fn excerpt(v: &mut Service, h: &Mock) -> V {
    h.advance(31_000);
    let mut messages = [
        incoming(GROUP, "om_question", QUESTION),
        incoming(GROUP, "om_private", "没有选中的私人消息"),
        merged(mine("om_owner", ORIGINAL), &json!({"chatId":GROUP})),
        incoming(GROUP, "om_feedback", FEEDBACK),
    ];
    for (i, m) in messages.iter_mut().enumerate() {
        m["createTimeMs"] = json!(h.now() - 1000 + i as i64 * 100);
    }
    h.incoming.lock().unwrap().extend(messages);
    let grant = v.grants().unwrap()[0]["grantId"].clone();
    v.read_window(s(&grant), GROUP).unwrap();
    select(v)
}

fn knowledge() -> V {
    json!({"category":"knowledge","indices":[2,0],"case":{
        "problem":"报销时发票被占用","conditions":"草稿占用",
        "action":"释放草稿占用","result":"提问者反馈原单已通过"}})
}
fn preference() -> V {
    json!({"category":"preference","indices":[1],"text":"我习惯先给结论，再列步骤。"})
}
// Inbox reads classify each message using its account's current send ledger.
fn record_verified_send(db: &Connection, account: &str) {
    let op = json!({"operationId":"op","chatId":GROUP,"text":ORIGINAL,"parentMessageId":null,
        "authorization":{"approvalId":"approved","accountKey":account,"chatId":GROUP,
        "text":ORIGINAL,"parentMessageId":null,"approvedBy":"user","maxUses":1}});
    db.execute(
        "INSERT INTO operations VALUES (?,'op','approved',?,'receipt','verified','om_owner',NULL,?,?)",
        params![account,op.to_string(),NOW,NOW],
    ).unwrap();
}
fn summarize(v: &mut Service, h: &Mock, choice: &V, result: V) -> V {
    let before = h.count();
    h.push(answer(&result.to_string()));
    call(v, "agent.learnNow", choice.clone());
    v.agent_tick().unwrap();
    assert_eq!((h.count(), h.writes()), (before + 1, 0));
    let state = v.agent_snapshot().unwrap();
    assert_eq!(state["learning"]["running"], false);
    let summary = &state["learning"]["conversation"];
    assert_eq!(summary["id"], choice["selection"]["id"]);
    assert_eq!(summary["chatId"], GROUP);
    assert_eq!(summary["status"], "completed", "{summary}");
    summary["proposals"].clone()
}
fn quotes(v: &mut Service, id: &V) -> V {
    let view = call(v, "memory.list", json!({"section":"source","memoryId":id}));
    json!(
        items(&view["messages"])
            .iter()
            .map(|m| &m["text"])
            .collect::<Vec<_>>()
    )
}

#[test]
fn conversation_summary_can_cite_the_same_owner_message_for_both_categories() {
    let (_dir, h, mut v) = setup();
    let account = v.active_key().unwrap();
    let mut choice = excerpt(&mut v, &h);
    choice["selection"]["samples"] = json!([choice["selection"]["samples"][1]]);
    let k = json!({"category":"knowledge","indices":[0],"case":{
        "problem":"草稿占用","conditions":"未说明","action":"先释放草稿占用","result":"未说明"}});
    let p = merged(preference(), &json!({"indices":[0]}));
    let entries = summarize(&mut v, &h, &choice, json!({"notes":[k,p]}));
    let messages = h.requests.lock().unwrap()[0]["messages"].clone();
    let prompt = s(&messages[0]["content"]);
    assert!(prompt.contains("同一条样本可以同时提炼知识库和个人偏好"));
    assert!(prompt.contains("知识库可提多条，个人偏好最多一条"));
    assert!(prompt.contains("每批两类合计最多六条"));
    assert_eq!(
        items(&parse(s(&messages[1]["content"])).unwrap()["messages"]).len(),
        1
    );
    assert_eq!(items(&entries).len(), 2);
    assert!(v.memories(&account).unwrap().is_empty());
    for (i, category) in ["knowledge", "preference"].iter().enumerate() {
        let id = &entries[i]["memoryId"];
        assert_eq!(entries[i]["category"], *category);
        assert_eq!(entries[i]["indices"], json!([0]));
        assert_eq!(quotes(&mut v, id), json!([ORIGINAL]));
        call(
            &mut v,
            "memory.manage",
            json!({"action":"confirm","memoryId":id}),
        );
        let saved = v.memories(&account).unwrap();
        assert_eq!(saved.len(), i + 1);
        let note = saved.iter().find(|m| m["memoryId"] == *id).unwrap();
        assert_eq!(note["category"], *category);
        assert_eq!(note["scope"], "chat");
        assert_eq!(note["allowedChatIds"], json!([GROUP]));
        assert_eq!(note["source"]["messageIds"], json!(["om_owner"]));
    }
    assert!(v.proposals(&account, None).unwrap().is_empty());
    assert_eq!((h.count(), h.writes()), (1, 0));
}

#[test]
fn conversation_summary_reviews_each_category_with_only_its_own_selected_evidence() {
    for first in [0usize, 1] {
        let (_dir, h, mut v) = setup();
        let account = v.active_key().unwrap();
        let choice = excerpt(&mut v, &h);
        let entries = summarize(
            &mut v,
            &h,
            &choice,
            json!({"notes":[preference(),knowledge()]}),
        );
        assert!(v.memories(&account).unwrap().is_empty());
        let k = &entries[0]["memoryId"];
        let p = &entries[1]["memoryId"];
        assert_ne!(k, p);
        assert_eq!(
            entries,
            json!([
                {"category":"knowledge","memoryId":k,"indices":[0,2]},
                {"category":"preference","memoryId":p,"indices":[1]}
            ])
        );
        let mut notes = vec![];
        for (id, category, kind, refs) in [
            (
                k,
                "knowledge",
                "fact",
                json!(["om_question", "om_feedback"]),
            ),
            (p, "preference", "owner_preference", json!(["om_owner"])),
        ] {
            let mut note = call(
                &mut v,
                "memory.list",
                json!({"section":"proposal","memoryId":id}),
            );
            remove(&mut note, &["version"]);
            assert_eq!(note["category"], category);
            assert_eq!(note["kind"], kind);
            assert_eq!(note["pending"], true);
            assert_eq!(note["trust"], "third_party");
            assert_eq!(note["scope"], "chat");
            assert_eq!(note["allowedChatIds"], json!([GROUP]));
            assert_eq!(note["source"]["type"], "conversation_summary");
            assert_eq!(note["source"]["messageIds"], refs);
            notes.push(note);
        }
        assert_eq!(notes[0]["source"]["taskId"], notes[1]["source"]["taskId"]);
        assert_eq!(notes[1]["text"], preference()["text"]);
        assert_eq!(quotes(&mut v, k), json!([QUESTION, FEEDBACK]));
        assert_eq!(quotes(&mut v, p), json!([ORIGINAL]));

        let rest = &notes[1 - first];
        call(
            &mut v,
            "memory.manage",
            json!({"action":"dismiss","memoryId":notes[first]["memoryId"]}),
        );
        assert!(v.memories(&account).unwrap().is_empty());
        assert_eq!(v.proposals(&account, None).unwrap(), [rest.clone()]);
        let id = &rest["memoryId"];
        assert_eq!(
            quotes(&mut v, id),
            if first == 0 {
                json!([ORIGINAL])
            } else {
                json!([QUESTION, FEEDBACK])
            }
        );
        call(
            &mut v,
            "memory.manage",
            json!({"action":"confirm","memoryId":id}),
        );
        let saved = v.memories(&account).unwrap();
        assert_eq!(saved.len(), 1);
        for field in [
            "memoryId",
            "category",
            "kind",
            "text",
            "scope",
            "allowedChatIds",
            "source",
        ] {
            assert_eq!(saved[0][field], rest[field], "{field}");
        }
        assert_eq!(saved[0]["trust"], "owner");
        assert!(v.proposals(&account, None).unwrap().is_empty());
        assert_eq!((h.count(), h.writes()), (1, 0));
    }
}

#[test]
fn conversation_summary_accepts_an_empty_answer_or_only_an_owner_preference() {
    let (_dir, h, mut v) = setup();
    let account = v.active_key().unwrap();
    let mut choice = excerpt(&mut v, &h);
    assert_eq!(
        summarize(&mut v, &h, &choice, json!({"notes":[]})),
        json!([])
    );
    assert!(v.proposals(&account, None).unwrap().is_empty());
    choice["selection"]["id"] = json!("only-preference");
    let entries = summarize(&mut v, &h, &choice, json!({"notes":[preference()]}));
    let id = &entries[0]["memoryId"];
    assert_eq!(
        entries,
        json!([{"category":"preference","memoryId":id,"indices":[1]}])
    );
    assert!(v.memories(&account).unwrap().is_empty());
    assert_eq!(quotes(&mut v, id), json!([ORIGINAL]));
    assert_eq!(
        request(
            &mut v,
            "memory.manage",
            json!({"action":"confirm","memoryId":id,"scope":"chat","allowedChatIds":[GROUP,"oc_not_selected"]})
        )["ok"],
        false
    );
    call(
        &mut v,
        "memory.manage",
        json!({"action":"confirm","memoryId":id,"scope":"chat","allowedChatIds":[PERSON]}),
    );
    let saved = v.memories(&account).unwrap();
    assert_eq!(saved[0]["scope"], "chat");
    assert_eq!(saved[0]["chatId"], GROUP);
    assert_eq!(saved[0]["allowedChatIds"], json!([PERSON]));
}

#[test]
fn personal_handling_in_a_selection_needs_complete_owner_quotes_and_survives_only_unchanged_text() {
    let (_dir, h, mut v) = setup();
    let account = v.active_key().unwrap();
    let first = "项目交接我来当面谈。";
    let second = "我会亲自沟通人员调整。";
    let peer = "你能跟他们谈谈吗？";
    let mut messages = [
        incoming(GROUP, "om_q", peer),
        mine("om_owner1", first),
        mine("om_owner2", second),
    ];
    h.advance(31_000);
    for (i, m) in messages.iter_mut().enumerate() {
        m["chatId"] = json!(GROUP);
        m["createTimeMs"] = json!(h.now() - 1000 + i as i64 * 100);
    }
    h.incoming.lock().unwrap().extend(messages);
    let grant = v.grants().unwrap()[0]["grantId"].clone();
    v.read_window(s(&grant), GROUP).unwrap();
    let preview = call(
        &mut v,
        "data.messages",
        json!({"chatId":GROUP,"summary":{"mode":"topic"}}),
    );
    let choice = chosen(&preview, &[0, 1, 2]);
    let personal = json!({"category":"preference","indices":[2,1],
        "text":"项目人员变动时提醒我亲自沟通。","handlingProof":[second,first]});
    let entries = summarize(
        &mut v,
        &h,
        &choice,
        json!({"notes":[
            merged(personal.clone(), &json!({"indices":[0,1],"handlingProof":[peer,first]})),
            merged(personal.clone(), &json!({"handlingProof":["亲自沟通人员调整。",first]})),
            personal
        ]}),
    );
    assert_eq!(items(&entries).len(), 1);
    let id = &entries[0]["memoryId"];
    assert_eq!(quotes(&mut v, id), json!([first, second]));
    assert_eq!(
        v.proposals(&account, None).unwrap()[0]["source"]["personalHandling"],
        true
    );
    call(
        &mut v,
        "memory.manage",
        json!({"action":"confirm","memoryId":id,"category":"preference","text":"简要说明安排。"}),
    );
    let saved = &v.memories(&account).unwrap()[0];
    assert!(saved["source"].get("personalHandling").is_none());
    assert!(task_memory(saved).get("personalHandling").is_none());
}

#[test]
fn conversation_summary_skips_only_misattributed_preferences() {
    for (source, indices) in [
        ("peer", json!([0])),
        ("mixed", json!([1, 2])),
        ("agent_echo", json!([1])),
        ("unsure", json!([1])),
        ("wrong_sender", json!([1])),
    ] {
        let (dir, h, mut v) = setup();
        let account = v.active_key().unwrap();
        let mut choice = excerpt(&mut v, &h);
        if source == "agent_echo" {
            record_verified_send(&message_db(&dir, &v), &account);
            choice = select(&mut v);
            let data = v.conversation_payload(&choice["selection"]).unwrap();
            assert_eq!(data["messages"][1]["speaker"], "代理代发");
        } else if source == "wrong_sender" {
            assert_eq!(message_db(&dir,&v).execute("UPDATE messages SET message_json=json_set(message_json,'$.sender.id',?) WHERE message_id='om_owner'",[PEER]).unwrap(),1);
            choice = select(&mut v);
        } else if source == "unsure" {
            v.db.execute("INSERT INTO agent_operations VALUES('op','t',?,?,'auto:1','messages_reply','hash',?,'unknown',NULL,'p',1,?,?)",params![account,GROUP,json!({"chatId":GROUP,"text":ORIGINAL}).to_string(),NOW,NOW]).unwrap();
            choice = select(&mut v);
            let data = v.conversation_payload(&choice["selection"]).unwrap();
            assert_eq!(data["messages"][1]["speaker"], "来源待核对");
        }
        let mut candidate = preference();
        candidate["indices"] = indices;
        let entries = summarize(
            &mut v,
            &h,
            &choice,
            json!({"notes":[candidate,knowledge()]}),
        );
        let notes = v.proposals(&account, None).unwrap();
        assert_eq!(notes.len(), 1, "{source}");
        assert_eq!(notes[0]["category"], "knowledge");
        assert_eq!(
            entries,
            json!([{"category":"knowledge","memoryId":notes[0]["memoryId"],"indices":[0,2]}])
        );
        assert_eq!(
            quotes(&mut v, &notes[0]["memoryId"]),
            json!([QUESTION, FEEDBACK])
        );
        if source == "peer" {
            choice["selection"]["id"] = json!("peer-only");
            let result = summarize(&mut v, &h, &choice, json!({"notes":[candidate]}));
            assert_eq!(result, json!([]));
            assert_eq!(v.proposals(&account, None).unwrap(), notes);
        }
    }
}

#[test]
fn conversation_summary_source_never_labels_an_unverified_sender_as_me() {
    for conflicting_identity in [false, true] {
        let (dir, h, mut v) = setup();
        let account = v.active_key().unwrap();
        excerpt(&mut v, &h);
        if conflicting_identity {
            // The inbox classifies a different user's ID as a regular peer.
            // A non-user claiming the owner's ID has ambiguous attribution.
            assert_eq!(message_db(&dir,&v).execute("UPDATE messages SET message_json=json_set(message_json,'$.sender.type','app') WHERE message_id='om_owner'",[]).unwrap(),1);
        } else {
            v.db.execute("INSERT INTO agent_operations VALUES('op','t',?,?,'auto:1','messages_reply','hash',?,'unknown',NULL,'p',1,?,?)",params![account,GROUP,json!({"chatId":GROUP,"text":ORIGINAL}).to_string(),NOW,NOW]).unwrap();
        }
        let choice = select(&mut v);
        let payload = v.conversation_payload(&choice["selection"]).unwrap();
        assert_eq!(payload["messages"][1]["speaker"], "来源待核对");
        let k = merged(knowledge(), &json!({"indices":[1]}));
        let entries = summarize(&mut v, &h, &choice, json!({"notes":[k, preference()]}));
        assert_eq!(items(&entries).len(), 1);
        let view = call(
            &mut v,
            "memory.list",
            json!({"section":"source","memoryId":entries[0]["memoryId"]}),
        );
        assert_eq!(items(&view["messages"]).len(), 1);
        assert_eq!(view["messages"][0]["text"], ORIGINAL);
        assert_eq!(view["messages"][0]["sender"], "来源待核对");
    }
}

#[test]
fn conversation_summary_validates_the_entire_reply_before_writing_any_suggestion() {
    let (_dir, h, mut v) = setup();
    let account = v.active_key().unwrap();
    let choice = excerpt(&mut v, &h);
    let payload = v.conversation_payload(&choice["selection"]).unwrap();
    // Exercise the commit boundary against real selection and task records.
    // A successful empty result also gives us an unchanged ledger to compare.
    assert_eq!(
        summarize(&mut v, &h, &choice, json!({"notes":[]})),
        json!([])
    );
    let task = v
        .agent_tasks(&account, Some(GROUP))
        .unwrap()
        .into_iter()
        .find(|t| t["learning"]["selection"] == choice["selection"])
        .unwrap();
    let k = knowledge();
    let p = preference();
    let mut invalid = vec![
        json!({}),
        k["case"].clone(),
        json!({"notes":{}}),
        json!({"notes":[null]}),
        json!({"notes":[k,p],"category":"knowledge"}),
        json!({"notes":[k,k]}),
        json!({"notes":[p,p]}),
        json!({"notes":[k,p,p]}),
        json!({"notes":[k,{"category":"preference","text":"遗漏依据"}]}),
        json!({"notes":[p,{"category":"knowledge","indices":[0],"text":"未提供案例"}]}),
        json!({"notes":[k,{"category":"preference","indices":[1],"case":k["case"]}]}),
        json!({"notes":[p,merged(k.clone(),&json!({"indices":[0,3]}))]}),
    ];
    for extra in [
        json!({"category":"style"}),
        json!({"scope":"global"}),
        json!({"allowedChatIds":[PERSON]}),
        json!({"source":{"messageIds":["om_private"]}}),
        json!({"memoryId":"owner"}),
        json!({"case":k["case"]}),
        json!({"text":" "}),
        json!({"text":"先说结论\n再列步骤"}),
        json!({"text":false}),
        json!({"indices":[]}),
        json!({"indices":[1,1]}),
        json!({"indices":[3]}),
        json!({"indices":[-1]}),
        json!({"indices":[1.5]}),
        json!({"indices":["1"]}),
        json!({"indices":1}),
        json!({"indices":null}),
    ] {
        invalid.push(json!({"notes":[k,merged(p.clone(),&extra)]}));
    }
    for body in invalid {
        let err = v
            .conversation_finish(&task, &payload, &answer(&body.to_string()))
            .unwrap_err();
        assert_eq!(err.kind, "protocol", "{body}");
        assert!(v.proposals(&account, None).unwrap().is_empty(), "{body}");
    }
    let reply = answer(&json!({"notes":[k,p]}).to_string());
    v.db.execute_batch("CREATE TEMP TRIGGER fail_second_proposal BEFORE INSERT ON agent_memory_proposals
        WHEN json_extract(NEW.memory_json,'$.category')='preference' AND EXISTS(SELECT 1 FROM agent_memory_proposals)
        BEGIN SELECT RAISE(ABORT,'fixture'); END;").unwrap();
    assert_eq!(
        v.conversation_finish(&task, &payload, &reply)
            .unwrap_err()
            .kind,
        "storage"
    );
    assert!(v.proposals(&account, None).unwrap().is_empty());
    assert!(v.memories(&account).unwrap().is_empty());
    assert_eq!(v.agent_task(s(&task["taskId"])).unwrap(), task);
}

#[test]
fn conversation_summary_deduplicates_each_category_without_swallowing_shared_sources() {
    for existing in ["knowledge", "preference"] {
        let (_dir, h, mut v) = setup();
        let account = v.active_key().unwrap();
        let mut choice = excerpt(&mut v, &h);
        let k = merged(knowledge(), &json!({"indices":[0,1,2]}));
        let p = preference();
        let first = if existing == "knowledge" { &k } else { &p };
        let entries = summarize(&mut v, &h, &choice, json!({"notes":[first]}));
        let id = &entries[0]["memoryId"];
        call(
            &mut v,
            "memory.manage",
            json!({"action":"confirm","memoryId":id}),
        );
        let saved = v.memories(&account).unwrap();
        assert_eq!(saved.len(), 1);
        choice["selection"]["id"] = json!("another-turn");
        let next = summarize(&mut v, &h, &choice, json!({"notes":[k,p]}));
        let expected = if existing == "knowledge" { &p } else { &k };
        let pending = v.proposals(&account, None).unwrap();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0]["category"], expected["category"]);
        assert_eq!(
            next,
            json!([{"memoryId":pending[0]["memoryId"],"category":expected["category"],"indices":expected["indices"]}])
        );
        assert_eq!(v.memories(&account).unwrap(), saved);
    }
}

#[test]
fn conversation_summary_returns_each_pending_id_once_with_its_own_evidence() {
    let (_dir, h, mut v) = setup();
    let account = v.active_key().unwrap();
    let choice = excerpt(&mut v, &h);
    // The two phrasings differ before local matching ignores the optional 的.
    let step = json!({"category":"knowledge","knowledgeType":"procedure","title":"发票占用",
        "text":"先释放草稿占用再提交原单","verification":"pending","indices":[0,1]});
    let variant = merged(step.clone(), &json!({"text":"先释放草稿的占用再提交原单"}));
    let outcome = json!({"category":"knowledge","knowledgeType":"fact","title":"原单状态",
        "text":"提问者反馈释放占用后原单通过。","verification":"pending","indices":[2]});
    let entries = summarize(
        &mut v,
        &h,
        &choice,
        json!({"notes":[step,outcome,variant,preference()]}),
    );
    let pending = v.proposals(&account, None).unwrap();
    assert_eq!(pending.len(), 3);
    let step_id = &pending[0]["memoryId"];
    let outcome_id = &pending[1]["memoryId"];
    let preference_id = &pending[2]["memoryId"];
    assert_eq!(
        entries,
        json!([
            {"category":"knowledge","memoryId":step_id,"indices":[0,1]},
            {"category":"knowledge","memoryId":outcome_id,"indices":[2]},
            {"category":"preference","memoryId":preference_id,"indices":[1]}
        ])
    );
    assert_eq!(quotes(&mut v, step_id), json!([QUESTION, ORIGINAL]));
    assert_eq!(quotes(&mut v, outcome_id), json!([FEEDBACK]));
    assert_eq!(quotes(&mut v, preference_id), json!([ORIGINAL]));
    assert!(v.memories(&account).unwrap().is_empty());
}

#[test]
fn conversation_summary_rechecks_authorship_after_inference_and_before_either_write() {
    let (dir, h, mut v) = setup();
    let choice = excerpt(&mut v, &h);
    let db = message_db(&dir, &v);
    let key = v.active_key().unwrap();
    let data = v.conversation_payload(&choice["selection"]).unwrap();
    assert_eq!(data["messages"][1]["speaker"], "本人");
    *h.before_model_return.lock().unwrap() = Some(Box::new(move || {
        record_verified_send(&db, &key);
    }));
    h.push(answer(
        &json!({"notes":[knowledge(),preference()]}).to_string(),
    ));
    call(&mut v, "agent.learnNow", choice);
    v.agent_tick().unwrap();
    let account = v.active_key().unwrap();
    assert_eq!((h.count(), h.writes()), (1, 0));
    let current = select(&mut v);
    let data = v.conversation_payload(&current["selection"]).unwrap();
    assert_eq!(data["messages"][1]["speaker"], "代理代发");
    assert!(v.proposals(&account, None).unwrap().is_empty());
    assert!(v.memories(&account).unwrap().is_empty());
}

#[test]
fn conversation_summary_binds_quote_access_to_each_proposal_and_the_original_grant() {
    let (_dir, h, mut v) = setup();
    let account = v.active_key().unwrap();
    let choice = excerpt(&mut v, &h);
    let entries = summarize(
        &mut v,
        &h,
        &choice,
        json!({"notes":[knowledge(),preference()]}),
    );
    let k = &entries[0]["memoryId"];
    let p = &entries[1]["memoryId"];
    let original = v
        .proposals(&account, None)
        .unwrap()
        .into_iter()
        .find(|m| m["memoryId"] == *p)
        .unwrap();
    for ids in [
        json!(["om_question", "om_feedback"]),
        json!(["om_private"]),
        json!(["om_owner", "om_question"]),
    ] {
        let mut tampered = original.clone();
        tampered["source"]["messageIds"] = ids;
        v.save_proposal(&tampered).unwrap();
        assert_eq!(quotes(&mut v, p), json!([]));
        assert_eq!(quotes(&mut v, k), json!([QUESTION, FEEDBACK]));
    }
    v.save_proposal(&original).unwrap();
    assert_eq!(quotes(&mut v, p), json!([ORIGINAL]));
    call(
        &mut v,
        "reading.revoke",
        json!({"grantId":choice["selection"]["grantId"]}),
    );
    call(
        &mut v,
        "reading.inbox",
        json!({"confirm":true,"drafts":false,"modelFingerprint":null}),
    );
    assert_eq!(quotes(&mut v, p), json!([]));
    assert_eq!(quotes(&mut v, k), json!([]));
    assert_eq!((h.count(), h.writes()), (1, 0));
}

#[test]
fn conversation_summary_retains_only_evidence_still_needed_by_pending_reviews() {
    for first in [0usize, 1] {
        let (_dir, h, mut v) = setup();
        let choice = excerpt(&mut v, &h);
        // The question is selected but neither proposal cites it.
        let k = json!({"category":"knowledge","indices":[2],"case":{
            "problem":"草稿占用","conditions":"未说明","action":"释放草稿占用","result":"原单已通过"}});
        let entries = summarize(&mut v, &h, &choice, json!({"notes":[k,preference()]}));
        let review = |v: &mut Service, index: usize| {
            let action = if index == 0 { "dismiss" } else { "confirm" };
            call(
                v,
                "memory.manage",
                json!({"action":action,"memoryId":entries[index]["memoryId"]}),
            );
        };
        // Finish the separate task recognizer's use of the owner's reply.
        h.expect_extraction();
        extraction_tests::flush(&mut v, &h);
        h.advance(6 * DAY);
        v.retention_tick().unwrap();
        assert_eq!(v.list_messages(GROUP, None).unwrap().len(), 4);
        h.advance(2 * DAY);
        v.retention_tick().unwrap();
        assert_eq!(v.list_messages(GROUP, None).unwrap().len(), 2);
        assert_eq!(quotes(&mut v, &entries[0]["memoryId"]), json!([FEEDBACK]));
        assert_eq!(quotes(&mut v, &entries[1]["memoryId"]), json!([ORIGINAL]));

        review(&mut v, first);
        h.advance(HOUR);
        v.retention_tick().unwrap();
        let remaining = if first == 0 { ORIGINAL } else { FEEDBACK };
        let messages = v.list_messages(GROUP, None).unwrap();
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0]["text"], remaining);
        assert_eq!(
            quotes(&mut v, &entries[1 - first]["memoryId"]),
            json!([remaining])
        );
        review(&mut v, 1 - first);
        h.advance(HOUR);
        v.retention_tick().unwrap();
        assert!(v.list_messages(GROUP, None).unwrap().is_empty());
        assert_eq!(h.writes(), 0);
    }
}
