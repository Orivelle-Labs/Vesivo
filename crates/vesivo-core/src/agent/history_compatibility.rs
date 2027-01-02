//! Exercise one populated account across the pre-counter and current formats.
//! Build through ordinary requests so task references, scopes, approvals,
//! model usage and platform receipts are consistent with one another.
use super::*;

fn personal_work(v: &mut Service) {
    let create = |v: &mut Service, title: &str| {
        call(
            v,
            "tasks.local",
            json!({"action":"create","title":title,"note":"","dueAtMs":null,"dueDay":null}),
        )["taskChange"]["taskId"]
            .clone()
    };
    let active = create(v, "原来的标题");
    call(
        v,
        "tasks.update",
        json!({"taskId":active,"title":"本人改过的标题","dueAtMs":null,"completionCriteria":"本人验收"}),
    );
    let done = create(v, "已经验收");
    let removed = create(v, "本人删除");
    for id in [&done, &removed] {
        call(v, "tasks.control", json!({"taskId":id,"action":"complete"}));
    }
    let version = v.agent.work_version.get();
    call(
        v,
        "tasks.deleteCompleted",
        json!({"taskIds":[removed],"workVersion":version}),
    );
    assert!(v.agent_task(s(&removed)).unwrap().is_null());
    let edited = v.agent_task(s(&active)).unwrap();
    assert_eq!(edited["status"], "waiting_information");
    assert_eq!(edited["title"], "本人改过的标题");
    assert_eq!(v.agent_task(s(&done)).unwrap()["status"], "completed");
}

fn memory_choices(v: &mut Service) {
    let account = v.active_key().unwrap();
    let create = |v: &mut Service, text: &str| {
        call(
            v,
            "memory.save",
            json!({"chatId":PERSON,"category":"preference","text":text,
            "allowedChatIds":[PERSON],"expiresAtMs":null}),
        )["agent"]["memories"][0]["memoryId"]
            .clone()
    };
    let removed = create(v, "删除的偏好");
    call(v, "memory.delete", json!({"memoryId":removed}));
    let saved = create(v, "原来的偏好");
    call(
        v,
        "memory.save",
        json!({"memoryId":saved,"chatId":PERSON,"category":"preference",
        "text":"本人改为先说结论","allowedChatIds":[GROUP],"expiresAtMs":null}),
    );
    assert!(
        v.learning_propose(
            &json!({"accountKey":account,"chatId":PERSON,"category":"knowledge",
        "text":"待核对的交付地点","source":{"type":"scheduled","messageIds":["om_unknown"]}})
        )
        .unwrap()
    );
}

fn account_history(v: &Service) -> V {
    let key = v.active_key().unwrap();
    let memories = v.memories(&key).unwrap();
    assert!(learning::applicable(memories.clone(), PERSON, v.now()).is_empty());
    let applied = learning::applicable(memories.clone(), GROUP, v.now());
    assert_eq!(applied.len(), 1);
    assert_eq!(applied[0]["text"], "本人改为先说结论");
    let calls = v.a_rows(
        "SELECT json_array(call_id,task_id,policy_id,policy_version,status,reserved_tokens,usage_json)
         FROM agent_calls ORDER BY rowid", [],
    ).unwrap();
    assert_eq!(calls.len(), 6);
    let snapshot = v.snapshot().unwrap();
    let data = &snapshot["data"];
    assert_eq!(
        data["counts"]["total"],
        json!({"messageCount":2,"bodyCount":2,"operationCount":1,"unknownCount":1})
    );
    assert_eq!(data["counts"]["period"], data["counts"]["total"]);
    assert_eq!(data["workCount"], 2);
    assert_eq!(data["memoryCount"], 1);
    assert_eq!(data["proposalCount"], 1);
    let tasks = v.agent_tasks(&key, None).unwrap();
    let unknown = tasks.iter().find(|t| t["status"] == "unknown").unwrap();
    let operations = v.known_ops(s(&unknown["taskId"])).unwrap();
    assert_eq!(operations.len(), 1);
    assert_eq!(operations[0]["status"], "unknown");
    assert_eq!(unknown["usage"]["tokens"], 250);
    let pending: Vec<_> = items(&snapshot["agent"]["approvals"])
        .iter()
        .filter(|a| a["status"] == "pending")
        .collect();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0]["chatId"], GROUP);
    assert_eq!(pending[0]["arguments"]["text"], "仍需本人审核");
    json!({
        "binding":v.binding().unwrap(), "scopes":v.connection["scopeGranted"],
        "grants":snapshot["readGrants"], "default":v.default_policy(&key).unwrap(),
        "permissions":v.a_rows("SELECT permission_json FROM permissions WHERE account_key=? ORDER BY chat_id", [&key]).unwrap(),
        "policies":v.policies(&key).unwrap(), "tasks":tasks, "approvals":v.approvals(&key).unwrap(),
        "calls":calls, "operations":operations, "counts":data["counts"],
        "confirmed":memories, "pending":v.proposals(&key,None).unwrap(),
        "removed":v.a_rows("SELECT json_array(memory_id,memory_json) FROM agent_memories WHERE deleted=1 ORDER BY rowid", []).unwrap()
    })
}

#[test]
fn mixed_history_remains_scoped_and_never_replays_after_counter_import() {
    let (root, h, mut v) = setup();
    personal_work(&mut v);
    h.lose_reply.store(true, SeqCst);
    h.push(answer("仅发送这一次"));
    h.feed(&mut v, incoming(PERSON, "om_unknown", "请确认地点"));
    let private = approval(&v);
    approve(&mut v, &private["approvalId"]);
    memory_choices(&mut v);
    h.push(answer("仍需本人审核"));
    h.feed(
        &mut v,
        merged(
            incoming(GROUP, "om_pending", "何时交付？"),
            &json!({"mentionOpenIds":[OWNER]}),
        ),
    );
    let before = account_history(&v);
    assert_eq!(items(&before["removed"]).len(), 1);
    assert_eq!((h.count(), h.writes()), (2, 1));
    // This is the only additive table since v1.2.17. The existing messages
    // and unknown send must be imported once, without changing their ledgers.
    message_db(&root, &v)
        .execute_batch("DROP TABLE data_counters")
        .unwrap();
    drop(v);
    for _ in 0..2 {
        let mut v = restore(&root, &h);
        v.agent_tick().unwrap();
        assert_eq!(account_history(&v), before);
        assert_eq!((h.count(), h.writes()), (2, 1));
    }
}
