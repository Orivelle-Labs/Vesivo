use super::*;

fn automatic(root: &Scratch, h: &Arc<Mock>) -> (Service, String) {
    let mut service = connected(root, h);
    *h.directory.lock().unwrap() = page(json!([oracle()["directory"][1]]));
    let grant = call(
        &mut service,
        "reading.inbox",
        json!({"confirm":true,"drafts":false,"modelFingerprint":null}),
    )["readGrants"][0]["grantId"]
        .clone();
    service.inbox_tick().unwrap();
    h.advance(2_000);
    (service, s(&grant).to_owned())
}

fn more(items: V, token: &str) -> V {
    ok(json!({"items":items,"hasMore":true,"nextPageToken":token}))
}

fn batch(first: usize) -> V {
    V::Array(
        (first..first + 50)
            .map(|i| peer(&format!("om_{i:03}"), 500))
            .collect(),
    )
}

fn checkpoint(service: &Service) -> V {
    service
        .current_store()
        .unwrap()
        .chat(CHAT)
        .unwrap()
        .unwrap()["checkpointSec"]
        .clone()
}

fn receipts(service: &Service) -> Vec<(String, i64, i64, Option<String>)> {
    service
        .db
        .prepare("SELECT status,requests,messages,error_kind FROM runs ORDER BY rowid")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

#[test]
fn automatic_collection_resumes_a_full_window_without_publishing_partial_messages() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let (mut service, _) = automatic(&root, &h);
    h.push(more(batch(0), "second"));
    h.push(more(batch(50), "third"));
    service.inbox_tick().unwrap();
    let snapshot = service.snapshot().unwrap();
    assert_eq!(snapshot["runtime"]["inbox"]["error"], V::Null);
    assert_eq!(snapshot["data"]["messageCount"], 0);
    assert_eq!(checkpoint(&service), BASE / 1000);
    assert_eq!(h.calls("listMessages").len(), 2);
    assert_eq!(snapshot["readGrants"][0]["usage"][0]["requestsUsed"], 2);
    assert!(!snapshot.to_string().contains("om_099"));
    assert!(!snapshot.to_string().contains("third"));
    assert!(h.calls("messageReadStatus").is_empty());
    h.advance(24_000);
    service.inbox_tick().unwrap();
    assert_eq!(h.calls("listMessages").len(), 2);

    // Even a burst with every message in the same millisecond can be drained.
    h.advance(7_000);
    h.push(page(json!([peer("om_099", 500), peer("om_100", 500)])));
    service.inbox_tick().unwrap();
    let calls = h.calls("listMessages");
    assert_eq!(calls.len(), 3);
    assert_eq!(
        calls[2],
        merged(calls[0].clone(), &json!({"pageToken":"third"}))
    );
    assert_eq!(checkpoint(&service), BASE / 1000 + 2);
    let snapshot = service.snapshot().unwrap();
    assert_eq!(snapshot["runtime"]["inbox"]["error"], V::Null);
    assert_eq!(snapshot["data"]["messageCount"], 101);
    assert_eq!(snapshot["chats"][0]["activity"]["unreadCount"], 101);
    let usage = &snapshot["readGrants"][0]["usage"][0];
    assert_eq!(usage["windowsUsed"], 2);
    assert_eq!(usage["requestsUsed"], 3);
    let lookups = h.calls("messageReadStatus");
    assert_eq!(lookups.len(), 2);
    assert!(lookups.iter().all(|p| items(&p["messageIds"]).len() == 50));
    assert_eq!(lookups[0]["messageIds"][0], "om_001");
    assert_eq!(
        receipts(&service),
        [
            ("partial".into(), 2, 100, None),
            ("complete".into(), 1, 2, None),
        ]
    );
    let summary: String = service
        .current_store()
        .unwrap()
        .db
        .query_row(
            "SELECT summary_json FROM sync_runs ORDER BY id DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let summary = parse(&summary).unwrap();
    assert_eq!(summary["pageCount"], 3);
    assert_eq!(summary["requestCount"], 3);
    assert_eq!(summary["duplicateCount"], 1);
    assert_eq!(summary["insertedCount"], 101);

    h.advance(31_000);
    h.push(page(json!([peer("om_100", 500), peer("om_new", 10_000)])));
    service.inbox_tick().unwrap();
    let calls = h.calls("listMessages");
    assert!(calls[3].get("pageToken").is_none());
    assert_eq!(calls[3]["endTimeSec"], h.now() / 1000);
    assert_eq!(checkpoint(&service), h.now() / 1000);
    assert_eq!(service.chats().unwrap()[0]["activity"]["unreadCount"], 102);
    // The pending reminder outside the first two batches is still reconciled.
    *h.read_status.lock().unwrap() = ok(json!({"om_000":true}));
    for _ in 0..2 {
        h.advance(31_000);
        h.push(page(json!([])));
        service.inbox_tick().unwrap();
    }
    assert_eq!(service.chats().unwrap()[0]["activity"]["unreadCount"], 101);
}

#[test]
fn a_full_terminal_page_commits_immediately_even_after_several_windows() {
    for windows in [1, 4] {
        let root = Scratch::new();
        let h = Mock::fixture();
        let (mut service, _) = automatic(&root, &h);
        let end = h.now() / 1000;
        for i in 0..windows {
            if i > 0 {
                h.advance(31_000);
            }
            let first = i * 100;
            h.push(more(batch(first), &format!("page_{}", first + 50)));
            let next = batch(first + 50);
            h.push(if i + 1 == windows {
                page(next)
            } else {
                more(next, &format!("page_{}", first + 100))
            });
            service.inbox_tick().unwrap();
            assert!(service.snapshot().unwrap()["runtime"]["inbox"]["error"].is_null());
            if i + 1 < windows {
                assert_eq!(checkpoint(&service), BASE / 1000);
                assert!(service.list_messages(CHAT, None).unwrap().is_empty());
            }
        }
        let calls = h.calls("listMessages");
        assert_eq!(calls.len(), 2 * windows);
        for (i, call) in calls.iter().enumerate() {
            assert_eq!(call["endTimeSec"], end);
            if i > 0 {
                assert_eq!(call["pageToken"], format!("page_{}", i * 50));
            }
        }
        assert!(service.inbox.monitor.pending.is_empty());
        assert_eq!(checkpoint(&service), end);
        assert_eq!(
            service.list_messages(CHAT, None).unwrap().len(),
            windows * 100
        );
        assert_eq!(h.calls("messageReadStatus").len(), 2);
    }
}

#[test]
fn requests_including_retries_are_bounded_and_recall_wins_across_windows() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let (mut service, _) = automatic(&root, &h);
    h.push(more(
        json!([peer("om_pre", 0), peer("om_recalled", 100)]),
        "a",
    ));
    h.push(json!({"ok":false,"kind":"network"}));
    h.push(more(json!([]), "b"));
    h.push(more(json!([peer("om_keep", 150)]), "c"));
    service.inbox_tick().unwrap();
    assert_eq!(receipts(&service), [("partial".into(), 4, 3, None)]);
    assert_eq!(checkpoint(&service), BASE / 1000);
    h.advance(31_000);
    h.push(page(json!([
        merged(peer("om_recalled", 100), &json!({"deleted":true})),
        peer("om_too_new", 5_000)
    ])));
    service.inbox_tick().unwrap();
    let calls = h.calls("listMessages");
    assert_eq!(calls.len(), 5);
    assert_eq!(calls[1], calls[2]);
    assert_eq!(calls[4]["pageToken"], "c");
    let rows = service.list_messages(CHAT, None).unwrap();
    assert_eq!(rows.len(), 2);
    let gone = rows
        .iter()
        .find(|r| r["messageId"] == "om_recalled")
        .unwrap();
    assert_eq!(gone["deleted"], true);
    assert!(gone["text"].is_null());
    assert_eq!(gone["eligibleForReply"], false);
    assert!(rows.iter().any(|r| r["messageId"] == "om_keep"));
    assert_eq!(service.chats().unwrap()[0]["activity"]["unreadCount"], 1);
}

#[test]
fn a_last_request_failure_is_not_replaced_with_a_local_permission_error() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let (mut service, _) = automatic(&root, &h);
    for token in ["a", "b", "c"] {
        h.push(more(json!([peer("om_uncommitted", 100)]), token));
    }
    h.push(json!({"ok":false,"kind":"rate_limit","retryAfterMs":500}));
    service.inbox_tick().unwrap();
    assert_eq!(h.calls("listMessages").len(), 4);
    assert_eq!(
        receipts(&service),
        [("failed".into(), 4, 3, Some("rate_limit".into()))]
    );
    assert_eq!(
        service.snapshot().unwrap()["runtime"]["inbox"]["error"],
        "飞书限流，稍后自动重试"
    );
    assert_eq!(checkpoint(&service), BASE / 1000);
    assert!(service.inbox.monitor.pending.is_empty());
}

#[test]
fn two_busy_groups_drain_independently_while_other_chats_get_a_turn() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let (mut service, _) = automatic(&root, &h);
    let other = "oc_other";
    let quiet = "oc_quiet";
    let group = |id: &str| merged(oracle()["directory"][1].clone(), &json!({"chatId":id}));
    *h.directory.lock().unwrap() = page(json!([group(CHAT), group(other), group(quiet)]));

    h.push(more(batch(0), "a2"));
    h.push(more(batch(50), "a3"));
    service.inbox_tick().unwrap();
    h.advance(3_000);
    let from_other = |mid: &str| merged(peer(mid, 500), &json!({"chatId":other}));
    for token in ["b2", "b3", "b4", "b5"] {
        h.push(more(json!([from_other(&format!("om_{token}"))]), token));
    }
    service.inbox_tick().unwrap();
    h.advance(3_000);
    h.push(page(json!([])));
    service.inbox_tick().unwrap();
    assert_eq!(h.calls("listMessages")[6]["chatId"], quiet);
    assert_eq!(service.snapshot().unwrap()["data"]["messageCount"], 0);

    h.advance(30_000);
    h.push(page(json!([peer("om_a_end", 750)])));
    service.inbox_tick().unwrap();
    h.advance(3_000);
    h.push(page(json!([from_other("om_b_end")])));
    service.inbox_tick().unwrap();
    let calls = h.calls("listMessages");
    assert_eq!(
        calls[7],
        merged(calls[0].clone(), &json!({"pageToken":"a3"}))
    );
    assert_eq!(
        calls[8],
        merged(calls[2].clone(), &json!({"pageToken":"b5"}))
    );
    assert_eq!(service.list_messages(CHAT, None).unwrap().len(), 101);
    assert_eq!(service.list_messages(other, None).unwrap().len(), 5);
    assert!(service.inbox.monitor.pending.is_empty());
    assert!(service.snapshot().unwrap()["runtime"]["inbox"]["error"].is_null());
}

#[test]
fn stopped_read_never_carries_uncommitted_bodies_or_tokens_into_a_new_session() {
    for stop in ["pause", "revoke", "restart", "cancel"] {
        let root = Scratch::new();
        let h = Mock::fixture();
        let (mut service, mut id) = automatic(&root, &h);
        h.push(more(batch(0), "second"));
        h.push(more(batch(50), "stale"));
        service.inbox_tick().unwrap();
        assert_eq!(service.inbox.monitor.pending.len(), 1);
        match stop {
            "pause" => {
                for paused in [true, false] {
                    call(
                        &mut service,
                        "reading.pause",
                        json!({"grantId":id,"paused":paused}),
                    );
                }
            }
            "revoke" => {
                call(&mut service, "reading.revoke", json!({"grantId":id}));
                id = s(&call(
                    &mut service,
                    "reading.inbox",
                    json!({"confirm":true,"drafts":false,"modelFingerprint":null}),
                )["readGrants"][0]["grantId"])
                .to_owned();
            }
            "restart" => {
                drop(service);
                service = Service::open(&root.0, h.clone()).unwrap();
                call(&mut service, "runtime.startup", json!({}));
                service.tick().unwrap();
            }
            "cancel" => {
                h.advance(31_000);
                h.cancel_on_page.store(true, SeqCst);
                h.push(page(json!([peer("om_cancelled", 700)])));
                service.inbox_tick().unwrap();
                assert!(h.cancelled.swap(false, SeqCst));
                h.cancel_on_page.store(false, SeqCst);
            }
            _ => unreachable!(),
        }
        assert!(service.inbox.monitor.pending.is_empty(), "{stop}");
        assert_eq!(checkpoint(&service), BASE / 1000, "{stop}");
        h.advance(31_000);
        h.push(page(json!([peer("om_only", 5_000)])));
        service.read_window(&id, CHAT).unwrap();
        let calls = h.calls("listMessages");
        let last = calls.last().unwrap();
        assert!(last.get("pageToken").is_none(), "{stop}");
        assert_eq!(
            last["startTimeSec"],
            (BASE + if stop == "revoke" { 2000 } else { 0 }) / 1000
        );
        let rows = service.list_messages(CHAT, None).unwrap();
        assert_eq!(rows.len(), 1, "{stop}");
        assert_eq!(rows[0]["messageId"], "om_only");
    }
}

#[test]
fn invalid_continuation_reports_the_error_and_restarts_from_the_checkpoint() {
    for (error, kind) in [
        (more(json!([]), "second"), "protocol"),
        (json!({"ok":false,"kind":"permission"}), "permission"),
        (
            json!({"ok":false,"kind":"rate_limit","retryAfterMs":60000}),
            "rate_limit",
        ),
        (
            page(json!([merged(
                peer("om_bad", 700),
                &json!({"chatId":"oc_other"})
            )])),
            "protocol",
        ),
    ] {
        let root = Scratch::new();
        let h = Mock::fixture();
        let (mut service, _) = automatic(&root, &h);
        h.push(more(batch(0), "second"));
        h.push(more(batch(50), "third"));
        service.inbox_tick().unwrap();
        h.advance(31_000);
        h.push(error);
        service.inbox_tick().unwrap();
        assert_eq!(receipts(&service)[1].3.as_deref(), Some(kind));
        assert!(service.snapshot().unwrap()["runtime"]["inbox"]["error"].is_string());
        assert_eq!(checkpoint(&service), BASE / 1000);
        assert!(service.list_messages(CHAT, None).unwrap().is_empty());
        h.advance(61_000);
        h.push(page(json!([peer("om_retry", 600)])));
        service.inbox_tick().unwrap();
        let calls = h.calls("listMessages");
        assert_eq!(calls[2]["pageToken"], "third");
        assert!(calls[3].get("pageToken").is_none());
        assert_eq!(calls[3]["startTimeSec"], calls[0]["startTimeSec"]);
        assert_eq!(service.list_messages(CHAT, None).unwrap().len(), 1);
        assert!(service.snapshot().unwrap()["runtime"]["inbox"]["error"].is_null());
    }
}

#[test]
fn only_continuous_grants_can_carry_pages_and_only_with_a_valid_next_token() {
    for finite in [true, false] {
        let root = Scratch::new();
        let h = Mock::fixture();
        let (mut service, id) = if finite {
            let mut service = connected(&root, &h);
            let id = manual(&mut service);
            h.push(more(json!(vec![peer("om_partial", -500); 20]), "next"));
            (service, id)
        } else {
            let (mut service, id) = automatic(&root, &h);
            discover(&mut service);
            h.push(more(batch(0), "next"));
            h.push(more(batch(50), ""));
            (service, id)
        };
        let reply = run(&mut service, &id);
        assert_eq!(
            reply["error"]["kind"],
            if finite { "permission" } else { "protocol" }
        );
        assert!(service.inbox.monitor.pending.is_empty());
        assert!(service.list_messages(CHAT, None).unwrap().is_empty());
    }
}
