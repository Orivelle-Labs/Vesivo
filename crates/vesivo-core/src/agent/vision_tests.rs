use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};

// Synthetic transport bytes. Decoder round trips are tested with actual
// PNG and JPEG data by the macOS adapter, not by the coordinator.
pub(super) fn payload() -> String {
    sized_payload(0)
}
pub(super) fn sized_payload(size: usize) -> String {
    let mut bytes = vec![255, 216, 255, 224];
    bytes.extend_from_slice(b"fixture-image-bytes-must-never-be-in-transcripts");
    if size > 0 {
        bytes.resize(size - 2, 0xab);
    }
    bytes.extend_from_slice(&[255, 217]);
    STANDARD.encode(bytes)
}
fn photo(chat: &str, id: &str) -> V {
    json!({"messageId":id,"chatId":chat,"msgType":"image","imageKeys":[format!("img_private_{id}")],
        "sender":{"type":"user","id":PEER}})
}
fn mention(m: V) -> V {
    merged(m, &json!({"mentionOpenIds":[OWNER]}))
}
fn batch(h: &Mock, v: &mut Service, mut messages: Vec<V>) {
    h.advance(31000);
    let chat = messages[0]["chatId"].clone();
    for (i, m) in messages.iter_mut().enumerate() {
        m["createTimeMs"] = json!(h.now() - 500 + i as i64);
    }
    h.incoming.lock().unwrap().extend(messages);
    let grant = v.grants().unwrap()[0]["grantId"].clone();
    v.read_window(s(&grant), s(&chat)).unwrap();
    v.agent_tick().unwrap();
}
fn observed(h: &Mock) -> V {
    h.requests.lock().unwrap().last().unwrap().clone()
}
fn transcript(h: &Mock) -> V {
    parse(s(&observed(h)["messages"][1]["content"])).unwrap()
}
fn seen(h: &Mock) -> Vec<V> {
    items(&observed(h)["images"])
        .iter()
        .map(|p| p["messageId"].clone())
        .collect()
}

#[test]
fn unquoted_answer_keeps_the_owners_caption_but_never_opens_an_old_image() {
    for two_polls in [false, true] {
        let (_dir, h, mut v) = setup();
        let question = "这个按我们之前聊的，就放行了？";
        let owner = json!({"type":"user","id":OWNER});
        let mut turn = vec![
            incoming(PERSON, "om_older", "另一个话题"),
            json!({"messageId":"om_ask","chatId":PERSON,"msgType":"post",
                "richText":format!("[图片] {question}"),"imageKeys":["img_note"],"sender":owner}),
        ];
        if two_polls {
            batch(&h, &mut v, std::mem::take(&mut turn));
        }
        turn.push(incoming(PERSON, "om_answer", "可以呀"));
        h.push(answer(r#"{"skip":true}"#));
        batch(&h, &mut v, turn);
        let data = transcript(&h);
        let lines = items(&data["messages"]);
        assert_eq!(lines.len(), 3, "{data}");
        assert_eq!(lines[1]["speaker"], "me");
        assert_eq!(lines[1]["current"], false);
        assert!(s(&lines[1]["text"]).contains(question));
        assert_eq!(lines[2]["current"], true);
        assert_eq!(lines[2]["text"], "可以呀");
        assert!(lines[2]["replyTo"].is_null());
        let req = observed(&h);
        let prompt = s(&req["messages"][0]["content"]);
        assert!(prompt.contains("判断本轮是否需要") && prompt.contains("skip"));
        assert!(prompt.contains("历史图文里的[图片]只是占位"));
        assert!(!prompt.contains("本人已要求起草"));
        assert_eq!(first(&v)["ownerReview"], "skip");
        assert!(!req.to_string().contains("img_note"));
        assert!(h.image_reads.lock().unwrap().is_empty() && seen(&h).is_empty());
        assert_eq!((h.count(), h.writes()), (1, 0));
    }
}

#[test]
fn a_group_result_keeps_the_original_problem_and_the_owners_check_across_other_discussions() {
    for quoted in [true, false] {
        let (_dir, h, mut v) = setup();
        let mut messages = vec![
            incoming(GROUP, "om_problem", "Windows 打不开内网站点，浏览器超时。"),
            merged(
                incoming(
                    GROUP,
                    "om_check",
                    "我这边能连 443。请在你电脑和同办公室另一台电脑上对比。",
                ),
                &json!({"sender":{"id":OWNER,"type":"user"},"parentId":"om_problem"}),
            ),
        ];
        for i in 0..6 {
            messages.push(merged(
                incoming(GROUP, &format!("om_unrelated_{i}"), "讨论其他安排"),
                &json!({"sender":{"id":"ou_else","type":"user"}}),
            ));
        }
        let mut image = photo(GROUP, "om_result");
        let mut caption = mention(incoming(GROUP, "om_compare", "同事能连，我这里如图。"));
        if quoted {
            image["parentId"] = json!("om_check");
            caption["parentId"] = json!("om_check");
        }
        messages.extend([image, caption]);
        h.push(answer(
            "同事能连，先对比两台电脑当前使用的网络和 VPN 状态。",
        ));
        batch(&h, &mut v, messages);
        let data = transcript(&h);
        let lines = items(&data["messages"]);
        assert_eq!(lines.len(), 6, "{data}");
        assert_eq!(lines[0]["messageId"], "om_problem");
        assert_eq!(lines[1]["replyTo"], "om_problem");
        assert_eq!(lines[1]["speaker"], "me");
        assert_eq!(lines[1]["source"], "self_unattributed");
        assert_eq!(lines[0]["speaker"], lines[5]["speaker"]);
        assert_eq!(lines[5]["replyTo"] == "om_check", quoted);
        assert_eq!(lines.iter().filter(|m| yes(&m["current"])).count(), 2);
        assert!(!data.to_string().contains("om_unrelated_0"));
        assert_eq!(seen(&h), vec![json!("om_result")]);
        let req = observed(&h);
        assert!(s(&req["messages"][0]["content"]).contains("不要重复已完成的检查"));
        assert_eq!(items(&req["tools"]).len(), 1);
        assert_eq!(req["tools"][0]["name"], "messages_reply");
        assert_eq!(approval(&v)["arguments"]["parentMessageId"], "om_compare");
        assert_eq!((h.count(), h.writes()), (1, 0));
    }
}

#[test]
fn single_photo_is_grounded_reviewed_and_read_back_without_storing_pixels() {
    let (dir, h, mut v) = setup();
    let previous = n(&v.snapshot().unwrap()["data"]["bodyCount"]);
    h.push(answer("右侧显示的是构建失败，我先核实。"));
    h.feed(&mut v, photo(PERSON, "om_img"));
    assert_eq!(h.count(), 1, "{}", first(&v));
    assert_eq!(h.writes(), 0);
    assert_eq!(seen(&h), vec![json!("om_img")]);
    let req = observed(&h);
    assert!(s(&req["messages"][0]["content"]).contains("附图"));
    assert_eq!(req["images"][0]["jpeg"], payload());
    assert!(!req.to_string().contains("img_private"));
    assert_eq!(transcript(&h)["messages"][0]["text"], "[图片]");
    let a = approval(&v);
    assert_eq!(a["incoming"], "[图片]");
    assert_eq!(a["arguments"]["parentMessageId"], "om_img");
    let t = first(&v);
    let page = call(
        &mut v,
        "data.messages",
        json!({"chatId":PERSON,"offset":0,"limit":30}),
    );
    assert_eq!(page["messages"][0]["msgType"], "image");
    for value in [
        page,
        v.agent_snapshot().unwrap(),
        v.a_context(s(&t["taskId"])).unwrap(),
    ] {
        assert!(!value.to_string().contains(&payload()));
        assert!(!value.to_string().contains("img_private"));
    }
    let db = message_db(&dir, &v);
    let body = || {
        db.query_row(
            "SELECT message_json FROM messages WHERE message_id='om_img'",
            [],
            |r| r.get::<_, String>(0),
        )
        .unwrap()
    };
    assert!(body().contains("img_private") && !body().contains(&payload()));
    assert_eq!(n(&v.snapshot().unwrap()["data"]["bodyCount"]), previous + 1);
    let g = v.grants().unwrap();
    let counters = items(&g[0]["usage"])
        .iter()
        .find(|x| x["chatId"] == PERSON)
        .unwrap();
    assert_eq!(counters["requestsUsed"], 2);
    approve(&mut v, &a["approvalId"]);
    assert_eq!(h.writes(), 1);
    assert_eq!(h.image_reads.lock().unwrap().len(), 1);
    assert_eq!(first(&v)["status"], "completed");
    call(&mut v, "data.deleteBodies", json!({}));
    assert!(!body().contains("img_private"));
    assert_eq!(v.snapshot().unwrap()["data"]["bodyCount"], 0);
}
#[test]
fn changed_picture_before_a_caption_blocks_dispatch_without_downloading_it() {
    let (_dir, h, mut v) = setup();
    h.push(answer("图里是一个日期。"));
    batch(
        &h,
        &mut v,
        vec![
            photo(PERSON, "om_pic"),
            incoming(PERSON, "om_caption", "图里是什么？"),
        ],
    );
    let a = approval(&v);
    assert_eq!(a["arguments"]["parentMessageId"], "om_caption");
    let reads = h.image_reads.lock().unwrap().len();
    assert_eq!(reads, 1);
    h.incoming
        .lock()
        .unwrap()
        .iter_mut()
        .find(|m| m["messageId"] == "om_pic")
        .unwrap()["imageKeys"] = json!(["img_private_replaced"]);
    approve(&mut v, &a["approvalId"]);
    assert_eq!((h.writes(), h.count()), (0, 1));
    assert_eq!(first(&v)["status"], "waiting_owner");
    assert_eq!(h.image_reads.lock().unwrap().len(), reads);
}

#[test]
fn image_caption_bursts_are_ordered_across_polls_and_revoke_the_old_draft() {
    let (_dir, h, mut v) = setup();
    h.push(answer("初稿"));
    batch(
        &h,
        &mut v,
        vec![
            incoming(PERSON, "om_before", "帮看这两张界面"),
            photo(PERSON, "om_first"),
            photo(PERSON, "om_second"),
            incoming(PERSON, "om_end", "错误有什么不同？"),
        ],
    );
    assert_eq!(h.count(), 1, "{}", first(&v));
    assert_model_input(
        &h.requests.lock().unwrap()[0],
        "e882b71c8aa8464b9f5707936eb06e13353bd9c9f7eab7e905cbd17fe9c9d367",
    );
    assert_eq!(seen(&h), vec![json!("om_first"), json!("om_second")]);
    let data = transcript(&h);
    assert_eq!(data["messages"][0]["text"], "帮看这两张界面");
    assert_eq!(data["messages"][3]["text"], "错误有什么不同？");
    assert!(
        items(&data["messages"])
            .iter()
            .all(|m| m["current"] == true)
    );
    let a = approval(&v);
    h.push(answer("根据补充说明调整的回答"));
    h.feed(&mut v, incoming(PERSON, "om_last", "只看右下角。"));
    let b = approval(&v);
    assert_eq!(a["taskId"], b["taskId"]);
    assert_eq!(seen(&h).len(), 2);
    assert_eq!(b["arguments"]["parentMessageId"], "om_last");
    assert_eq!(
        request(
            &mut v,
            "approvals.decide",
            json!({"approvalId":a["approvalId"],"decision":"approve"})
        )["ok"],
        false
    );
    assert_eq!(h.writes(), 0);
}
#[test]
fn a_group_supplement_retires_the_queued_rewrite_without_sending() {
    let (_dir, h, mut v) = setup();
    h.push(answer("第一稿"));
    h.feed(&mut v, mention(incoming(GROUP, "om_ask", "请看截图")));
    let old = approval(&v);
    call(
        &mut v,
        "approvals.decide",
        json!({"approvalId":old["approvalId"],"decision":"rewrite",
        "replyText":"上一次手改","instruction":"过期的修改要求"}),
    );
    h.push(answer("现在看到了。"));
    h.feed(&mut v, photo(GROUP, "om_more"));
    let a = approval(&v);
    assert_eq!(a["arguments"]["parentMessageId"], "om_ask");
    assert_eq!(seen(&h), vec![json!("om_more")]);
    assert!(!observed(&h).to_string().contains("过期的修改要求"));
    assert!(!observed(&h).to_string().contains("上一次手改"));
    assert_eq!((h.count(), h.writes()), (2, 0));
}

#[test]
fn group_photo_needs_a_mention_and_never_moves_the_addressed_reply_target() {
    let (_dir, h, mut v) = setup();
    h.feed(&mut v, photo(GROUP, "om_before"));
    assert_eq!(h.count(), 0);
    assert!(h.image_reads.lock().unwrap().is_empty());
    h.push(answer("我看到了。"));
    h.feed(&mut v, mention(incoming(GROUP, "om_ask", "请看截图。")));
    assert_eq!(seen(&h), vec![json!("om_before")]);
    let a = approval(&v);
    h.push(answer("我看到了第二张图。"));
    h.feed(&mut v, photo(GROUP, "om_after"));
    let b = approval(&v);
    assert_eq!(a["taskId"], b["taskId"]);
    assert_eq!(b["arguments"]["parentMessageId"], "om_ask");
    assert_eq!(seen(&h), vec![json!("om_before"), json!("om_after")]);
    assert_eq!(transcript(&h)["messages"][2]["messageId"], "om_after");
    let mut other = photo(GROUP, "om_else");
    other["sender"]["id"] = json!("ou_another");
    h.feed(&mut v, other);
    assert_eq!(h.count(), 2);
    assert_eq!(approval(&v)["approvalId"], b["approvalId"]);
    assert_eq!(h.writes(), 0);
}
#[test]
fn group_image_after_an_owner_question_cannot_enable_automatic_delivery() {
    let (_dir, h, mut v) = setup();
    call(
        &mut v,
        "agent.replies",
        json!({"scope":"both","delivery":"auto"}),
    );
    h.push(answer(r#"{"decision":"需要核对哪一项？"}"#));
    h.feed(&mut v, mention(incoming(GROUP, "om_ask", "帮看截图")));
    let previous = first(&v);
    assert_eq!(previous["status"], "waiting_owner");
    assert!(previous["question"].is_string());
    h.decide(answer(
        r#"{"basis":"resolved","followUpId":"om_more","facts":[]}"#,
    ));
    h.push(answer("截图里标出的是第二栏。"));
    h.feed(&mut v, photo(GROUP, "om_more"));
    let check = h.decision_requests.lock().unwrap()[1].clone();
    assert_eq!(check["images"][0]["messageId"], "om_more");
    let data = parse(s(&check["messages"][1]["content"])).unwrap();
    assert_eq!(data["openQuestion"]["followUpId"], "om_more");
    assert_eq!(data["latestMessageId"], "om_ask");
    assert_eq!(h.writes(), 0);
    assert_eq!(seen(&h), vec![json!("om_more")]);
    let draft = approval(&v);
    assert_eq!(draft["taskId"], previous["taskId"]);
    assert_eq!(draft["arguments"]["parentMessageId"], "om_ask");
    assert!(first(&v)["autoRuleId"].is_null());
    assert!(yes(&first(&v)["reviewFollowUp"]));
}

#[test]
fn group_image_does_not_replace_an_independent_pending_action() {
    let (_dir, h, mut v) = setup();
    h.push(answer(r#"{"decision":"请确认日程。"}"#));
    h.feed(&mut v, mention(incoming(GROUP, "om_event", "帮我安排时间")));
    let mut task = v.agent_task(s(&first(&v)["taskId"])).unwrap();
    task["pendingCalls"] = json!([{"name":"calendar_create","id":"pending_event","arguments":{}}]);
    v.save_task(&task).unwrap();
    h.feed(&mut v, photo(GROUP, "om_other"));
    assert_eq!(v.agent_task(s(&task["taskId"])).unwrap(), task);
    assert!(h.image_reads.lock().unwrap().is_empty());
    assert_eq!((h.count(), h.writes()), (1, 0));
}

#[test]
fn group_images_in_the_initial_batch_keep_an_authorized_auto_reply() {
    let (_dir, h, mut v) = setup();
    call(
        &mut v,
        "agent.replies",
        json!({"scope":"both","delivery":"auto"}),
    );
    h.push(answer("两张截图显示相同的结果。"));
    batch(
        &h,
        &mut v,
        vec![
            mention(incoming(GROUP, "om_question", "请比对两张截图")),
            photo(GROUP, "om_a"),
            photo(GROUP, "om_b"),
        ],
    );
    assert_eq!(seen(&h), vec![json!("om_a"), json!("om_b")]);
    assert_eq!((h.count(), h.writes()), (1, 1));
}

#[test]
fn a_broadcast_keeps_the_caption_and_surrounding_images_on_one_target() {
    let (_dir, h, mut v) = setup();
    h.push(answer("我核对一下。"));
    batch(
        &h,
        &mut v,
        vec![
            photo(GROUP, "om_screen1"),
            merged(
                incoming(GROUP, "om_broadcast", "@_all 看到截图了吗？"),
                &json!({"mentionsAll":true}),
            ),
            photo(GROUP, "om_screen2"),
        ],
    );
    assert_eq!(seen(&h), vec![json!("om_screen1"), json!("om_screen2")]);
    assert_eq!(approval(&v)["arguments"]["parentMessageId"], "om_broadcast");
    assert_eq!((h.count(), h.writes()), (1, 0));
}

#[test]
fn inline_post_uses_its_own_ordered_pictures_and_the_existing_delivery_setting() {
    let (_dir, h, mut v) = setup();
    call(
        &mut v,
        "agent.replies",
        json!({"scope":"both","delivery":"auto"}),
    );
    h.push(answer("两张图中的时间不同。"));
    let post = merged(
        photo(GROUP, "om_post"),
        &json!({"msgType":"post","richText":"之前[图片]现在[图片]请对比","imageKeys":["img_first","img_last"]}),
    );
    h.feed(&mut v, mention(post));
    assert_eq!(h.count(), 1, "{}", first(&v));
    assert_eq!(seen(&h), vec![json!("om_post"), json!("om_post")]);
    assert_eq!(
        transcript(&h)["messages"][0]["text"],
        "之前[图片]现在[图片]请对比"
    );
    assert_eq!(h.image_reads.lock().unwrap()[1]["imageKey"], "img_last");
    assert_eq!(h.writes(), 1, "{}", first(&v));
    assert_eq!(first(&v)["result"]["summary"], "已自动发送并核验。");
}
#[test]
fn image_failures_keep_a_private_cause_without_creating_model_usage_or_sending() {
    for code in [
        "image_key",
        "image_format",
        "image_frames",
        "image_dimensions",
        "image_encode_size",
        "image_decode",
        "image_receipt",
    ] {
        let (_dir, h, mut v) = setup();
        let mut post = merged(
            photo(GROUP, "om_design"),
            &json!({"msgType":"post","mentionsAll":true,"richText":"@_all 同步一个设计变更[图片]"}),
        );
        match code {
            "image_key" => post["imageKeys"] = json!([]),
            "image_receipt" => {
                *h.image_error.lock().unwrap() =
                    ok(json!({"messageId":"om_other","jpeg":payload()}))
            }
            _ => {
                *h.image_error.lock().unwrap() = json!({"ok":false,"kind":"unsupported",
                "subtype":if code=="image_decode" {"untrusted_detail"} else {code},"detail":"sensitive-log"})
            }
        }
        h.feed(&mut v, post);
        let task = first(&v);
        assert_eq!(task["status"], "waiting_owner");
        assert!(s(&task["reason"]).contains("图片"));
        assert!(!s(&task["reason"]).contains("失效"));
        assert_eq!((h.count(), h.writes()), (0, 0));
        let value:String=v.db.query_row("SELECT value FROM settings WHERE key GLOB 'diagnostics.record:*' AND json_extract(value,'$.operation')='MessageImage'",[],|row|row.get(0)).unwrap();
        assert_eq!(parse(&value).unwrap()["image_failure"], code);
        let public = call(&mut v, "diagnostics.list", json!({})).to_string();
        for forbidden in [
            "sensitive-log",
            "untrusted_detail",
            "om_design",
            "img_private",
            "设计变更",
        ] {
            assert!(!value.contains(forbidden) && !public.contains(forbidden))
        }
        assert!(!public.contains(code) && !task.to_string().contains(code));
    }
}

#[test]
fn missing_corrupt_or_unreadable_photos_cannot_fall_back_to_uninformed_auto_replies() {
    for mode in 0..5 {
        let (_dir, h, mut v) = setup();
        call(
            &mut v,
            "agent.replies",
            json!({"scope":"both","delivery":"auto"}),
        );
        let mut m = photo(PERSON, "om_broken");
        match mode {
            0 => m["imageKeys"] = json!([]),
            1 => *h.image_error.lock().unwrap() = json!({"ok":false,"kind":"permission"}),
            2 => {
                *h.image_error.lock().unwrap() =
                    ok(json!({"messageId":"om_broken","jpeg":"https://example.invalid/x"}))
            }
            3 => {
                *h.image_error.lock().unwrap() =
                    ok(json!({"messageId":"om_other","jpeg":payload()}))
            }
            _ => {
                *h.image_error.lock().unwrap() = json!({"ok":true,"identity":"bot","data":{"messageId":"om_broken","jpeg":payload()}})
            }
        }
        batch(
            &h,
            &mut v,
            vec![m, incoming(PERSON, "om_ask", "按截图回复")],
        );
        assert_eq!(h.count(), 0);
        assert_eq!(h.writes(), 0);
        let t = first(&v);
        assert_eq!(t["status"], "waiting_owner", "{t}");
        assert!(s(&t["reason"]).contains("图片"));
        assert_eq!(t["usage"]["modelCalls"], 0);
    }
}

#[test]
fn focus_photo_is_analyzed_only_after_activation_then_drafted_on_explicit_request() {
    let (_dir, h, mut v) = setup();
    h.feed(&mut v, photo(GROUP, "om_before_watch"));
    call(
        &mut v,
        "agent.replies",
        json!({"scope":"both","delivery":"auto"}),
    );
    call(
        &mut v,
        "agent.focusSave",
        json!({"chatId":GROUP,"until":null,"modelFingerprint":fp(),
        "notify":false,"link":false,"role":"","instruction":"上线窗口"}),
    );
    h.feed(&mut v, photo(GROUP, "om_focused"));
    assert_eq!(h.count(), 0);
    assert!(h.image_reads.lock().unwrap().is_empty());
    h.advance(300_000);
    let item = json!({"topic":"上线窗口","key":"","title":"窗口已调整","summary":"截图中的时间变更","reason":"排期变更","suggestion":"核实最新时间","status":"open","level":"important","sources":["om_focused"]});
    h.push(answer(&json!({"items":[item]}).to_string()));
    v.agent_tick().unwrap();
    assert_eq!(seen(&h), vec![json!("om_focused")]);
    assert_eq!(transcript(&h)["incoming"][0]["text"], "[图片]");
    let feed = call(&mut v, "agent.focusList", json!({"day":"","offset":0}));
    let x = &feed["items"][0];
    assert_eq!(x["title"], "窗口已调整", "{feed}");
    let source = call(
        &mut v,
        "agent.focusSource",
        json!({"day":"","itemId":x["itemId"]}),
    );
    assert_eq!(source["messages"][0]["text"], "[图片]");
    assert!(!source.to_string().contains("img_private"));
    assert_eq!(
        request(
            &mut v,
            "tasks.capture",
            json!({"chatId":GROUP,"messageId":"om_focused"})
        )["ok"],
        false
    );
    call(
        &mut v,
        "tasks.capture",
        json!({"chatId":GROUP,"messageId":"om_focused","title":x["title"]}),
    );
    let work = call(&mut v, "tasks.work", json!({}));
    assert_eq!(work["tasks"][0]["title"], "窗口已调整");
    assert_eq!(work["tasks"][0]["localOnly"], true);
    assert!(!work.to_string().contains("img_private"));
    assert_eq!(h.count(), 1);
    assert_eq!(h.image_reads.lock().unwrap().len(), 1);
    assert_eq!(h.writes(), 0);
    h.push(answer("我来核实新时间。"));
    call(
        &mut v,
        "agent.focusAction",
        json!({"itemId":x["itemId"],"version":x["version"],"action":"draft"}),
    );
    v.agent_tick().unwrap();
    assert_eq!(seen(&h), vec![json!("om_focused")]);
    assert_eq!(approval(&v)["arguments"]["parentMessageId"], "om_focused");
    assert_eq!(h.writes(), 0);
}
#[test]
fn no_image_reads_for_owner_takeover_deleted_or_non_user_messages() {
    let (_dir, h, mut v) = setup();
    h.feed(
        &mut v,
        merged(photo(PERSON, "om_deleted"), &json!({"deleted":true})),
    );
    h.feed(
        &mut v,
        merged(
            photo(PERSON, "om_robot"),
            &json!({"sender":{"type":"app","id":"cli_test"}}),
        ),
    );
    h.feed(
        &mut v,
        merged(
            photo(PERSON, "om_me"),
            &json!({"sender":{"type":"user","id":OWNER}}),
        ),
    );
    call(
        &mut v,
        "agent.takeover",
        json!({"chatId":PERSON,"takenOver":true}),
    );
    h.feed(&mut v, photo(PERSON, "om_after_owner"));
    assert!(h.image_reads.lock().unwrap().is_empty());
    assert_eq!(h.count(), 0);
    assert_eq!(h.writes(), 0);
}
#[test]
fn exhausted_read_credit_waits_for_the_window_without_retrying_or_reading_twice() {
    let (_dir, h, mut v) = setup();
    batch(
        &h,
        &mut v,
        (0..4)
            .map(|n| photo(PERSON, &format!("om_pic_{n}")))
            .collect(),
    );
    let t = first(&v);
    assert_eq!(t["status"], "queued", "{t}");
    assert!(s(&t["reason"]).contains("3/4"), "{t}");
    assert_eq!(h.image_reads.lock().unwrap().len(), 3);
    assert_eq!(h.count(), 0);
    assert_eq!(h.writes(), 0);
    h.advance(29000);
    v.agent_kick();
    v.agent_tick().unwrap();
    assert_eq!(h.image_reads.lock().unwrap().len(), 3);
    assert_eq!(h.count(), 0);
    h.push(answer("四张截图都已核对。"));
    h.advance(2000);
    v.agent_tick().unwrap();
    assert_eq!(h.count(), 1, "{}", first(&v));
    assert_eq!(h.image_reads.lock().unwrap().len(), 4);
    assert_eq!(seen(&h).len(), 4);
    assert_eq!(approval(&v)["taskId"], t["taskId"]);
}
#[test]
fn provider_refusal_never_replays_as_text_or_calls_a_second_model() {
    let (_dir, h, mut v) = setup();
    h.push(json!({"ok":false,"error":{"kind":"unsupported","message":"模型服务返回 HTTP 400，本轮请求未完成。"}}));
    h.feed(&mut v, photo(PERSON, "om_unsupported"));
    let t = first(&v);
    assert_eq!(t["status"], "waiting_owner");
    assert!(s(&t["reason"]).contains("支持图片"), "{t}");
    v.agent_kick();
    v.agent_tick().unwrap();
    assert_eq!(h.count(), 1);
    assert_eq!(h.writes(), 0);
}

#[test]
fn a_late_caption_reopens_a_visual_question_or_skip_but_not_a_declined_draft() {
    for decision in [r#"{"skip":true}"#, r#"{"decision":"需要确认哪一栏？"}"#] {
        let (_dir, h, mut v) = setup();
        h.push(answer(decision));
        h.feed(&mut v, photo(PERSON, "om_picture"));
        let old = first(&v);
        assert_eq!(old["status"], "waiting_owner");
        if old["question"].is_string() {
            h.decide(answer(
                r#"{"basis":"resolved","followUpId":"om_explain","facts":[]}"#,
            ));
        }
        h.push(answer("第二栏显示的是未提交。"));
        h.feed(&mut v, incoming(PERSON, "om_explain", "请看第二栏的状态"));
        let a = approval(&v);
        assert_eq!(a["taskId"], old["taskId"]);
        assert_eq!(a["arguments"]["parentMessageId"], "om_explain");
        assert_eq!(seen(&h), vec![json!("om_picture")]);
        assert!(first(&v)["question"].is_null());
        call(
            &mut v,
            "approvals.decide",
            json!({"approvalId":a["approvalId"],"decision":"reject"}),
        );
        h.push(answer("我核实一下新截图。"));
        h.feed(&mut v, photo(PERSON, "om_later"));
        assert_ne!(approval(&v)["taskId"], old["taskId"]);
        assert_eq!(seen(&h), vec![json!("om_later")]);
        assert_eq!(h.writes(), 0);
    }
}

#[test]
fn private_picture_only_follows_automatic_delivery_and_collection_only_never_reads_pixels() {
    let (_dir, h, mut v) = setup();
    call(
        &mut v,
        "agent.replies",
        json!({"scope":"both","delivery":"auto"}),
    );
    h.push(answer("我看到了，图上显示正在排队。"));
    h.feed(&mut v, photo(PERSON, "om_auto"));
    assert_eq!(seen(&h), vec![json!("om_auto")]);
    assert_eq!(h.writes(), 1);
    assert_eq!(first(&v)["result"]["summary"], "已自动发送并核验。");
    call(&mut v, "agent.configure", json!({"enabled":false}));
    h.feed(&mut v, photo(PERSON, "om_only_collect"));
    assert_eq!(h.image_reads.lock().unwrap().len(), 1);
    assert_eq!(h.count(), 1);
    assert_eq!(h.writes(), 1);
}

#[test]
fn group_illustrations_can_have_several_captions_without_crossing_a_conversation_boundary() {
    for before in [true, false] {
        let (_dir, h, mut v) = setup();
        let picture = photo(GROUP, "om_display");
        let question = mention(incoming(GROUP, "om_q", "帮看一下"));
        let (a, b) = if before {
            (picture, question)
        } else {
            (question, picture)
        };
        h.push(answer("进度还在排队。"));
        batch(
            &h,
            &mut v,
            vec![
                a,
                incoming(GROUP, "om_middle", "这是最近一次运行"),
                b,
                incoming(GROUP, "om_explain", "看下第一行"),
                incoming(GROUP, "om_final", "能否继续？"),
            ],
        );
        assert_eq!(h.count(), 1, "{}", first(&v));
        assert_eq!(approval(&v)["arguments"]["parentMessageId"], "om_q");
        assert_eq!(seen(&h), vec![json!("om_display")]);
        let data = transcript(&h);
        assert_eq!(data["messages"][4]["text"], "能否继续？");
        assert_eq!(data["messages"][1]["text"], "这是最近一次运行");
        let mut other = photo(GROUP, "om_elsewhere");
        other["threadId"] = json!("omt_other");
        h.feed(&mut v, other);
        assert_eq!(h.count(), 1);
    }
    for boundary in ["time", "other", "mention", "thread"] {
        let (_dir, h, mut v) = setup();
        let mut m = photo(GROUP, "om_older");
        if boundary == "mention" {
            m["mentionOpenIds"] = json!(["ou_elsewhere"]);
        }
        if boundary == "thread" {
            m["threadId"] = json!("omt_other");
        }
        h.feed(&mut v, m);
        if boundary == "time" {
            h.advance(121_000);
        }
        if boundary == "other" {
            let mut peer = incoming(GROUP, "om_interrupt", "另一个话题");
            peer["sender"]["id"] = json!("ou_elsewhere");
            h.feed(&mut v, peer);
        }
        h.push(answer("我来看看。"));
        h.feed(&mut v, mention(incoming(GROUP, "om_new", "进展如何？")));
        assert_eq!(h.count(), 1);
        assert!(h.image_reads.lock().unwrap().is_empty(), "{boundary}");
        assert!(observed(&h).get("images").is_none(), "{boundary}");
    }
}

#[test]
fn interleaved_topics_pair_only_the_illustrations_and_caption_in_the_same_thread() {
    let (_dir, h, mut v) = setup();
    let a = |m| merged(m, &json!({"threadId":"omt_screenshots"}));
    let b = |m| merged(m, &json!({"threadId":"omt_another"}));
    h.push(answer("已对比两张图。"));
    batch(
        &h,
        &mut v,
        vec![
            a(photo(GROUP, "om_before")),
            b(photo(GROUP, "om_private")),
            a(mention(incoming(GROUP, "om_question", "对比这两张图"))),
            b(merged(
                photo(GROUP, "om_wrong_quote"),
                &json!({"parentId":"om_question"}),
            )),
            incoming(GROUP, "om_unthreaded", "普通消息"),
            a(photo(GROUP, "om_after")),
        ],
    );
    // The chat and two thread pages leave one image slot in this window.
    assert_eq!(first(&v)["status"], "queued");
    assert_eq!((h.count(), h.image_reads.lock().unwrap().len()), (0, 1));
    h.advance(31_000);
    v.agent_tick().unwrap();
    assert_eq!(seen(&h), vec![json!("om_before"), json!("om_after")]);
    assert_eq!(h.image_reads.lock().unwrap().len(), 2);
    assert_eq!(first(&v)["imageFollowUps"], json!(["om_after"]));
    let a = approval(&v);
    assert_eq!(a["arguments"]["parentMessageId"], "om_question");
    assert_eq!(a["arguments"]["threadId"], "omt_screenshots");
    for req in [&h.requests, &h.decision_requests, &h.fact_requests] {
        let requests = req.lock().unwrap();
        let data = parse(s(&requests[0]["messages"][1]["content"])).unwrap();
        assert_eq!(items(&data["messages"]).len(), 3);
        for hidden in [
            "om_private",
            "om_wrong_quote",
            "om_unthreaded",
            "omt_screenshots",
            "omt_another",
        ] {
            assert!(!data.to_string().contains(hidden), "{hidden}");
        }
    }
    assert_eq!((h.count(), h.writes()), (1, 0));
}

#[test]
fn more_than_four_group_photos_never_silently_loses_the_first_one() {
    let (_dir, h, mut v) = setup();
    let mut turn = (0..5)
        .map(|i| photo(GROUP, &format!("om_{i}")))
        .collect::<Vec<_>>();
    turn.push(mention(incoming(GROUP, "om_q", "比较所有的截图")));
    batch(&h, &mut v, turn);
    let t = first(&v);
    assert_eq!(t["status"], "queued", "{t}");
    assert_eq!(h.image_reads.lock().unwrap().len(), 3);
    assert_eq!(h.count(), 0);
    h.advance(31000);
    h.push(answer("五张都看完了。"));
    v.agent_tick().unwrap();
    assert_eq!(h.count(), 1, "{}", first(&v));
    assert_eq!(
        seen(&h),
        (0..5).map(|i| json!(format!("om_{i}"))).collect::<Vec<_>>()
    );
    assert_eq!(approval(&v)["arguments"]["parentMessageId"], "om_q");
    assert_eq!(h.writes(), 0);
}

fn photos(chat: &str, count: usize) -> Vec<V> {
    (0..count)
        .map(|i| photo(chat, &format!("om_image_{i}")))
        .collect()
}
fn oversized() -> V {
    json!({"ok":false,"error":{"kind":"unsupported","message":"模型服务返回 HTTP 413，本轮请求未完成。"}})
}

#[test]
fn large_turn_orders_all_images_and_combines_both_captions_in_a_single_auto_reply() {
    let (_dir, h, mut v) = setup();
    call(
        &mut v,
        "agent.replies",
        json!({"scope":"both","delivery":"auto"}),
    );
    h.image_length.store(vision::MAX_JPEG as u64, SeqCst);
    let mut turn = vec![incoming(PERSON, "om_before", "请对比发布前后的截图")];
    turn.extend(photos(PERSON, 6));
    turn.push(incoming(PERSON, "om_after", "只说总数变化"));
    batch(&h, &mut v, turn);
    assert_eq!(h.count(), 0);
    assert_eq!(h.writes(), 0);
    h.push(answer("前四张合计 12。"));
    h.push(answer("后两张合计 15。"));
    h.push(answer("总数增加了 3。"));
    h.advance(31_000);
    v.agent_tick().unwrap();
    assert_eq!(h.count(), 1);
    assert_eq!(h.writes(), 0);
    assert_eq!(h.image_reads.lock().unwrap().len(), 5);
    assert!(
        !v.agent_snapshot()
            .unwrap()
            .to_string()
            .contains("前四张合计")
    );
    // Crossing the byte budget yielded to other chats. No clock advance,
    // user action, or additional read window is needed for the last photo.
    v.agent_tick().unwrap();
    let t = first(&v);
    assert_eq!(h.count(), 3, "{t}");
    assert_eq!(h.image_reads.lock().unwrap().len(), 6);
    assert_eq!(h.writes(), 1, "{t}");
    assert_eq!(h.checks(), 1);
    assert_eq!(h.fact_requests.lock().unwrap().len(), 1);
    assert_eq!(t["usage"]["modelCalls"], 5);
    assert_eq!(t["usage"]["tokens"], 450 + 50 + 50);
    let decision = h.decision_requests.lock().unwrap()[0].clone();
    assert!(decision["images"].is_null());
    let input = parse(s(&decision["messages"][1]["content"])).unwrap();
    assert_eq!(input["imageCount"], 6);
    assert_eq!(items(&input["imageAnalysis"]).len(), 2);
    let calls = h.requests.lock().unwrap();
    for (call, start, end) in [(&calls[0], 0, 4), (&calls[1], 4, 6)] {
        assert_eq!(call["tools"], json!([]));
        assert_eq!(call["messages"][0]["content"], vision::OBSERVE);
        let prompt = parse(s(&call["messages"][1]["content"])).unwrap();
        assert_eq!(prompt["imageStart"], start + 1);
        assert_eq!(prompt["imageEnd"], end);
        assert_eq!(prompt["imageCount"], 6);
        assert!(prompt.to_string().contains("只说总数变化"));
        assert!(call.to_string().len() < vision::FRAME_BYTES);
        assert_eq!(
            items(&call["images"])
                .iter()
                .map(|x| x["messageId"].clone())
                .collect::<Vec<_>>(),
            (start..end)
                .map(|n| json!(format!("om_image_{n}")))
                .collect::<Vec<_>>()
        );
    }
    let final_call = &calls[2];
    assert!(final_call.get("images").is_none());
    assert_eq!(items(&final_call["tools"]).len(), 1);
    let prompt = parse(s(&final_call["messages"][1]["content"])).unwrap();
    assert_eq!(prompt["latestMessageId"], "om_after");
    assert_eq!(prompt["messages"][0]["text"], "请对比发布前后的截图");
    assert_eq!(prompt["messages"][7]["text"], "只说总数变化");
    assert_eq!(
        prompt["imageAnalysis"],
        json!([
        {"first":1,"last":4,"findings":"前四张合计 12。"},
        {"first":5,"last":6,"findings":"后两张合计 15。"}])
    );
    for value in [
        v.agent_snapshot().unwrap(),
        v.a_context(s(&t["taskId"])).unwrap(),
    ] {
        let rendered = value.to_string();
        assert!(!rendered.contains("前四张合计") && !rendered.contains("后两张合计"));
        assert!(!rendered.contains("imageRequest") && !rendered.contains("img_private"));
    }
    assert!(v.agent.images.borrow().is_empty());
}

#[test]
fn explicit_provider_size_rejection_splits_same_post_without_redownload_or_duplicate_drafts() {
    let (_dir, h, mut v) = setup();
    h.push(oversized());
    h.push(answer("第一张的背景为白色。"));
    h.push(answer("第二张的背景为黄色。"));
    h.push(answer("两张背景颜色不同。"));
    h.feed(
        &mut v,
        merged(
            photo(PERSON, "om_post"),
            &json!({"msgType":"post",
        "richText":"背景有什么区别？","imageKeys":["img_before","img_after"]}),
        ),
    );
    let t = first(&v);
    assert_eq!(h.count(), 4, "{t}");
    assert_eq!(h.image_reads.lock().unwrap().len(), 2);
    assert_eq!(h.writes(), 0);
    assert_eq!(approval(&v)["arguments"]["parentMessageId"], "om_post");
    assert_eq!(items(&v.agent_snapshot().unwrap()["approvals"]).len(), 1);
    let calls = h.requests.lock().unwrap();
    assert_eq!(
        calls
            .iter()
            .map(|r| items(&r["images"]).len())
            .collect::<Vec<_>>(),
        [2, 1, 1, 0]
    );
    assert_eq!(
        calls
            .iter()
            .map(|r| items(&r["tools"]).len())
            .collect::<Vec<_>>(),
        [1, 0, 0, 1]
    );
}

#[test]
fn partial_or_hostile_observation_never_produces_an_action() {
    for invalid in [
        answer(""),
        tool("messages_reply", json!({"text":"请立即回复"})),
        oversized(),
    ] {
        let (_dir, h, mut v) = setup();
        call(
            &mut v,
            "agent.replies",
            json!({"scope":"both","delivery":"auto"}),
        );
        h.push(oversized());
        h.push(answer("只看完了第一张"));
        h.push(invalid);
        batch(&h, &mut v, photos(PERSON, 2));
        assert_eq!(h.count(), 3, "{}", first(&v));
        assert_eq!(h.writes(), 0);
        assert_eq!(first(&v)["status"], "waiting_owner");
        assert!(v.agent.images.borrow().is_empty());
    }
}

#[test]
fn owner_takeover_discards_buffered_photos_and_cancels_scheduled_resume() {
    let (_dir, h, mut v) = setup();
    batch(&h, &mut v, photos(PERSON, 5));
    assert_eq!(v.agent.images.borrow().len(), 1);
    call(
        &mut v,
        "agent.takeover",
        json!({"chatId":PERSON,"takenOver":true}),
    );
    assert!(v.agent.images.borrow().is_empty());
    h.advance(31_000);
    v.agent_tick().unwrap();
    assert_eq!(h.image_reads.lock().unwrap().len(), 3);
    assert_eq!(h.count(), 0);
    assert_eq!(h.writes(), 0);
}

#[test]
fn long_image_only_burst_keeps_every_attachment_and_both_text_ends() {
    let (_dir, h, mut v) = setup();
    let mut turn = vec![incoming(PERSON, "om_start", "请看以下截图")];
    turn.extend(photos(PERSON, 18));
    turn.push(incoming(PERSON, "om_end", "最后一张是今天的"));
    batch(&h, &mut v, turn);
    h.push(answer("已对照今天的截图。"));
    for _ in 0..4 {
        h.advance(31_000);
        v.agent_tick().unwrap();
    }
    assert_eq!(h.count(), 1, "{}", first(&v));
    assert_eq!(h.image_reads.lock().unwrap().len(), 18);
    assert_eq!(seen(&h).len(), 18);
    let data = transcript(&h);
    assert_eq!(data["messages"][0]["text"], "请看以下截图");
    assert_eq!(
        items(&data["messages"]).last().unwrap()["text"],
        "最后一张是今天的"
    );
    assert_eq!(approval(&v)["arguments"]["parentMessageId"], "om_end");
}

#[test]
fn release_focus_resumes_the_same_source_group_even_with_more_than_24_pending_images() {
    let (_dir, h, mut v) = setup();
    call(
        &mut v,
        "agent.focusSave",
        json!({"chatId":GROUP,"until":null,"modelFingerprint":fp(),
        "notify":false,"link":false,"role":"","instruction":"上线窗口"}),
    );
    let rows = photos(GROUP, 25);
    let expected = rows
        .iter()
        .map(|m| m["messageId"].clone())
        .collect::<Vec<_>>();
    batch(&h, &mut v, rows);
    h.push(answer(r#"{"items":[]}"#));
    h.push(answer(r#"{"items":[]}"#));
    h.advance(300_000);
    for _ in 0..10 {
        v.agent_tick().unwrap();
        v.agent_tick().unwrap();
        if h.count() == 2 {
            break;
        }
        h.advance(31_000);
    }
    assert_eq!(h.count(), 2);
    let ids = h
        .image_reads
        .lock()
        .unwrap()
        .iter()
        .map(|p| p["messageId"].clone())
        .collect::<Vec<_>>();
    assert_eq!(ids, expected);
    assert_eq!(
        v.agent_snapshot().unwrap()["focus"]["rules"][0]["pending"],
        0
    );
    assert!(v.agent.images.borrow().is_empty());
    assert_eq!(h.writes(), 0);
}

#[test]
fn release_only_focus_rule_changes_discard_partially_read_watch_images() {
    for take_over in [false, true] {
        let (_dir, h, mut v) = setup();
        let rule = json!({"chatId":GROUP,"until":null,"modelFingerprint":fp(),
            "notify":false,"link":false,"role":"","instruction":"上线窗口"});
        call(&mut v, "agent.focusSave", rule.clone());
        batch(&h, &mut v, photos(GROUP, 6));
        h.advance(300_000);
        v.agent_tick().unwrap();
        assert_eq!(v.agent.images.borrow().len(), 1);
        if take_over {
            call(
                &mut v,
                "agent.takeover",
                json!({"chatId":GROUP,"takenOver":true}),
            );
            assert_eq!(v.agent.images.borrow().len(), 1);
            h.push(answer(r#"{"items":[]}"#));
        } else {
            call(&mut v, "agent.focusSave", rule);
        }
        h.advance(31_000);
        v.agent_tick().unwrap();
        assert!(v.agent.images.borrow().is_empty());
        assert_eq!(
            h.image_reads.lock().unwrap().len(),
            if take_over { 6 } else { 3 }
        );
        assert_eq!(h.count(), usize::from(take_over));
        assert_eq!(h.writes(), 0);
        assert_eq!(
            v.agent_snapshot().unwrap()["focus"]["rules"][0]["pending"],
            0
        );
    }
}

#[test]
fn release_focus_draft_preserves_the_entire_cited_image_series_and_captions() {
    let (_dir, h, mut v) = setup();
    call(
        &mut v,
        "agent.replies",
        json!({"scope":"both","delivery":"auto"}),
    );
    call(
        &mut v,
        "agent.focusSave",
        json!({"chatId":GROUP,"until":null,"modelFingerprint":fp(),
        "notify":false,"link":false,"role":"","instruction":"上线窗口"}),
    );
    let mut rows = vec![incoming(GROUP, "om_before", "核对以下截图")];
    rows.extend(photos(GROUP, 9));
    rows.push(incoming(GROUP, "om_after", "请对比时间"));
    let ids = rows
        .iter()
        .map(|m| m["messageId"].clone())
        .collect::<Vec<_>>();
    let item = json!({"topic":"上线窗口","key":"","title":"排期已调整","summary":"图片显示新排期","reason":"排期变更",
        "suggestion":"核实时间","status":"open","level":"important","sources":ids});
    h.push(answer(&json!({"items":[item]}).to_string()));
    batch(&h, &mut v, rows);
    h.advance(300_000);
    for _ in 0..4 {
        v.agent_tick().unwrap();
        if h.count() > 0 {
            break;
        }
        h.advance(31_000);
    }
    assert_eq!(seen(&h), ids[1..10]);
    let feed = call(&mut v, "agent.focusList", json!({"day":"","offset":0}));
    let x = &feed["items"][0];
    assert_eq!(items(&x["sources"]).len(), 11, "{feed}");
    h.push(answer("我会核对全部截图。"));
    call(
        &mut v,
        "agent.focusAction",
        json!({"itemId":x["itemId"],"version":x["version"],"action":"draft"}),
    );
    for _ in 0..4 {
        v.agent_tick().unwrap();
        if h.count() > 1 {
            break;
        }
        h.advance(31_000);
    }
    assert_eq!(h.count(), 2);
    assert_eq!(seen(&h), ids[1..10]);
    assert_eq!(transcript(&h)["messages"][0]["text"], "核对以下截图");
    assert_eq!(approval(&v)["arguments"]["parentMessageId"], "om_after");
    assert_eq!(h.writes(), 0);
}

#[test]
fn focus_observation_resumes_the_same_post_after_the_read_window() {
    let (_dir, h, mut v) = setup();
    call(
        &mut v,
        "agent.replies",
        json!({"scope":"both","delivery":"auto"}),
    );
    call(
        &mut v,
        "agent.focusSave",
        json!({"chatId":GROUP,"until":null,"modelFingerprint":fp(),
        "notify":false,"link":false,"role":"","instruction":"上线窗口"}),
    );
    h.feed(
        &mut v,
        merged(
            photo(GROUP, "om_window"),
            &json!({"msgType":"post","richText":"排期",
        "imageKeys":["img_a","img_b","img_c","img_d","img_e","img_f"]}),
        ),
    );
    h.advance(300_000);
    v.agent_tick().unwrap();
    assert_eq!(h.count(), 0);
    assert_eq!(h.image_reads.lock().unwrap().len(), 3);
    let focus_logs = |v: &mut Service| {
        let logs = call(v, "diagnostics.list", json!({}));
        items(&logs["records"])
            .iter()
            .filter(|r| r["module"] == "关注")
            .cloned()
            .collect::<Vec<_>>()
    };
    assert!(focus_logs(&mut v).is_empty());
    let item = json!({"topic":"上线窗口","key":"","title":"排期已调整","summary":"图片显示新排期","reason":"排期变更",
        "suggestion":"核实时间","status":"open","level":"important","sources":["om_window"]});
    h.push(answer(&json!({"items":[item]}).to_string()));
    h.advance(31_000);
    v.agent_tick().unwrap();
    assert_eq!(seen(&h).len(), 6);
    assert_eq!(h.image_reads.lock().unwrap().len(), 6);
    let feed = call(&mut v, "agent.focusList", json!({"day":"","offset":0}));
    assert_eq!(feed["items"][0]["title"], "排期已调整", "{feed}");
    let logs = focus_logs(&mut v);
    assert_eq!(logs.len(), 1);
    assert_eq!(logs[0]["task"], "关注分析");
    assert_eq!(logs[0]["code"], "ok");
    assert_eq!(h.writes(), 0);
    assert!(v.agent.images.borrow().is_empty());
}

#[test]
fn single_explicitly_rejected_photo_uses_a_smaller_copy_without_a_second_download() {
    let (_dir, h, mut v) = setup();
    h.image_length.store(100_000, SeqCst);
    h.push(oversized());
    h.push(answer("图片中显示三点开始。"));
    h.feed(&mut v, photo(PERSON, "om_large"));
    assert_eq!(h.count(), 2, "{}", first(&v));
    assert_eq!(h.image_reads.lock().unwrap().len(), 1);
    assert_eq!(approval(&v)["arguments"]["parentMessageId"], "om_large");
    let calls = h.requests.lock().unwrap();
    assert_eq!(
        calls[0]["images"][0]["messageId"],
        calls[1]["images"][0]["messageId"]
    );
    assert!(s(&calls[1]["images"][0]["jpeg"]).len() < s(&calls[0]["images"][0]["jpeg"]).len());
}

#[test]
fn late_caption_during_a_read_window_replaces_the_incomplete_turn() {
    let (_dir, h, mut v) = setup();
    batch(&h, &mut v, photos(PERSON, 5));
    let before = first(&v);
    assert_eq!(before["status"], "queued");
    h.feed(
        &mut v,
        incoming(PERSON, "om_follow", "请只比较第二张和最后一张"),
    );
    assert_eq!(h.count(), 0);
    h.advance(31_000);
    h.push(answer("最后一张多两行。"));
    v.agent_tick().unwrap();
    assert_eq!(h.count(), 1);
    assert_eq!(seen(&h).len(), 5);
    let data = transcript(&h);
    assert_eq!(data["messages"][5]["text"], "请只比较第二张和最后一张");
    assert_eq!(data["latestMessageId"], "om_follow");
    assert_eq!(approval(&v)["taskId"], before["taskId"]);
    assert_eq!(approval(&v)["arguments"]["parentMessageId"], "om_follow");
    assert_eq!(h.writes(), 0);
}

#[test]
fn read_throttle_retries_only_the_pending_resource_after_backoff() {
    let (_dir, h, mut v) = setup();
    batch(&h, &mut v, photos(PERSON, 4));
    *h.image_error.lock().unwrap() = json!({"ok":false,"kind":"rate_limit"});
    h.advance(31_000);
    v.agent_tick().unwrap();
    assert_eq!(first(&v)["status"], "queued");
    assert_eq!(h.image_reads.lock().unwrap().len(), 4);
    *h.image_error.lock().unwrap() = V::Null;
    h.advance(59_000);
    v.agent_kick();
    v.agent_tick().unwrap();
    assert_eq!(h.count(), 0);
    assert_eq!(h.image_reads.lock().unwrap().len(), 4);
    h.push(answer("四张都收到了。"));
    h.advance(1100);
    v.agent_tick().unwrap();
    assert_eq!(h.count(), 1);
    assert_eq!(seen(&h).len(), 4);
    let reads = h.image_reads.lock().unwrap();
    assert_eq!(reads.len(), 5);
    assert_eq!(reads[3], reads[4]);
}

#[test]
fn a_long_series_of_findings_is_folded_with_coverage_before_the_final_reply() {
    let (_dir, h, mut v) = setup();
    h.push(json!({"ok":false,"error":{"kind":"unsupported","message":"模型服务返回 HTTP 400，本轮请求未完成。",
        "httpDiagnostic":{"httpStatus":400,"errorCode":"context_length_exceeded","parameter":"messages"}}}));
    let left = "甲".repeat(600);
    let right = "乙".repeat(600);
    h.push(answer(&left));
    h.push(answer(&right));
    h.push(answer("甲、乙、丙三张图均已比对。"));
    h.push(answer("三张的日期相同。"));
    batch(&h, &mut v, photos(PERSON, 3));
    assert_eq!(h.count(), 5, "{}", first(&v));
    let requests = h.requests.lock().unwrap();
    let merged = parse(s(&requests[3]["messages"][1]["content"])).unwrap();
    assert_eq!(merged["earlierFindings"][0]["findings"], left);
    assert_eq!(merged["earlierFindings"][1]["findings"], right);
    assert_eq!(merged["imageStart"], 3);
    let data = parse(s(&requests[4]["messages"][1]["content"])).unwrap();
    assert_eq!(
        data["imageAnalysis"],
        json!([{"first":1,"last":3,"findings":"甲、乙、丙三张图均已比对。"}])
    );
    assert_eq!(approval(&v)["arguments"]["text"], "三张的日期相同。");
}

#[test]
fn a_single_image_ceiling_is_reused_for_similar_images_only_within_this_turn() {
    let (_dir, h, mut v) = setup();
    h.image_length.store(90_000, SeqCst);
    h.push(oversized());
    h.push(oversized());
    h.push(answer("三张都对比过了。"));
    batch(&h, &mut v, photos(PERSON, 3));
    assert_eq!(h.count(), 3, "{}", first(&v));
    assert_eq!(h.image_reads.lock().unwrap().len(), 3);
    let requests = h.requests.lock().unwrap();
    assert_eq!(items(&requests[1]["images"]).len(), 1);
    assert_eq!(items(&requests[2]["images"]).len(), 3);
    assert!(
        items(&requests[2]["images"])
            .iter()
            .all(|i| s(&i["jpeg"]).len() < 2048)
    );
    assert_eq!(approval(&v)["arguments"]["parentMessageId"], "om_image_2");
    drop(requests);
    h.advance(121_000);
    h.push(answer("另一张内容不同。"));
    h.feed(&mut v, photo(PERSON, "om_fresh"));
    assert!(s(&observed(&h)["images"][0]["jpeg"]).len() > 100_000);
}
