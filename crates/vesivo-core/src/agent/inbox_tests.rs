use super::*;

fn action(t: &V, action: &str, note: &str) -> V {
    json!({"action":action,"taskId":t["taskId"],"version":t["informationVersion"],"note":note})
}

fn broadcast(id: &str) -> V {
    merged(
        incoming(GROUP, id, "@_all 请核对验收日期"),
        &json!({"mentionsAll":true}),
    )
}

#[test]
fn model_policy_review_rebinds_inherited_drafts_without_toggling_the_agent() {
    check_model_policy_review(false, 0);
    check_model_policy_review(false, 120_000);
}

#[test]
fn model_policy_review_requires_separate_consent_for_a_custom_chat() {
    check_model_policy_review(true, 0);
    check_model_policy_review(true, 120_000);
}

fn check_model_policy_review(custom: bool, delay: i64) {
    let (_dir, h, mut v) = setup();
    let account = v.active_key().unwrap();
    let input = policy(&v);
    if custom {
        call(&mut v, "agent.policy.save", input.clone());
    }
    let old = v.policy(&account, PERSON).unwrap();
    let next = "b".repeat(64);
    call(
        &mut v,
        "native.modelChanged",
        json!({"model":{"fingerprint":next,"ready":true,"protocol":"openai-responses"}}),
    );
    call(
        &mut v,
        "agent.replies",
        json!({"scope":"both","delivery":"auto"}),
    );
    h.feed(&mut v, incoming(PERSON, "om_review", "怎么查验收进度？"));
    let task = first(&v);
    assert_eq!(task["status"], "waiting_owner");
    assert_eq!(
        task["reason"],
        "模型传输许可或模型配置已变化，请重新审阅策略。"
    );
    assert!(task["autoRuleId"].is_null());
    assert_eq!(v.agent_snapshot().unwrap()["enabled"], true);
    let bind =
        |fp: &str| json!({"grantId":old["readGrantId"],"modelFingerprint":fp,"confirm":true});
    let still_blocked = |v: &Service| {
        assert_eq!(v.policy(&account, PERSON).unwrap(), old);
        assert_eq!(first(v), task);
        assert_eq!((h.checks(), h.count(), h.writes()), (0, 0, 0));
        assert!(h.fact_requests.lock().unwrap().is_empty());
    };
    assert_eq!(request(&mut v, "agent.drafts", bind(&fp()))["ok"], false);
    v.agent_tick().unwrap();
    assert_eq!(
        v.default_policy(&account).unwrap()["modelFingerprint"],
        fp()
    );
    still_blocked(&v);

    // Exercise a realistic delay as well as same-millisecond activation,
    // where a time cutoff alone cannot prevent accidental delivery.
    h.advance(delay);
    call(&mut v, "agent.drafts", bind(&next));
    assert_eq!(
        v.default_policy(&account).unwrap()["modelFingerprint"],
        next
    );
    if custom {
        v.agent_tick().unwrap();
        still_blocked(&v);
        call(&mut v, "agent.policy.save", input);
    }
    let saved = v.policy(&account, PERSON).unwrap();
    assert_eq!(saved["modelFingerprint"], next);
    assert_eq!(yes(&saved["inherited"]), !custom);
    assert_eq!(saved["actions"], old["actions"]);
    h.push(tool(
        "messages_reply",
        json!({"chatId":PERSON,"parentMessageId":"om_review",
        "text":"打开验收记录看进度。","sourceDocumentIds":[]}),
    ));
    v.agent_tick().unwrap();
    let draft = approval(&v);
    assert_eq!(v.reply_settings(&account).unwrap()["delivery"], "auto");
    assert_eq!(draft["taskId"], task["taskId"]);
    assert_eq!(draft["arguments"]["parentMessageId"], "om_review");
    assert_eq!(draft["policyVersion"], saved["version"]);
    assert_eq!(h.requests.lock().unwrap()[0]["modelFingerprint"], next);
    assert_eq!((h.checks(), h.count(), h.writes()), (1, 1, 0));
}

#[test]
fn custom_reply_respects_the_exact_automatic_regrant_instant() {
    check_regranted_context(false);
}

#[test]
fn custom_reply_keeps_explicitly_authorized_history_before_manual_approval() {
    check_regranted_context(true);
}

fn check_regranted_context(manual_history: bool) {
    let (_dir, h, mut v) = setup();
    // Both rows fall in the first second of the replacement grant, but
    // precede the instant automatic reading was approved again.
    h.advance(100);
    let parent = merged(
        incoming(GROUP, "om_old_parent", "旧授权的引用原文"),
        &json!({"createTimeMs":h.now()+31_000-100}),
    );
    h.direct_reads
        .lock()
        .unwrap()
        .insert("om_old_parent".into(), ok(json!({"message":parent})));
    h.feed(
        &mut v,
        merged(
            incoming(GROUP, "om_old_child", "旧授权的上下文"),
            &json!({"parentId":"om_old_parent"}),
        ),
    );
    let old = call(
        &mut v,
        "data.messages",
        json!({"chatId":GROUP,"summary":{"mode":"topic"}}),
    );
    assert_eq!(old["total"], 2);
    assert_eq!(old["messages"][0]["messageId"], "om_old_parent");
    assert_eq!(v.list_messages(GROUP, None).unwrap().len(), 1);
    call(&mut v, "reading.revoke", json!({"grantId":old["grantId"]}));
    call(
        &mut v,
        "reading.inbox",
        json!({"confirm":true,"drafts":true,"modelFingerprint":fp()}),
    );
    v.agent_tick().unwrap();
    let new = &v.grants().unwrap()[0];
    assert_ne!(new["grantId"], old["grantId"]);
    for m in items(&old["messages"]) {
        assert_eq!(n(&m["createTimeMs"]) / 1000, new["earliestReadSec"]);
        assert!(n(&m["createTimeMs"]) < n(&new["approvedAtMs"]));
    }
    if manual_history {
        call(
            &mut v,
            "reading.grant",
            json!({"scope":"chat","chatIds":[GROUP],"earliestReadSec":h.now()/1000-1,
                "expiresAtMs":h.now()+4_000_000,"maxWindowsPerChat":10,
                "maxMessagesPerWindow":100,"maxRequestsPerWindow":4,"minIntervalMs":30_000}),
        );
    }
    let mut custom = policy(&v);
    custom["chatId"] = json!(GROUP);
    call(&mut v, "agent.policy.save", custom);
    assert!(!yes(
        &v.policy(&v.active_key().unwrap(), GROUP).unwrap()["draftOnly"]
    ));
    h.push(tool(
        "messages_reply",
        json!({"chatId":GROUP,"parentMessageId":"om_new",
        "text":"我来核对。","sourceDocumentIds":[]}),
    ));
    h.advance(900);
    h.feed(
        &mut v,
        merged(
            incoming(GROUP, "om_new", "新授权后的问题"),
            &json!({"mentionOpenIds":[OWNER],"parentId":"om_old_parent"}),
        ),
    );
    assert_eq!((h.count(), h.writes()), (1, 0));
    let req = h.requests.lock().unwrap()[0].clone();
    let data = parse(s(&req["messages"][1]["content"])).unwrap();
    let current = items(&data["messages"]).last().unwrap();
    assert_eq!(current["messageId"], "om_new");
    assert_eq!(current["text"], "新授权后的问题");
    for item in [
        "om_old_parent",
        "旧授权的引用原文",
        "om_old_child",
        "旧授权的上下文",
    ] {
        assert_eq!(req.to_string().contains(item), manual_history, "{data}");
    }
    if manual_history {
        assert_eq!(current["replyTo"], "om_old_parent");
    } else {
        assert_eq!(current["quoteUnavailable"], true);
    }
}

#[test]
fn a_problem_uses_relevant_approved_cases_even_with_newer_tone_preferences() {
    for custom in [false, true] {
        let (_dir, h, mut v) = setup();
        if custom {
            let custom = policy(&v);
            call(&mut v, "agent.policy.save", custom);
        }
        let rule = "差旅报销被退回，先看退回原因，再修改原单。";
        let case = "发票重复时先查同一张发票是否在草稿里被占用。";
        let a = v.active_key().unwrap();
        let shared = json!({"memoryId":"m_case","accountKey":a,"chatId":GROUP,"category":"knowledge",
            "kind":"fact","text":case,"allowedChatIds":[PERSON],"scope":"chat",
            "verification":"pending","knowledgeType":"investigation",
            "source":{"type":"conversation_summary","messageIds":["om_private_source"]},
            "trust":"owner","updatedAtMs":h.now(),"expiresAtMs":null});
        v.save_memory(&shared).unwrap();
        for extra in [
            json!({"memoryId":"m_disabled","disabled":true}),
            json!({"memoryId":"m_expired","expiresAtMs":h.now()}),
            json!({"memoryId":"m_invalidated","verification":"invalidated"}),
        ] {
            let mut hidden = merged(shared.clone(), &extra);
            hidden["text"] = json!("差旅报销被退回，提示发票重复，失效经验");
            v.save_memory(&hidden).unwrap();
        }
        for (chat, category, note) in [
            (PERSON, "knowledge", rule),
            (PERSON, "preference", "先说结论"),
            (PERSON, "preference", "少用感叹号"),
            (PERSON, "preference", "短句交流"),
            (PERSON, "knowledge", "发版之前先核对版本号"),
            (
                GROUP,
                "knowledge",
                "其他群的差旅报销被退回，发票重复，跨群秘密",
            ),
        ] {
            call(
                &mut v,
                "memory.save",
                json!({"chatId":chat,"category":category,"text":note,"expiresAtMs":null,"allowedChatIds":[chat]}),
            );
        }
        let body = "先在草稿里搜一下这张发票，看是不是已经被另一张单据占用了。";
        let reply = if custom {
            tool(
                "messages_reply",
                json!({"chatId":PERSON,"parentMessageId":"om_claim","text":body,"sourceDocumentIds":[]}),
            )
        } else {
            answer(body)
        };
        h.push(reply);
        h.feed(
            &mut v,
            incoming(
                PERSON,
                "om_claim",
                "我的差旅报销怎么又被退回了？这次提示发票重复。",
            ),
        );
        let checks = h.decision_requests.lock().unwrap();
        assert_eq!(checks.len(), 1);
        let decision = s(&checks[0]["messages"][1]["content"]);
        assert!(
            !decision.contains(case) && !decision.contains(rule) && !decision.contains("先说结论")
        );
        drop(checks);
        let req = h.requests.lock().unwrap()[0].clone();
        let prompt = s(&req["messages"][0]["content"]);
        assert!(prompt.contains("能解决就直接给出具体做法和验证方式"));
        assert!(prompt.contains("缺对方才能提供的线索时直接向对方追问"));
        assert!(prompt.contains("pending 或缺省只能作待核实的线索"));
        assert!(prompt.contains("knowledge（知识库）"));
        assert!(prompt.contains("preference（个人偏好）"));
        assert!(!prompt.contains("Apply relevant reply_review notes"));
        assert!(!prompt.contains("Test-NetConnection"));
        let data = parse(s(&req["messages"][1]["content"])).unwrap();
        let notes = if custom {
            &data["memories"]
        } else {
            &data["references"]
        };
        assert!(
            items(notes)
                .iter()
                .any(|m| m["category"] == "knowledge" && m["text"] == rule),
            "{data}"
        );
        assert!(items(notes).iter().any(|m| m["category"] == "knowledge"
            && m["text"] == case
            && m["knowledgeType"] == "investigation"
            && m["verification"] == "pending"));
        let preferences = if custom { notes } else { &data["preferences"] };
        assert!(
            items(preferences)
                .iter()
                .any(|m| m["category"] == "preference" && m["text"] == "短句交流")
        );
        assert!(!data.to_string().contains("跨群秘密"));
        assert!(!data.to_string().contains("先核对版本号"));
        assert!(!data.to_string().contains("失效经验"));
        assert!(!data.to_string().contains("om_private_source"));
        assert!(!data.to_string().contains(GROUP));
        assert!(!data.to_string().contains("memoryId"));
        if !custom {
            assert_eq!(items(notes).len() + items(&data["preferences"]).len(), 3);
            assert_eq!(
                preferences,
                &json!([{"category":"preference","text":"短句交流"}])
            );
        }
        assert_eq!(approval(&v)["arguments"]["text"], body);
        assert_eq!((h.count(), h.writes()), (1, 0));
    }
}

#[test]
fn long_results_keep_the_failure_and_final_status_within_the_wire_budget() {
    for custom in [false, true] {
        let (_dir, h, mut v) = setup();
        if custom {
            let custom = policy(&v);
            call(&mut v, "agent.policy.save", custom);
        }
        let body = format!(
            "任务启动失败\n{}\n最后提示空间不足",
            "详细日志一行\n".repeat(1200)
        );
        h.push(tool(
            "messages_reply",
            json!({"chatId":PERSON,"parentMessageId":"om_log",
            "text":"先看任务所在磁盘的剩余空间。","sourceDocumentIds":[]}),
        ));
        h.feed(&mut v, incoming(PERSON, "om_log", &body));
        let req = h.requests.lock().unwrap()[0].clone();
        let data = parse(s(&req["messages"][1]["content"])).unwrap();
        let log = s(&data["messages"][0]["text"]);
        assert!(log.starts_with("任务启动失败") && log.ends_with("最后提示空间不足"));
        assert!(log.len() < body.len());
        assert_eq!(data["messages"][0]["truncated"], true);
        assert!(selected(&req, &["messages", "tools"]).to_string().len() <= MODEL_BYTES);
        assert_eq!(approval(&v)["arguments"]["parentMessageId"], "om_log");
        assert_eq!((h.count(), h.writes()), (1, 0));
    }
}

#[test]
fn the_owner_supplies_measurements_and_rewrites_keep_the_case_in_review() {
    let (_dir, h, mut v) = setup();
    for (category, text) in [
        ("knowledge", "Windows 访问超时要核对系统环境"),
        ("preference", "按步骤逐行列出检查方法"),
    ] {
        call(
            &mut v,
            "memory.save",
            json!({"chatId":PERSON,"category":category,
            "text":text,"expiresAtMs":null,"allowedChatIds":[PERSON]}),
        );
    }
    h.push(answer("同办公室其他人也打不开吗？"));
    h.feed(
        &mut v,
        incoming(
            PERSON,
            "om_service",
            "Windows 上访问 192.0.2.24 超时，怎么排查？",
        ),
    );
    let first = approval(&v);
    let note = "我刚测过，ping 和 443 都能通。让对方在 PowerShell 自查，并找同办公室的人对照。";
    let revised = "我这边 ping 和 443 都能通。麻烦打开 PowerShell，依次跑一下这三条，把关键结果打码后发来。\nipconfig\ntracert -d 192.0.2.24\nTest-NetConnection 192.0.2.24 -Port 443\n再请同办公室的同事测一下同一端口，看是单机还是办公室网络的问题。";
    h.push(answer(revised));
    call(
        &mut v,
        "approvals.decide",
        json!({"decision":"rewrite","approvalId":first["approvalId"],
        "replyText":first["arguments"]["text"],"instruction":note}),
    );
    v.agent_tick().unwrap();
    let requests = h.requests.lock().unwrap();
    let initial = parse(s(&requests[0]["messages"][1]["content"])).unwrap();
    assert!(initial.get("ownerNote").is_none());
    assert!(!initial.to_string().contains("443"));
    let revision = &requests[1];
    let data = parse(s(&revision["messages"][1]["content"])).unwrap();
    for context in [&initial, &data] {
        assert_eq!(
            context["references"],
            json!([{"category":"knowledge","text":"Windows 访问超时要核对系统环境"}])
        );
        assert_eq!(
            context["preferences"],
            json!([{"category":"preference","text":"按步骤逐行列出检查方法"}])
        );
    }
    assert_eq!(data["ownerNote"], note);
    assert_eq!(data["previousDraft"], first["arguments"]["text"]);
    let prompt = s(&revision["messages"][0]["content"]);
    assert!(prompt.contains("knowledge（知识库）") && prompt.contains("preference（个人偏好）"));
    assert!(prompt.contains("本人明确说明的实测结果") && prompt.contains("不要虚构检查"));
    assert!(prompt.contains("同条件对照") && prompt.contains("截图提醒遮住敏感内容"));
    assert_eq!(revision["tools"], requests[0]["tools"]);
    assert_eq!(items(&revision["tools"]).len(), 1);
    assert_eq!(revision["tools"][0]["name"], "messages_reply");
    drop(requests);
    let pending = approval(&v);
    assert_ne!(pending["approvalId"], first["approvalId"]);
    assert_eq!(pending["arguments"]["text"], revised);
    assert_eq!(pending["arguments"]["parentMessageId"], "om_service");
    assert_eq!((h.count(), h.writes()), (2, 0));
}

#[test]
fn retention_keeps_a_pending_turn_then_its_task_until_completion_and_undo_expiry() {
    let (dir, h, mut v) = setup();
    h.push(answer("我来确认。"));
    h.feed(&mut v, incoming(PERSON, "om_need", "请确认这份排期。"));
    let t = first(&v);
    h.advance(8 * DAY);
    v.retention_tick().unwrap();
    assert_eq!(v.list_messages(PERSON, None).unwrap().len(), 1);
    assert_eq!(
        v.approvals(&v.active_key().unwrap()).unwrap()[0]["incoming"],
        "请确认这份排期。"
    );
    call(&mut v, "tasks.inbox", action(&t, "track", "核对排期"));
    drop(v);
    let mut v = restore(&dir, &h);
    v.retention_tick().unwrap();
    assert_eq!(
        v.list_messages(PERSON, None).unwrap()[0]["messageId"],
        "om_need"
    );
    let task = call(&mut v, "tasks.work", json!({}))["tasks"][0].clone();
    assert_eq!(task["title"], "核对排期");
    h.advance(HOUR);
    call(
        &mut v,
        "tasks.local",
        json!({"action":"complete","taskId":task["taskId"],"version":task["localVersion"]}),
    );
    v.retention_tick().unwrap();
    assert_eq!(v.list_messages(PERSON, None).unwrap().len(), 1);
    h.advance(30_001);
    v.expire_local_change();
    v.retention_tick().unwrap();
    assert!(v.list_messages(PERSON, None).unwrap().is_empty());
    let completed = v.agent_task(s(&task["taskId"])).unwrap();
    assert_eq!(completed["title"], "核对排期");
    assert_eq!(completed["status"], "completed");
    assert!(!completed.to_string().contains("这份排期"));
    assert!(v.approvals(&v.active_key().unwrap()).unwrap().is_empty());
    assert_eq!((h.count(), h.writes()), (1, 0));
}

#[test]
fn followups_share_one_draft_and_one_decision_across_polls() {
    for chat in [PERSON, GROUP] {
        let (_dir, h, mut v) = setup();
        let peer = |id: &str, text: &str| {
            let mut m = incoming(chat, id, text);
            if chat == GROUP {
                m["mentionOpenIds"] = json!([OWNER]);
            }
            m
        };
        h.push(answer(r#"{"decision":"是哪个版本？"}"#));
        h.feed(&mut v, peer("om_issue", "授权之后还是这样"));
        let question = first(&v);
        h.advance(5 * 60_000);
        h.decide(answer(
            r#"{"basis":"resolved","followUpId":"om_version","facts":[]}"#,
        ));
        h.push(answer("我来核对这个版本。"));
        h.feed(&mut v, peer("om_version", "补充一下，是桌面版。"));
        let draft = approval(&v);
        assert_eq!(draft["taskId"], question["taskId"]);
        h.push(answer("方便发一下桌面版回到应用时的提示吗？"));
        h.feed(&mut v, peer("om_step", "在同意授权回到应用后出现。"));
        let snapshot = v.agent_snapshot().unwrap();
        assert_eq!(items(&snapshot["approvals"]).len(), 1);
        let current = approval(&v);
        assert_eq!(current["arguments"]["parentMessageId"], "om_step");
        let t = first(&v);
        assert_eq!(
            t["source"]["messageIds"],
            json!(["om_issue", "om_version", "om_step"])
        );
        assert!(t["question"].is_null());
        assert_eq!(
            request(&mut v, "tasks.inbox", action(&question, "dismiss", ""))["ok"],
            false
        );
        assert_eq!(
            request(
                &mut v,
                "approvals.decide",
                json!({"approvalId":draft["approvalId"],"decision":"approve"})
            )["ok"],
            false
        );
        let request = h.requests.lock().unwrap()[2].clone();
        let data = parse(s(&request["messages"][1]["content"])).unwrap();
        assert_eq!(
            items(&data["messages"])
                .iter()
                .filter(|m| yes(&m["current"]))
                .count(),
            3
        );
        assert!(s(&request["messages"][0]["content"]).contains("合并成一条"));
        assert_eq!(h.writes(), 0);
        approve(&mut v, &current["approvalId"]);
        assert_eq!(h.writes(), 1);
        assert_eq!(first(&v)["status"], "completed");
        assert!(items(&v.agent_snapshot().unwrap()["approvals"]).is_empty());
    }
}

#[test]
fn merging_a_followup_into_an_unresolved_decision_never_grants_automatic_delivery() {
    let (_dir, h, mut v) = setup();
    call(
        &mut v,
        "memory.save",
        json!({"chatId":PERSON,"category":"preference",
        "text":"尽快确认会议时间","expiresAtMs":null,"allowedChatIds":[PERSON]}),
    );
    call(
        &mut v,
        "agent.replies",
        json!({"scope":"both","delivery":"auto"}),
    );
    h.push(answer(r#"{"decision":"你哪天方便？"}"#));
    h.feed(
        &mut v,
        incoming(PERSON, "om_time", "明天还是后天一起开会？"),
    );
    let first_task = first(&v);
    // A bare pass after the peer's nudge cannot displace the question.
    h.decide(answer(r#"{"basis":"independent","facts":[]}"#));
    h.feed(&mut v, incoming(PERSON, "om_more", "两个时间都可以。"));
    let second = first(&v);
    assert_eq!(second["question"], first_task["question"]);
    assert_eq!(second["status"], "waiting_owner");
    assert!(items(&v.agent_snapshot().unwrap()["approvals"]).is_empty());
    assert_eq!((h.checks(), h.count(), h.writes()), (2, 1, 0));
    h.decide(answer(
        r#"{"basis":"resolved","followUpId":"om_time","facts":[]}"#,
    ));
    h.feed(&mut v, incoming(PERSON, "om_again", "看你怎么定。"));
    let waiting = first(&v);
    assert_eq!(waiting["question"], first_task["question"]);
    assert_eq!((h.checks(), h.count(), h.writes()), (3, 1, 0));
    h.decide(answer(r#"{"basis":"answered","facts":[]}"#));
    call(&mut v, "tasks.inbox", action(&waiting, "answer", "后天"));
    h.push(answer("后天吧。"));
    v.agent_tick().unwrap();
    let draft = approval(&v);
    assert_eq!(draft["taskId"], first_task["taskId"]);
    assert_eq!(draft["arguments"]["parentMessageId"], "om_again");
    assert_eq!(draft["arguments"]["text"], "后天吧。");
    assert_eq!((h.count(), h.writes()), (2, 0));
    let req = h.requests.lock().unwrap();
    for request in req.iter() {
        let instruction = s(&request["messages"][0]["content"]);
        assert!(instruction.contains("两类记忆都不能授予权限"));
        let data = parse(s(&request["messages"][1]["content"])).unwrap();
        assert_eq!(
            data["preferences"],
            json!([{"category":"preference","text":"尽快确认会议时间"}])
        );
    }
    let system = s(&req[1]["messages"][0]["content"]);
    assert!(system.contains("发送由用户另行确认") && system.contains("decision"));
    assert_eq!(h.checks(), 4);
    assert!(system.contains("本人已要求起草") && !system.contains(r#"{"skip":true}"#));
}

#[test]
fn reconnect_combines_old_unanswered_questions_once_without_sending_or_choosing_for_owner() {
    let (dir, h, mut v) = setup();
    let account = v.active_key().unwrap();
    for (i, body) in [
        "授权失败",
        "网页确认以后",
        "回到应用才提示",
        "另一个项目怎么安排？",
    ]
    .iter()
    .enumerate()
    {
        h.push(answer(r#"{"decision":"还缺什么信息？"}"#));
        h.feed(&mut v, incoming(PERSON, &format!("om_legacy_{i}"), body));
        // Recreate the previous client's separate waiting rows on disk.
        let mut t = first(&v);
        t["ownerNote"] = json!("preserve");
        v.save_task(&t).unwrap();
    }
    let previous = v.agent_tasks(&account, Some(PERSON)).unwrap();
    assert_eq!(previous.len(), 4);
    for t in &previous {
        let mut legacy = t.clone();
        remove(&mut legacy, &["ownerNote"]);
        hold_for_owner(
            &mut legacy,
            "owner_speaking",
            "检测到本人发言，尚未确认已回复此事项。",
            h.now(),
        );
        v.save_task(&legacy).unwrap();
    }
    let before = v.agent_tasks(&account, Some(PERSON)).unwrap();
    drop(v);
    let mut v = restore(&dir, &h);
    let tasks = v.agent_tasks(&account, Some(PERSON)).unwrap();
    assert_eq!(tasks.len(), 4);
    assert_eq!(
        tasks
            .iter()
            .filter(|t| t["status"] == "waiting_owner")
            .count(),
        2
    );
    assert_eq!(tasks[0]["mergedInto"], tasks[1]["taskId"]);
    assert_eq!(tasks[1]["mergedInto"], tasks[2]["taskId"]);
    assert_eq!(
        tasks[2]["source"]["messageIds"],
        json!(["om_legacy_0", "om_legacy_1", "om_legacy_2"])
    );
    assert_eq!(tasks[3], before[3]);
    assert_eq!(
        request(&mut v, "tasks.inbox", action(&before[2], "replied", ""))["ok"],
        false
    );
    v.recheck_inbox().unwrap();
    assert_eq!(v.agent_tasks(&account, Some(PERSON)).unwrap(), tasks);
    assert_eq!((h.count(), h.writes()), (4, 0));
    call(&mut v, "tasks.inbox", action(&tasks[2], "replied", ""));
    assert_eq!(
        v.agent_task(s(&tasks[2]["taskId"])).unwrap()["reason"],
        "本人已回复"
    );
    assert_eq!(v.agent_task(s(&tasks[3]["taskId"])).unwrap(), tasks[3]);
    assert_eq!((h.count(), h.writes()), (4, 0));
}

#[test]
fn distinct_speakers_threads_and_explicit_subject_changes_stay_independent() {
    let (_dir, h, mut v) = setup();
    for (id, text, sender, thread) in [
        ("om_a", "请核对版本", PEER, ""),
        ("om_b", "另一个项目什么时候交付？", PEER, ""),
        ("om_c", "请核对日期", "ou_another", ""),
        ("om_d", "还有日志吗？", PEER, "omt_files"),
        ("om_e", "请再看一次", PEER, "omt_release"),
        ("om_f", "补充了日志", PEER, "omt_files"),
    ] {
        let mut m = incoming(GROUP, id, text);
        m["mentionOpenIds"] = json!([OWNER]);
        m["sender"]["id"] = json!(sender);
        if !thread.is_empty() {
            m["threadId"] = json!(thread);
        }
        h.push(answer("我看一下。"));
        h.feed(&mut v, m);
    }
    let turns = v
        .agent_tasks(&v.active_key().unwrap(), Some(GROUP))
        .unwrap();
    assert_eq!(turns.len(), 5);
    assert_eq!(turns[3]["source"]["messageIds"], json!(["om_d", "om_f"]));
    assert_eq!(items(&v.agent_snapshot().unwrap()["approvals"]).len(), 5);
    assert_eq!(h.writes(), 0);
}

#[test]
fn snapshots_only_expose_live_feishu_topic_quiet_periods() {
    let (_dir, h, v) = setup();
    let account = v.active_key().unwrap();
    let mut p = v.policy(&account, GROUP).unwrap();
    let now = h.now();
    p["topicQuietUntil"] = json!({
        "omt_live":now+100,
        "omt_elapsed":now-1,
        "omt_expiring":now,
        "omt_bad":"tomorrow",
        "omt_oversized":MAX_INT+1,
        "legacy":now+200,
        "omt_":now+200
    });
    v.save_policy(&p).unwrap();
    let visible = || {
        items(&v.agent_snapshot().unwrap()["policies"])
            .iter()
            .find(|policy| policy["chatId"] == GROUP)
            .unwrap()
            .get("topicQuietUntil")
            .cloned()
    };
    assert_eq!(visible(), Some(json!({"omt_live":now+100})));
    h.advance(100);
    assert!(visible().is_none());
    assert_eq!(
        v.policy(&account, GROUP).unwrap()["topicQuietUntil"],
        p["topicQuietUntil"]
    );
    p["topicQuietUntil"] = json!(["omt_wrong_shape"]);
    v.save_policy(&p).unwrap();
    assert!(visible().is_none());
}

#[test]
fn the_owners_quiet_period_restricts_only_automatic_replies_in_the_same_thread() {
    for (owner_scope, other_scope) in [
        (
            json!({"threadId":"omt_current"}),
            json!({"threadId":"omt_other"}),
        ),
        (json!({"threadId":"omt_current"}), json!({})),
        (json!({}), json!({"threadId":"omt_other"})),
    ] {
        let (_dir, h, mut v) = setup();
        call(
            &mut v,
            "agent.replies",
            json!({"scope":"both","delivery":"auto"}),
        );
        let mine = merged(
            incoming(GROUP, "om_owner", "请再核对一下。"),
            &json!({"sender":{"type":"user","id":OWNER}}),
        );
        h.feed(&mut v, merged(mine, &owner_scope));
        let spoken = h.now();
        let ask = |id, scope: &V| {
            merged(
                merged(
                    incoming(GROUP, id, "能帮看下吗？"),
                    &json!({"mentionOpenIds":[OWNER]}),
                ),
                scope,
            )
        };
        h.push(answer("这条仍需本人确认。"));
        h.expect_extraction();
        h.feed(&mut v, ask("om_same", &owner_scope));
        let pending = approval(&v);
        assert_eq!(pending["arguments"]["threadId"], owner_scope["threadId"]);
        assert_eq!(pending["arguments"]["parentMessageId"], "om_same");
        assert_eq!(h.writes(), 0);
        let p = v.policy(&v.active_key().unwrap(), GROUP).unwrap();
        let until = if let Some(id) = crate::topic::id(&owner_scope) {
            n(&p["topicQuietUntil"][id])
        } else {
            n(&p["autoUntil"])
        };
        assert!(until > spoken + 30 * 60_000);
        h.push(answer("我来看看。"));
        h.feed(&mut v, ask("om_other", &other_scope));
        assert_eq!(h.writes(), 1, "{}", v.agent_snapshot().unwrap()["tasks"]);
        assert_eq!(approval(&v), pending);
        let sent = h.sent.lock().unwrap();
        assert_eq!(sent[0]["threadId"], other_scope["threadId"]);
        assert_eq!(sent[0]["parentId"], "om_other");
    }
}

#[test]
fn same_poll_owner_activity_and_a_misleading_quote_cannot_hide_a_sibling_topic() {
    let (_dir, h, mut v) = setup();
    h.advance(31_000);
    let before = merged(
        incoming(GROUP, "om_question", "核对下合同"),
        &json!({
            "threadId":"omt_contract","mentionOpenIds":[OWNER],"createTimeMs":h.now()-300
        }),
    );
    let mine = merged(
        incoming(GROUP, "om_answer", "我已经回复了另一个话题"),
        &json!({
            "threadId":"omt_budget","sender":{"type":"user","id":OWNER},"createTimeMs":h.now()-200
        }),
    );
    let plain = merged(
        incoming(GROUP, "om_plain", "群内另一个问题"),
        &json!({
            "parentId":"om_question","mentionOpenIds":[OWNER],"createTimeMs":h.now()-100
        }),
    );
    h.incoming.lock().unwrap().extend([before, mine, plain]);
    h.push(answer("这条属于合同问题。"));
    h.push(answer("群内问题请补充上下文。"));
    let grant = v.grants().unwrap()[0]["grantId"].clone();
    v.read_window(s(&grant), GROUP).unwrap();
    v.agent_tick().unwrap();
    let snapshot = v.agent_snapshot().unwrap();
    assert_eq!(items(&snapshot["approvals"]).len(), 2);
    for req in h.requests.lock().unwrap().iter() {
        let data = parse(s(&req["messages"][1]["content"])).unwrap();
        assert_eq!(items(&data["messages"]).len(), 1);
        assert_eq!(data["messages"][0]["messageId"], data["latestMessageId"]);
        if data["latestMessageId"] == "om_plain" {
            assert_eq!(data["messages"][0]["quoteUnavailable"], true);
        }
    }
    assert_eq!((h.count(), h.writes()), (2, 0));
}

#[test]
fn custom_policy_filters_related_work_and_rejects_an_old_mixed_transcript() {
    let (dir, h, mut v) = setup();
    let mut custom = policy(&v);
    custom["chatId"] = json!(GROUP);
    call(&mut v, "agent.policy.save", custom);
    for (mid, scope, body) in [
        ("om_one", json!({"threadId":"omt_one"}), "话题一的待办"),
        ("om_two", json!({"threadId":"omt_two"}), "话题二的待办"),
        ("om_plain", json!({}), "普通消息待办"),
    ] {
        h.feed(&mut v, merged(incoming(GROUP, mid, body), &scope));
        call(
            &mut v,
            "tasks.capture",
            json!({"chatId":GROUP,"messageId":mid,"title":body}),
        );
    }
    h.push(tool("messages_reply",json!({"chatId":GROUP,"parentMessageId":"om_ask","text":"我会看一下。","sourceDocumentIds":[]})));
    h.feed(
        &mut v,
        merged(
            incoming(GROUP, "om_ask", "帮忙看看？"),
            &json!({"threadId":"omt_one","mentionOpenIds":[OWNER]}),
        ),
    );
    let request = h.requests.lock().unwrap()[0].clone();
    let data = parse(s(&request["messages"][1]["content"])).unwrap();
    assert_eq!(items(&data["relatedTasks"]).len(), 1, "{data}");
    assert_eq!(data["relatedTasks"][0]["title"], "话题一的待办");
    assert!(!data.to_string().contains("话题二的待办"));
    assert!(!data.to_string().contains("普通消息待办"));
    let a = approval(&v);
    let mut t = v.agent_task(s(&a["taskId"])).unwrap();
    v.check_reply_topic(&t).unwrap();
    for bad in ["om_two", "om_plain"] {
        let mut mixed = t.clone();
        push(&mut mixed["contextMessageIds"], json!(bad)).unwrap();
        assert!(v.check_reply_topic(&mixed).is_err());
    }
    // Simulate a saved, pre-isolation model turn on restart.
    t["status"] = json!("queued");
    t["pendingCalls"] = json!([]);
    push(&mut t["contextMessageIds"], json!("om_two")).unwrap();
    v.save_task(&t).unwrap();
    drop(v);
    let mut v = restore(&dir, &h);
    v.agent_tick().unwrap();
    let blocked = v.agent_task(s(&t["taskId"])).unwrap();
    assert_eq!(blocked["status"], "waiting_owner");
    assert!(s(&blocked["reason"]).contains("话题"));
    assert_eq!((h.count(), h.writes()), (1, 0));
}

#[test]
fn transfer_is_atomic_local_and_cannot_reuse_the_old_approval() {
    let (root, h, mut v) = setup();
    h.push(answer("待确认的草稿"));
    h.feed(&mut v, broadcast("om_notice"));
    let a = approval(&v);
    let t = first(&v);
    let track = action(&t, "track", "核对验收日期");
    let id = s(&t["taskId"]);
    assert_eq!(a["incoming"], "@所有人 请核对验收日期");
    assert_eq!(
        request(&mut v, "tasks.inbox", action(&t, "track", " "))["ok"],
        false
    );
    assert_eq!(
        request(&mut v, "tasks.inbox", action(&t, "track", &"验".repeat(81)))["ok"],
        false
    );

    // Fail after the local task has been inserted and the approval revoked.
    v.db.execute_batch(
        "CREATE TEMP TRIGGER fail_transfer BEFORE UPDATE ON agent_tasks
        WHEN NEW.status='cancelled' BEGIN SELECT RAISE(ABORT, 'fixture'); END;",
    )
    .unwrap();
    assert_eq!(request(&mut v, "tasks.inbox", track.clone())["ok"], false);
    assert_eq!(v.agent_snapshot().unwrap()["workCount"], 0);
    assert_eq!(approval(&v), a);
    assert_eq!(v.agent_task(id).unwrap()["status"], "waiting_owner");
    v.db.execute_batch("DROP TRIGGER fail_transfer").unwrap();

    h.push(answer("另一个独立问题"));
    h.feed(
        &mut v,
        merged(broadcast("om_sibling"), &json!({"threadId":"omt_another"})),
    );
    call(&mut v, "agent.configure", json!({"enabled":false}));
    call(&mut v, "tasks.inbox", track.clone());
    let finished = v.agent_task(id).unwrap();
    assert_eq!(finished["reason"], "已转为任务，未发送回复");
    assert_eq!(finished["status"], "cancelled");
    assert_eq!(finished["pendingCalls"], json!([]));
    assert_eq!(v.a_context(id).unwrap(), json!([]));
    assert_eq!(approval(&v)["arguments"]["parentMessageId"], "om_sibling");
    assert_eq!(request(&mut v, "tasks.inbox", track)["ok"], false);
    assert_eq!(
        request(
            &mut v,
            "approvals.decide",
            json!({"approvalId":a["approvalId"],"decision":"approve"})
        )["ok"],
        false
    );
    drop(v);
    let mut v = restore(&root, &h);
    let page = call(&mut v, "tasks.work", json!({}));
    assert_eq!(page["total"], 1);
    let job = &page["tasks"][0];
    assert_eq!(job["title"], "核对验收日期");
    assert_eq!(job["instruction"], "@所有人 请核对验收日期");
    assert_eq!(job["source"]["messageIds"], json!(["om_notice"]));
    assert_eq!(job["status"], "waiting_information");
    assert_eq!(job["localOnly"], true);
    assert_eq!(
        v.agent_snapshot().unwrap()["overview"]["upcoming"][0]["taskId"],
        job["taskId"]
    );
    assert_eq!((h.count(), h.writes()), (2, 0));
}

#[test]
fn transfer_handles_skip_decision_and_previously_captured_messages() {
    for prior in ["none", "open", "completed"] {
        let (_root, h, mut v) = setup();
        h.push(answer(if prior == "none" {
            r#"{"skip":true}"#
        } else {
            r#"{"decision":"哪天核对？","suggestions":["核对排期后再答复"]}"#
        }));
        h.feed(&mut v, incoming(PERSON, "om_capture", "验收前请核对排期"));
        let t = first(&v);
        if prior != "none" {
            call(
                &mut v,
                "tasks.capture",
                json!({"chatId":PERSON,"messageId":"om_capture","title":"手工记录"}),
            );
            if prior == "completed" {
                let job = first(&v);
                call(
                    &mut v,
                    "tasks.control",
                    json!({"taskId":job["taskId"],"action":"complete"}),
                );
            }
        }
        call(&mut v, "tasks.inbox", action(&t, "track", "核对排期"));
        v.agent_tick().unwrap();
        let snap = v.agent_snapshot().unwrap();
        assert_eq!(snap["overview"]["openCount"], 1);
        assert_eq!(snap["workCount"], if prior == "completed" { 2 } else { 1 });
        assert_eq!(
            snap["overview"]["upcoming"][0]["title"],
            if prior == "open" {
                "手工记录"
            } else {
                "核对排期"
            }
        );
        let closed = v.agent_task(s(&t["taskId"])).unwrap();
        assert_eq!(closed["status"], "cancelled");
        assert!(closed.get("suggestions").is_none());
        assert_eq!((h.count(), h.writes()), (1, 0));
    }
}

#[test]
fn unresolved_legacy_followups_with_a_custom_policy_still_offer_review_or_closure() {
    let (_dir, h, mut v) = setup();
    let mut custom = policy(&v);
    custom["chatId"] = json!(GROUP);
    call(&mut v, "agent.policy.save", custom);
    let a = v.active_key().unwrap();
    assert!(!yes(&v.policy(&a, GROUP).unwrap()["draftOnly"]));
    for id in ["om_review_one", "om_review_two"] {
        h.push(answer(r#"{"decision":"哪一天方便？"}"#));
        h.feed(
            &mut v,
            merged(
                incoming(GROUP, id, "明天方便讨论吗？"),
                &json!({"mentionOpenIds":[OWNER],"threadId":format!("omt_{id}")}),
            ),
        );
    }
    seed_legacy_hold(&v, GROUP);
    let held = v.agent_tasks(&a, Some(GROUP)).unwrap();
    assert_eq!(held.len(), 2);
    assert!(
        held.iter()
            .all(|t| t["ownerReview"] == "owner_speaking" && t["status"] == "waiting_owner")
    );
    assert_eq!(h.count(), 2);
    call(&mut v, "tasks.inbox", action(&held[0], "replied", ""));
    let closed = v.agent_task(s(&held[0]["taskId"])).unwrap();
    assert_eq!(closed["status"], "cancelled");
    assert_eq!(closed["reason"], "本人已回复");
    assert_eq!(v.policy(&a, GROUP).unwrap()["takenOver"], true);
    assert_eq!((h.count(), h.writes()), (2, 0));
    let t = &held[1];
    let request_draft = json!({"chatId":GROUP,"takenOver":false,"draft":{"taskId":t["taskId"],"version":t["informationVersion"]}});
    call(&mut v, "agent.takeover", request_draft);
    h.push(answer("可以先把议题和预计时长发我吗？"));
    v.agent_tick().unwrap();
    assert_eq!(
        approval(&v)["arguments"]["parentMessageId"],
        "om_review_two"
    );
    assert_eq!(v.agent_task(s(&closed["taskId"])).unwrap(), closed);
    assert_eq!(
        request(&mut v, "tasks.inbox", action(t, "replied", ""))["ok"],
        false
    );
    assert_eq!((h.count(), h.writes()), (3, 0));
    let requests = h.requests.lock().unwrap();
    assert_eq!(items(&requests[2]["tools"]).len(), 1);
    assert_eq!(requests[2]["tools"][0]["name"], "messages_reply");
    assert!(s(&requests[2]["messages"][0]["content"]).contains("本人已要求起草"));
}
#[test]
fn explicit_draft_without_an_answer_cannot_bypass_the_question_or_adopt_a_suggestion() {
    let (_dir, h, mut v) = setup();
    h.push(answer(
        r#"{"decision":"你希望安排哪一天？","suggestions":["周二上午","周三下午"]}"#,
    ));
    h.feed(
        &mut v,
        incoming(PERSON, "om_no_choice", "周二上午和周三下午，哪个时间方便？"),
    );
    let t = first(&v);
    assert_eq!(t["question"], "你希望安排哪一天？");
    assert_eq!(
        request(&mut v, "tasks.inbox", action(&t, "redraft", ""))["ok"],
        false
    );
    assert_eq!(
        request(&mut v, "tasks.inbox", action(&t, "answer", "   "))["ok"],
        false
    );
    assert_eq!(
        request(
            &mut v,
            "tasks.control",
            json!({"taskId":t["taskId"],"action":"resume"})
        )["ok"],
        false
    );
    v.agent_tick().unwrap();
    assert_eq!(first(&v), t);
    assert_eq!((h.checks(), h.count(), h.writes()), (1, 1, 0));
    h.push(answer("我看下日程，再跟你确认时间。"));
    call(
        &mut v,
        "tasks.inbox",
        action(&t, "answer", "先看下日程，再确认"),
    );
    v.agent_tick().unwrap();
    let a = approval(&v);
    assert_eq!(a["arguments"]["parentMessageId"], "om_no_choice");
    assert_eq!(a["arguments"]["text"], "我看下日程，再跟你确认时间。");
    assert_eq!((h.count(), h.writes()), (2, 0));
    let requests = h.requests.lock().unwrap();
    let prompt = s(&requests[1]["messages"][0]["content"]);
    assert!(prompt.contains("本人已要求起草") && prompt.contains("不替本人表态或承诺"));
    assert!(prompt.contains("decision") && !prompt.contains("skip"));
    let data = parse(s(&requests[1]["messages"][1]["content"])).unwrap();
    assert_eq!(data["ownerNote"], "先看下日程，再确认");
    assert_eq!(data["ownerQuestion"], t["question"]);
    assert!(data.get("suggestions").is_none());
}

#[test]
fn returning_a_question_instead_of_a_requested_draft_never_loops_or_sends_the_question() {
    let (_dir, h, mut v) = setup();
    let question = r#"{"decision":"你要选哪天？","suggestions":["周二","周三"]}"#;
    h.push(answer(question));
    h.feed(&mut v, incoming(PERSON, "om_ask_again", "哪天合适？"));
    let ask = first(&v);
    h.push(answer(question));
    call(
        &mut v,
        "tasks.inbox",
        action(&ask, "answer", "先问对方具体时间"),
    );
    v.agent_tick().unwrap();
    let waiting = first(&v);
    assert!(waiting["ownerReview"].is_null());
    assert_eq!(waiting["question"], ask["question"]);
    assert_eq!(waiting["suggestions"], ask["suggestions"]);
    assert!(items(&v.agent_snapshot().unwrap()["approvals"]).is_empty());
    assert_eq!((h.count(), h.writes()), (2, 0));
    h.push(answer("方便说一下具体时间吗？"));
    assert_eq!(
        request(&mut v, "tasks.inbox", action(&waiting, "redraft", ""))["ok"],
        false
    );
    call(
        &mut v,
        "tasks.inbox",
        action(&waiting, "answer", "只问具体时间"),
    );
    v.agent_tick().unwrap();
    let req = h.requests.lock().unwrap()[2].clone();
    let data = parse(s(&req["messages"][1]["content"])).unwrap();
    assert_eq!(
        data["priorOwnerAnswers"][0]["ownerNote"],
        "先问对方具体时间"
    );
    assert_eq!(data["ownerNote"], "只问具体时间");
    assert_eq!(approval(&v)["arguments"]["text"], "方便说一下具体时间吗？");
    assert_eq!((h.count(), h.writes()), (3, 0));
}

#[test]
fn decision_suggestions_are_not_sent_and_the_turn_stays_pending_while_drafting() {
    let (_dir, h, mut v) = setup();
    call(
        &mut v,
        "agent.replies",
        json!({"scope":"both","delivery":"auto"}),
    );
    let choices = json!(["先核对测试进度再定上线时间", "改为分批上线"]);
    h.push(answer(
        &json!({"decision":"这周如何上线？","suggestions":choices}).to_string(),
    ));
    h.feed(
        &mut v,
        incoming(PERSON, "om_choice", "验收还有两项没通过，这周怎么安排？"),
    );
    let t = first(&v);
    assert_eq!(t["suggestions"], choices);
    assert_eq!(t["status"], "waiting_owner");
    assert_eq!(h.count(), 1);
    assert_eq!(h.writes(), 0);
    assert!(items(&v.agent_snapshot().unwrap()["approvals"]).is_empty());
    let chosen = "先核对测试进度，暂不确认上线时间";
    h.inbox_updates.lock().unwrap().clear();
    call(&mut v, "tasks.inbox", action(&t, "answer", chosen));
    let queued = first(&v);
    assert_eq!(queued["taskId"], t["taskId"]);
    assert_eq!(queued["status"], "queued");
    assert_eq!(queued["renewedAtMs"], h.now());
    assert!(queued.get("question").is_none() && queued.get("suggestions").is_none());
    assert!(queued.get("autoRuleId").is_none());
    assert_eq!(
        request(&mut v, "tasks.inbox", action(&t, "track", "过期操作"))["ok"],
        false
    );
    h.push(answer("我先核对下测试进度，再确认上线时间。"));
    v.agent_tick().unwrap();
    let a = approval(&v);
    assert_eq!(a["taskId"], t["taskId"]);
    assert_eq!(a["arguments"]["parentMessageId"], "om_choice");
    assert_eq!((h.count(), h.writes()), (2, 0));
    let requests = h.requests.lock().unwrap();
    let input = parse(s(&requests[1]["messages"][1]["content"])).unwrap();
    assert_eq!(input["ownerNote"], chosen);
    assert!(!input.to_string().contains("改为分批上线"));
    let updates = h.inbox_updates.lock().unwrap();
    let states = updates
        .iter()
        .map(|rows| {
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].0, t["taskId"]);
            s(&rows[0].1)
        })
        .collect::<Vec<_>>();
    assert_eq!(states.first(), Some(&"queued"));
    assert!(states.contains(&"running"));
    assert_eq!(states.last(), Some(&"waiting_owner"));
    assert!(
        states
            .iter()
            .all(|status| matches!(*status, "queued" | "running" | "waiting_owner"))
    );
}

#[test]
fn mentions_all_count_once_respect_scope_and_survive_review() {
    let (_dir, h, mut v) = setup();
    h.feed(&mut v, incoming(GROUP, "om_fake", "@所有人 @我"));
    h.feed(
        &mut v,
        merged(
            incoming(GROUP, "om_else", "@其他人"),
            &json!({"mentionOpenIds":["ou_other"]}),
        ),
    );
    assert_eq!(h.count(), 0);
    h.push(answer("我核对一下。"));
    h.feed(&mut v, broadcast("om_all"));
    v.recheck_inbox().unwrap();
    let a = approval(&v);
    let snap = v.snapshot().unwrap();
    let chat = items(&snap["chats"])
        .iter()
        .find(|c| c["chatId"] == GROUP)
        .unwrap();
    assert_eq!(chat["activity"]["mentionedMe"], true);
    assert_eq!(chat["activity"]["mentionsAll"], true);
    let rows = call(&mut v, "data.messages", json!({"chatId":GROUP,"limit":3}));
    let latest = &rows["messages"][0];
    assert_eq!(latest["eligibleForReply"], true);
    assert_eq!(latest["mentionedMe"], true);
    assert_eq!(latest["text"], "@所有人 请核对验收日期");
    assert_eq!(rows["messages"][1]["eligibleForReply"], false);
    assert_eq!(rows["messages"][2]["mentionedMe"], false);
    assert_eq!(a["arguments"]["parentMessageId"], "om_all");
    assert_eq!(h.writes(), 0);
    approve(&mut v, &a["approvalId"]);
    assert_eq!(h.writes(), 1);
    h.expect_extraction();
    call(
        &mut v,
        "agent.replies",
        json!({"scope":"direct","delivery":"review"}),
    );
    h.feed(
        &mut v,
        merged(broadcast("om_both"), &json!({"mentionOpenIds":[OWNER]})),
    );
    assert_eq!(h.count(), 2);
    assert_eq!(
        v.snapshot().unwrap()["data"]["traffic"]["days"][6]["mentions"],
        2
    );
}

#[test]
fn upgrade_keeps_old_auto_rules_from_sending_broadcast_replies_without_consent() {
    let (dir, h, v) = setup();
    let account = v.active_key().unwrap();
    v.aset(
        &format!("replySettings:{account}"),
        &json!({"scope":"both","delivery":"auto","id":v.id(),"afterMs":v.now()}),
    )
    .unwrap();
    drop(v);
    let mut v = restore(&dir, &h);
    assert_eq!(v.agent_snapshot().unwrap()["broadcastNeedsDecision"], true);
    h.feed(&mut v, broadcast("om_old_all"));
    let original = first(&v);
    assert_eq!(original["ownerReview"], "broadcast");
    h.feed(&mut v, broadcast("om_more"));
    let merged_turn = first(&v);
    assert_eq!(original["taskId"], merged_turn["taskId"]);
    assert_eq!(
        merged_turn["source"]["messageIds"],
        json!(["om_old_all", "om_more"])
    );
    assert_eq!(merged_turn["status"], "waiting_owner");
    assert!(merged_turn["autoRuleId"].is_null());
    assert_eq!(
        request(&mut v, "tasks.inbox", action(&original, "redraft", ""))["ok"],
        false
    );
    drop(v);
    let mut v = restore(&dir, &h);
    v.agent_tick().unwrap();
    assert_eq!((h.count(), h.writes()), (0, 0));
    call(&mut v, "tasks.inbox", action(&merged_turn, "dismiss", ""));
    assert_eq!(
        v.agent_task(s(&original["taskId"])).unwrap()["status"],
        "cancelled"
    );
    assert_eq!((h.count(), h.writes()), (0, 0));

    // Changing between two group scopes does not opt into wider auto delivery.
    call(
        &mut v,
        "agent.replies",
        json!({"scope":"mentioned","delivery":"auto"}),
    );
    h.feed(&mut v, broadcast("om_handoff"));
    let pending = first(&v);
    assert_eq!(pending["ownerReview"], "broadcast");
    assert_eq!((h.count(), h.writes()), (0, 0));
    h.push(answer("我核对一下。"));
    call(&mut v, "tasks.inbox", action(&pending, "redraft", ""));
    v.agent_tick().unwrap();
    let a = approval(&v);
    assert_eq!(a["arguments"]["parentMessageId"], "om_handoff");
    assert_eq!((h.count(), h.writes()), (1, 0));
    approve(&mut v, &a["approvalId"]);
    assert_eq!(h.writes(), 1);
    h.expect_extraction();
    h.feed(&mut v, broadcast("om_next"));
    assert_eq!(first(&v)["ownerReview"], "broadcast");
    assert_eq!((h.count(), h.writes()), (2, 1));
    h.push(answer("收到。"));
    h.feed(
        &mut v,
        merged(
            incoming(GROUP, "om_direct", "请你确认"),
            &json!({"mentionOpenIds":[OWNER]}),
        ),
    );
    assert_eq!((h.count(), h.writes()), (3, 2));
    assert_eq!(
        v.agent_task(s(&original["taskId"])).unwrap()["status"],
        "cancelled"
    );
}

#[test]
fn broadcast_choice_holds_supplementary_images_and_never_reuses_an_automatic_rule() {
    let (_dir, h, mut v) = setup();
    let account = v.active_key().unwrap();
    let rule = json!({"scope":"mentioned","delivery":"auto","id":v.id(),"afterMs":v.now()});
    v.aset(&format!("replySettings:{account}"), &rule).unwrap();
    h.feed(&mut v, broadcast("om_broadcast"));
    let before = first(&v);
    h.feed(
        &mut v,
        json!({"messageId":"om_details","chatId":GROUP,"msgType":"image",
        "imageKeys":["img_details"],"sender":{"type":"user","id":PEER}}),
    );
    assert_eq!((h.count(), h.writes()), (0, 0));
    assert!(h.image_reads.lock().unwrap().is_empty());
    let pending = first(&v);
    assert_eq!(pending["ownerReview"], "broadcast");
    assert_eq!(pending["taskId"], before["taskId"]);
    assert_eq!(pending["imageFollowUps"], json!(["om_details"]));
    h.push(answer("我看下图片。"));
    call(&mut v, "tasks.inbox", action(&pending, "redraft", ""));
    v.agent_tick().unwrap();
    assert_eq!(h.image_reads.lock().unwrap().len(), 1);
    let draft = approval(&v);
    assert_eq!(draft["arguments"]["parentMessageId"], "om_broadcast");
    assert_eq!((h.count(), h.writes()), (1, 0));
    // A stale in-flight plan must still require review at the last send check.
    let mut t = v.agent_task(s(&draft["taskId"])).unwrap();
    t["status"] = json!("running");
    t["autoRuleId"] = rule["id"].clone();
    remove(&mut t, &["renewedAtMs", "reviewFollowUp"]);
    v.save_task(&t).unwrap();
    let permission = v
        .authorize_tool(
            &t,
            "messages_reply",
            &draft["arguments"],
            &v.policy(&account, GROUP).unwrap(),
        )
        .unwrap();
    assert!(permission["needsApproval"].is_string() && permission["automatic"].is_null());
}

#[test]
fn rich_broadcast_follows_delivery_but_a_bare_placeholder_requires_review() {
    let (_dir, h, mut v) = setup();
    call(
        &mut v,
        "agent.replies",
        json!({"scope":"mentioned","delivery":"auto"}),
    );
    h.push(answer("可以。"));
    h.feed(
        &mut v,
        json!({"chatId":GROUP,"messageId":"om_post","msgType":"post",
        "sender":{"id":PEER,"type":"user"},"mentionsAll":true,"richText":"@_all 通知收到了吗？"}),
    );
    assert_eq!(h.writes(), 1);
    let input = parse(s(&h.requests.lock().unwrap()[0]["messages"][1]["content"])).unwrap();
    assert_eq!(input["messages"][0]["mentionsAll"], true);
    assert_eq!(input["messages"][0]["text"], "@_all 通知收到了吗？");
    h.push(answer("需核对。"));
    h.feed(
        &mut v,
        merged(broadcast("om_fallback"), &json!({"unverifiedAll":true})),
    );
    let a = approval(&v);
    assert_eq!(a["arguments"]["parentMessageId"], "om_fallback");
    assert_eq!((h.count(), h.writes()), (2, 1));
    // Even a previously assigned automatic rule must be checked against the
    // original mention again immediately before delivery.
    let mut t = v.agent_task(s(&a["taskId"])).unwrap();
    let account = s(&t["accountKey"]).to_owned();
    let policy = v.policy(&account, GROUP).unwrap();
    t["status"] = json!("running");
    t["autoRuleId"] = v.reply_settings(&account).unwrap()["id"].clone();
    v.save_task(&t).unwrap();
    let grant = v
        .authorize_tool(&t, "messages_reply", &a["arguments"], &policy)
        .unwrap();
    assert!(grant["needsApproval"].is_string() && grant["automatic"].is_null());
}

#[test]
fn decision_directions_survive_restart_and_clear_with_the_source() {
    let (dir, h, mut v) = setup();
    h.push(answer(
        r#"{"decision":"如何沟通？","suggestions":["先核实具体交付日期"]}"#,
    ));
    h.feed(&mut v, incoming(PERSON, "om_plan", "进度如何？"));
    drop(v);
    let mut v = restore(&dir, &h);
    let t = first(&v);
    assert_eq!(t["suggestions"], json!(["先核实具体交付日期"]));
    call(&mut v, "data.deleteBodies", json!({}));
    let cleared = v.agent_task(s(&t["taskId"])).unwrap();
    assert!(yes(&cleared["bodyDeleted"]));
    assert!(cleared.get("suggestions").is_none() && cleared.get("question").is_none());
    assert_eq!((h.count(), h.writes()), (1, 0));
}

#[test]
fn late_owner_sync_never_cancels_the_newer_followup_or_reopens_an_older_request() {
    let (_dir, h, mut v) = setup();
    h.push(answer("我来核对。"));
    h.feed(&mut v, incoming(PERSON, "om_newer", "还有一个问题。"));
    let follow = approval(&v);
    let account = v.active_key().unwrap();
    let at = h.now() - 2_000;
    h.expect_extraction();
    for message in [
        merged(
            incoming(PERSON, "om_late_owner", "我来处理。"),
            &json!({"sender":{"type":"user","id":OWNER},"createTimeMs":at}),
        ),
        merged(
            incoming(PERSON, "om_older", "旧问题。"),
            &json!({"createTimeMs":at-100}),
        ),
    ] {
        h.advance(31_000);
        h.incoming.lock().unwrap().push(message);
        let grant = v.grants().unwrap()[0]["grantId"].clone();
        v.read_window(s(&grant), PERSON).unwrap();
        v.agent_tick().unwrap();
        assert_eq!(approval(&v), follow);
        assert_eq!(v.policy(&account, PERSON).unwrap()["takenOver"], false);
    }
    assert_eq!(v.list_messages(PERSON, None).unwrap().len(), 3);
    assert_eq!((h.count(), h.writes()), (2, 0));
}

#[test]
fn reconnect_only_retires_legacy_questions_before_real_owner_speech() {
    let (dir, h, mut v) = setup();
    h.push(answer(r#"{"decision":"什么时候？"}"#));
    h.feed(&mut v, incoming(PERSON, "om_prior", "本周？"));
    let mut old = first(&v);
    let mut m = incoming(PERSON, "om_owner", "好的。");
    m["sender"]["id"] = json!(OWNER);
    h.feed(&mut v, m);
    h.push(answer("我来核对。"));
    h.expect_extraction();
    h.feed(&mut v, incoming(PERSON, "om_later", "下周呢？"));
    let new = approval(&v);
    hold_for_owner(
        &mut old,
        "owner_speaking",
        "检测到本人发言，尚未确认已回复此事项。",
        h.now(),
    );
    v.save_task(&old).unwrap();
    drop(v);
    let v = restore(&dir, &h);
    let closed = v.agent_task(s(&old["taskId"])).unwrap();
    assert_eq!(closed["status"], "cancelled");
    assert!(closed["ownerReview"].is_null());
    assert_eq!(approval(&v), new);
    v.recheck_inbox().unwrap();
    assert_eq!(v.agent_task(s(&old["taskId"])).unwrap(), closed);
    assert_eq!((h.count(), h.writes()), (3, 0));
}

#[test]
fn saved_reply_recheck_rejects_changed_or_removed_messages_in_the_whole_turn() {
    for (id, field, value) in [
        ("om_first", "$.text", json!("改期")),
        ("om_last", "$.text", json!("改到下周")),
        ("om_last", "$.deleted", json!(true)),
        ("om_first", "$.bodyDeleted", json!(true)),
    ] {
        let (dir, h, mut v) = setup();
        h.push(answer("第一稿"));
        h.feed(&mut v, incoming(PERSON, "om_first", "请帮忙核对。"));
        h.push(answer("我会核对。"));
        h.feed(
            &mut v,
            incoming(PERSON, "om_last", "补充一下，是明天的会议。"),
        );
        let a = approval(&v);
        assert_eq!(items(&first(&v)["source"]["messageIds"]).len(), 2);
        h.advance(600_000);
        let db = message_db(&dir, &v);
        assert_eq!(db.execute(
            "UPDATE messages SET message_json=json_set(message_json,?1,json(?2)) WHERE message_id=?3",
            params![field,value.to_string(),id],
        ).unwrap(), 1);
        let result = request(
            &mut v,
            "approvals.decide",
            json!({"decision":"recheck","approvalId":a["approvalId"]}),
        );
        assert_eq!(result["ok"], false, "{id} {field}");
        assert_eq!(first(&v)["status"], "waiting_owner");
        assert_eq!(
            v.agent_snapshot().unwrap()["approvals"][0]["status"],
            "expired"
        );
        assert_eq!((h.count(), h.writes()), (2, 0));
    }
}

#[test]
fn changed_feishu_parent_cannot_send_a_rechecked_draft() {
    let (dir, h, mut v) = setup();
    h.push(answer("我会参加。"));
    h.feed(&mut v, incoming(PERSON, "om_edit", "明天开会"));
    let old = approval(&v);
    h.advance(600_000);
    call(
        &mut v,
        "approvals.decide",
        json!({"approvalId":old["approvalId"],"decision":"recheck"}),
    );
    let fresh = approval(&v);
    h.incoming
        .lock()
        .unwrap()
        .iter_mut()
        .find(|m| m["messageId"] == "om_edit")
        .unwrap()["text"] = json!("取消会议");
    approve(&mut v, &fresh["approvalId"]);
    assert_eq!(h.writes(), 0);
    assert_eq!(first(&v)["status"], "waiting_owner");
    assert!(!v.uncertain(s(&old["taskId"])).unwrap());
    let db = message_db(&dir, &v);
    assert_eq!(
        db.query_row("SELECT count(*) FROM operations", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
    assert_eq!(
        v.list_messages(PERSON, None)
            .unwrap()
            .iter()
            .find(|m| m["messageId"] == "om_edit")
            .unwrap()["text"],
        "取消会议"
    );
    assert!(
        v.agent_snapshot().unwrap()["approvals"]
            .as_array()
            .unwrap()
            .iter()
            .all(|a| a["status"] != "pending")
    );
    let held = first(&v);
    assert!(s(&held["reason"]).contains("未发送"));
    h.push(answer("知道了，那就取消。"));
    call(&mut v, "tasks.inbox", action(&held, "redraft", ""));
    v.agent_tick().unwrap();
    let new = approval(&v);
    assert!(
        h.requests.lock().unwrap().last().unwrap()["messages"]
            .to_string()
            .contains("取消会议")
    );
    assert_eq!((h.count(), h.writes()), (2, 0));
    assert_ne!(fresh["approvalId"], new["approvalId"]);
    approve(&mut v, &new["approvalId"]);
    assert_eq!(h.writes(), 1);
    assert_eq!(first(&v)["status"], "completed");
}

#[test]
fn a_recalled_only_message_leaves_no_pending_reply_or_send_to_retry() {
    let (dir, h, mut v) = setup();
    h.push(answer("收到。"));
    h.feed(&mut v, incoming(PERSON, "om_recalled", "这条先不发。"));
    let a = approval(&v);
    h.incoming
        .lock()
        .unwrap()
        .iter_mut()
        .find(|m| m["messageId"] == "om_recalled")
        .unwrap()["deleted"] = json!(true);
    approve(&mut v, &a["approvalId"]);
    drop(v);
    let mut v = restore(&dir, &h);
    let retired = v.agent_task(s(&a["taskId"])).unwrap();
    assert_eq!(retired["status"], "cancelled");
    assert!(final_state(&retired));
    assert!(items(&retired["pendingCalls"]).is_empty());
    assert!(items(&v.agent_snapshot().unwrap()["approvals"]).is_empty());
    assert_eq!(
        request(&mut v, "tasks.inbox", action(&retired, "redraft", ""))["ok"],
        false
    );
    assert_eq!(
        request(
            &mut v,
            "approvals.decide",
            json!({"decision":"approve","approvalId":a["approvalId"]})
        )["ok"],
        false
    );
    v.agent_tick().unwrap();
    assert_eq!((h.count(), h.writes()), (1, 0));
}

#[test]
fn dispatch_checks_earlier_messages_and_never_imports_a_different_sender() {
    for (patch, expected) in [
        (json!({"text":"改到下周"}), "改到下周"),
        (json!({"deleted":true}), ""),
        (
            json!({"sender":{"id":"ou_other","type":"user"},"text":"其他人"}),
            "明天开会",
        ),
    ] {
        let (_dir, h, mut v) = setup();
        h.push(answer("可以。"));
        h.feed(&mut v, incoming(PERSON, "om_first", "明天开会"));
        h.push(answer("可以，上午见。"));
        h.feed(&mut v, incoming(PERSON, "om_last", "上午十点。"));
        let a = approval(&v);
        assert_eq!(a["arguments"]["parentMessageId"], "om_last");
        assert_eq!(items(&first(&v)["source"]["messageIds"]).len(), 2);
        {
            let mut incoming = h.incoming.lock().unwrap();
            let initial = incoming
                .iter_mut()
                .find(|m| m["messageId"] == "om_first")
                .unwrap();
            extend(initial, patch);
        }
        approve(&mut v, &a["approvalId"]);
        assert_eq!(h.writes(), 0);
        assert_eq!(first(&v)["status"], "waiting_owner");
        let stored = v.list_messages(PERSON, Some(&json!(["om_first"]))).unwrap();
        assert_eq!(s(&stored[0]["text"]), expected);
        assert_eq!(stored[0]["sender"]["id"], PEER);
        assert_eq!(yes(&stored[0]["deleted"]), expected.is_empty());
        assert_eq!(h.count(), 2);
        if expected.is_empty() {
            let held = first(&v);
            h.push(answer("上午见。"));
            call(&mut v, "tasks.inbox", action(&held, "redraft", ""));
            v.agent_tick().unwrap();
            let next = approval(&v);
            assert_eq!(next["arguments"]["parentMessageId"], "om_last");
            assert_eq!(h.writes(), 0);
            approve(&mut v, &next["approvalId"]);
            assert_eq!(h.writes(), 1);
            assert_eq!(first(&v)["status"], "completed");
        }
    }
}

#[test]
fn legacy_reply_without_source_version_requires_a_complete_preview() {
    for complete in [true, false] {
        let (dir, h, mut v) = setup();
        let text = if complete {
            "时间确定了吗？".to_owned()
        } else {
            "待确认".repeat(160)
        };
        h.push(answer("我再确认。"));
        h.feed(&mut v, incoming(PERSON, "om_old", &text));
        let account = v.active_key().unwrap();
        let mut old = v.approvals(&account).unwrap().pop().unwrap();
        assert!(old["sourceVersion"].is_string());
        assert!(approval(&v).get("sourceVersion").is_none());
        remove(&mut old, &["sourceVersion"]);
        v.save_approval(&old, &account).unwrap();
        h.advance(600_000);
        drop(v);
        let mut v = restore(&dir, &h);
        let result = request(
            &mut v,
            "approvals.decide",
            json!({"approvalId":old["approvalId"],"decision":"recheck"}),
        );
        assert_eq!(result["ok"], complete);
        if complete {
            let fresh = approval(&v);
            assert_ne!(fresh["approvalId"], old["approvalId"]);
            assert_eq!(fresh["arguments"], old["arguments"]);
            let db = message_db(&dir, &v);
            db.execute(
                "UPDATE messages SET message_json=json_set(message_json,'$.text','已改期')",
                [],
            )
            .unwrap();
            let send = request(
                &mut v,
                "approvals.decide",
                json!({"approvalId":fresh["approvalId"],"decision":"approve"}),
            );
            assert_eq!(send["ok"], false);
            assert_eq!(send["error"]["kind"], "conflict");
        } else {
            assert_eq!(result["error"]["kind"], "conflict");
        }
        assert_eq!(first(&v)["status"], "waiting_owner");
        assert_eq!((h.count(), h.writes()), (1, 0));
    }
}

#[test]
fn delayed_owner_reply_retires_even_a_rechecked_draft_without_losing_new_mail() {
    let (_dir, h, mut v) = setup();
    h.push(answer("我来核对。"));
    h.feed(&mut v, incoming(PERSON, "om_question", "原计划？"));
    let old = approval(&v);
    let owner_time = h.now() + 120_000;
    h.advance(600_000);
    call(
        &mut v,
        "approvals.decide",
        json!({"decision":"recheck","approvalId":old["approvalId"]}),
    );
    let fresh = approval(&v);
    let spoken = merged(
        incoming(PERSON, "om_owner", "计划已发。"),
        &json!({"sender":{"type":"user","id":OWNER},"createTimeMs":owner_time}),
    );
    h.incoming.lock().unwrap().push(spoken);
    let grant = v.grants().unwrap()[0]["grantId"].clone();
    v.read_window(s(&grant), PERSON).unwrap();
    v.agent_tick().unwrap();
    assert_eq!(first(&v)["status"], "cancelled");
    assert!(items(&v.agent_snapshot().unwrap()["approvals"]).is_empty());
    h.advance(600_000);
    for decision in ["approve", "recheck"] {
        let result = request(
            &mut v,
            "approvals.decide",
            json!({"approvalId":fresh["approvalId"],"decision":decision}),
        );
        assert_eq!(result["ok"], false);
    }
    h.push(answer("我再核对下周的安排。"));
    h.expect_extraction();
    h.feed(&mut v, incoming(PERSON, "om_new_question", "下周的呢？"));
    assert_eq!(
        approval(&v)["arguments"]["parentMessageId"],
        "om_new_question"
    );
    assert_eq!((h.count(), h.writes()), (3, 0));
}

#[test]
fn owner_speech_also_retires_replies_while_drafting_is_off_or_custom() {
    for off in [true, false] {
        let (_dir, h, mut v) = setup();
        if !off {
            let p = policy(&v);
            call(&mut v, "agent.policy.save", p);
        }
        h.push(answer(r#"{"decision":"哪一天方便？"}"#));
        h.feed(&mut v, incoming(PERSON, "om_before", "明天？"));
        let id = first(&v)["taskId"].clone();
        if off {
            call(&mut v, "agent.configure", json!({"enabled":false}));
        }
        let mut m = incoming(PERSON, "om_spoke", "我核对下。");
        m["sender"]["id"] = json!(OWNER);
        h.feed(&mut v, m);
        assert_eq!(
            v.agent_task(s(&id)).unwrap()["status"],
            "cancelled",
            "off={off}"
        );
        if off {
            call(&mut v, "agent.configure", json!({"enabled":true}));
        }
        v.agent_tick().unwrap();
        assert_eq!((h.count(), h.writes()), (1, 0));
    }
}
