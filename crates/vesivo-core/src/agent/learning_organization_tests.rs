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
