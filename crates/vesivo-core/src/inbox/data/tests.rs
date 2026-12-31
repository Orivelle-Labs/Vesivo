//! Topic page and search coverage using the isolated local inbox fixture.
use super::*;

fn setup(mode: &str) -> (Scratch, Arc<Mock>, Service) {
    let dir = Scratch::new();
    let host = Mock::fixture();
    let mut v = connected(&dir, &host);
    let mut chats = oracle()["directory"].clone();
    chats[1]["chatMode"] = json!(mode);
    if mode == "group" {
        chats[1]["groupMessageType"] = json!("thread");
    }
    *host.directory.lock().unwrap() = page(chats);
    discover(&mut v);
    call(
        &mut v,
        "reading.inbox",
        json!({"confirm":true,"drafts":false,"modelFingerprint":null}),
    );
    let store = v.current_store().unwrap();
    store.select_chat(CHAT, "group", BASE / 1000).unwrap();
    store
        .commit_window(CHAT, (&[], &[]), BASE / 1000, true, &mut json!({}), BASE)
        .unwrap();
    host.advance(60_000);
    (dir, host, v)
}

fn message(id: &str, thread: &str, at: i64, text: &str) -> V {
    merged(peer(id, at), &json!({"threadId":thread,"text":text}))
}

fn save(v: &Service, messages: &[V]) {
    v.current_store()
        .unwrap()
        .commit_window(
            CHAT,
            (messages, &[]),
            v.now() / 1000,
            false,
            &mut json!({}),
            v.now(),
        )
        .unwrap();
}

fn task(v: &Service, id: &str, thread: &str, source: &str, status: &str) {
    v.save_task(&json!({"accountKey":v.active_key().unwrap(),"chatId":CHAT,
        "taskId":id,"businessKey":format!("inbox:{id}"),"threadId":thread,"status":status,
        "source":{"type":"message","messageIds":[source]}}))
        .unwrap();
}

#[test]
fn both_group_modes_page_and_count_threads_without_a_model_or_processing_permission() {
    for mode in ["topic", "group"] {
        let (_dir, h, mut v) = setup(mode);
        let mut messages = (0..40)
            .map(|i| {
                message(
                    &format!("om_{i}"),
                    &format!("omt_{i}"),
                    100 + i,
                    &format!("讨论 {i}"),
                )
            })
            .collect::<Vec<_>>();
        messages[1]["sender"]["id"] = json!("ou_fixture_peer");
        messages[2]["sender"]["id"] = json!("ou_fixture_owner");
        messages[3]["mentionsAll"] = json!(true);
        messages.push(merged(message("om_last","omt_1",200,"@_user_1 看过了吗？"), &json!({
            "rootId":"om_1","parentId":"om_1","mentionOpenIds":["ou_fixture_owner"],"mentionBackfill":true
        })));
        messages.push(peer("om_plain", 201));
        save(&v, &messages);
        task(&v, "needs_check", "omt_1", "om_last", "waiting_owner");
        task(&v, "closed", "omt_2", "om_2", "completed");
        task(&v, "wrong_thread", "omt_5", "om_6", "waiting_owner");
        let before = h.methods.lock().unwrap().len();
        let first = call(&mut v, "data.topics", json!({"chatId":CHAT,"limit":6}));
        assert_eq!(
            first["counts"],
            json!({"all":40,"at":2,"pending":1,"mine":1})
        );
        assert_eq!(first["total"], 40);
        assert_eq!(first["offset"], 0);
        assert_eq!(items(&first["topics"]).len(), 6);
        assert_eq!(first["topics"][1]["threadId"], "omt_39");
        let top = &first["topics"][0];
        assert_eq!(top["threadId"], "omt_1");
        assert_eq!(top["threadTitle"], "讨论 1");
        assert_eq!(top["rootCreatedAtMs"], BASE + 101);
        assert_eq!(top["lastMessageAtMs"], BASE + 200);
        assert_eq!(top["messageCount"], 2);
        assert_eq!(top["snippet"], "@我 看过了吗？");
        assert_eq!(top["pending"], true);
        assert!(!first.to_string().contains("ou_"));
        let target = call(
            &mut v,
            "data.topics",
            json!({"chatId":CHAT,"threadId":"omt_0","limit":6}),
        );
        assert_eq!(target["offset"], 36);
        assert_eq!(target["topics"][3]["threadId"], "omt_0");
        assert_eq!(
            target,
            call(
                &mut v,
                "data.topics",
                json!({"chatId":CHAT,"offset":36,"limit":6})
            )
        );
        for (filter, total, id) in [
            ("at", 2, "omt_1"),
            ("mine", 1, "omt_2"),
            ("pending", 1, "omt_1"),
        ] {
            let page = call(
                &mut v,
                "data.topics",
                json!({"chatId":CHAT,"filter":filter}),
            );
            assert_eq!(page["counts"], first["counts"]);
            assert_eq!(page["total"], total);
            assert_eq!(page["topics"][0]["threadId"], id);
        }
        let contact = call(
            &mut v,
            "data.topics",
            json!({"chatId":CHAT,"query":"合成联系"}),
        );
        assert_eq!(
            contact["counts"],
            json!({"all":1,"at":1,"pending":1,"mine":0})
        );
        assert_eq!(contact["topics"][0]["messageId"], "om_1");
        assert_eq!(contact["topics"][0]["senderName"], "合成联系人");
        assert_eq!(contact["topics"][0]["hitCount"], 1);
        let mention = call(
            &mut v,
            "data.messages",
            json!({"chatId":CHAT,"threadId":"omt_1","query":"@我","limit":1}),
        );
        assert_eq!(mention["hitMessageId"], "om_last");
        assert_eq!(mention["messages"][0]["mentionBackfill"], true);
        assert_eq!(mention["messages"][0]["quote"]["text"], "讨论 1");
        assert_eq!(h.methods.lock().unwrap().len(), before);
    }
}

#[test]
fn rich_topic_labels_and_search_excerpts_are_plain_without_rewriting_messages() {
    let (_dir, h, mut v) = setup("group");
    let name = "网关模型上新和KW限免公告";
    let rich = format!(
        "<b>{name}</b>\n1、正式上线 <strong>Kimi K3.2 Flash</strong>\n2、<font color='red'>限免一周</font>"
    );
    let mut root = message("om_root", "omt_news", 10, "");
    root.as_object_mut().unwrap().remove("text");
    root["msgType"] = json!("post");
    root["richText"] = json!(rich);
    save(&v, &[root]);
    let before = h.methods.lock().unwrap().len();
    let list = call(&mut v, "data.topics", json!({"chatId":CHAT}));
    let row = &list["topics"][0];
    assert_eq!(row["threadTitle"], name);
    assert_eq!(row["snippet"], "1、正式上线 Kimi K3.2 Flash 2、限免一周");

    let reply = format!(
        "<font color=\"#999999\">{}追加<b>结果</b></font>",
        "进度".repeat(90)
    );
    save(
        &v,
        &[merged(
            message("om_reply", "omt_news", 20, &reply),
            &json!({"rootId":"om_root","parentId":"om_root"}),
        )],
    );
    let list = call(&mut v, "data.topics", json!({"chatId":CHAT}));
    let row = &list["topics"][0];
    assert_eq!(row["threadTitle"], name);
    assert_eq!(row["messageId"], "om_reply");
    assert_eq!(row["snippet"], format!("{}…", "进度".repeat(64)));
    for (term, id) in [
        ("网关模型上新", "om_root"),
        ("正式上线 Kimi", "om_root"),
        ("追加结果", "om_reply"),
    ] {
        let query = json!({"chatId":CHAT,"query":term});
        let page = call(&mut v, "data.topics", query.clone());
        let row = &page["topics"][0];
        assert_eq!(row["hitCount"], 1);
        assert_eq!(row["messageId"], id);
        let preview = s(&row["snippet"]);
        assert!(
            preview.contains(term) && !preview.contains('<'),
            "{preview}"
        );
        let thread = merged(query, &json!({"threadId":"omt_news"}));
        let found = call(&mut v, "data.messages", thread);
        assert_eq!(found["hitMessageId"], id);
    }
    let markup = call(
        &mut v,
        "data.topics",
        json!({"chatId":CHAT,"query":"font color"}),
    );
    assert_eq!(markup["total"], 0);
    let spaced = json!({"chatId":CHAT,"query":" 正式上线   Kimi "});
    let page = call(&mut v, "data.topics", spaced.clone());
    assert_eq!(page["topics"][0]["messageId"], "om_root");
    let thread = merged(spaced, &json!({"threadId":"omt_news"}));
    assert_eq!(
        call(&mut v, "data.messages", thread)["hitMessageId"],
        "om_root"
    );
    for params in [
        json!({"chatId":CHAT}),
        json!({"chatId":CHAT,"threadId":"omt_news"}),
    ] {
        let history = call(&mut v, "data.messages", params);
        let rows = items(&history["messages"]);
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|m| m["threadTitle"] == name));
        assert_eq!(rows[0]["text"], reply);
        assert_eq!(rows[1]["richText"], rich);
    }
    assert_eq!(h.methods.lock().unwrap().len(), before);
}

#[test]
fn search_in_a_busy_group_reaches_the_last_directory_page_without_loading_earlier_pages() {
    let (_dir, h, mut v) = setup("topic");
    let store = v.current_store().unwrap();
    // 1,200 topics, 10 messages each. Only the first reply to the oldest
    // topic contains the exact phrase. No topic has been opened yet.
    let template = message("om_template", "omt_template", 1, "周会记录");
    store
        .db
        .execute(
            "WITH RECURSIVE n(i) AS (VALUES(0) UNION ALL SELECT i+1 FROM n WHERE i<11999)
         INSERT INTO messages SELECT ?1, 'om_'||i, ?2, json_set(?3,
             '$.messageId','om_'||i, '$.threadId','omt_'||(i/10),
             '$.rootId','om_'||(i/10*10), '$.createTimeMs',?4+i,
             '$.text',CASE i WHEN 1 THEN '周四上午对齐首发范围' ELSE '周会记录' END),
             ?4+i, 0, 1 FROM n",
            params![store.key, CHAT, template.to_string(), BASE + 1],
        )
        .unwrap();
    let before = h.methods.lock().unwrap().len();
    let result = call(
        &mut v,
        "data.topics",
        json!({"chatId":CHAT,"query":"首发范围","limit":6}),
    );
    assert_eq!(result["total"], 1);
    let row = &result["topics"][0];
    assert_eq!(row["threadId"], "omt_0");
    assert_eq!(row["messageId"], "om_1");
    assert_eq!(row["messageCount"], 10);
    let last = call(
        &mut v,
        "data.topics",
        json!({"chatId":CHAT,"threadId":"omt_0","limit":6}),
    );
    assert_eq!(last["total"], 1200);
    assert_eq!(last["offset"], 1194);
    assert_eq!(last["topics"][5]["threadId"], "omt_0");
    assert_eq!(h.methods.lock().unwrap().len(), before);
}

#[test]
fn search_and_anchors_locate_old_matches_inside_the_thread_not_the_latest_window() {
    let (_dir, _, mut v) = setup("topic");
    let mut rows = vec![message("om_root", "omt_target", 10, "夜间发布 · VesIVO")];
    for i in 1..=95 {
        let text = match i {
            2 => format!("{}夜间发布 vEsivo 后检查", "İ审批🕊".repeat(100)),
            35 => "夜间发布 100%_".to_owned(),
            _ => "普通跟帖".to_owned(),
        };
        let mut m = merged(
            message(&format!("om_reply_{i}"), "omt_target", 10 + i, &text),
            &json!({"rootId":"om_root","parentId":"om_root"}),
        );
        if i == 35 {
            m.as_object_mut().unwrap().remove("text");
            m["msgType"] = json!("post");
            m["richText"] = json!(text);
        }
        rows.push(m);
    }
    rows.push(message(
        "om_latest",
        "omt_latest",
        109,
        "另一条夜间发布消息",
    ));
    save(&v, &rows);
    let page = call(
        &mut v,
        "data.topics",
        json!({"chatId":CHAT,"query":" 夜间发布 "}),
    );
    assert_eq!(page["total"], 2);
    let target = &page["topics"][1];
    assert_eq!(target["messageCount"], 96);
    assert_eq!(target["hitCount"], 3);
    assert_eq!(target["messageId"], "om_reply_35");
    assert_eq!(target["snippet"], "夜间发布 100%_");
    for (index, id, start) in [
        (0, "om_root", 90),
        (1, "om_reply_2", 90),
        (2, "om_reply_35", 60),
    ] {
        let p = json!({"chatId":CHAT,"threadId":"omt_target","query":"夜间发布","hitIndex":index,"limit":30});
        let page = call(&mut v, "data.messages", p);
        assert_eq!(page["total"], 96);
        assert_eq!(page["offset"], start);
        assert_eq!(page["hitCount"], 3);
        assert_eq!(page["hitIndex"], index);
        assert_eq!(page["hitMessageId"], id);
        assert!(
            items(&page["messages"])
                .iter()
                .any(|m| m["messageId"] == id)
        );
        assert!(
            items(&page["messages"])
                .iter()
                .all(|m| m["threadId"] == "omt_target" && m["threadTitle"] == "夜间发布 · VesIVO")
        );
        assert!(!page.to_string().contains("ou_"));
    }
    let page = call(
        &mut v,
        "data.messages",
        json!({"chatId":CHAT,"threadId":"omt_target","query":"夜间发布","limit":30}),
    );
    assert_eq!(page["hitIndex"], 2);
    let anchor = call(
        &mut v,
        "data.messages",
        json!({"chatId":CHAT,"threadId":"omt_target","anchorMessageId":"om_reply_2","limit":30}),
    );
    assert_eq!(anchor["offset"], 90);
    assert!(anchor.get("hitIndex").is_none());
    let case = call(
        &mut v,
        "data.topics",
        json!({"chatId":CHAT,"query":"VESIVO"}),
    );
    assert_eq!(case["topics"][0]["hitCount"], 2);
    let snippet = s(&case["topics"][0]["snippet"]);
    assert!(snippet.starts_with('…') && snippet.contains("vEsivo"));
    assert!(snippet.chars().count() < 140);
    let literal = call(&mut v, "data.topics", json!({"chatId":CHAT,"query":"%_"}));
    assert_eq!(literal["topics"][0]["hitCount"], 1);
}

#[test]
fn deleted_unreadable_and_expired_rows_cannot_leak_through_titles_counts_or_quotes() {
    let (_dir, h, mut v) = setup("group");
    let old = message("om_root", "omt_redacted", 1, "保密：旧话题根");
    let visible = merged(
        message("om_child", "omt_redacted", 60_000, "新跟帖"),
        &json!({
            "parentId":"om_root","rootId":"om_root",
        }),
    );
    let before_grant = message("om_earlier", "omt_denied", 0, "保密：授权之前");
    let recalled = merged(
        message("om_recalled", "omt_redacted", 59_900, "保密：撤回"),
        &json!({"deleted":true}),
    );
    let purged = merged(
        message("om_purged", "omt_redacted", 59_900, "保密：清除"),
        &json!({"bodyDeleted":true,"mentionsAll":true}),
    );
    save(
        &v,
        &[
            old,
            visible,
            before_grant,
            recalled,
            purged,
            peer("om_plain", 5),
        ],
    );
    let store = v.current_store().unwrap();
    for (account, chat, id) in [
        ("other", CHAT, "om_other"),
        (&*store.key, "oc_other", "om_away"),
    ] {
        let mut m = message(id, "omt_redacted", 60_000, "保密：其他会话");
        m["chatId"] = json!(chat);
        store
            .db
            .execute(
                "INSERT INTO messages VALUES (?,?,?,?,?,0,0)",
                params![account, id, chat, m.to_string(), h.now()],
            )
            .unwrap();
    }
    task(&v, "gone", "omt_redacted", "om_purged", "waiting_owner");
    let p = json!({"chatId":CHAT,"query":"保密"});
    let result = v.topic_page(&p).unwrap();
    assert_eq!(result["total"], 1);
    assert_eq!(result["topics"][0]["hitCount"], 1);
    assert_eq!(result["topics"][0]["messageId"], "om_root");
    assert_eq!(result["counts"]["pending"], 0);
    assert_eq!(result["counts"]["at"], 0);
    h.advance(7 * 86_400_000);
    let active = v.topic_page(&json!({"chatId":CHAT})).unwrap();
    assert_eq!(active["total"], 1);
    let topic = &active["topics"][0];
    assert_eq!(topic["messageCount"], 1);
    assert_eq!(topic["threadTitle"], "");
    assert_eq!(topic["snippet"], "新跟帖");
    assert!(topic.get("rootCreatedAtMs").is_none());
    assert_eq!(v.topic_page(&p).unwrap()["total"], 0);
    let view = v
        .message_page(&merged(p, &json!({"threadId":"omt_redacted"})))
        .unwrap();
    assert_eq!(view["hitCount"], 0);
    assert!(view.get("hitMessageId").is_none());
    assert_eq!(view["messages"][0]["quote"]["unavailable"], true);
    assert!(!view.to_string().contains("保密"));
    h.advance(1);
    assert_eq!(v.topic_page(&json!({"chatId":CHAT})).unwrap()["total"], 0);
    v.connection["identityState"] = json!("unverified");
    assert!(v.topic_page(&json!({"chatId":CHAT})).is_err());
}

#[test]
fn local_search_survives_paused_collection_but_not_grant_revocation_or_identity_loss() {
    let (_dir, _, mut v) = setup("topic");
    save(&v, &[message("om_local", "omt_local", 4, "已收录")]);
    let grant = v.global_read().unwrap()["grantId"].clone();
    call(
        &mut v,
        "reading.pause",
        json!({"grantId":grant,"paused":true}),
    );
    let p = json!({"chatId":CHAT,"query":"收录"});
    assert_eq!(call(&mut v, "data.topics", p.clone())["total"], 1);
    assert!(
        v.topic_page(&json!({"chatId":"oc_fixture_person"}))
            .is_err()
    );
    assert!(v.topic_page(&json!({"chatId":"oc_unseen"})).is_err());
    call(&mut v, "reading.revoke", json!({"grantId":grant}));
    assert!(v.topic_page(&p).is_err());
    assert!(
        v.message_page(&merged(p, &json!({"threadId":"omt_local"})))
            .is_err()
    );
}

#[test]
fn invalid_scope_cannot_turn_topic_search_into_unfiltered_history() {
    let (_dir, _, v) = setup("group");
    for bad in [
        json!({"threadId":"omt_a","offset":1}),
        json!({"threadId":"om_root"}),
        json!({"filter":"other"}),
        json!({"query":34}),
        json!({"query":"中".repeat(81)}),
        json!({"query":"a\nb"}),
        json!({"limit":0}),
        json!({"offset":-1}),
    ] {
        assert!(
            v.topic_page(&merged(json!({"chatId":CHAT}), &bad)).is_err(),
            "{bad}"
        );
    }
    for bad in [
        json!({"query":"正文"}),
        json!({"anchorMessageId":"om_root"}),
        json!({"threadId":"omt_a","query":" "}),
        json!({"threadId":"omt_a","query":"正文","offset":0}),
        json!({"threadId":"omt_a","query":"正文","anchorMessageId":"om_root"}),
        json!({"threadId":"omt_a","query":"正文","hitIndex":-1}),
        json!({"threadId":"omt_a","hitIndex":0}),
        json!({"threadId":"omt_a","anchorMessageId":"oc_other"}),
        json!({"threadId":"omt_a","query":"正文","summary":{}}),
    ] {
        assert!(
            v.message_page(&merged(json!({"chatId":CHAT}), &bad))
                .is_err(),
            "{bad}"
        );
    }
}

#[test]
fn manual_range_and_equal_timestamps_preserve_the_regular_chats_aliases_and_order() {
    let dir = Scratch::new();
    let h = Mock::fixture();
    let mut v = connected(&dir, &h);
    let _grant = manual(&mut v);
    let from = n(&oracle()["grant"]["earliestReadSec"]);
    let at = from * 1000;
    let mut plain = peer("om_0", at - BASE);
    plain["sender"]["id"] = json!("ou_first_unlabelled");
    let earlier = message("om_1", "omt_same", at - BASE - 1, "授权前的历史");
    let root = message("om_2", "omt_same", at - BASE, "标题\n分行");
    let child = merged(
        message("om_3", "omt_same", at - BASE, "标题在这里"),
        &json!({
            "rootId":"om_2","parentId":"om_2","mentionEnabledAtMs":at,"mentionBackfill":true
        }),
    );
    let store = v.current_store().unwrap();
    store.select_chat(CHAT, "group", from).unwrap();
    store
        .commit_window(
            CHAT,
            (&[plain, earlier, child, root], &[]),
            BASE / 1000,
            true,
            &mut json!({}),
            h.now(),
        )
        .unwrap();
    let page = call(
        &mut v,
        "data.topics",
        json!({"chatId":CHAT,"query":"标题 分行"}),
    );
    assert_eq!(page["topics"][0]["messageCount"], 2);
    assert_eq!(page["topics"][0]["threadTitle"], "标题 分行");
    assert_eq!(page["topics"][0]["senderName"], "群成员 2");
    assert_eq!(page["topics"][0]["messageId"], "om_2");
    let find = |index| json!({"chatId":CHAT,"threadId":"omt_same","query":"群成员 2","hitIndex":index,"limit":1});
    for (index, offset, id) in [(0, 1, "om_3"), (1, 0, "om_2")] {
        let page = call(&mut v, "data.messages", find(index));
        assert_eq!(page["offset"], offset);
        assert_eq!(page["hitMessageId"], id);
        assert_eq!(page["messages"][0]["messageId"], id);
        assert_eq!(page["messages"][0]["senderName"], "群成员 2");
        assert!(!page.to_string().contains("mentionEnabledAtMs"));
    }
    h.advance(n(&oracle()["grant"]["expiresAtMs"]) - BASE);
    assert!(v.topic_page(&json!({"chatId":CHAT})).is_err());
    assert!(v.message_page(&find(0)).is_err());
}
