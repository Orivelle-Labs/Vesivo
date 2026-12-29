use super::*;

pub(super) fn setup(root: &Scratch, h: &Arc<Mock>, mode: &str) -> (Service, String) {
    let mut v = connected(root, h);
    let mut group = oracle()["directory"][1].clone();
    group["chatMode"] = json!(mode);
    if mode == "group" {
        group["groupMessageType"] = json!("thread");
    }
    *h.directory.lock().unwrap() = page(json!([group]));
    let chat = discover(&mut v)["items"][0].clone();
    assert!(yes(&chat["selectable"]) && yes(&chat["selected"]));
    assert!(crate::topic::required(&chat));
    assert_eq!(h.calls("groupMuteStatus")[0]["chatIds"], json!([CHAT]));
    let id = automatic(&mut v);
    h.advance(31_000);
    (v, id)
}

fn automatic(v: &mut Service) -> String {
    s(&call(
        v,
        "reading.inbox",
        json!({"confirm":true,"drafts":false,"modelFingerprint":null}),
    )["readGrants"][0]["grantId"])
    .to_owned()
}

fn topic(id: &str, thread: &str, delta: i64) -> V {
    merged(peer(id, delta), &json!({"threadId":thread}))
}

fn reply(id: &str, thread: &str, parent: &str, delta: i64) -> V {
    merged(
        topic(id, thread, delta),
        &json!({"parentId":parent,"rootId":parent}),
    )
}

fn more(rows: V, token: &str) -> V {
    ok(json!({"items":rows,"hasMore":true,"nextPageToken":token}))
}

#[test]
fn group_detail_is_lazy_cached_and_optional_for_thread_isolation() {
    for available in [true, false] {
        let root = Scratch::new();
        let h = Mock::fixture();
        let mut v = connected(&root, &h);
        *h.directory.lock().unwrap() = page(json!([oracle()["directory"][1]]));
        if available {
            *h.group_detail.lock().unwrap() =
                ok(json!({"chatId":CHAT,"groupMessageType":"thread"}));
        }
        assert!(discover(&mut v)["items"][0]["groupMessageType"].is_null());
        let g = automatic(&mut v);
        h.advance(31_000);
        h.push(page(json!([peer("om_plain", 1_000)])));
        v.read_window(&g, CHAT).unwrap();
        assert!(h.calls("groupMessageType").is_empty());
        assert!(v.snapshot().unwrap()["chats"][0]["hasTopics"].is_null());
        h.advance(31_000);
        h.push(page(json!([topic("om_a", "omt_a", 40_000)])));
        h.push(page(json!([reply("om_child", "omt_a", "om_a", 41_000)])));
        v.read_window(&g, CHAT).unwrap();
        assert_eq!(v.list_messages(CHAT, None).unwrap().len(), 3);
        assert_eq!(h.calls("groupMessageType"), vec![json!({"chatId":CHAT})]);
        assert_eq!(v.grants().unwrap()[0]["usage"][0]["requestsUsed"], 4);
        assert_eq!(
            crate::topic::required(&discover(&mut v)["items"][0]),
            available
        );
        h.advance(31_000);
        h.push(page(json!([])));
        h.push(page(json!([reply("om_again", "omt_a", "om_a", 70_000)])));
        v.read_window(&g, CHAT).unwrap();
        assert_eq!(h.calls("groupMessageType").len(), 1);
        let rows = v.list_messages(CHAT, None).unwrap();
        assert_eq!(rows.iter().filter(|m| m["threadId"] == "omt_a").count(), 3);
        if !available {
            assert_eq!(v.snapshot().unwrap()["chats"][0]["hasTopics"], true);
            call(&mut v, "reading.revoke", json!({"grantId":g}));
            assert!(v.snapshot().unwrap()["chats"][0]["hasTopics"].is_null());
        }
    }
}

#[test]
fn busy_groups_can_resolve_their_mode_without_starving_unvisited_threads() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let mut v = connected(&root, &h);
    *h.directory.lock().unwrap() = page(json!([oracle()["directory"][1]]));
    *h.group_detail.lock().unwrap() = ok(json!({"chatId":CHAT,"groupMessageType":"thread"}));
    discover(&mut v);
    let g = automatic(&mut v);
    h.advance(31_000);
    h.push(page(json!([
        topic("om_a", "omt_a", 1000),
        topic("om_b", "omt_b", 2000),
        topic("om_c", "omt_c", 3000)
    ])));
    h.push(page(json!([])));
    h.push(page(json!([])));
    v.read_window(&g, CHAT).unwrap();
    assert!(crate::topic::required(&v.chats().unwrap()[0]));
    assert_eq!(h.calls("listMessages").len(), 3);
    assert_eq!(h.calls("groupMessageType").len(), 1);
    h.advance(31_000);
    h.push(page(json!([])));
    h.push(page(json!([reply("om_child", "omt_c", "om_c", 4000)])));
    h.push(page(json!([])));
    h.push(page(json!([])));
    v.read_window(&g, CHAT).unwrap();
    assert_eq!(h.calls("listMessages")[4]["threadId"], "omt_c");
    assert_eq!(v.list_messages(CHAT, None).unwrap().len(), 4);
    assert_eq!(v.grants().unwrap()[0]["usage"][0]["requestsUsed"], 8);
}

#[test]
fn both_group_modes_read_replies_once_and_revisit_old_topics_without_replaying_history() {
    for mode in ["topic", "group"] {
        let root = Scratch::new();
        let h = Mock::fixture();
        let (mut v, g) = setup(&root, &h, mode);
        let a = topic("om_a", "omt_a", 2_000);
        let b = topic("om_b", "omt_b", 3_000);
        h.push(page(json!([a, b])));
        h.push(page(json!([
            reply("om_future", "omt_a", "om_a", 40_000),
            reply("om_first", "omt_a", "om_a", 5_000),
            a,
            topic("om_before", "omt_a", 0)
        ])));
        h.push(page(json!([reply("om_second", "omt_b", "om_b", 6_000)])));
        v.read_window(&g, CHAT).unwrap();
        let calls = h.calls("listMessages");
        assert_eq!(calls.len(), 3);
        for (i, id) in [(1, "omt_a"), (2, "omt_b")] {
            assert_eq!(calls[i], json!({"chatId":CHAT,"threadId":id,"pageSize":50}));
        }
        assert_eq!(v.list_messages(CHAT, None).unwrap().len(), 4);
        assert_eq!(v.chats().unwrap()[0]["activity"]["unreadCount"], 4);
        assert!(h.calls("getMessage").is_empty());
        drop(v);
        let mut v = Service::open(&root.0, h.clone()).unwrap();
        call(&mut v, "runtime.startup", json!({}));
        v.tick().unwrap();
        h.advance(31_000);
        h.push(page(json!([])));
        h.push(more(
            json!([reply("om_future", "omt_a", "om_a", 40_000)]),
            "older",
        ));
        // A complete page preceding the per-thread bound ends a descending scan.
        h.push(more(json!([a]), "unneeded"));
        h.push(page(json!([b])));
        v.read_window(&g, CHAT).unwrap();
        let calls = h.calls("listMessages");
        assert_eq!(calls[3]["startTimeSec"], BASE / 1000 + 29);
        assert_eq!(calls[4]["threadId"], "omt_a");
        assert_eq!(calls[5]["pageToken"], "older");
        assert_eq!(calls[6]["threadId"], "omt_b");
        assert_eq!(v.chats().unwrap()[0]["activity"]["unreadCount"], 5);
        assert_eq!(v.list_messages(CHAT, None).unwrap().len(), 5);
        assert_eq!(v.grants().unwrap()[0]["usage"][0]["requestsUsed"], 7);
    }
}

#[test]
fn thread_pagination_resumes_only_its_own_token_and_commits_the_complete_window() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let (mut v, g) = setup(&root, &h, "topic");
    h.push(more(json!([topic("om_root", "omt_a", 1_000)]), "shared"));
    h.push(page(json!([])));
    h.push(more(
        json!([reply("om_last", "omt_a", "om_root", 6_000)]),
        "shared",
    ));
    h.push(more(
        json!([reply("om_prior", "omt_a", "om_root", 5_000)]),
        "next",
    ));
    v.read_window(&g, CHAT).unwrap();
    assert!(v.list_messages(CHAT, None).unwrap().is_empty());
    assert_eq!(v.inbox.monitor.pending.len(), 1);
    assert!(!v.snapshot().unwrap().to_string().contains("om_last"));
    h.advance(31_000);
    h.push(page(json!([reply(
        "om_earliest",
        "omt_a",
        "om_root",
        4_000
    )])));
    v.read_window(&g, CHAT).unwrap();
    assert_eq!(
        h.calls("listMessages")[4],
        json!({"chatId":CHAT,"threadId":"omt_a","pageSize":50,"pageToken":"next"})
    );
    assert_eq!(v.list_messages(CHAT, None).unwrap().len(), 4);
    assert_eq!(
        v.current_store().unwrap().chat(CHAT).unwrap().unwrap()["checkpointSec"],
        BASE / 1000 + 31
    );
}

#[test]
fn mixed_threads_repeated_tokens_and_wrong_chat_never_commit_a_partial_window() {
    for bad in [
        json!({"ok":false,"kind":"business","code":230073}),
        page(json!([topic("om_wrong", "omt_b", 2_000)])),
        page(json!([peer("om_untagged", 2_000)])),
        page(json!([merged(
            topic("om_other", "omt_a", 2_000),
            &json!({"chatId":"oc_other"})
        )])),
        more(json!([]), "repeat"),
        merged(page(json!([])), &json!({"identity":"bot"})),
    ] {
        let root = Scratch::new();
        let h = Mock::fixture();
        let (mut v, g) = setup(&root, &h, "group");
        h.push(page(json!([topic("om_root", "omt_a", 1_000)])));
        h.push(more(
            json!([reply("om_ok", "omt_a", "om_root", 3_000)]),
            "repeat",
        ));
        let expected = if bad["code"] == 230073 {
            "permission"
        } else {
            "protocol"
        };
        h.push(bad);
        assert_eq!(v.read_window(&g, CHAT).unwrap_err().kind, expected);
        assert!(v.inbox.monitor.pending.is_empty());
        assert!(v.list_messages(CHAT, None).unwrap().is_empty());
        assert_eq!(
            v.current_store().unwrap().chat(CHAT).unwrap().unwrap()["checkpointSec"],
            BASE / 1000
        );
    }
}

#[test]
fn a_renewed_grant_can_find_new_replies_but_never_imports_preconsent_text() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let (mut v, g) = setup(&root, &h, "topic");
    h.push(page(json!([topic("om_root", "omt_a", 1_000)])));
    h.push(page(json!([])));
    v.read_window(&g, CHAT).unwrap();
    call(&mut v, "reading.revoke", json!({"grantId":g}));
    assert_eq!(v.read_window(&g, CHAT).unwrap_err().kind, "permission");
    h.advance(31_000);
    let g = automatic(&mut v);
    h.advance(31_000);
    h.push(page(json!([])));
    h.push(page(json!([
        reply("om_allowed", "omt_a", "om_root", 63_000),
        reply("om_at_consent", "omt_a", "om_root", 62_000),
        reply("om_forbidden", "omt_a", "om_root", 50_000)
    ])));
    v.read_window(&g, CHAT).unwrap();
    let rows = v.list_messages(CHAT, None).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1]["messageId"], "om_allowed");
    assert_eq!(h.calls("listMessages").len(), 4);
}

#[test]
fn old_and_new_threads_rotate_inside_the_existing_budget() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let (mut v, g) = setup(&root, &h, "topic");
    h.push(page(json!(
        (0..5)
            .map(|i| topic(&format!("om_{i}"), &format!("omt_{i}"), 100 + i))
            .collect::<Vec<_>>()
    )));
    for _ in 0..3 {
        h.push(page(json!([])));
    }
    v.read_window(&g, CHAT).unwrap();
    assert_eq!(h.calls("listMessages").len(), 4);
    assert_eq!(v.list_messages(CHAT, None).unwrap().len(), 5);
    h.advance(31_000);
    h.push(page(json!([])));
    h.push(page(json!([reply("om_new", "omt_3", "om_3", 6_000)])));
    h.push(page(json!([])));
    h.push(page(json!([])));
    v.read_window(&g, CHAT).unwrap();
    let reads = h.calls("listMessages");
    assert_eq!(reads[5]["threadId"], "omt_3");
    assert_eq!(reads[6]["threadId"], "omt_4");
    assert_eq!(v.list_messages(CHAT, None).unwrap().len(), 6);
    h.advance(8 * 86_400_000);
    h.push(page(json!([])));
    v.read_window(&g, CHAT).unwrap();
    assert_eq!(h.calls("listMessages").len(), 9);
}

#[test]
fn cross_thread_quotes_cannot_enter_local_previews_cached_context_or_feedback() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let (mut v, g) = setup(&root, &h, "topic");
    h.push(page(json!([
        topic("om_a", "omt_a", 500),
        topic("om_b", "omt_b", 600)
    ])));
    h.push(page(json!([
        reply("om_local", "omt_a", "om_b", 2_000),
        reply("om_cache", "omt_a", "om_missing", 1_000)
    ])));
    h.push(page(json!([])));
    h.reads
        .lock()
        .unwrap()
        .push_back(ok(json!({"message":topic("om_missing","omt_b",800)})));
    v.read_window(&g, CHAT).unwrap();
    let messages = call(&mut v, "data.messages", json!({"chatId":CHAT}));
    for m in &items(&messages["messages"])[..2] {
        assert_eq!(m["quote"]["unavailable"], true);
        assert!(m["quote"]["text"].is_null());
    }
    assert!(
        !v.current_store()
            .unwrap()
            .known_message("om_missing")
            .unwrap()
    );
    assert!(
        v.local_replies(CHAT, &json!(["om_b"]), h.now())
            .unwrap()
            .is_empty()
    );
}

#[test]
fn invisible_threads_do_not_block_the_group_or_skip_their_unread_replies() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let (mut v, g) = setup(&root, &h, "topic");
    h.push(page(json!(
        (0..5)
            .map(|i| topic(&format!("om_{i}"), &format!("omt_{i}"), 100 + i))
            .collect::<Vec<_>>()
    )));
    h.push(json!({"ok":false,"kind":"business","code":230073}));
    h.push(json!({"ok":false,"kind":"permission","code":"230073"}));
    h.push(json!({"ok":false,"kind":"business","code":230073}));
    v.read_window(&g, CHAT).unwrap();
    assert_eq!(v.list_messages(CHAT, None).unwrap().len(), 5);
    h.advance(31_000);
    // A replay of a hidden root is not a reason to consume a slot again.
    h.push(page(json!([topic("om_1", "omt_1", 101)])));
    h.push(page(json!([reply("om_now", "omt_3", "om_3", 32_000)])));
    h.push(page(json!([])));
    v.read_window(&g, CHAT).unwrap();
    let reads = h.calls("listMessages");
    assert_eq!(reads.len(), 7);
    assert_eq!(reads[5]["threadId"], "omt_3");
    assert_eq!(reads[6]["threadId"], "omt_4");
    h.advance(300_000);
    h.push(page(json!([])));
    // This reply predates the refusal. The visibility check must not have
    // advanced the topic's watermark past the unseen text.
    h.push(page(json!([reply("om_then", "omt_0", "om_0", 2_000)])));
    h.push(page(json!([])));
    h.push(page(json!([])));
    v.read_window(&g, CHAT).unwrap();
    assert_eq!(h.calls("listMessages")[8]["threadId"], "omt_0");
    assert_eq!(v.list_messages(CHAT, None).unwrap().len(), 7);
}

#[test]
fn finite_read_never_exceeds_its_grant_or_marks_a_partial_topic_as_read() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let mut v = connected(&root, &h);
    *h.directory.lock().unwrap() =
        page(json!([{"chatId":CHAT,"chatType":"group","chatMode":"topic"}]));
    discover(&mut v);
    let grant = merged(
        oracle()["grant"].clone(),
        &json!({"maxRequestsPerWindow":1}),
    );
    let id = call(&mut v, "reading.grant", grant)["readGrants"][0]["grantId"].clone();
    h.push(page(json!([topic("om_first", "omt_one", -5_000)])));
    assert_eq!(v.read_window(s(&id), CHAT).unwrap_err().kind, "permission");
    assert!(v.list_messages(CHAT, None).unwrap().is_empty());
    assert_eq!(h.calls("listMessages").len(), 1);
    assert!(v.inbox.monitor.pending.is_empty());
    let grant = merged(
        oracle()["grant"].clone(),
        &json!({"maxRequestsPerWindow":2,"maxMessagesPerWindow":2}),
    );
    let id = call(&mut v, "reading.grant", grant)["readGrants"][0]["grantId"].clone();
    h.advance(2_000);
    h.push(page(json!([topic("om_first", "omt_one", -5_000)])));
    h.push(page(json!([reply(
        "om_new", "omt_one", "om_first", -4_000
    )])));
    v.read_window(s(&id), CHAT).unwrap();
    assert_eq!(h.calls("listMessages")[2]["pageSize"], 1);
    let baseline = v.list_messages(CHAT, None).unwrap();
    assert_eq!(baseline.len(), 2);
    assert!(
        baseline
            .iter()
            .all(|m| yes(&m["baseline"]) && !yes(&m["eligibleForReply"]))
    );
    h.advance(2_000);
    h.push(page(json!([])));
    h.push(more(
        json!([
            reply("om_new", "omt_one", "om_first", -4_000),
            topic("om_first", "omt_one", -5_000)
        ]),
        "older",
    ));
    v.read_window(s(&id), CHAT).unwrap();
    assert_eq!(v.list_messages(CHAT, None).unwrap(), baseline);
}

#[test]
fn a_root_may_acquire_a_topic_once_without_replaying_or_moving_it() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let mut v = connected(&root, &h);
    let g = manual(&mut v);
    let original = peer("om_before", -500);
    h.push(page(json!([original])));
    v.read_window(&g, CHAT).unwrap();
    h.advance(1_000);
    let updated = merged(
        topic("om_before", "omt_a", -500),
        &json!({"text":"do not overwrite"}),
    );
    h.push(page(json!([updated])));
    h.push(page(json!([])));
    v.read_window(&g, CHAT).unwrap();
    let saved = v.list_messages(CHAT, None).unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0]["threadId"], "omt_a");
    assert_eq!(saved[0]["text"], original["text"]);
    assert!(yes(&saved[0]["baseline"]));
    h.advance(1_000);
    h.push(page(json!([topic("om_before", "omt_b", -500)])));
    h.push(page(json!([])));
    h.push(page(json!([])));
    assert_eq!(v.read_window(&g, CHAT).unwrap_err().kind, "protocol");
    assert_eq!(v.list_messages(CHAT, None).unwrap(), saved);
}

#[test]
fn creating_thread_indexes_on_an_old_store_leaves_damaged_rows_to_the_owner() {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(store::SCHEMA).unwrap();
    db.execute_batch(
        "DROP INDEX messages_by_thread; DROP INDEX thread_scans; DROP INDEX mentions_by_thread;
         INSERT INTO messages VALUES ('key','om_a','oc_a','{bad',1,0,0);
         INSERT INTO sync_runs (account_key,chat_id,summary_json) VALUES ('key','oc_a','{bad');",
    )
    .unwrap();
    db.execute_batch(store::SCHEMA).unwrap();
    db.execute_batch(store::SCHEMA).unwrap();
    assert_eq!(
        db.query_row("SELECT message_json FROM messages", [], |r| r
            .get::<_, String>(0))
            .unwrap(),
        "{bad"
    );
}

#[test]
fn old_quote_can_become_a_thread_root_but_cannot_be_reused_by_another_topic() {
    for had_thread in [false, true] {
        let root = Scratch::new();
        let h = Mock::fixture();
        let mut v = connected(&root, &h);
        let g = manual(&mut v);
        let cached = if had_thread {
            topic("om_cached", "omt_a", -1_000)
        } else {
            peer("om_cached", -1_000)
        };
        v.current_store()
            .unwrap()
            .cache_quote(CHAT, &cached)
            .unwrap();
        h.push(page(json!([topic("om_cached", "omt_b", -1_000)])));
        h.push(page(json!([])));
        let result = v.read_window(&g, CHAT);
        let store = v.current_store().unwrap();
        if had_thread {
            assert_eq!(result.unwrap_err().kind, "protocol");
            assert!(store.stored_message(CHAT, "om_cached").unwrap().is_none());
            assert!(store.known_message("om_cached").unwrap());
        } else {
            result.unwrap();
            let promoted = store.stored_message(CHAT, "om_cached").unwrap().unwrap();
            assert_eq!(promoted["threadId"], "omt_b");
        }
    }
}

#[test]
fn legacy_child_quote_is_superseded_once_without_restoring_removed_bodies() {
    for flag in ["live", "deleted", "bodyDeleted"] {
        let root = Scratch::new();
        let h = Mock::fixture();
        let (mut v, g) = setup(&root, &h, "group");
        // v1.2.12 discarded thread, root and parent IDs in cached quotes.
        let mut old = peer("om_child", 30_000);
        if flag == "deleted" {
            old["deleted"] = json!(true);
        }
        v.current_store().unwrap().cache_quote(CHAT, &old).unwrap();
        if flag == "bodyDeleted" {
            call(&mut v, "data.deleteBodies", json!({}));
            call(&mut v, "runtime.pause", json!({"paused":false}));
        }
        let child = merged(
            reply("om_child", "omt_a", "om_root", 30_000),
            &json!({"text":"正式分页内容"}),
        );
        h.push(page(json!([topic("om_root", "omt_a", 1_000)])));
        h.push(page(json!([child])));
        v.read_window(&g, CHAT).unwrap();
        let store = v.current_store().unwrap();
        assert!(!store.db.exists("SELECT 1 FROM message_quotes", []).unwrap());
        let rows = v.list_messages(CHAT, None).unwrap();
        let row = rows.iter().find(|m| m["messageId"] == "om_child").unwrap();
        assert_eq!(row["threadId"], "omt_a");
        assert_eq!(row["eligibleForReply"], flag == "live");
        if flag == "live" {
            assert_eq!(row["text"], child["text"]);
            assert_eq!(row["parentId"], "om_root");
        } else {
            assert_eq!(row[flag], true);
            assert!(row["text"].is_null());
        }
        // The child falls inside the next window's two-second overlap.
        h.advance(31_000);
        h.push(page(json!([])));
        h.push(page(json!([child])));
        v.read_window(&g, CHAT).unwrap();
        assert_eq!(v.list_messages(CHAT, None).unwrap(), rows);
        let duplicates: i64 = v.current_store().unwrap().db.query_row(
            "SELECT json_extract(summary_json,'$.duplicateCount') FROM sync_runs ORDER BY id DESC LIMIT 1",
            [],
            |r| r.get(0),
        ).unwrap();
        assert_eq!(duplicates, 1);
    }
}

#[test]
fn promoting_a_child_rejects_mismatched_quotes_and_existing_ordinary_messages() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let (mut v, g) = setup(&root, &h, "group");
    h.push(page(json!([peer("om_plain", 30_000)])));
    v.read_window(&g, CHAT).unwrap();
    let store = v.current_store().unwrap();
    store.cache_quote(CHAT, &peer("om_cached", 30_000)).unwrap();
    store
        .cache_quote(CHAT, &topic("om_other", "omt_b", 30_000))
        .unwrap();
    let before = store.chat(CHAT).unwrap();
    let child = reply("om_cached", "omt_a", "om_root", 30_000);
    for bad in [
        merged(
            child.clone(),
            &json!({"sender":{"id":"ou_changed","type":"user"}}),
        ),
        merged(child.clone(), &json!({"msgType":"image"})),
        reply("om_cached", "omt_a", "om_root", 30_001),
        reply("om_other", "omt_a", "om_root", 30_000),
        reply("om_plain", "omt_a", "om_root", 30_000),
    ] {
        h.advance(31_000);
        h.push(page(json!([topic("om_root", "omt_a", 29_500)])));
        h.push(page(json!([bad])));
        assert_eq!(v.read_window(&g, CHAT).unwrap_err().kind, "protocol");
        let store = v.current_store().unwrap();
        assert_eq!(store.chat(CHAT).unwrap(), before);
        assert!(store.stored_message(CHAT, "om_root").unwrap().is_none());
        for mid in ["om_cached", "om_other"] {
            assert!(store.known_message(mid).unwrap());
            assert!(store.stored_message(CHAT, mid).unwrap().is_none());
        }
        assert_eq!(
            store.stored_message(CHAT, "om_plain").unwrap(),
            Some(peer("om_plain", 30_000))
        );
    }
}
