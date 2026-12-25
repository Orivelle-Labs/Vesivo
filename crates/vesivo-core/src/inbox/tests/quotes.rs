use super::*;

fn child(id: &str, parent: &str, at: i64) -> V {
    merged(peer(id, at), &json!({"parentId":parent,"rootId":"om_root"}))
}
fn history(v: &mut Service) -> V {
    call(v, "data.messages", json!({"chatId":CHAT,"limit":1}))
}

#[test]
fn local_parent_across_pages_is_rendered_without_a_lookup_or_exposing_private_fields() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let mut v = connected(&root, &h);
    let g = manual(&mut v);
    let parent = merged(
        card("om_parent", -3000),
        &json!({"richText":"**工单状态** @_user_1",
        "mentionRefs":[{"key":"@_user_1","name":"小李","openId":"ou_friend"}],
        "imageKeys":["img_never"],"cloudLinks":["private-link"]}),
    );
    h.push(page(json!([
        child("om_child", "om_parent", -500),
        peer("om_root", -4000),
        parent
    ])));
    assert_eq!(run(&mut v, &g)["ok"], true);
    let rows = history(&mut v);
    assert_eq!(rows["total"], 3);
    let quote = &rows["messages"][0]["quote"];
    assert_eq!(quote["text"], "**工单状态** @小李");
    assert!(s(&quote["senderName"]).starts_with("群成员"));
    for forbidden in [
        "ou_",
        "img_never",
        "private-link",
        "om_parent",
        "mentionRefs",
    ] {
        assert!(!quote.to_string().contains(forbidden));
    }
    assert!(h.calls("getMessage").is_empty());
    assert!(
        v.message_views(CHAT, Some(&json!(["om_child"])), 0, 1)
            .unwrap()["messages"][0]["quote"]
            .is_null()
    );
    h.advance(1000);
    h.push(page(json!([merged(parent, &json!({"deleted":true}))])));
    assert_eq!(run(&mut v, &g)["ok"], true);
    let after = history(&mut v);
    assert_eq!(after["messages"][0]["quote"]["deleted"], true);
    assert!(!after.to_string().contains("工单状态"));
}

#[test]
fn direct_fetch_is_deduplicated_charged_and_never_replayed_as_a_new_event() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let mut v = connected(&root, &h);
    discover(&mut v);
    let g = call(
        &mut v,
        "reading.inbox",
        json!({"confirm":true,"drafts":false,"modelFingerprint":null}),
    )["readGrants"][0]["grantId"]
        .clone();
    h.advance(31000);
    let pair = json!([
        child("om_first", "om_parent", 1900),
        child("om_second", "om_parent", 2300)
    ]);
    h.push(page(pair.clone()));
    let parent = merged(
        child("om_parent", "om_ancestor", 1000),
        &json!({"text":"补取的原问题","cloudLinks":["secret"]}),
    );
    h.reads
        .lock()
        .unwrap()
        .push_back(ok(json!({"message":parent})));
    assert_eq!(run(&mut v, s(&g))["ok"], true);
    let snap = v.snapshot().unwrap();
    assert_eq!(
        snap["readGrants"][0]["usage"]
            .as_array()
            .unwrap()
            .iter()
            .find(|u| u["chatId"] == CHAT)
            .unwrap()["requestsUsed"],
        2
    );
    assert_eq!(snap["data"]["messageCount"], 2);
    assert_eq!(snap["data"]["bodyCount"], 3);
    assert_eq!(
        items(&snap["chats"])
            .iter()
            .find(|c| c["chatId"] == CHAT)
            .unwrap()["activity"]["unreadCount"],
        2
    );
    assert_eq!(v.list_messages(CHAT, None).unwrap().len(), 2);
    assert_eq!(
        history(&mut v)["messages"][0]["quote"]["text"],
        "补取的原问题"
    );
    h.advance(31000);
    h.push(page(pair));
    assert_eq!(run(&mut v, s(&g))["ok"], true);
    assert_eq!(h.calls("getMessage"), [json!({"messageId":"om_parent"})]);
    let raw: String = v
        .current_store()
        .unwrap()
        .db
        .query_row("SELECT message_json FROM message_quotes", [], |r| r.get(0))
        .unwrap();
    assert!(!raw.contains("secret") && !raw.contains("om_ancestor"));
    call(&mut v, "data.deleteBodies", json!({}));
    assert_eq!(v.data_counts().unwrap()["bodyCount"], 0);
    let store = v.current_store().unwrap();
    let cleared: String = store
        .db
        .query_row("SELECT message_json FROM message_quotes", [], |r| r.get(0))
        .unwrap();
    assert_eq!(
        parse(&cleared).unwrap(),
        json!({
            "messageId":"om_parent","chatId":CHAT,"createTimeMs":BASE+1000,"msgType":"text",
            "sender":{"id":"ou_other","type":"user"},"bodyDeleted":true
        })
    );
    assert_eq!(
        store
            .db
            .query_row("SELECT count(*) FROM message_quotes", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        1
    );
    assert!(history(&mut v)["messages"][0]["quote"].is_null());
}

#[test]
fn lookup_failures_and_bad_or_out_of_scope_results_do_not_block_the_child_or_leak_bodies() {
    for bad in [
        json!({"ok":false,"kind":"permission"}),
        json!({"ok":false,"kind":"network"}),
        ok(json!({"message":peer("om_other",-3000)})),
        ok(json!({"message":merged(peer("om_parent",-3000), &json!({"chatId":"oc_other"}))})),
        ok(json!({"message":peer("om_parent",-61000)})),
        ok(json!({"message":peer("om_parent",0)})),
        merged(
            ok(json!({"message":peer("om_parent",-3000)})),
            &json!({"identity":"bot"}),
        ),
    ] {
        let root = Scratch::new();
        let h = Mock::fixture();
        let mut v = connected(&root, &h);
        let g = manual(&mut v);
        h.push(page(json!([child("om_child", "om_parent", -1000)])));
        h.reads.lock().unwrap().push_back(bad);
        assert_eq!(run(&mut v, &g)["ok"], true);
        assert_eq!(
            history(&mut v)["messages"][0]["quote"],
            json!({"unavailable":true,"canRestore":true})
        );
        assert_eq!(h.calls("getMessage").len(), 1);
        assert_eq!(
            v.current_store()
                .unwrap()
                .db
                .query_row("SELECT count(*) FROM message_quotes", [], |r| r
                    .get::<_, i64>(0))
                .unwrap(),
            0
        );
    }
}

#[test]
fn cached_agent_reply_keeps_its_attribution_without_exposing_a_second_edge() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let mut v = connected(&root, &h);
    let g = manual(&mut v);
    let store = v.current_store().unwrap();
    store.select_chat(CHAT, "group", BASE / 1000 - 60).unwrap();
    let op = store
        .prepare_send(&send_op(store, "quote"), &h.id(), BASE)
        .unwrap();
    store.claim_send(&op, BASE).unwrap();
    let accepted = store
        .finish_send(&op, "accepted", Some("om_echo"), &V::Null, BASE)
        .unwrap();
    store
        .finish_send(&accepted, "verified", None, &V::Null, BASE)
        .unwrap();
    let echo = merged(
        child("om_echo", "om_parent", -3000),
        &json!({"sender":{"type":"user","id":store.owner},"text":op["text"]}),
    );
    assert_eq!(store.classify(&echo).unwrap(), "agent_echo");
    h.push(page(json!([child("om_child", "om_echo", -1000)])));
    h.reads
        .lock()
        .unwrap()
        .push_back(ok(json!({"message":echo})));
    assert_eq!(run(&mut v, &g)["ok"], true);
    assert_eq!(
        history(&mut v)["messages"][0]["quote"]["source"],
        "agent_echo"
    );
    let mut rows = v.list_messages(CHAT, None).unwrap();
    v.include_cached_quotes(CHAT, &mut rows, &json!(["om_child"]))
        .unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1]["source"], "agent_echo");
    assert_eq!(rows[1]["eligibleForReply"], false);
    assert!(!rows[1].to_string().contains("om_parent"));
}

#[test]
fn recall_wins_across_duplicate_pages_in_both_orders_and_drops_the_body() {
    for recall_first in [false, true] {
        let root = Scratch::new();
        let h = Mock::fixture();
        let mut v = connected(&root, &h);
        let g = manual(&mut v);
        let original = peer("om_parent", -3000);
        let recalled = merged(
            original.clone(),
            &json!({"deleted":true, "richText":"撤回原文",
            "imageKeys":["img_hidden"],"cloudLinks":["private"],"mentionRefs":[{"name":"小蓝"}]}),
        );
        let (first, last) = if recall_first {
            (recalled, original)
        } else {
            (original, recalled)
        };
        h.push(ok(
            json!({"items":[first],"hasMore":true,"nextPageToken":"late"}),
        ));
        h.push(page(json!([last, child("om_child", "om_parent", -1000)])));
        assert_eq!(run(&mut v, &g)["ok"], true);
        let quote = &history(&mut v)["messages"][0]["quote"];
        assert_eq!(quote["deleted"], true);
        assert!(quote["text"].is_null());
        let parent = v
            .current_store()
            .unwrap()
            .stored_message(CHAT, "om_parent")
            .unwrap()
            .unwrap();
        for key in ["text", "richText", "mentionRefs", "cloudLinks", "imageKeys"] {
            assert!(parent.get(key).is_none(), "{key}");
        }
        assert!(h.calls("getMessage").is_empty());
    }
}

#[test]
fn recalled_quote_cannot_be_revived_by_new_replies_or_late_pages() {
    check_removed_quote(false);
}

#[test]
fn cleared_quote_cannot_be_refetched_by_new_replies_or_revived_by_late_pages() {
    check_removed_quote(true);
}

fn check_removed_quote(manual_delete: bool) {
    let root = Scratch::new();
    let h = Mock::fixture();
    let mut v = connected(&root, &h);
    let grant = manual(&mut v);
    let original = merged(
        child("om_late", "om_older", -800),
        &json!({
            "text":"不再显示的原文","richText":"删除富文本","mentionRefs":[{"name":"名字"}],
            "imageKeys":["private-image"],"cloudLinks":["private-link"]
        }),
    );
    let first = if manual_delete {
        original.clone()
    } else {
        merged(original.clone(), &json!({"deleted":true}))
    };
    let flag = if manual_delete {
        "bodyDeleted"
    } else {
        "deleted"
    };
    h.push(page(json!([child("om_first", "om_late", -300)])));
    h.reads
        .lock()
        .unwrap()
        .push_back(ok(json!({"message":first})));
    assert_eq!(run(&mut v, &grant)["ok"], true);
    assert_eq!(h.calls("getMessage"), [json!({"messageId":"om_late"})]);
    if manual_delete {
        call(&mut v, "data.deleteBodies", json!({}));
        call(&mut v, "runtime.pause", json!({"paused":false}));
    }
    h.advance(1000);
    h.push(page(json!([child("om_new", "om_late", 500)])));
    h.reads
        .lock()
        .unwrap()
        .push_back(ok(json!({"message":original})));
    assert_eq!(run(&mut v, &grant)["ok"], true);
    assert_eq!(h.calls("getMessage").len(), 1);
    assert_eq!(history(&mut v)["messages"][0]["quote"][flag], true);
    h.advance(1000);
    h.push(page(json!([original])));
    assert_eq!(run(&mut v, &grant)["ok"], true);
    let m = v
        .current_store()
        .unwrap()
        .stored_message(CHAT, "om_late")
        .unwrap()
        .unwrap();
    assert_eq!(m[flag], true);
    assert!(
        !v.current_store()
            .unwrap()
            .db
            .exists(
                "SELECT 1 FROM message_quotes WHERE message_id='om_late'",
                []
            )
            .unwrap()
    );
    assert_eq!(history(&mut v)["messages"][0]["quote"][flag], true);
    for field in [
        "text",
        "richText",
        "mentionRefs",
        "parentId",
        "imageKeys",
        "cloudLinks",
    ] {
        assert!(m.get(field).is_none(), "{field}");
    }
    assert_eq!(h.calls("getMessage").len(), 1);
    assert_eq!(v.chats().unwrap()[0]["activity"]["unreadCount"], 1);
}

#[test]
fn a_live_quote_can_enter_history_and_resolve_its_own_direct_parent() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let mut v = connected(&root, &h);
    let grant = manual(&mut v);
    let parent = child("om_late", "om_earlier", -800);
    h.push(page(json!([child("om_first", "om_late", -100)])));
    h.reads
        .lock()
        .unwrap()
        .push_back(ok(json!({"message":parent})));
    assert_eq!(run(&mut v, &grant)["ok"], true);
    assert_eq!(h.calls("getMessage"), [json!({"messageId":"om_late"})]);
    h.advance(1000);
    h.push(page(json!([parent])));
    h.reads
        .lock()
        .unwrap()
        .push_back(ok(json!({"message":peer("om_earlier",-1200)})));
    assert_eq!(run(&mut v, &grant)["ok"], true);
    assert_eq!(
        h.calls("getMessage"),
        [
            json!({"messageId":"om_late"}),
            json!({"messageId":"om_earlier"})
        ]
    );
    let page = call(&mut v, "data.messages", json!({"chatId":CHAT,"limit":2}));
    assert_eq!(page["total"], 2);
    assert_eq!(page["messages"][1]["quote"]["text"], "隔离测试");
    assert_eq!(v.chats().unwrap()[0]["activity"]["unreadCount"], 1);
}

#[test]
fn recall_in_an_expired_overlap_also_erases_a_retained_cached_quote() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let mut v = connected(&root, &h);
    let grant = manual(&mut v);
    let parent = peer("om_parent", -1000);
    h.push(page(json!([child("om_child", "om_parent", -100)])));
    h.reads
        .lock()
        .unwrap()
        .push_back(ok(json!({"message":parent})));
    assert_eq!(run(&mut v, &grant)["ok"], true);
    let store = v.current_store().unwrap();
    let later = BASE + 8 * 86_400_000;
    let recalled = merged(parent, &json!({"deleted":true}));
    let inserted = store
        .commit_window(
            CHAT,
            (&[recalled], &[]),
            later / 1000,
            false,
            &mut json!({}),
            later,
        )
        .unwrap();
    assert!(inserted.is_empty());
    let quote = &history(&mut v)["messages"][0]["quote"];
    assert_eq!(quote["deleted"], true);
    assert!(quote.get("text").is_none());
}

#[test]
fn legacy_resolved_mention_repairs_only_the_missing_quote() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let mut v = connected(&root, &h);
    discover(&mut v);
    let params = merged(
        oracle()["grant"].clone(),
        &json!({"maxRequestsPerWindow":1}),
    );
    let g = call(&mut v, "reading.grant", params)["readGrants"][0]["grantId"].clone();
    let reply = merged(
        child("om_legacy", "om_parent", -1000),
        &json!({"text":"@_user_1 你看一下","mentionOpenIds":["ou_fixture_owner"]}),
    );
    h.push(page(json!([reply])));
    assert_eq!(run(&mut v, s(&g))["ok"], true);
    let row = &history(&mut v)["messages"][0];
    assert_eq!(row["text"], "@我 你看一下");
    assert!(row["canRestore"].is_null());
    assert_eq!(row["quote"]["canRestore"], true);
    let target = json!({"grantId":g,"chatId":CHAT,"restoreMessageId":"om_legacy"});
    h.advance(1000);
    h.reads
        .lock()
        .unwrap()
        .push_back(ok(json!({"message":peer("om_parent",-3000)})));
    let result = request(&mut v, "reading.run", target.clone());
    assert_eq!(h.calls("getMessage"), [json!({"messageId":"om_parent"})]);
    assert_eq!(result["ok"], true);
    assert_eq!(history(&mut v)["messages"][0]["quote"]["text"], "隔离测试");
    h.advance(1000);
    assert_eq!(
        request(&mut v, "reading.run", target)["error"]["kind"],
        "permission"
    );
    assert_eq!(h.calls("getMessage").len(), 1);
}

#[test]
fn exhausted_page_budget_leaves_manual_repair_bound_to_the_original_child_only() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let mut v = connected(&root, &h);
    discover(&mut v);
    let params = merged(
        oracle()["grant"].clone(),
        &json!({"maxRequestsPerWindow":1}),
    );
    let g = call(&mut v, "reading.grant", params)["readGrants"][0]["grantId"].clone();
    h.push(page(json!([child("om_child", "om_parent", -1000)])));
    assert_eq!(run(&mut v, s(&g))["ok"], true);
    assert_eq!(history(&mut v)["messages"][0]["quote"]["canRestore"], true);
    let before = v.current_store().unwrap().chat(CHAT).unwrap();
    let target = |id: &str| json!({"grantId":g,"chatId":CHAT,"restoreMessageId":id});
    h.advance(1000);
    assert_eq!(
        request(&mut v, "reading.run", target("om_parent"))["error"]["kind"],
        "permission"
    );
    assert!(h.calls("getMessage").is_empty());
    h.reads
        .lock()
        .unwrap()
        .push_back(ok(json!({"message":peer("om_parent",-3000)})));
    call(&mut v, "reading.run", target("om_child"));
    assert_eq!(history(&mut v)["messages"][0]["quote"]["text"], "隔离测试");
    assert_eq!(v.current_store().unwrap().chat(CHAT).unwrap(), before);
    h.advance(1000);
    assert_eq!(
        request(&mut v, "reading.run", target("om_child"))["error"]["kind"],
        "permission"
    );
    assert_eq!(h.calls("getMessage"), [json!({"messageId":"om_parent"})]);
    h.push(page(json!([merged(
        peer("om_parent", -3000),
        &json!({"deleted":true})
    )])));
    assert_eq!(run(&mut v, s(&g))["ok"], true);
    let q = &history(&mut v)["messages"][0]["quote"];
    assert_eq!(q["deleted"], true);
    assert!(q["text"].is_null());
}
