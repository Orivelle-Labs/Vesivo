//! Exercise the existing CLI and model boundaries. JPEG transport is a
//! synthetic fixture; no profile, live Feishu or model endpoint is accessed.
use super::*;

fn photo(id: &str) -> V {
    json!({"chatId":GROUP,"messageId":id,"sender":{"id":PEER,"type":"user"},
        "msgType":"image","imageKeys":[format!("img_private_{id}")]})
}

fn feed(v: &mut Service, h: &Mock, mut turn: Vec<V>) {
    h.advance(31_000);
    for (i, m) in turn.iter_mut().enumerate() {
        m["createTimeMs"] = json!(h.now() - 1000 + i as i64);
    }
    h.incoming.lock().unwrap().extend(turn);
    let grant = v.grants().unwrap()[0]["grantId"].clone();
    v.read_window(s(&grant), GROUP).unwrap();
}

fn chosen_images(page: &V, indices: &[usize]) -> V {
    let mut selection = chosen(page, indices);
    for (i, &source) in indices.iter().enumerate() {
        let row = &page["messages"][source];
        for key in ["imageCount", "imageHash"] {
            if let Some(value) = row.get(key) {
                selection["selection"]["samples"][i][key] = value.clone();
            }
        }
    }
    selection
}

fn preview(v: &mut Service) -> V {
    call(
        v,
        "data.messages",
        json!({"chatId":GROUP,"summary":{"mode":"range","fromMs":NOW,"toMs":NOW+DAY}}),
    )
}

fn config_images(scheduled: bool) -> V {
    merged(config(true, scheduled), &json!({"includeImages":true}))
}

fn answer_turn() -> Vec<V> {
    vec![
        photo("om_context"),
        merged(
            mine("om_help", "可尝试切换模型作对照，兼容性原因有待验证。"),
            &json!({"chatId":GROUP,"parentId":"om_context"}),
        ),
    ]
}

#[test]
fn clicked_pictures_and_inline_photos_are_explicit_ordered_and_not_retained() {
    let (_dir, h, mut v) = setup();
    feed(
        &mut v,
        &h,
        vec![
            photo("om_personal"),
            merged(
                photo("om_note"),
                &json!({"msgType":"post","richText":"应用提示异常[图片][图片]",
            "imageKeys":["img_private_post_1","img_private_post_2"]}),
            ),
            photo("om_screen"),
            incoming(GROUP, "om_skip", "未选的消息"),
        ],
    );
    let page = preview(&mut v);
    assert_eq!(page["total"], 4);
    assert_eq!(page["maxImages"], 4);
    assert_eq!(page["messages"][1]["imageCount"], 2);
    assert_eq!(page["messages"][2]["text"], "[图片]");
    assert!(!page.to_string().contains("img_private"));
    assert!(h.image_reads.lock().unwrap().is_empty());
    // A stale client, or an altered image count, cannot grant image access.
    let selected = chosen_images(&page, &[2, 1]);
    assert_eq!(
        request(&mut v, "agent.learnNow", chosen(&page, &[2, 1]))["ok"],
        false
    );
    let mut bad = selected.clone();
    bad["selection"]["samples"][0]["imageCount"] = json!(3);
    assert_eq!(request(&mut v, "agent.learnNow", bad)["ok"], false);
    let mut bad = selected.clone();
    bad["selection"]["samples"][0]["imageHash"] = json!(fp());
    assert_eq!(request(&mut v, "agent.learnNow", bad)["ok"], false);
    assert!(h.image_reads.lock().unwrap().is_empty());
    call(&mut v, "agent.learnNow", selected.clone());
    h.push(answer(r#"{"notes":[]}"#));
    v.agent_tick().unwrap();
    assert_eq!((h.count(), h.writes()), (1, 0));
    let request = h.requests.lock().unwrap()[0].clone();
    let data = parse(s(&request["messages"][1]["content"])).unwrap();
    assert!(matches_summary_prompt(&selected["selection"], &data));
    assert_eq!(data["messages"][0]["imageCount"], 1);
    assert_eq!(data["messages"][1]["imageCount"], 2);
    assert_eq!(items(&request["images"]).len(), 3);
    let reads = h.image_reads.lock().unwrap();
    assert_eq!(reads.len(), 3);
    for (i, (mid, key)) in [
        ("om_screen", "img_private_om_screen"),
        ("om_note", "img_private_post_1"),
        ("om_note", "img_private_post_2"),
    ]
    .iter()
    .enumerate()
    {
        assert_eq!(reads[i]["imageKey"], *key);
        assert_eq!(request["images"][i]["messageId"], *mid);
        assert_eq!(request["images"][i]["jpeg"], vision_tests::payload());
    }
    for private in [
        "img_private",
        "om_personal",
        "om_note",
        "om_screen",
        "未选的消息",
    ] {
        assert!(!data.to_string().contains(private));
    }
    let snapshot = v.agent_snapshot().unwrap();
    assert_eq!(snapshot["learning"]["conversation"]["status"], "completed");
    assert!(!snapshot.to_string().contains(&vision_tests::payload()));
    assert!(!snapshot.to_string().contains("img_private"));
}

#[test]
fn image_keys_changed_before_or_after_inference_cannot_support_a_summary() {
    for after in [false, true] {
        let (dir, h, mut v) = setup();
        feed(&mut v, &h, vec![photo("om_photo")]);
        let selection = chosen_images(&preview(&mut v), &[0]);
        call(&mut v, "agent.learnNow", selection);
        let db = message_db(&dir, &v);
        let change = move || {
            assert_eq!(db.execute("UPDATE messages SET message_json=json_set(message_json,'$.imageKeys[0]','img_other') WHERE message_id='om_photo'",[]).unwrap(),1);
        };
        if after {
            *h.before_model_return.lock().unwrap() = Some(Box::new(change));
            h.push(knowledge_summary(&json!({"problem":"不兼容","conditions":"应用","action":"试着切换模型","result":"未验证"}),&[0]));
        } else {
            change();
        }
        v.agent_tick().unwrap();
        assert_eq!(h.count(), usize::from(after));
        assert_eq!(h.image_reads.lock().unwrap().len(), usize::from(after));
        assert!(
            v.proposals(&v.active_key().unwrap(), None)
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            v.agent_snapshot().unwrap()["learning"]["conversation"]["status"],
            "waiting_owner"
        );
    }
}

#[test]
fn missing_or_unreadable_image_never_becomes_an_implicit_text_summary() {
    for reason in ["decode", "revoke", "unsupported_model"] {
        let (_dir, h, mut v) = setup();
        if reason == "unsupported_model" {
            call(
                &mut v,
                "native.modelChanged",
                json!({"model":{"fingerprint":fp(),"ready":true,"protocol":"codex-app-server",
                    "hardOutputTokenLimit":false,"requiresReportedUsage":true}}),
            );
        }
        feed(&mut v, &h, vec![photo("om_photo")]);
        let page = preview(&mut v);
        call(&mut v, "agent.learnNow", chosen_images(&page, &[0]));
        if reason == "revoke" {
            call(&mut v, "reading.revoke", json!({"grantId":page["grantId"]}));
        } else if reason == "decode" {
            *h.image_error.lock().unwrap() =
                json!({"ok":false,"kind":"unsupported","subtype":"image_decode"});
        }
        let _ = v.agent_tick();
        assert_eq!(
            h.image_reads.lock().unwrap().len(),
            usize::from(reason == "decode")
        );
        if reason != "revoke" {
            assert_eq!(
                v.agent_snapshot().unwrap()["learning"]["conversation"]["status"],
                "waiting_owner"
            );
        }
        assert_eq!((h.count(), h.writes()), (0, 0));
        assert!(
            v.proposals(&v.active_key().unwrap(), None)
                .unwrap()
                .is_empty()
        );
    }
}

#[test]
fn immediate_and_scheduled_learning_use_only_the_linked_opted_in_screenshot() {
    for scheduled in [false, true] {
        let (_dir, h, mut v) = setup();
        call(&mut v, "agent.learning", config_images(scheduled));
        let mut rows = answer_turn();
        rows.insert(
            0,
            merged(
                photo("om_unrelated"),
                &json!({"sender":{"id":"ou_different","type":"user"}}),
            ),
        );
        feed(&mut v, &h, rows);
        assert!(h.image_reads.lock().unwrap().is_empty());
        assert_eq!(v.learning_view().unwrap()["ready"], 1);
        if scheduled {
            h.expect_extraction();
            extraction_tests::flush(&mut v, &h);
            h.advance(DAY + HOUR);
            h.push(answer(r#"{"notes":[]}"#));
            v.agent_tick().unwrap();
        } else {
            next(&mut v, &h, r#"{"notes":[]}"#);
        }
        let request = h.requests.lock().unwrap().last().unwrap().clone();
        let data = parse(s(&request["messages"][1]["content"])).unwrap();
        assert_eq!(data[0]["imageIndices"], json!([1]), "{data}");
        assert_eq!(data[0]["imageCount"], 1);
        assert_ne!(data[0]["preferenceOnly"], true);
        assert!(!data.to_string().contains("om_"));
        assert_eq!(request["images"][0]["messageId"], "om_context");
        assert_eq!(h.image_reads.lock().unwrap().len(), 1);
        assert_eq!(v.learning_view().unwrap()["ready"], 0);
        assert_eq!(h.writes(), 0);
    }
}

#[test]
fn oversized_picture_sample_stays_ready_without_blocking_later_text_in_the_same_chat() {
    for scheduled in [false, true] {
        let (_dir, h, mut v) = setup();
        call(&mut v, "agent.learning", config_images(scheduled));
        assert_eq!(v.grants().unwrap()[0]["maxRequestsPerWindow"], 4);
        let mut rows = answer_turn();
        rows[0]["msgType"] = json!("post");
        rows[0]["richText"] = json!("现场截图[图片][图片][图片][图片][图片]");
        rows[0]["imageKeys"] = json!(["img_a", "img_b", "img_c", "img_d", "img_e"]);
        let reply = "提交报销前先核对发票号码。";
        rows.push(incoming(GROUP, "om_invoice", "报销前要核对什么？"));
        rows.push(merged(
            mine("om_answer", reply),
            &json!({"chatId":GROUP,"parentId":"om_invoice"}),
        ));
        feed(&mut v, &h, rows);
        if scheduled {
            // Finish task extraction for both owner turns before the daily slot.
            for _ in 0..2 {
                h.expect_extraction();
                extraction_tests::flush(&mut v, &h);
            }
            assert_eq!(h.count(), 2);
            h.advance(DAY + HOUR);
        }
        let before = h.count();
        let view = v.learning_view().unwrap();
        assert_eq!(view["ready"], 2);
        assert_eq!(view["manualCount"], 1);
        assert_eq!(view["deferredImageSamples"], 1);
        if scheduled {
            h.push(answer(r#"{"notes":[]}"#));
            v.agent_tick().unwrap();
        } else {
            next(&mut v, &h, r#"{"notes":[]}"#);
        }
        assert_eq!(h.count(), before + 1, "scheduled={scheduled}");
        let request = h.requests.lock().unwrap()[before].clone();
        let samples = parse(s(&request["messages"][1]["content"])).unwrap();
        assert_eq!(items(&samples).len(), 1);
        assert_eq!(samples[0]["actual"], reply);
        assert_eq!(samples[0]["incoming"], "报销前要核对什么？");
        assert!(request.get("images").is_none());
        assert!(h.image_reads.lock().unwrap().is_empty());
        let view = v.learning_view().unwrap();
        assert_eq!(view["ready"], 1);
        assert_eq!(view["manualCount"], 0);
        assert_eq!(view["deferredImageSamples"], 1);
        assert!(v.learning_plan(false).unwrap().is_empty());
        for (id, status) in [("om_help", "ready"), ("om_answer", "processed")] {
            assert!(
                v.db.exists(
                    "SELECT 1 FROM agent_samples WHERE chat_id=? AND ref=? AND status=?",
                    params![GROUP, id, status],
                )
                .unwrap(),
                "scheduled={scheduled} {id} should be {status}"
            );
        }
        assert_eq!(h.writes(), 0);
    }
}

#[test]
fn turning_image_learning_on_never_grants_access_to_older_pictures() {
    for enable_later in [false, true] {
        let (_dir, h, mut v) = setup();
        enable(&mut v);
        feed(&mut v, &h, answer_turn());
        if enable_later {
            h.advance(2000);
            call(&mut v, "agent.learning", config_images(false));
        }
        next(&mut v, &h, r#"{"notes":[]}"#);
        assert_eq!(h.count(), 1);
        assert!(h.image_reads.lock().unwrap().is_empty());
        let request = h.requests.lock().unwrap()[0].clone();
        assert!(request.get("images").is_none());
        let data = parse(s(&request["messages"][1]["content"])).unwrap();
        assert!(data[0].get("imageCount").is_none());
        assert_eq!(data[0]["preferenceOnly"], true);
    }
}

#[test]
fn selected_photos_need_a_complete_read_window_before_spending_any_credit() {
    let (_dir, h, mut v) = setup();
    feed(
        &mut v,
        &h,
        (0..5).map(|i| photo(&format!("om_pic_{i}"))).collect(),
    );
    let page = preview(&mut v);
    assert_eq!(page["maxImages"], 4);
    let too_many = chosen_images(&page, &[0, 1, 2, 3, 4]);
    assert_eq!(request(&mut v, "agent.learnNow", too_many)["ok"], false);
    let mut four = chosen_images(&page, &[0, 1, 2, 3]);
    call(&mut v, "agent.learnNow", four.clone());
    v.agent_tick().unwrap();
    assert_eq!(h.count(), 0);
    assert!(h.image_reads.lock().unwrap().is_empty());
    assert_eq!(
        v.agent_snapshot().unwrap()["learning"]["conversation"]["status"],
        "waiting_owner"
    );

    h.advance(31_000);
    four["selection"]["id"] = json!("fresh-selection");
    call(&mut v, "agent.learnNow", four);
    h.push(answer(r#"{"notes":[]}"#));
    v.agent_tick().unwrap();
    assert_eq!(h.image_reads.lock().unwrap().len(), 4);
    assert_eq!(h.count(), 1);
    assert_eq!(
        v.agent_snapshot().unwrap()["learning"]["conversation"]["status"],
        "completed"
    );
}

#[test]
fn a_paused_grant_discards_in_flight_image_results_without_consuming_samples() {
    for manual_selection in [true, false] {
        let (dir, h, mut v) = setup();
        if !manual_selection {
            call(&mut v, "agent.learning", config_images(false));
        }
        feed(&mut v, &h, answer_turn());
        let params = if manual_selection {
            chosen_images(&preview(&mut v), &[0, 1])
        } else {
            json!({"modelFingerprint":fp()})
        };
        call(&mut v, "agent.learnNow", params);
        let db = Connection::open(dir.0.join("client.sqlite")).unwrap();
        *h.before_model_return.lock().unwrap() = Some(Box::new(move || {
            assert_eq!(db.execute("UPDATE grants SET grant_json=json_set(grant_json,'$.collectionPaused',json('true'))", []).unwrap(), 1);
        }));
        h.push(answer(r#"{"notes":[]}"#));
        v.agent_tick().unwrap();
        assert_eq!(h.count(), 1);
        assert_eq!(h.image_reads.lock().unwrap().len(), 1);
        if manual_selection {
            assert_eq!(
                v.agent_snapshot().unwrap()["learning"]["conversation"]["status"],
                "waiting_owner"
            );
        } else {
            let count: i64 =
                v.db.query_row(
                    "SELECT count(*) FROM agent_samples WHERE status='ready'",
                    [],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(count, 1);
        }
    }
}

#[test]
fn linked_questions_and_screenshot_feedback_are_bound_to_their_own_positions() {
    let (_dir, h, mut v) = setup();
    call(&mut v, "agent.learning", config_images(false));
    let mut turn = answer_turn();
    turn.push(merged(photo("om_feedback"), &json!({"parentId":"om_help"})));
    turn.push(merged(
        photo("om_stranger"),
        &json!({"parentId":"om_help","sender":{"type":"user","id":"ou_stranger"}}),
    ));
    feed(&mut v, &h, turn);
    next(&mut v, &h, r#"{"notes":[]}"#);
    let request = h.requests.lock().unwrap()[0].clone();
    let samples = parse(s(&request["messages"][1]["content"])).unwrap();
    assert_eq!(samples[0]["incomingImageIndices"], json!([1]));
    assert_eq!(samples[0]["feedback"][0]["imageIndices"], json!([2]));
    assert_eq!(samples[0]["imageCount"], 2);
    assert_eq!(request["images"][1]["messageId"], "om_feedback");
    assert_eq!(h.image_reads.lock().unwrap().len(), 2);
    assert!(!samples.to_string().contains("om_"));
    assert_eq!(h.writes(), 0);
}

#[test]
fn screenshots_in_the_question_and_its_parent_have_distinct_labels() {
    let (_dir, h, mut v) = setup();
    call(&mut v, "agent.learning", config_images(false));
    let mut turn = answer_turn();
    turn[0]["parentId"] = json!("om_parent");
    turn.insert(
        0,
        merged(
            photo("om_parent"),
            &json!({"sender":{"id":"ou_other","type":"user"}}),
        ),
    );
    feed(&mut v, &h, turn);
    next(&mut v, &h, r#"{"notes":[]}"#);
    let request = h.requests.lock().unwrap()[0].clone();
    let samples = parse(s(&request["messages"][1]["content"])).unwrap();
    assert_eq!(samples[0]["imageIndices"], json!([1, 2]));
    assert_eq!(samples[0]["incomingImageIndices"], json!([1]));
    assert_eq!(samples[0]["context"][0]["imageIndices"], json!([2]));
    assert_eq!(request["images"][0]["messageId"], "om_context");
    assert_eq!(request["images"][1]["messageId"], "om_parent");
    assert!(!samples.to_string().contains("om_"));
}

#[test]
fn reviewing_selected_and_linked_photos_checks_the_binding_without_a_second_download() {
    for selected in [false, true] {
        let (dir, h, mut v) = setup();
        if !selected {
            call(&mut v, "agent.learning", config_images(false));
        }
        feed(&mut v, &h, answer_turn());
        let mut note = json!({"category":"knowledge","knowledgeType":"troubleshooting",
            "title":"任务因不兼容结果暂停","text":"可尝试切换模型作对照，兼容性原因有待验证。",
            "verification":"pending","indices":[0,1]});
        let params = if selected {
            chosen_images(&preview(&mut v), &[0, 1])
        } else {
            note["conflict"] = json!(false);
            note["indices"] = json!([0]);
            json!({"modelFingerprint":fp()})
        };
        call(&mut v, "agent.learnNow", params);
        h.push(answer(&json!({"notes":[note]}).to_string()));
        v.agent_tick().unwrap();
        let account = v.active_key().unwrap();
        let proposals = v.proposals(&account, None).unwrap();
        assert_eq!(proposals.len(), 1, "selected={selected}");
        assert_eq!(proposals[0]["verification"], "pending");
        assert!(v.memories(&account).unwrap().is_empty());
        let source = json!({"section":"source","memoryId":proposals[0]["memoryId"]});
        let view = call(&mut v, "memory.list", source.clone());
        assert_eq!(
            view["messages"][0]["kind"], "image",
            "selected={selected} {view}"
        );
        assert_eq!(view["messages"][0]["imageCount"], 1);
        assert_eq!(
            view["messages"][1]["text"],
            "可尝试切换模型作对照，兼容性原因有待验证。"
        );
        let db = message_db(&dir, &v);
        assert_eq!(db.execute("UPDATE messages SET message_json=json_set(message_json,'$.imageKeys[0]','img_changed') WHERE message_id='om_context'", []).unwrap(), 1);
        let stale = call(&mut v, "memory.list", source);
        assert!(
            items(&stale["messages"])
                .iter()
                .all(|m| m["kind"] != "image")
        );
        for item in [view, stale, json!(proposals)] {
            assert!(!item.to_string().contains("img_private"));
            assert!(!item.to_string().contains(&vision_tests::payload()));
        }
        assert_eq!(h.image_reads.lock().unwrap().len(), 1);
        assert_eq!((h.count(), h.writes()), (1, 0));
    }
}
