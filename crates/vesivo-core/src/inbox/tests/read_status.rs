use super::*;

fn start(service: &mut Service) -> String {
    s(&call(
        service,
        "reading.inbox",
        json!({"confirm":true,"drafts":false,"modelFingerprint":null}),
    )["readGrants"][0]["grantId"])
    .to_owned()
}

fn automatic(root: &Scratch, h: &Arc<Mock>) -> (Service, String) {
    let mut service = connected(root, h);
    *h.directory.lock().unwrap() = page(json!([oracle()["directory"][1]]));
    discover(&mut service);
    let grant = start(&mut service);
    service.inbox_tick().unwrap();
    h.advance(2000);
    (service, grant)
}

fn activity(service: &Service) -> V {
    service.chats().unwrap()[0]["activity"].clone()
}

fn pending(service: &Service) -> Vec<String> {
    service
        .db
        .prepare("SELECT message_id FROM inbox_unread ORDER BY message_id")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

#[test]
fn consecutive_empty_cycles_and_unchanged_directory_reads_keep_the_same_click() {
    for kind in ["empty", "access", "message", "write"] {
        let root = Scratch::new();
        let h = Mock::fixture();
        let (mut service, _) = automatic(&root, &h);
        *h.mute.lock().unwrap() = ok(json!({CHAT:false}));
        h.push(page(json!([])));
        service.inbox_tick().unwrap();
        let seen = service.revision().unwrap();
        let click = json!({"requestId":h.id(),"method":"preferences.save","expectedRevision":seen,
            "params":{"appearance":"dark","defaultMarker":true}});
        for i in 0..3 {
            h.advance(31_000);
            if i == 1 {
                if kind == "access" {
                    h.status.lock().unwrap()["data"]["scopes"]
                        .as_array_mut()
                        .unwrap()
                        .push(json!("docx:document:readonly"));
                } else if kind == "write" {
                    call(
                        &mut service,
                        "preferences.save",
                        json!({"appearance":"light","defaultMarker":false}),
                    );
                }
                call(
                    &mut service,
                    "chats.discover",
                    json!({"chatType":"all","recent":true}),
                );
            }
            h.push(page(if kind == "message" && i == 1 {
                json!([peer("om_after", 62_000)])
            } else {
                json!([])
            }));
            service.inbox_tick().unwrap();
        }
        let current = service.revision().unwrap();
        assert!(current > seen);
        let result = service.handle(&click, false);
        assert_eq!(result["ok"], kind == "empty", "{kind} {}", result["error"]);
        if kind != "empty" {
            assert_eq!(result["error"]["code"], "stale_revision");
            assert_eq!(service.revision().unwrap(), current);
        }
    }
}

#[test]
fn fresh_and_subsequent_lookups_only_acknowledge_confirmed_peer_ids() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let (mut service, _) = automatic(&root, &h);
    *h.read_status.lock().unwrap() = ok(json!({"om_a":true,"om_b":false,"om_extra":true}));
    h.push(page(json!([
        peer("om_a", 500),
        peer("om_a", 500),
        peer("om_b", 500),
        peer("om_c", 500),
        merged(
            peer("om_self", 600),
            &json!({"sender":{"id":"ou_fixture_owner","type":"user"}})
        ),
        merged(peer("om_system", 600), &json!({"msgType":"system"})),
        merged(peer("om_gone", 700), &json!({"deleted":true})),
        peer("om_old", 0)
    ])));
    service.inbox_tick().unwrap();
    assert_eq!(
        h.calls("messageReadStatus"),
        [json!({"messageIds":["om_a","om_b","om_c"]})]
    );
    assert_eq!(pending(&service), ["om_b", "om_c"]);
    let old = activity(&service);
    assert_eq!(old["unreadCount"], 2);
    assert_eq!(service.list_messages(CHAT, None).unwrap().len(), 6);
    assert_eq!(
        service.snapshot().unwrap()["data"]["traffic"]["days"][6]["group"],
        3
    );

    h.advance(31_000);
    *h.read_status.lock().unwrap() = ok(json!({"om_b":true,"om_c":false,"om_late":false}));
    h.push(page(json!([peer("om_b", 500), peer("om_late", 300)])));
    service.inbox_tick().unwrap();
    assert_eq!(
        h.calls("messageReadStatus")[1]["messageIds"],
        json!(["om_c", "om_b"])
    );
    assert_eq!(
        h.calls("messageReadStatus")[2]["messageIds"],
        json!(["om_late"])
    );
    assert_eq!(pending(&service), ["om_c", "om_late"]);
    let current = activity(&service);
    assert_ne!(current["id"], old["id"]);
    assert_eq!(current["unreadCount"], 2);
    assert_eq!(current["atMs"], old["atMs"]);

    // A stale batch cannot clear a later arrival or consume an ID twice.
    let account = service.active_key().unwrap();
    for _ in 0..2 {
        service
            .apply_read_status(
                &account,
                &[(CHAT, "om_b"), (CHAT, "om_c")],
                &json!({"om_b":true,"om_c":true,"om_late":true}),
            )
            .unwrap();
    }
    call(
        &mut service,
        "chats.markRead",
        json!({"chatId":CHAT,"activityId":old["id"]}),
    );
    assert_eq!(pending(&service), ["om_late"]);
    assert_eq!(activity(&service)["unreadCount"], 1);
    call(
        &mut service,
        "chats.markRead",
        json!({"chatId":CHAT,"activityId":current["id"]}),
    );
    assert!(pending(&service).is_empty());
    h.advance(31_000);
    h.push(page(json!([])));
    service.inbox_tick().unwrap();
    assert_eq!(activity(&service)["unreadCount"], 0);
    assert_eq!(h.calls("messageReadStatus").len(), 3);
}

#[test]
fn legacy_count_backfills_once_then_partial_reads_survive_restart() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let (mut service, id) = automatic(&root, &h);
    h.push(page(json!([peer("om_ack", 500)])));
    service.read_window(&id, CHAT).unwrap();
    let ack = activity(&service);
    call(
        &mut service,
        "chats.markRead",
        json!({"chatId":CHAT,"activityId":ack["id"]}),
    );
    h.advance(31_000);
    h.push(page(json!([
        peer("om_late", 400),
        peer("om_tied", 500),
        merged(
            peer("om_self", 700),
            &json!({"sender":{"id":"ou_fixture_owner","type":"user"}})
        ),
        merged(peer("om_deleted", 900), &json!({"deleted":true}))
    ])));
    service.read_window(&id, CHAT).unwrap();
    service.db.execute_batch("DROP TABLE inbox_unread").unwrap();
    drop(service);
    let mut service = Service::open(&root.0, h.clone()).unwrap();
    assert_eq!(pending(&service), ["om_late", "om_tied"]);
    call(&mut service, "runtime.startup", json!({}));
    service.connection_tick().unwrap();
    *h.read_status.lock().unwrap() = ok(json!({"om_tied":true,"om_late":false}));
    service.inbox_tick().unwrap();
    h.advance(2000);
    service.inbox_tick().unwrap();
    assert_eq!(pending(&service), ["om_late"]);
    assert_eq!(activity(&service)["unreadCount"], 1);
    drop(service);
    let mut service = Service::open(&root.0, h.clone()).unwrap();
    assert_eq!(pending(&service), ["om_late"]);
    call(&mut service, "runtime.startup", json!({}));
    service.connection_tick().unwrap();
    *h.read_status.lock().unwrap() = ok(json!({"om_late":true}));
    service.inbox_tick().unwrap();
    h.advance(2000);
    service.inbox_tick().unwrap();
    assert_eq!(activity(&service)["unreadCount"], 0);
    assert!(pending(&service).is_empty());
    assert_eq!(service.list_messages(CHAT, None).unwrap().len(), 5);
}

#[test]
fn failed_lookup_preserves_unread_and_a_new_grant_cannot_recheck_an_older_message() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let (mut service, id) = automatic(&root, &h);
    *h.read_status.lock().unwrap() = json!({"ok":false,"kind":"network"});
    h.push(page(json!([peer("om_unknown", 1000)])));
    service.inbox_tick().unwrap();
    assert_eq!(activity(&service)["unreadCount"], 1);
    assert!(service.snapshot().unwrap()["runtime"]["inbox"]["error"].is_null());
    assert_eq!(
        service
            .current_store()
            .unwrap()
            .chat(CHAT)
            .unwrap()
            .unwrap()["checkpointSec"],
        BASE / 1000 + 2
    );
    *h.read_status.lock().unwrap() = ok(json!({"om_unknown":true}));
    call(
        &mut service,
        "reading.pause",
        json!({"grantId":id,"paused":true}),
    );
    h.advance(31_000);
    service.inbox_tick().unwrap();
    assert_eq!(h.calls("messageReadStatus").len(), 1);
    call(&mut service, "reading.revoke", json!({"grantId":id}));
    let next = start(&mut service);
    service.inbox_tick().unwrap();
    h.advance(2000);
    h.push(page(json!([peer("om_after", 34_000)])));
    service.inbox_tick().unwrap();
    assert_eq!(
        h.calls("messageReadStatus"),
        [
            json!({"messageIds":["om_unknown"]}),
            json!({"messageIds":["om_after"]})
        ]
    );
    assert_eq!(activity(&service)["unreadCount"], 2);
    assert_ne!(next, id);
    call(&mut service, "data.deleteBodies", json!({}));
    assert!(pending(&service).is_empty());
    assert!(activity(&service).is_null());
}

#[test]
fn muted_excluded_and_out_of_scope_chats_are_not_sent_for_lookup() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let (mut service, _) = automatic(&root, &h);
    *h.mute.lock().unwrap() = ok(json!({CHAT:true}));
    h.push(page(json!([peer("om_muted", 500)])));
    service.inbox_tick().unwrap();
    assert_eq!(pending(&service), ["om_muted"]);
    assert!(h.calls("messageReadStatus").is_empty());

    *h.mute.lock().unwrap() = ok(json!({CHAT:false}));
    h.status.lock().unwrap()["data"]["scopes"] = json!([
        "im:chat:read",
        "im:message",
        "im:message.p2p_msg:get_as_user"
    ]);
    h.advance(31_000);
    service.inbox_tick().unwrap();
    assert!(h.calls("messageReadStatus").is_empty());
    assert_eq!(activity(&service)["unreadCount"], 1);

    h.status.lock().unwrap()["data"]["scopes"] = json!(feishu::READ_SCOPES);
    call(
        &mut service,
        "chats.update",
        json!({"chatId":CHAT,"selected":false,"paused":false,
        "marker":false,"actions":{},"decision":"denied","expiresAtMs":null}),
    );
    assert!(pending(&service).is_empty());
    service.inbox_tick().unwrap();
    h.advance(31_000);
    service.inbox_tick().unwrap();
    assert!(h.calls("messageReadStatus").is_empty());
}

#[test]
fn status_rate_limit_respects_retry_after_without_stopping_collection() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let (mut service, _) = automatic(&root, &h);
    *h.read_status.lock().unwrap() = json!({"ok":false,"kind":"rate_limit","retryAfterMs":90_000});
    h.push(page(json!([peer("om_a", 500)])));
    service.inbox_tick().unwrap();
    *h.read_status.lock().unwrap() = ok(json!({"om_a":true,"om_b":true}));
    for (step, expected) in [(1, 2), (2, 2), (3, 0)] {
        h.advance(31_000);
        h.push(page(if step == 1 {
            json!([peer("om_b", 30_500)])
        } else {
            json!([])
        }));
        service.inbox_tick().unwrap();
        assert_eq!(activity(&service)["unreadCount"], expected);
    }
    assert_eq!(h.calls("listMessages").len(), 4);
    assert_eq!(h.calls("messageReadStatus").len(), 2);
    assert!(pending(&service).is_empty());
}

#[test]
fn cancelled_lookup_cannot_acknowledge_committed_messages() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let (mut service, _) = automatic(&root, &h);
    *h.read_status.lock().unwrap() = ok(json!({"om_keep":true}));
    h.cancel_on_status.store(true, SeqCst);
    h.push(page(json!([peer("om_keep", 500)])));
    service.inbox_tick().unwrap();
    assert_eq!(h.calls("messageReadStatus").len(), 1);
    assert_eq!(pending(&service), ["om_keep"]);
    assert_eq!(activity(&service)["unreadCount"], 1);
}

#[test]
fn lookup_expiry_drops_the_response_and_stops_the_next_page() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let (mut service, grant) = automatic(&root, &h);
    let deadline = h.now() + 1000;
    call(
        &mut service,
        "chats.update",
        json!({
            "chatId":CHAT,"selected":true,"paused":false,"marker":false,
            "actions":{},"readMode":"inherit","decision":"allowed","expiresAtMs":deadline
        }),
    );
    let rows: Vec<_> = (0..51)
        .map(|i| peer(&format!("om_{i:02}"), 500 + i))
        .collect();
    h.push(ok(
        json!({"items":rows[..50],"hasMore":true,"nextPageToken":"next"}),
    ));
    h.push(page(json!(rows[50..])));
    h.advance_on_status.store(1000, SeqCst);
    *h.read_status.lock().unwrap() = ok(json!({"om_00":true,"om_50":true}));
    service.read_window(&grant, CHAT).unwrap();
    assert_eq!(h.calls("messageReadStatus").len(), 1);
    assert_eq!(pending(&service).len(), 51);
    assert_eq!(activity(&service)["unreadCount"], 51);
}

#[test]
fn lookup_cancellation_keeps_the_stop_request_current() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let (mut service, _) = automatic(&root, &h);
    h.push(page(json!([peer("om_pending", 500)])));
    service.inbox_tick().unwrap();
    h.advance(31_000);
    *h.read_status.lock().unwrap() = ok(json!({"om_pending":true}));
    h.cancel_on_status.store(true, SeqCst);
    service.inbox_tick().unwrap();
    assert!(h.cancelled.swap(false, SeqCst));
    let stop = json!({"requestId":service.id(),"method":"runtime.pause","params":{"paused":true},
        "expectedRevision":h.cancelled_revision.load(SeqCst)});
    let reply = service.handle(&stop, true);
    assert_eq!(reply["ok"], true, "{}", reply["error"]);
    assert!(service.paused);
    assert_eq!(pending(&service), ["om_pending"]);
    assert_eq!(h.calls("listMessages").len(), 1);
}

#[test]
fn both_new_and_existing_reminders_are_batched_and_rotate_past_unknowns() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let (mut service, _) = automatic(&root, &h);
    let rows: Vec<_> = (0..52)
        .map(|i| peer(&format!("om_{i:02}"), 500 + i))
        .collect();
    h.push(ok(
        json!({"items":rows[..50],"hasMore":true,"nextPageToken":"next"}),
    ));
    h.push(page(json!(rows[50..])));
    service.inbox_tick().unwrap();
    assert_eq!(pending(&service).len(), 52);
    *h.read_status.lock().unwrap() = ok(json!({"om_00":true,"om_01":true}));
    for expected in [52, 50] {
        h.advance(31_000);
        h.push(page(json!([])));
        service.inbox_tick().unwrap();
        assert_eq!(activity(&service)["unreadCount"], expected);
    }
    let calls = h.calls("messageReadStatus");
    assert_eq!(
        calls
            .iter()
            .map(|p| items(&p["messageIds"]).len())
            .collect::<Vec<_>>(),
        [50, 2, 50, 50]
    );
    assert_eq!(calls[3]["messageIds"][0], "om_01");
}
