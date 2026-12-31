//! Semantic organization goes through the real coordinator, with synthetic
//! model replies. A model result alone never grants a memory mutation.
use super::*;

fn completed(v: &Service) -> V {
    let state = v.agent_snapshot().unwrap();
    assert_eq!(state["memoryOrganization"]["running"], false);
    assert!(state.get("organizationRequest").is_none());
    state
}

fn run_reply(v: &mut Service, h: &Mock, response: V) -> V {
    assert_eq!(start_scan(v)["memoryOrganization"]["batchCount"], 1);
    h.push(response);
    v.agent_tick().unwrap();
    completed(v)
}

fn known(v: &Service, id: &str, text: &str, status: &str) -> V {
    merged(
        confirmed_row(v, id, text),
        &json!({"category":"knowledge","kind":"fact","knowledgeType":"investigation","verification":status}),
    )
}

#[test]
fn knowledge_update_requires_two_current_records_and_explicit_review_then_allows_undo() {
    let (root, h, mut v) = setup();
    let a = v.active_key().unwrap();
    let old = known(&v, "old", "排查　响应异常\n切换模型对照。", "pending");
    let new = known(&v, "new", "排查　响应异常\n反馈称已完成对照。", "executed");
    let draft = "排查　响应异常\n本次已切换模型对照，未反馈复测结果。";
    v.save_memory(&old).unwrap();
    assert!(
        !v.offer_memory_update(&old, &new, "complement", Some(draft))
            .unwrap()
    );
    v.save_memory(&new).unwrap();
    for change in [
        json!({"text":"先前的原文"}),
        json!({"verification":"invalidated"}),
        json!({"verification":"verified"}),
        json!({"accountKey":"other"}),
        json!({"pending":true}),
        json!({"allowedChatIds":[PERSON,GROUP]}),
        json!({"expiresAtMs":NOW+DAY}),
        json!({"source":{"type":"owner_gui","messageIds":[]}}),
    ] {
        let stale = merged(old.clone(), &change);
        assert!(
            !v.offer_memory_update(&stale, &new, "complement", Some(draft))
                .unwrap()
        );
    }
    for (kind, body) in [
        ("unknown", None),
        ("conflict", Some(draft)),
        ("complement", None),
        ("complement", Some("  ")),
    ] {
        assert!(!v.offer_memory_update(&old, &new, kind, body).unwrap());
    }
    assert!(
        v.offer_memory_update(&old, &new, "complement", Some(draft))
            .unwrap()
    );
    assert!(
        !v.offer_memory_update(&old, &new, "complement", Some(draft))
            .unwrap()
    );
    let before = v.memories(&a).unwrap();
    assert_eq!(before, vec![new, old]);
    let group = v.agent_snapshot().unwrap()["memorySuggestions"][0].clone();
    assert_eq!(group["suggestedText"], draft);
    assert_eq!(group["memoryIds"], json!(["old", "new"]));
    // A scan does not discard an unreviewed update, nor charge for it again.
    assert_eq!(
        scan_with(&mut v, &h, &[])["agent"]["memorySuggestions"],
        json!([group])
    );
    drop(v);
    let mut v = restore(&root, &h);
    let result = call(
        &mut v,
        "memory.resolve",
        json!({
            "groupId":group["groupId"], "action":"merge", "text":draft
        }),
    );
    let rows = v.memories(&a).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["memoryId"], "old");
    assert_eq!(rows[0]["verification"], "pending");
    assert_eq!(rows[0]["knowledgeType"], "investigation");
    assert_eq!(items(&rows[0]["source"]["origins"]).len(), 2);
    assert_eq!(rows[0]["text"], draft);
    call(
        &mut v,
        "memory.resolve",
        json!({
            "action":"undo","changeId":result["memoryResolution"]["changeId"]
        }),
    );
    assert_eq!(v.memories(&a).unwrap(), before);
    call(
        &mut v,
        "memory.resolve",
        json!({"groupId":group["groupId"],"action":"keep"}),
    );
    assert!(scan_with(&mut v, &h, &[])["agent"]["memorySuggestions"].is_null());
    assert_eq!(v.memories(&a).unwrap(), before);
    assert_eq!((h.count(), h.writes()), (0, 0));
}

#[test]
fn knowledge_corrections_never_retire_the_older_record_until_owner_choice() {
    let (_dir, h, mut v) = setup();
    let a = v.active_key().unwrap();
    let old = known(
        &v,
        "before",
        "排查　终端确认\n旧版以推送完成为准。",
        "verified",
    );
    let new = known(
        &v,
        "after",
        "排查　终端确认\n推送完成后仍需检查在线状态。",
        "executed",
    );
    v.save_memory(&old).unwrap();
    v.save_memory(&new).unwrap();
    assert!(v.offer_memory_update(&old, &new, "conflict", None).unwrap());
    let current = || crate::learning::applicable(v.memories(&a).unwrap(), PERSON, NOW);
    assert_eq!(current().len(), 2);
    let group = v.agent_snapshot().unwrap()["memorySuggestions"][0].clone();
    assert_eq!(group["kind"], "conflict");
    assert!(group.get("suggestedText").is_none());
    let result = call(
        &mut v,
        "memory.resolve",
        json!({
            "groupId":group["groupId"],"action":"choose","memoryId":"after"
        }),
    );
    assert_eq!(
        crate::learning::applicable(v.memories(&a).unwrap(), PERSON, NOW),
        std::slice::from_ref(&new)
    );
    call(
        &mut v,
        "memory.resolve",
        json!({
            "action":"undo","changeId":result["memoryResolution"]["changeId"]
        }),
    );
    assert_eq!(v.memories(&a).unwrap(), [new, old]);
    assert_eq!((h.count(), h.writes()), (0, 0));
}

#[test]
fn identical_text_with_new_evidence_preserves_an_explicit_choice_of_records() {
    let body = "排查　服务异常\n切换模型做同条件对照。";
    review_new_evidence(body, body);
}

#[test]
fn a_title_free_update_can_advance_the_evidence_for_a_legacy_generated_note() {
    review_new_evidence(
        "排查　服务异常\n服务异常时切换模型做同条件对照。",
        "服务异常时切换模型做同条件对照。",
    );
}

fn review_new_evidence(original: &str, body: &str) {
    let (_dir, _h, mut v) = setup();
    let a = v.active_key().unwrap();
    let old = known(&v, "old", original, "pending");
    v.save_memory(&old).unwrap();
    let candidate = json!({"accountKey":a,"chatId":PERSON,"category":"knowledge","text":body,
        "verification":"verified","knowledgeType":"investigation","source":{"type":"scheduled","messageIds":["om_next"]},
        "relatedMemory":{"memoryId":"old","hash":digest(&old),"relation":"complement","evidenceOnly":true,"draft":body}
    });
    assert!(v.learning_propose(&candidate).unwrap());
    assert!(v.learning_propose(&candidate).unwrap());
    let pending = v.proposals(&a, None).unwrap();
    assert_eq!(pending.len(), 1);
    let id = &pending[0]["memoryId"];
    assert_eq!(v.memories(&a).unwrap(), std::slice::from_ref(&old));
    call(
        &mut v,
        "memory.manage",
        json!({"action":"confirm","memoryId":id}),
    );
    assert!(!v.learning_propose(&candidate).unwrap());
    let group = v.agent_snapshot().unwrap()["memorySuggestions"][0].clone();
    assert_eq!(group["title"], "核对新增依据");
    assert_eq!(group["evidenceOnly"], true);
    assert_eq!(group["memoryIds"], json!(["old", id]));
    assert_eq!(group["kind"], "conflict");
    assert!(group.get("suggestedText").is_none());
    call(
        &mut v,
        "memory.resolve",
        json!({
            "groupId":group["groupId"],"action":"choose","memoryId":id
        }),
    );
    let approved = crate::learning::applicable(v.memories(&a).unwrap(), PERSON, NOW);
    assert_eq!(approved.len(), 1);
    assert_eq!(approved[0]["verification"], "verified");
    assert_eq!(approved[0]["memoryId"], *id);
    assert!(approved[0].get("relatedMemory").is_none());
    assert!(!v.learning_propose(&candidate).unwrap());
}

#[test]
fn editing_saved_knowledge_defaults_to_unverified_without_reviving_invalidated_content() {
    let (_dir, h, mut v) = setup();
    let a = v.active_key().unwrap();
    let old = known(&v, "case", "排查　服务异常\n已完成对照。", "verified");
    v.save_memory(&old).unwrap();
    let mut edit = selected(
        &old,
        &[
            "memoryId",
            "category",
            "text",
            "chatId",
            "scope",
            "allowedChatIds",
            "expiresAtMs",
        ],
    );
    call(&mut v, "memory.save", edit.clone());
    assert_eq!(v.memories(&a).unwrap()[0]["verification"], "verified");
    edit["text"] = json!("排查　服务异常\n另一个待核实方法。");
    call(&mut v, "memory.save", edit.clone());
    let edited = &v.memories(&a).unwrap()[0];
    assert_eq!(edited["verification"], "pending");
    assert_eq!(edited["knowledgeType"], "investigation");
    for override_field in [
        json!({"verification":"verified"}),
        json!({"knowledgeType":"fact"}),
    ] {
        assert_eq!(
            request(&mut v, "memory.save", merged(edit.clone(), &override_field))["ok"],
            false
        );
        assert_eq!(&v.memories(&a).unwrap()[0], edited);
    }
    let invalidated = merged(edited.clone(), &json!({"verification":"invalidated"}));
    v.save_memory(&invalidated).unwrap();
    assert!(crate::learning::applicable(v.memories(&a).unwrap(), PERSON, NOW).is_empty());
    edit["text"] = json!("新的记录内容");
    call(&mut v, "memory.save", edit);
    assert_eq!(v.memories(&a).unwrap()[0]["verification"], "invalidated");
    assert!(crate::learning_hints(&v.memories(&a).unwrap(), PERSON, NOW).is_empty());
    assert_eq!((h.count(), h.writes()), (0, 0));
}

#[test]
fn invalidated_knowledge_stays_off_across_edits_until_explicit_enable() {
    for category in ["knowledge", "preference"] {
        let (_dir, h, mut v) = setup();
        let a = v.active_key().unwrap();
        let old = known(&v, "retired", "原方案", "invalidated");
        v.save_memory(&old).unwrap();
        call(
            &mut v,
            "memory.save",
            json!({"memoryId":"retired","chatId":PERSON,
            "text":"另一方案","category":category,"scope":"global","allowedChatIds":[],"expiresAtMs":null}),
        );
        let edited = &v.memories(&a).unwrap()[0];
        assert_eq!(edited["disabled"], true);
        assert!(learning::applicable(v.memories(&a).unwrap(), GROUP, NOW).is_empty());
        call(
            &mut v,
            "memory.manage",
            json!({"memoryId":"retired","action":"enable"}),
        );
        let active = learning::applicable(v.memories(&a).unwrap(), GROUP, NOW);
        assert_eq!(active.len(), 1);
        if category == "knowledge" {
            assert_eq!(active[0]["verification"], "pending");
        } else {
            assert!(active[0].get("verification").is_none());
        }
        assert_eq!((h.count(), h.writes()), (0, 0));
    }
}

#[test]
fn global_knowledge_organizes_only_with_global_knowledge_and_undo_keeps_its_scope() {
    let (_dir, h, mut v) = setup();
    let account = v.active_key().unwrap();
    for (id, chat) in [("first", PERSON), ("second", GROUP), ("local", PERSON)] {
        let mut row = known(&v, id, "提交前检查草稿。", "pending");
        row["chatId"] = json!(chat);
        row["allowedChatIds"] = json!([chat]);
        v.save_memory(&row).unwrap();
        if id != "local" {
            call(
                &mut v,
                "memory.manage",
                json!({"action":"global","memoryId":id}),
            );
        }
    }
    let before = v.memories(&account).unwrap();
    let request =
        |a: &str, b: &str| memory_organization_input(&account, &before, &[json!(a), json!(b)], NOW);
    assert!(request("local", "first").is_none());
    let body = request("first", "second").unwrap();
    assert!(!body.contains("globalKnowledgeApproved") && !body.contains("allowedChatIds"));
    let scan = scan_with(&mut v, &h, &["duplicate"]);
    let out = call(
        &mut v,
        "memory.resolve",
        json!({
            "groupId":scan["agent"]["memorySuggestions"][0]["groupId"],
            "action":"merge","text":"提交前核对草稿。"
        }),
    );
    let active = learning::applicable(v.memories(&account).unwrap(), OTHER_GROUP, NOW);
    assert_eq!(active.len(), 1);
    assert_eq!(active[0]["allowedChatIds"], json!([]));
    assert_eq!(active[0]["globalKnowledgeApproved"], true);
    call(
        &mut v,
        "memory.resolve",
        json!({"action":"undo","changeId":out["memoryResolution"]["changeId"]}),
    );
    assert_eq!(v.memories(&account).unwrap(), before);
    assert_eq!(learning::applicable(before, OTHER_GROUP, NOW).len(), 2);
    assert_eq!((h.count(), h.writes()), (1, 0));
}

#[test]
fn hints_bind_complete_originals_but_learning_and_organization_omit_sources_and_retired_rows() {
    let (_root, _h, v) = setup();
    let a = v.active_key().unwrap();
    let mut row = known(&v, "a", "排查　服务异常\n先看报错。", "verified");
    row["source"] = json!({"type":"merged","messageIds":["om_private"],"origins":[{"chatId":GROUP,"messageIds":["om_private"]}]});
    let other = known(&v, "b", "排查　服务异常\n保留复测反馈。", "pending");
    let notes = vec![
        row.clone(),
        known(&v, "gone", "不可引用", "invalidated"),
        known(&v, "bad", "未知状态", "unknown"),
        other.clone(),
    ];
    let hints = crate::learning::learning_hint_origins(&notes, PERSON, NOW);
    assert_eq!(hints.len(), 2);
    assert_eq!(hints[0].1, row);
    assert_eq!(hints[1].1, other);
    let payload = crate::learning_hints(&notes, PERSON, NOW);
    assert_eq!(payload, [hints[0].0.clone(), hints[1].0.clone()]);
    let body = memory_organization_input(&a, &notes, &[json!("a"), json!("b")], NOW).unwrap();
    let value = parse(&body).unwrap();
    assert_eq!(value["memories"][0]["verification"], "verified");
    assert_eq!(value["memories"][1]["verification"], "pending");
    for wire in [json!(payload).to_string(), body] {
        assert!(wire.contains("investigation"));
        for private in [
            "om_private",
            GROUP,
            "不可引用",
            "未知状态",
            "source",
            "memoryId",
            "accountKey",
        ] {
            assert!(!wire.contains(private), "{wire}");
        }
    }
    for hidden in ["gone", "bad"] {
        assert!(memory_organization_input(&a, &notes, &[json!("a"), json!(hidden)], NOW).is_none());
    }
}

#[test]
fn dissimilar_phrasing_reaches_only_the_learning_model_with_automation_stopped() {
    let (_dir, h, mut v) = setup();
    call(&mut v, "agent.learning", config(false, false));
    call(&mut v, "agent.configure", json!({"enabled":false}));
    call(
        &mut v,
        "native.modelChanged",
        json!({"model":{"fingerprint":fp(),"ready":true,"protocol":"openai-responses"}}),
    );
    assert!(v.agent.stopped && !v.agent.requested);
    let a = v.active_key().unwrap();
    let left = "请开门见山。";
    let right = "第一句话就把最终判断告诉对方。";
    seed_pair(&v, left, right);
    for (id, patch) in [
        ("off", json!({"disabled":true})),
        ("expired", json!({"expiresAtMs":NOW})),
        ("limited", json!({"expiresAtMs":NOW+DAY})),
        ("elsewhere", json!({"allowedChatIds":[GROUP]})),
        ("global", json!({"scope":"global","allowedChatIds":[]})),
        ("unrelated", json!({"category":"knowledge","kind":"fact"})),
        ("otherAccount", json!({"accountKey":"different-owner"})),
    ] {
        v.save_memory(&merged(confirmed_row(&v, id, "不能发送"), &patch))
            .unwrap();
    }
    let pending = merged(
        confirmed_row(&v, "pending", "待确认内容"),
        &json!({"trust":"third_party","pending":true}),
    );
    v.save_proposal(&pending).unwrap();
    let prior = v.memories(&a).unwrap();
    let out = scan_with(&mut v, &h, &["duplicate"]);
    assert_eq!(out["agent"]["enabled"], false);
    assert_eq!(out["agent"]["learning"]["enabled"], false);
    assert!(v.agent.stopped && !v.agent.requested && v.agent.manual_batches.is_empty());
    assert_eq!(v.memories(&a).unwrap(), prior);
    assert_eq!(v.proposals(&a, None).unwrap(), [pending]);
    assert_eq!(
        out["agent"]["memorySuggestions"][0]["suggestedText"],
        "先说明处理结果，再补充依据。"
    );
    assert_eq!(h.writes(), 0);
    let requests = h.requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    let r = &requests[0];
    assert_eq!(r["policyId"], "memory.organize");
    assert_eq!(r["modelFingerprint"], fp());
    assert_eq!(r["tools"], json!([]));
    assert!(r.get("images").is_none());
    assert_eq!(
        r["messages"],
        json!([
            {"role":"system","content":crate::MEMORY_ORGANIZATION_PROMPT},
            {"role":"user","content":json!({"category":"preference","memories":[{"index":0,"text":right},{"index":1,"text":left}]}).to_string()}
        ])
    );
}

#[test]
fn one_run_sends_separate_typed_batches_with_no_provenance_or_chat_metadata() {
    let (_dir, h, mut v) = setup();
    seed_pair(&v, "答复尽量简短。", "用短句。");
    for (id, text) in [
        ("a", "已验收才能发货。"),
        ("b", "发货前须完成验收。"),
        ("other", "另一会话的内容"),
    ] {
        let chat = if id == "other" { GROUP } else { PERSON };
        let row = merged(
            confirmed_row(&v, id, text),
            &json!({"category":"knowledge","kind":"fact","allowedChatIds":[chat]}),
        );
        v.save_memory(&row).unwrap();
    }
    let account = v.active_key().unwrap();
    let saved = v.memories(&account).unwrap();
    assert_eq!(start_scan(&mut v)["memoryOrganization"]["batchCount"], 2);
    for _ in 0..2 {
        h.push(answer(r#"{"groups":[]}"#));
        v.agent_tick().unwrap();
    }
    assert_eq!(completed(&v)["memoryOrganization"]["groups"], 0);
    assert_eq!(v.memories(&account).unwrap(), saved);
    assert_eq!(h.writes(), 0);
    let requests = h.requests.lock().unwrap();
    let bodies: Vec<_> = requests
        .iter()
        .map(|r| parse(s(&r["messages"][1]["content"])).unwrap())
        .collect();
    assert_eq!(bodies.len(), 2);
    for (category, first, second) in [
        ("knowledge", "发货前须完成验收。", "已验收才能发货。"),
        ("preference", "用短句。", "答复尽量简短。"),
    ] {
        let expected = json!({"category":category,"memories":[
            {"index":0,"text":first},{"index":1,"text":second}
        ]});
        assert!(bodies.contains(&expected), "{bodies:?}");
    }
}

#[test]
fn launch_rejects_stale_model_version_pause_and_duplicate_work_before_inference() {
    let (_dir, h, mut v) = setup();
    seed_pair(&v, "发版先审核", "发布前先确认");
    let params = organization_params(&v);
    for rejected in [
        json!({}),
        merged(params.clone(), &json!({"modelFingerprint":"0".repeat(64)})),
        merged(params.clone(), &json!({"memoryVersion":"old"})),
        merged(
            params.clone(),
            &json!({"text":"attempt to substitute input"}),
        ),
    ] {
        assert_eq!(request(&mut v, "memory.organize", rejected)["ok"], false);
        assert!(!v.agent.organization.running());
    }
    let started = start_scan(&mut v);
    assert_eq!(
        request(&mut v, "memory.organize", params.clone())["ok"],
        false
    );
    assert_eq!(
        v.agent_snapshot().unwrap()["memoryOrganization"],
        started["memoryOrganization"]
    );
    call(&mut v, "runtime.pause", json!({"paused":true}));
    assert!(!v.agent.organization.running());
    assert_eq!(
        request(&mut v, "memory.organize", params.clone())["ok"],
        false
    );
    call(&mut v, "runtime.pause", json!({"paused":false}));
    call(&mut v, "native.modelChanged", json!({"model":null}));
    assert_eq!(request(&mut v, "memory.organize", params)["ok"], false);
    v.agent_tick().unwrap();
    assert_eq!(h.count(), 0);
}

#[test]
fn legacy_weekly_waits_for_explicit_model_consent_and_manual_does_not_provide_it() {
    let (_dir, h, mut v) = setup();
    let a = v.active_key().unwrap();
    let key = format!("maintenance:{a}");
    let cfg = merged(config(true, false), &json!({"weekly":true,"weeklyHour":9}));
    v.aset(
        &format!("learning:{a}"),
        &merged(
            cfg.clone(),
            &json!({"since":NOW-8*DAY,"generation":"legacy"}),
        ),
    )
    .unwrap();
    seed_pair(&v, "结论前置", "先说结果");
    assert_eq!(v.learning_view().unwrap()["weeklyNeedsConfirmation"], true);
    assert!(v.learning_next(false).unwrap().is_null());
    assert!(!v.agent.organization.running());
    scan_with(&mut v, &h, &["duplicate"]);
    assert_eq!(v.learning_view().unwrap()["weeklyNeedsConfirmation"], true);
    v.learning_next(false).unwrap();
    assert!(!v.agent.organization.running());
    assert!(v.aget(&key, V::Null).unwrap().is_null());
    call(&mut v, "agent.learning", cfg);
    assert!(
        v.learning_view()
            .unwrap()
            .get("weeklyNeedsConfirmation")
            .is_none()
    );
    v.learning_next(false).unwrap();
    assert!(v.agent.organization.running());
    h.push(model_pair("complement"));
    v.agent_tick().unwrap();
    let out = completed(&v);
    assert_eq!(out["memoryOrganization"]["manual"], false);
    assert_eq!(out["memorySuggestions"][0]["kind"], "complement");
    assert!(v.aget(&key, V::Null).unwrap()["weekly"].is_number());
    v.learning_next(false).unwrap();
    assert!(!v.agent.organization.running());
    let calls = h.requests.lock().unwrap();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0]["messages"], calls[1]["messages"]);
    assert_eq!(calls[0]["modelFingerprint"], calls[1]["modelFingerprint"]);
}

#[test]
fn invalid_results_cannot_replace_previous_suggestions_or_expose_model_text() {
    let (_dir, h, mut v) = setup();
    let a = v.active_key().unwrap();
    seed_pair(&v, "发票只能用一次", "同一发票不重复报销");
    let saved = v.memories(&a).unwrap();
    let previous = scan_with(&mut v, &h, &["duplicate"])["agent"]["memorySuggestions"].clone();
    let item = json!({"indices":[0,1],"kind":"duplicate","title":"发票","suggestedText":"不能泄露的模型输出"});
    let invalid = |patch: V| answer(&json!({"groups":[merged(item.clone(),&patch)]}).to_string());
    let failures = [
        invalid(json!({"indices":[1,1]})),
        invalid(json!({"indices":[0,2]})),
        invalid(json!({"indices":[-1,1]})),
        invalid(json!({"kind":"conflict"})),
        invalid(json!({"kind":"merge_now"})),
        invalid(json!({"category":"knowledge"})),
        answer(&json!({"category":"knowledge","groups":[item]}).to_string()),
        invalid(json!({"action":"delete"})),
        invalid(json!({"title":"  "})),
        invalid(json!({"title":"一\n二"})),
        invalid(json!({"suggestedText":null})),
        invalid(json!({"suggestedText":"a".repeat(2001)})),
        answer(&json!({"groups":[item,item]}).to_string()),
        answer("不是 JSON，不能泄露的模型输出"),
        merged(model_pair("duplicate"), &tool("sendText", json!({}))),
        json!({"ok":true,"message":model_pair("duplicate"),"usage":{}}),
        json!({"ok":false,"error":{"kind":"network","message":"不能泄露的模型输出"}}),
    ];
    for failure in failures {
        let out = run_reply(&mut v, &h, failure);
        let status = &out["memoryOrganization"];
        assert!(status["error"].is_string(), "{status}");
        assert!(status.get("groups").is_none());
        assert!(!out.to_string().contains("不能泄露的模型输出"));
        assert_eq!(out["memorySuggestions"], previous);
        assert_eq!(v.memories(&a).unwrap(), saved);
    }
    assert_eq!(h.writes(), 0);
    let refreshed = run_reply(&mut v, &h, answer(r#"{"groups":[]}"#));
    assert_eq!(refreshed["memoryOrganization"]["groups"], 0);
    assert!(refreshed["memorySuggestions"].is_null());
    assert_eq!(v.memories(&a).unwrap(), saved);
}

#[test]
fn refreshed_draft_invalidates_old_click_and_an_edit_erases_the_saved_draft() {
    let (_dir, h, mut v) = setup();
    let a = v.active_key().unwrap();
    seed_pair(&v, "先说结论", "结论前置");
    let previous = scan_with(&mut v, &h, &["duplicate"])["agent"]["memorySuggestions"][0].clone();
    let latest = run_reply(
        &mut v,
        &h,
        answer(
            r#"{"groups":[{"kind":"duplicate","indices":[1,0],"title":"核对主题","suggestedText":"新的合并建议"}]}"#,
        ),
    );
    let fresh = &latest["memorySuggestions"][0];
    assert_ne!(fresh["groupId"], previous["groupId"]);
    assert_eq!(fresh["memoryIds"], previous["memoryIds"]);
    assert_eq!(
        request(
            &mut v,
            "memory.resolve",
            json!({"action":"merge","groupId":previous["groupId"],"text":previous["suggestedText"]})
        )["ok"],
        false
    );
    assert_eq!(v.memories(&a).unwrap().len(), 2);
    let key = format!("organization:{a}");
    assert!(
        v.aget(&key, V::Null)
            .unwrap()
            .to_string()
            .contains("新的合并建议")
    );
    v.save_memory(&confirmed_row(&v, "first", "本人更新的内容"))
        .unwrap();
    assert!(
        !v.aget(&key, V::Null)
            .unwrap()
            .to_string()
            .contains("新的合并建议")
    );
    assert!(v.agent_snapshot().unwrap()["memorySuggestions"].is_null());
    assert_eq!(
        request(
            &mut v,
            "memory.resolve",
            json!({"action":"keep","groupId":fresh["groupId"]})
        )["ok"],
        false
    );
}

#[test]
fn cross_block_matches_publish_together_and_a_failed_final_batch_keeps_the_old_queue() {
    let (_dir, h, mut v) = setup();
    let a = v.active_key().unwrap();
    for i in 0..51 {
        v.save_memory(&confirmed_row(&v, &format!("row{i}"), &format!("记忆{i}")))
            .unwrap();
    }
    let before = v.memories(&a).unwrap();
    let empty = || answer(r#"{"groups":[]}"#);
    let across = answer(r#"{"groups":[{"kind":"conflict","indices":[25,0],"title":"不同说法"}]}"#);
    assert_eq!(start_scan(&mut v)["memoryOrganization"]["batchCount"], 3);
    for response in [empty(), across, empty()] {
        assert!(v.agent_snapshot().unwrap()["memorySuggestions"].is_null());
        h.push(response);
        v.agent_tick().unwrap();
    }
    let previous = completed(&v)["memorySuggestions"].clone();
    assert_eq!(previous[0]["memoryIds"], json!(["row50", "row0"]));
    assert!(previous[0].get("suggestedText").is_none());
    start_scan(&mut v);
    for response in [model_pair("duplicate"), empty(), answer("unexpected")] {
        h.push(response);
        v.agent_tick().unwrap();
        assert_eq!(v.agent_snapshot().unwrap()["memorySuggestions"], previous);
    }
    assert!(completed(&v)["memoryOrganization"]["error"].is_string());
    assert_eq!(v.memories(&a).unwrap(), before);
    assert_eq!(h.count(), 6);

    // A user decision while awaiting the next batch must win, even when
    // "keep both" does not change the version of either memory.
    start_scan(&mut v);
    h.push(model_pair("duplicate"));
    v.agent_tick().unwrap();
    call(
        &mut v,
        "memory.resolve",
        json!({"action":"keep","groupId":previous[0]["groupId"]}),
    );
    v.agent_tick().unwrap();
    let state = completed(&v);
    assert!(state["memoryOrganization"]["error"].is_string());
    assert!(state["memorySuggestions"].is_null());
    assert_eq!(h.count(), 7);
    assert_eq!(v.memories(&a).unwrap(), before);
}

#[test]
fn edits_before_submission_and_expiry_during_inference_cancel_publication() {
    let (_dir, h, mut v) = setup();
    let a = v.active_key().unwrap();
    seed_pair(&v, "早上开会", "上午讨论");
    start_scan(&mut v);
    v.save_memory(&confirmed_row(&v, "first", "下午讨论"))
        .unwrap();
    v.agent_tick().unwrap();
    assert!(completed(&v)["memoryOrganization"]["error"].is_string());
    assert_eq!(h.count(), 0);
    for mut row in v.memories(&a).unwrap() {
        row["expiresAtMs"] = json!(NOW + 100);
        v.save_memory(&row).unwrap();
    }
    let before = v.memories(&a).unwrap();
    let clock = h.clone();
    *h.before_model_return.lock().unwrap() = Some(Box::new(move || clock.advance(100)));
    let out = run_reply(&mut v, &h, model_pair("conflict"));
    assert!(out["memoryOrganization"]["error"].is_string());
    assert!(out["memorySuggestions"].is_null());
    assert_eq!(v.memories(&a).unwrap(), before);
    assert_eq!(h.count(), 1);
}

#[test]
fn legacy_suggestions_stay_reviewable_but_need_a_model_draft_to_merge() {
    let (_dir, h, mut v) = setup();
    let a = v.active_key().unwrap();
    seed_pair(&v, "先给结论", "回答时开门见山");
    let before = v.memories(&a).unwrap();
    let id = digest(&json!(["duplicate", before[0], before[1]]));
    v.aset(
        &format!("organization:{a}"),
        &json!({"groups":[{
        "kind":"duplicate","groupId":id,"memoryIds":["second","first"]
    }],"kept":[]}),
    )
    .unwrap();
    let legacy = v.agent_snapshot().unwrap()["memorySuggestions"].clone();
    assert_eq!(legacy[0]["title"], "旧版整理建议");
    assert!(legacy[0].get("suggestedText").is_none());
    assert_eq!(
        request(
            &mut v,
            "memory.resolve",
            json!({"action":"merge","groupId":id,"text":"未经模型审阅"})
        )["ok"],
        false
    );
    let result = run_reply(&mut v, &h, answer("不能泄露的失败回执"));
    assert_eq!(result["memorySuggestions"], legacy);
    let logs = call(&mut v, "diagnostics.list", json!({}));
    let entries = items(&logs["records"])
        .iter()
        .filter(|e| e["task"] == "整理已确认记忆")
        .collect::<Vec<_>>();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["code"], "protocol");
    assert!(!logs.to_string().contains("不能泄露"));
    assert!(!logs.to_string().contains("开门见山"));
    let rerun = scan_with(&mut v, &h, &["duplicate"]);
    let refreshed = &rerun["agent"]["memorySuggestions"][0];
    assert_ne!(refreshed["groupId"], id);
    assert!(refreshed["suggestedText"].is_string());
    assert_eq!(v.memories(&a).unwrap(), before);
}
