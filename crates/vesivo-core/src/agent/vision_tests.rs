use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};

// Synthetic transport bytes. Decoder round trips are tested with actual
// PNG and JPEG data by the macOS adapter, not by the coordinator.
pub(super) fn payload() -> String {
    let mut bytes = vec![255, 216, 255, 224];
    bytes.extend_from_slice(b"fixture-image-bytes-must-never-be-in-transcripts");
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
        "confirm":true,"notify":false,"link":false,"role":"","instruction":"上线窗口","keywords":[]}),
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
fn exhausted_read_credit_does_not_start_a_partial_model_call() {
    let (_dir, h, mut v) = setup();
    batch(
        &h,
        &mut v,
        (0..4)
            .map(|n| photo(PERSON, &format!("om_pic_{n}")))
            .collect(),
    );
    let t = first(&v);
    assert_eq!(t["status"], "waiting_owner", "{t}");
    assert!(s(&t["reason"]).contains("额度"), "{t}");
    assert!(h.image_reads.lock().unwrap().is_empty());
    assert_eq!(h.count(), 0);
    assert_eq!(h.writes(), 0);
    h.advance(31_000);
    h.push(answer("四张截图都已核对。"));
    call(
        &mut v,
        "tasks.inbox",
        json!({"taskId":t["taskId"],"version":t["informationVersion"],"action":"redraft","note":""}),
    );
    v.agent_tick().unwrap();
    assert_eq!(h.count(), 1, "{}", first(&v));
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
fn more_than_four_group_photos_never_silently_loses_the_first_one() {
    let (_dir, h, mut v) = setup();
    let mut turn = (0..5)
        .map(|i| photo(GROUP, &format!("om_{i}")))
        .collect::<Vec<_>>();
    turn.push(mention(incoming(GROUP, "om_q", "比较所有的截图")));
    batch(&h, &mut v, turn);
    let t = first(&v);
    assert_eq!(t["status"], "waiting_owner", "{t}");
    assert!(s(&t["reason"]).contains("4 张"), "{t}");
    assert!(h.image_reads.lock().unwrap().is_empty());
    assert_eq!(h.count(), 0);
    assert_eq!(h.writes(), 0);
}
