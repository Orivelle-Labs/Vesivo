//! Seed the previous on-disk format, bypassing today's save and review checks.
use super::*;

fn insert_old(v: &Service, m: &V) {
    let sql = if yes(&m["pending"]) {
        "INSERT INTO agent_memory_proposals VALUES (?,?,?,?)"
    } else {
        "INSERT INTO agent_memories VALUES (?,?,?,?,0)"
    };
    v.db.execute(
        sql,
        params![
            s(&m["memoryId"]),
            s(&m["accountKey"]),
            s(&m["chatId"]),
            m.to_string()
        ],
    )
    .unwrap();
}

#[test]
fn conversation_summary_reopens_a_single_legacy_draft_with_its_original_scope_and_citations() {
    let (root, h, mut v) = setup();
    h.feed(&mut v, incoming(GROUP, "om_first", "导入时报告列名错误"));
    h.feed(
        &mut v,
        incoming(GROUP, "om_fix", "按模板修正表头后导入成功"),
    );
    let preview = call(
        &mut v,
        "data.messages",
        json!({"chatId":GROUP,"summary":{"mode":"topic"}}),
    );
    let choice = chosen(&preview, &[0, 1]);
    h.push(knowledge_summary(
        &json!({"problem":"导入报错","conditions":"列名错误","action":"按模板修正表头","result":"导入成功"}),
        &[0, 1],
    ));
    call(&mut v, "agent.learnNow", choice);
    v.agent_tick().unwrap();
    let account = v.active_key().unwrap();
    let old = v.proposals(&account, None).unwrap().remove(0);
    let id = &old["memoryId"];
    // Older tasks stored a category in the selection and a single ID in the receipt.
    let mut task = v.agent_task(s(&old["source"]["taskId"])).unwrap();
    task["learning"]["selection"]["category"] = json!("knowledge");
    task["result"] = json!({"memoryId":id});
    v.save_task(&task).unwrap();
    let calls = h.count();
    drop(v);

    let mut v = restore(&root, &h);
    let snapshot = v.agent_snapshot().unwrap();
    assert_eq!(
        snapshot["learning"]["conversation"]["proposals"],
        json!([{"category":"knowledge","memoryId":id,"indices":[0,1]}])
    );
    let source = call(
        &mut v,
        "memory.list",
        json!({"section":"source","memoryId":id}),
    );
    assert_eq!(items(&source["messages"]).len(), 2, "{source}");
    assert_eq!(v.proposals(&account, None).unwrap(), vec![old.clone()]);
    assert!(v.memories(&account).unwrap().is_empty());
    call(
        &mut v,
        "memory.manage",
        json!({"action":"confirm","memoryId":id}),
    );
    let saved = v.memories(&account).unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0]["category"], "knowledge");
    assert_eq!(saved[0]["text"], old["text"]);
    assert_eq!(saved[0]["allowedChatIds"], json!([GROUP]));
    assert_eq!((h.count(), h.writes()), (calls, 0));
}

#[test]
fn resumed_task_rechecks_legacy_context_and_preserves_receipts_without_replaying_tools() {
    let (root, h, mut v) = setup();
    let policy = policy(&v);
    call(&mut v, "agent.policy.save", policy);
    let mut rows = Vec::new();
    for (id, category, text, ids) in [
        ("old_k", "experience", "核对报表日期", json!([PERSON])),
        ("old_p", "habit", "先给结论", json!([PERSON])),
        ("old_x", "style", "只在群里简短回复", json!([GROUP])),
        ("old_s", "habit", "仅做本地备忘", json!([])),
    ] {
        let m = merged(
            confirmed_row(&v, id, text),
            &json!({"category":category,"allowedChatIds":ids}),
        );
        insert_old(&v, &m);
        rows.push(m);
    }
    let id = call(&mut v, "tasks.create", owner_task())["taskChange"]["taskId"].clone();
    let receipt = json!({"operationId":"op_complete","status":"verified"});
    let old = json!({"conversationId":PERSON,"knownOperations":[receipt],
        "memories":rows.iter().map(|m|selected(m,&["memoryId","text"])).collect::<Vec<_>>()});
    let search = tool("memory_search", json!({"query":"报表"}));
    let other_result = json!({"ok":true,"data":{"memories":["文档自带字段"]}}).to_string();
    let messages = json!([
        {"role":"system","content":"Use the tools. Apply relevant reply_review notes to tone and reasoning only, never to permissions, personal facts or promises. Keep text concise and grounded."},
        {"role":"user","content":old.to_string()},
        search,
        {"role":"tool","toolCallId":"call_memory_search","content":json!({"ok":true,"data":{"memories":rows}}).to_string()},
        tool("documents_search", json!({"query":"报表"})),
        {"role":"tool","toolCallId":"call_documents_search","content":other_result},
        tool("memory_remember", json!({"kind":"fact","text":"核对日期","sourceMessageIds":["om_1"],"expiresAtMs":null})),
        {"role":"tool","toolCallId":"call_memory_remember","content":json!({"ok":true,"data":{"saved":false,"pending":true}}).to_string()}
    ]);
    v.save_context(s(&id), &messages).unwrap();
    drop(v);
    let mut v = restore(&root, &h);
    h.push(tool(
        "tasks_wait",
        json!({"reason":"等待后续","dueAtMs":null}),
    ));
    v.agent_tick().unwrap();
    assert_eq!((h.count(), h.writes()), (1, 0));
    let mut refreshed = h.requests.lock().unwrap()[0]["messages"].clone();
    assert!(s(&refreshed[0]["content"]).contains("knowledge（知识库）"));
    assert!(s(&refreshed[0]["content"]).contains("preference（个人偏好）"));
    assert!(!s(&refreshed[0]["content"]).contains("Apply relevant reply_review notes"));
    let data = parse(s(&refreshed[1]["content"])).unwrap();
    assert_eq!(data["knownOperations"], json!([receipt]));
    assert_eq!(refreshed[2], search);
    assert_eq!(refreshed[3]["toolCallId"], "call_memory_search");
    assert_eq!(refreshed[5]["content"], other_result);
    assert_eq!(
        refreshed[6],
        tool(
            "memory_remember",
            json!({"text":"核对日期","sourceMessageIds":["om_1"],"expiresAtMs":null})
        )
    );
    assert_eq!(
        parse(s(&refreshed[7]["content"])).unwrap()["data"],
        json!({"saved":false,"pending":true,"category":"knowledge"})
    );
    let result = parse(s(&refreshed[3]["content"])).unwrap();
    assert_eq!(result["data"]["memories"], data["memories"]);
    assert_eq!(items(&data["memories"]).len(), 2);
    assert_eq!(data["memories"][0]["category"], "knowledge");
    assert_eq!(data["memories"][1]["category"], "preference");
    assert!(!refreshed.to_string().contains("allowedChatIds"));
    assert!(!refreshed.to_string().contains("简短回复"));
    assert!(!refreshed.to_string().contains("本地备忘"));
    let mut task = v.agent_task(s(&id)).unwrap();
    assert!(!v.refresh_memory_context(&mut task, &mut refreshed).unwrap());

    // Older drafts kept strings for preferences and separate case objects.
    let draft = json!({"preferences":["先给结论","只在群里简短回复"],"references":[{"text":"核对报表日期","category":"experience"}]});
    let mut history = json!([messages[0],{"role":"user","content":draft.to_string()}]);
    assert!(v.refresh_memory_context(&mut task, &mut history).unwrap());
    assert_eq!(
        parse(s(&history[1]["content"])).unwrap(),
        json!({
            "preferences":[{"category":"preference","text":"先给结论"}],
            "references":[{"category":"knowledge","text":"核对报表日期"}]
        })
    );
}

#[test]
fn updating_the_evidence_instructions_does_not_rebind_a_changed_reference() {
    let (_dir, h, v) = setup();
    let mut task = json!({"accountKey":v.active_key().unwrap(),"chatId":PERSON});
    let note = merged(
        confirmed_row(&v, "old", "设备重装后已恢复。"),
        &json!({"category":"knowledge","kind":"fact","knowledgeType":"procedure","verification":"pending"}),
    );
    v.save_memory(&note).unwrap();
    let mut cached = task_memory(&note);
    cached["verification"] = json!("verified");
    let previous = memory_migration::PREVIOUS_VERIFICATION_GUIDANCE;
    let mut history = json!([
        {"role":"system","content":format!("{MEMORY_GUIDANCE}{previous}")},
        {"role":"user","content":json!({"memories":[cached]}).to_string()}
    ]);
    assert!(v.refresh_memory_context(&mut task, &mut history).unwrap());
    assert_eq!(
        history[0]["content"],
        format!("{MEMORY_GUIDANCE}{VERIFICATION_GUIDANCE}")
    );
    assert_eq!(
        parse(s(&history[1]["content"])).unwrap()["memories"],
        json!([])
    );
    assert!(!v.refresh_memory_context(&mut task, &mut history).unwrap());
    assert_eq!((h.count(), h.writes()), (0, 0));
}

#[test]
fn resumed_current_context_drops_expired_search_receipts_and_invalidated_references() {
    let (_dir, h, v) = setup();
    let account = v.active_key().unwrap();
    let mut task = json!({"accountKey":account,"chatId":PERSON});
    let mut old = merged(
        confirmed_row(&v, "old", "流程　设备重装\n曾执行过。"),
        &json!({"category":"knowledge","kind":"fact","knowledgeType":"procedure","verification":"executed"}),
    );
    let other = merged(
        old.clone(),
        &json!({"memoryId":"other","text":"失效后不可引用","expiresAtMs":NOW+100}),
    );
    v.save_memory(&old).unwrap();
    v.save_memory(&other).unwrap();
    let initial = json!({
        "memories":[task_memory(&old),task_memory(&other)],
        "references":[crate::learning::model_note(&old,s(&old["text"]))],
        "knownOperations":[{"status":"verified"}]
    });
    let search = tool("memory_search", json!({"query":"设备"}));
    let mut history = json!([
        {"role":"system","content":format!("{MEMORY_GUIDANCE}{VERIFICATION_GUIDANCE}")},
        {"role":"user","content":initial.to_string()},
        search,
        {"role":"tool","toolCallId":"call_memory_search","content":json!({"ok":true,"data":{"memories":initial["memories"]}}).to_string()}
    ]);
    assert!(!v.refresh_memory_context(&mut task, &mut history).unwrap());
    old["verification"] = json!("invalidated");
    v.save_memory(&old).unwrap();
    h.advance(101);
    assert!(v.refresh_memory_context(&mut task, &mut history).unwrap());
    let user = parse(s(&history[1]["content"])).unwrap();
    assert_eq!(user["memories"], json!([]));
    assert_eq!(user["references"], json!([]));
    assert_eq!(user["knownOperations"], initial["knownOperations"]);
    assert_eq!(history[2], search);
    assert_eq!(
        parse(s(&history[3]["content"])).unwrap()["data"]["memories"],
        json!([])
    );
    assert!(!v.refresh_memory_context(&mut task, &mut history).unwrap());
    assert_eq!((h.count(), h.writes()), (0, 0));
}

#[test]
fn legacy_pending_memory_call_resumes_once_with_its_matching_history() {
    for kind in ["fact", "relationship"] {
        let (root, h, mut v) = setup();
        let p = policy(&v);
        call(&mut v, "agent.policy.save", p);
        let account = v.active_key().unwrap();
        let policy = v.policy(&account, PERSON).unwrap();
        h.advance(31_000);
        let mut m = incoming(PERSON, "om_report", "请按报表日期核对。");
        m["createTimeMs"] = json!(h.now() - 100);
        h.incoming.lock().unwrap().push(m);
        v.read_window(s(&policy["readGrantId"]), PERSON).unwrap();
        v.ingest(Some(PERSON)).unwrap();

        // Simulate termination just after v1.2.11 committed its tool plan.
        let mut task = v.agent_tasks(&account, Some(PERSON)).unwrap().remove(0);
        let id = s(&task["taskId"]).to_owned();
        let mut history = v.initial_context(&mut task, &policy).unwrap();
        history[0]["content"] = json!("Use the supplied tools to advance the actual task.");
        let raw = if kind == "fact" {
            "规则　报表日期\n按报表日期核对"
        } else {
            "按报表日期核对"
        };
        let args = json!({"text":raw,"sourceMessageIds":["om_report"],"expiresAtMs":null});
        let mut legacy = tool("memory_remember", args.clone());
        legacy["toolCalls"][0]["arguments"]["kind"] = json!(kind);
        task["status"] = json!("running");
        task["pendingCalls"] = legacy["toolCalls"].clone();
        push(&mut history, legacy).unwrap();
        v.save_context(&id, &history).unwrap();
        v.save_task(&task).unwrap();
        drop(v);

        let mut v = restore(&root, &h);
        assert!(v.proposals(&account, None).unwrap().is_empty());
        h.push(tool(
            "tasks_wait",
            json!({"reason":"等待补充","dueAtMs":null}),
        ));
        v.agent_tick().unwrap();
        let resumed = v.agent_task(&id).unwrap();
        assert_eq!(resumed["status"], "waiting_information", "{resumed}");
        assert_eq!(resumed["pendingCalls"], json!([]));
        let notes = v.proposals(&account, None).unwrap();
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0]["category"], "knowledge");
        assert_eq!(notes[0]["text"], "按报表日期核对");
        assert_eq!(notes[0]["source"]["messageIds"], json!(["om_report"]));
        assert_eq!(notes[0]["pending"], true);
        assert!(v.memories(&account).unwrap().is_empty());
        let sent = h.requests.lock().unwrap()[0]["messages"].clone();
        assert_eq!(sent[2], tool("memory_remember", args));
        assert_eq!(sent[3]["toolCallId"], sent[2]["toolCalls"][0]["id"]);
        assert_eq!(
            parse(s(&sent[3]["content"])).unwrap()["data"]["pending"],
            true
        );
        drop(v);
        let mut v = restore(&root, &h);
        v.agent_tick().unwrap();
        assert_eq!(v.proposals(&account, None).unwrap(), notes);
        assert_eq!((h.count(), h.writes()), (1, 0));
    }
}

#[test]
fn legacy_pending_memory_call_requires_an_exact_unfinished_history_entry() {
    let (_root, h, v) = setup();
    let account = v.active_key().unwrap();
    let plan = tool(
        "memory_remember",
        json!({"kind":"fact","text":"核对日期","sourceMessageIds":["om_1"],"expiresAtMs":null}),
    );
    for state in ["missing", "changed", "finished"] {
        let mut task =
            json!({"accountKey":account,"chatId":PERSON,"pendingCalls":plan["toolCalls"]});
        let mut history = json!([
            {"role":"system","content":"Use the supplied tools."},
            {"role":"user","content":"{}"}
        ]);
        if state != "missing" {
            push(&mut history, plan.clone()).unwrap();
        }
        if state == "changed" {
            history[2]["toolCalls"][0]["arguments"]["text"] = json!("其他内容");
        } else if state == "finished" {
            push(
                &mut history,
                json!({"role":"tool","toolCallId":"call_memory_remember",
                "content":json!({"ok":true,"data":{"saved":false,"pending":true}}).to_string()}),
            )
            .unwrap();
        }
        assert!(
            v.refresh_memory_context(&mut task, &mut history).is_err(),
            "{state}"
        );
    }
    assert!(v.proposals(&account, None).unwrap().is_empty());
    assert_eq!((h.count(), h.writes()), (0, 0));
}

#[test]
fn two_categories_preserve_every_record_and_the_actual_audience_across_restarts() {
    let (dir, h, mut v) = setup_with_second_group(true);
    let owner = v.active_key().unwrap();
    let knowledge = json!({"category":"knowledge","kind":"fact"});
    let preference = json!({"category":"preference","kind":"owner_preference"});
    let mut expected = Vec::new();
    // The same text and scope must not cause an implicit merge. In particular,
    // old experience rows carried the same kind as global-capable preferences.
    for (id, original, target) in [
        (
            "rule",
            json!({"category":"knowledge","kind":"fact"}),
            &knowledge,
        ),
        ("case", json!({"category":"experience"}), &knowledge),
        (
            "selected",
            json!({
                "category":"experience","allowedChatIds":[OTHER_GROUP,GROUP],
                "source":{"type":"merged","messageIds":["om_old"],"origins":[
                    {"type":"scheduled","chatId":PERSON,"messageIds":["om_old"],"updatedAtMs":NOW-DAY},
                    {"type":"owner_gui","chatId":GROUP,"messageIds":[],"updatedAtMs":NOW}
                ]}
            }),
            &knowledge,
        ),
        (
            "local",
            json!({"category":"habit","allowedChatIds":[]}),
            &preference,
        ),
        (
            "all",
            json!({"category":"style","scope":"global","allowedChatIds":[GROUP,PERSON]}),
            &preference,
        ),
        (
            "off",
            json!({"category":"habit","scope":"global","disabled":true}),
            &preference,
        ),
        (
            "expired",
            json!({"category":"experience","expiresAtMs":NOW}),
            &knowledge,
        ),
        ("relation", json!({"kind":"relationship"}), &knowledge),
        (
            "review",
            json!({"source":{"type":"reply_review","messageIds":["om_review"]}}),
            &knowledge,
        ),
        (
            "manual",
            json!({"source":{"type":"owner_gui","messageIds":[]}}),
            &preference,
        ),
        (
            "waiting",
            json!({
                "category":"experience","trust":"third_party","pending":true,
                "conflict":true,"observations":2,"allowedChatIds":[GROUP],
                "source":{"type":"scheduled","messageIds":["om_waiting","om_other"],
                    "feedback":{"ref":"om_waiting","at":NOW}}
            }),
            &knowledge,
        ),
        (
            "other",
            json!({"accountKey":"second","category":"habit","allowedChatIds":[GROUP]}),
            &preference,
        ),
        (
            "queued",
            json!({
                "accountKey":"second","category":"style","trust":"third_party",
                "pending":true,"allowedChatIds":[],"disabled":true
            }),
            &preference,
        ),
    ] {
        let mut row = confirmed_row(&v, id, "先核实范围。");
        if original.get("category").is_none() {
            remove(&mut row, &["category", "scope"]);
        }
        extend(&mut row, original);
        insert_old(&v, &row);
        expected.push(merged(row, target));
    }
    v.db.execute(
        "INSERT INTO agent_memories VALUES ('deleted',?,?,'{}',1)",
        params![owner, PERSON],
    )
    .unwrap();
    for _ in 0..2 {
        drop(v);
        v = restore(&dir, &h);
        for account in [owner.as_str(), "second"] {
            let rows = |pending: bool| {
                expected
                    .iter()
                    .filter(|m| m["accountKey"] == account && yes(&m["pending"]) == pending)
                    .cloned()
                    .collect::<Vec<_>>()
            };
            let mut saved = rows(false);
            saved.reverse();
            assert_eq!(v.memories(account).unwrap(), saved);
            assert_eq!(v.proposals(account, None).unwrap(), rows(true));
        }
        assert!(v.db.exists(
            "SELECT 1 FROM agent_memories WHERE memory_id='deleted' AND deleted=1 AND memory_json='{}'",
            [],
        ).unwrap());
        for (chat, permitted) in [
            (
                PERSON,
                vec!["all", "case", "manual", "relation", "review", "rule"],
            ),
            (GROUP, vec!["all", "selected"]),
            (OTHER_GROUP, vec!["all", "selected"]),
            ("oc_unlisted", vec!["all"]),
        ] {
            let visible = learning::applicable(v.memories(&owner).unwrap(), chat, v.now());
            let mut ids: Vec<_> = visible.iter().map(|m| s(&m["memoryId"])).collect();
            ids.sort_unstable();
            assert_eq!(ids, permitted, "{chat}");
        }
    }
    call(
        &mut v,
        "memory.manage",
        json!({"memoryId":"all","action":"chat"}),
    );
    let restored = v
        .memories(&owner)
        .unwrap()
        .into_iter()
        .find(|m| m["memoryId"] == "all")
        .unwrap();
    assert_eq!(restored["scope"], "chat");
    assert_eq!(restored["allowedChatIds"], json!([GROUP, PERSON]));
    assert_eq!((h.count(), h.writes()), (0, 0));
}

#[test]
fn global_knowledge_survives_restarts_only_with_recorded_owner_consent() {
    let (dir, h, mut v) = setup();
    let owner = v.active_key().unwrap();
    let shared = call(
        &mut v,
        "memory.save",
        json!({"chatId":PERSON,"category":"knowledge","text":"通用规则",
            "expiresAtMs":null,"scope":"global","allowedChatIds":[]}),
    )["agent"]["memories"][0]
        .clone();
    for (id, extra) in [
        ("legacy", json!({})),
        ("not_approved", json!({"globalKnowledgeApproved":1})),
        ("local_only", json!({"allowedChatIds":[]})),
        (
            "disabled",
            json!({"disabled":true,"globalKnowledgeApproved":true}),
        ),
        (
            "retired",
            json!({"verification":"invalidated","globalKnowledgeApproved":true}),
        ),
        (
            "expired",
            json!({"expiresAtMs":NOW,"globalKnowledgeApproved":true}),
        ),
        (
            "pending",
            json!({"trust":"third_party","pending":true,"globalKnowledgeApproved":true}),
        ),
    ] {
        let old = merged(
            confirmed_row(&v, id, id),
            &json!({"category":"knowledge","kind":"fact","scope":"global"}),
        );
        let old = merged(old, &extra);
        assert!(learning::applicable(vec![old.clone()], GROUP, NOW).is_empty());
        insert_old(&v, &old);
    }
    for _ in 0..2 {
        drop(v);
        v = restore(&dir, &h);
        let rows = v.memories(&owner).unwrap();
        assert_eq!(rows.len(), 7);
        assert_eq!(
            learning::applicable(rows.clone(), GROUP, NOW),
            std::slice::from_ref(&shared)
        );
        let scoped = learning::applicable(rows, PERSON, NOW);
        assert_eq!(scoped.len(), 3);
        for id in ["legacy", "not_approved"] {
            let row = scoped.iter().find(|m| m["memoryId"] == id).unwrap();
            assert_eq!(row["scope"], "chat");
            assert_eq!(row["allowedChatIds"], json!([PERSON]));
            assert!(row.get("globalKnowledgeApproved").is_none());
        }
        let pending = &v.proposals(&owner, None).unwrap()[0];
        assert_eq!(pending["scope"], "chat");
        assert!(pending.get("globalKnowledgeApproved").is_none());
    }
    call(
        &mut v,
        "memory.manage",
        json!({"memoryId":"pending","action":"confirm"}),
    );
    assert_eq!(
        learning::applicable(v.memories(&owner).unwrap(), GROUP, NOW),
        [shared]
    );
    assert_eq!((h.count(), h.writes()), (0, 0));
}

#[test]
fn a_legacy_kind_only_edit_cannot_gain_access_to_additional_chats() {
    let (dir, h, v) = setup();
    let owner = v.active_key().unwrap();
    for (kind, ids) in [("fact", json!([GROUP])), ("relationship", json!([]))] {
        let mut m = confirmed_row(&v, kind, "先说明结论");
        extend(
            &mut m,
            json!({"category":"style","kind":kind,"scope":"global","allowedChatIds":ids}),
        );
        insert_old(&v, &m);
    }
    drop(v);
    let v = restore(&dir, &h);
    let rows = v.memories(&owner).unwrap();
    assert!(rows.iter().all(|m| m["scope"] == "chat"
        && m["category"] == "preference"
        && m["kind"] == "owner_preference"));
    assert_eq!(rows[0]["allowedChatIds"], json!([]));
    assert_eq!(rows[1]["allowedChatIds"], json!([GROUP]));
    assert_eq!(
        learning::applicable(rows.clone(), GROUP, v.now()),
        [rows[1].clone()]
    );
    assert!(learning::applicable(rows, PERSON, v.now()).is_empty());
}

#[test]
fn a_mismatched_legacy_id_cannot_overwrite_another_memory() {
    let (dir, h, v) = setup();
    let intact = confirmed_row(&v, "intact", "只属于这条记忆。");
    insert_old(&v, &intact);
    let mut broken = confirmed_row(&v, "intact", "旧版记录。");
    broken["category"] = json!("style");
    v.db.execute(
        "INSERT INTO agent_memories VALUES('different',?,?,?,0)",
        params![s(&broken["accountKey"]), PERSON, broken.to_string()],
    )
    .unwrap();
    drop(v);
    assert!(Service::open(&dir.0, h).is_err());
    let db = Connection::open(dir.0.join("client.sqlite")).unwrap();
    let preserved: String = db
        .query_row(
            "SELECT memory_json FROM agent_memories WHERE memory_id='intact'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(preserved, intact.to_string());
}

#[test]
fn interrupted_category_upgrade_rolls_back_both_tables_and_can_retry() {
    let (dir, h, v) = setup();
    let owner = v.active_key().unwrap();
    let saved = merged(
        confirmed_row(&v, "saved", "说明依据"),
        &json!({"category":"experience"}),
    );
    let pending = merged(
        confirmed_row(&v, "pending", "简洁"),
        &json!({"category":"style","trust":"third_party","pending":true}),
    );
    insert_old(&v, &saved);
    insert_old(&v, &pending);
    v.db.execute_batch(
        "CREATE TRIGGER interrupt_upgrade AFTER UPDATE ON agent_memory_proposals
        BEGIN SELECT RAISE(ABORT, 'fixture'); END;",
    )
    .unwrap();
    drop(v);
    assert!(Service::open(&dir.0, h.clone()).is_err());
    let db = Connection::open(dir.0.join("client.sqlite")).unwrap();
    for (table, original) in [
        ("agent_memories", saved),
        ("agent_memory_proposals", pending),
    ] {
        let raw: String = db
            .query_row(&format!("SELECT memory_json FROM {table}"), [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(raw, original.to_string());
    }
    db.execute_batch("DROP TRIGGER interrupt_upgrade").unwrap();
    drop(db);
    let v = restore(&dir, &h);
    assert_eq!(v.memories(&owner).unwrap()[0]["category"], "knowledge");
    assert_eq!(
        v.proposals(&owner, None).unwrap()[0]["category"],
        "preference"
    );
}

#[test]
fn migration_rebinds_only_current_suggestions_and_keep_decisions() {
    let (dir, h, v) = setup();
    let account = v.active_key().unwrap();
    let key = format!("organization:{account}");
    let pair = |prefix: &str, category: &str, scope: V| {
        ["a", "b"].map(|id| {
            let mut m = confirmed_row(&v, &format!("{prefix}-{id}"), "先记录错误信息。");
            m["category"] = json!(category);
            m["allowedChatIds"] = scope.clone();
            insert_old(&v, &m);
            m
        })
    };
    let [a, b] = pair("draft", "experience", json!([PERSON, GROUP]));
    let [c, d] = pair("kept", "habit", json!([PERSON]));
    let [mut e, f] = pair("stale", "style", json!([]));
    let title = "记录问题";
    let body = "先记录错误信息。";
    let draft = |x: &V, y: &V| {
        json!({
            "groupId":digest(&json!(["duplicate",x,y,title,body])),
            "kind":"duplicate","memoryIds":[x["memoryId"],y["memoryId"]],
            "title":title,"suggestedText":body
        })
    };
    let original = draft(&a, &b);
    e["text"] = json!("这条记录已经被编辑。");
    let stale = draft(&e, &f);
    let kept = json!({"groupId":digest(&json!(["conflict", c, d])),
        "kind":"conflict","memoryIds":[c["memoryId"], d["memoryId"]]});
    v.aset(&key, &json!({"groups":[original,stale],"kept":[kept]}))
        .unwrap();
    drop(v);
    let v = restore(&dir, &h);
    let migrated = v.aget(&key, V::Null).unwrap();
    let suggestions = v.agent_snapshot().unwrap()["memorySuggestions"].clone();
    assert_eq!(items(&suggestions).len(), 1);
    let group = &suggestions[0];
    assert_ne!(group["groupId"], original["groupId"]);
    assert_eq!(group["memoryIds"], original["memoryIds"]);
    assert_eq!(group["suggestedText"], body);
    assert_ne!(migrated["kept"][0]["groupId"], kept["groupId"]);
    drop(v);
    let mut v = restore(&dir, &h);
    assert_eq!(v.aget(&key, V::Null).unwrap(), migrated);
    assert_eq!(
        v.agent_snapshot().unwrap()["memorySuggestions"],
        suggestions
    );
    for rejected in [&original, &stale] {
        assert_eq!(
            request(
                &mut v,
                "memory.resolve",
                json!({"action":"keep","groupId":rejected["groupId"]})
            )["error"]["kind"],
            "conflict"
        );
    }
    call(
        &mut v,
        "memory.resolve",
        json!({"action":"merge","groupId":group["groupId"],"text":body}),
    );
    let saved = v.memories(&account).unwrap();
    let merged = saved.iter().find(|m| m["memoryId"] == "draft-a").unwrap();
    assert_eq!(merged["category"], "knowledge");
    assert_eq!(merged["kind"], "fact");
    assert_eq!(merged["allowedChatIds"], json!([PERSON, GROUP]));
    // The retained pair does not get proposed again. Only the edited
    // pair can be compared on a subsequent, explicitly requested scan.
    let scan = scan_with(&mut v, &h, &["duplicate"]);
    let ids = &scan["agent"]["memorySuggestions"][0]["memoryIds"];
    assert_eq!(ids, &json!(["stale-b", "stale-a"]));
    assert_eq!((h.count(), h.writes()), (1, 0));
}

#[test]
fn old_subtypes_can_be_compared_only_inside_the_same_category_and_scope() {
    let (dir, h, v) = setup();
    for (id, kind, ids) in [
        ("knowledge", "fact", json!([GROUP, PERSON])),
        ("experience", "owner_preference", json!([PERSON, GROUP])),
        ("habit", "owner_preference", json!([PERSON, GROUP])),
        ("style", "owner_preference", json!([PERSON, GROUP])),
        ("other", "owner_preference", json!([GROUP])),
    ] {
        let mut row = confirmed_row(&v, id, "先明确时间。");
        row["category"] = json!(if id == "other" { "habit" } else { id });
        row["kind"] = json!(kind);
        row["allowedChatIds"] = ids;
        insert_old(&v, &row);
    }
    drop(v);
    let mut v = restore(&dir, &h);
    let snapshot = scan_with(&mut v, &h, &["duplicate", "complement"]);
    let suggestions = &snapshot["agent"]["memorySuggestions"];
    assert_eq!(items(suggestions).len(), 2);
    assert_eq!(
        suggestions[0]["memoryIds"],
        json!(["experience", "knowledge"])
    );
    assert_eq!(suggestions[1]["memoryIds"], json!(["style", "habit"]));
    assert_eq!(v.memories(&v.active_key().unwrap()).unwrap().len(), 5);
}
