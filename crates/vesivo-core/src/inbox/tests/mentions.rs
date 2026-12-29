use super::*;

const OWNER: &str = "ou_fixture_owner";
const DAY: i64 = 86_400_000;

impl Service {
    fn collect_mentions(&mut self, enabled_at_ms: i64) -> Result<bool> {
        self.collect_mention_slice(enabled_at_ms, self.mention_groups()?)
    }
}

fn setup(root: &Scratch, h: &Arc<Mock>, mode: &str) -> (Service, String) {
    h.status.lock().unwrap()["data"]["scopes"]
        .as_array_mut()
        .unwrap()
        .push(json!(feishu::MESSAGE_SEARCH));
    threads::setup(root, h, mode)
}
fn hit(id: &str, delta: i64) -> V {
    merged(
        peer(id, delta),
        &json!({"threadId":"omt_old","mentionOpenIds":[OWNER]}),
    )
}
fn search(h: &Arc<Mock>, ids: V) {
    h.searches.lock().unwrap().push_back(page(ids));
}
fn read(h: &Arc<Mock>, m: V) {
    h.reads.lock().unwrap().push_back(ok(json!({"message":m})));
}

#[test]
fn an_expired_root_does_not_hide_a_new_mention_in_either_group_mode() {
    for mode in ["topic", "group"] {
        let root = Scratch::new();
        let h = Mock::fixture();
        let (mut v, g) = setup(&root, &h, mode);
        let old = merged(peer("om_root", 1_000), &json!({"threadId":"omt_old"}));
        h.push(page(json!([old])));
        h.push(page(json!([])));
        v.read_window(&g, CHAT).unwrap();
        h.advance(8 * DAY);
        h.push(page(json!([])));
        v.read_window(&g, CHAT).unwrap();
        let checkpoint = v.current_store().unwrap().chat(CHAT).unwrap().unwrap();
        assert_eq!(h.calls("listMessages").len(), 3);
        h.advance(60_000);
        let m = merged(
            hit("om_hit", 8 * DAY + 35_000),
            &json!({"parentId":"om_parent","rootId":"om_root"}),
        );
        search(&h, json!(["om_hit", "om_hit"]));
        read(&h, m.clone());
        read(
            &h,
            merged(
                peer("om_parent", 8 * DAY + 29_000),
                &json!({"threadId":"omt_old"}),
            ),
        );
        assert!(v.collect_mentions(BASE + 8 * DAY + 31_001).unwrap());
        let store = v.current_store().unwrap();
        assert_eq!(store.chat(CHAT).unwrap().unwrap(), checkpoint);
        assert_eq!(
            store.stored_message(CHAT, "om_hit").unwrap().unwrap()["mentionBackfill"],
            true
        );
        assert!(store.known_message("om_parent").unwrap());
        assert!(store.stored_message(CHAT, "om_parent").unwrap().is_none());
        let visible = v.message_page(&json!({"chatId":CHAT})).unwrap();
        assert_eq!(visible["messages"][0]["mentionBackfill"], true);
        assert!(!visible.to_string().contains("mentionEnabledAtMs"));
        assert!(!visible.to_string().contains("mentionAwaitingHistory"));
        assert_eq!(v.chats().unwrap()[0]["activity"]["unreadCount"], 2);
        assert_eq!(h.calls("getMessage").len(), 2);
        search(&h, json!(["om_hit"]));
        h.advance(60_000);
        assert!(v.collect_mentions(BASE + 8 * DAY + 31_001).unwrap());
        assert_eq!(h.calls("getMessage").len(), 2);
        h.push(page(json!([])));
        h.push(page(json!([
            m,
            old,
            merged(
                peer("om_follow", 8 * DAY + 95_000),
                &json!({"threadId":"omt_old"})
            ),
            merged(
                peer("om_prior", 8 * DAY + 29_999),
                &json!({"threadId":"omt_old"})
            )
        ])));
        v.read_window(&g, CHAT).unwrap();
        assert_eq!(h.calls("listMessages")[4]["threadId"], "omt_old");
        let rows = v.list_messages(CHAT, None).unwrap();
        assert_eq!(
            rows.iter().filter(|m| yes(&m["mentionBackfill"])).count(),
            1
        );
        assert!(!rows.iter().any(|m| m["messageId"] == "om_prior"));
        assert_eq!(v.chats().unwrap()[0]["activity"]["unreadCount"], 3);
    }
}

#[test]
fn search_and_a_hidden_thread_cannot_complete_the_normal_reply_window() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let (mut v, grant) = setup(&root, &h, "topic");
    let hit = hit("om_deferred", 10_000);
    search(&h, json!(["om_deferred"]));
    read(&h, hit.clone());
    assert!(v.collect_mentions(BASE).unwrap());
    let pending =
        |v: &Service| yes(&v.list_messages(CHAT, None).unwrap()[0]["mentionAwaitingHistory"]);
    assert!(pending(&v));
    h.advance(31_000);
    h.push(page(json!([])));
    h.push(json!({"ok":false,"kind":"permission","code":"230073"}));
    v.read_window(&grant, CHAT).unwrap();
    assert!(pending(&v));
    h.advance(301_000);
    h.push(page(json!([])));
    h.push(page(json!([hit])));
    v.read_window(&grant, CHAT).unwrap();
    assert!(!pending(&v));
    assert_eq!(v.chats().unwrap()[0]["activity"]["unreadCount"], 1);
}

#[test]
fn candidate_verification_keeps_the_original_seconds_and_exact_consent_across_slices() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let (mut v, _) = setup(&root, &h, "topic");
    let enabled = BASE + 5_001;
    let candidates = [
        hit("om_before", 5_000),
        hit("om_at", 5_001),
        merged(
            hit("om_everyone", 5_002),
            &json!({"mentionsAll":true,"mentionOpenIds":[]}),
        ),
        hit("om_later", 31_001),
        merged(hit("om_removed", 8_000), &json!({"deleted":true})),
        merged(
            hit("om_sender", 9_000),
            &json!({"sender":{"type":"user","id":OWNER}}),
        ),
        merged(
            hit("om_other", 9_000),
            &json!({"mentionOpenIds":["ou_other"]}),
        ),
        hit("om_after", 5_002),
    ];
    search(
        &h,
        json!(
            candidates
                .iter()
                .map(|m| &m["messageId"])
                .collect::<Vec<_>>()
        ),
    );
    for m in candidates {
        read(&h, m)
    }
    assert!(!v.collect_mentions(enabled).unwrap());
    assert_eq!(h.calls("getMessage").len(), 3);
    assert!(!v.snapshot().unwrap().to_string().contains("om_later"));
    h.advance(5_000);
    assert!(!v.collect_mentions(enabled).unwrap());
    assert_eq!(h.calls("getMessage").len(), 7);
    h.advance(5_000);
    assert!(v.collect_mentions(enabled).unwrap());
    assert_eq!(
        h.calls("searchMentions"),
        vec![json!({"chatIds":[CHAT],"pageSize":50,
        "startTimeSec":BASE/1000+5,"endTimeSec":BASE/1000+31})]
    );
    let rows = v.list_messages(CHAT, None).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["messageId"], "om_after");
    assert_eq!(v.grants().unwrap()[0]["usage"][0]["windowsUsed"], 0);
}

fn next(h: &Arc<Mock>, token: &str) {
    h.searches
        .lock()
        .unwrap()
        .push_back(ok(json!({"items":[],"hasMore":true,"nextPageToken":token})));
}

#[test]
fn token_chain_reuses_exact_query_and_overlap_finds_a_late_index_result_after_restart() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let (mut v, _) = setup(&root, &h, "group");
    h.advance(1_200_000);
    for t in ["one", "two", "three", "private_token"] {
        next(&h, t)
    }
    assert!(!v.collect_mentions(BASE).unwrap());
    assert_eq!(h.calls("searchMentions").len(), 4);
    assert!(!v.snapshot().unwrap().to_string().contains("private_token"));
    h.advance(5_000);
    search(&h, json!([]));
    assert!(v.collect_mentions(BASE).unwrap());
    let calls = h.calls("searchMentions");
    assert_eq!(calls[4]["pageToken"], "private_token");
    for call in &calls {
        assert_eq!(call["chatIds"], calls[0]["chatIds"]);
        assert_eq!(call["startTimeSec"], calls[0]["startTimeSec"]);
        assert_eq!(call["endTimeSec"], calls[0]["endTimeSec"]);
    }
    drop(v);
    let mut v = Service::open(&root.0, h.clone()).unwrap();
    call(&mut v, "runtime.startup", json!({}));
    v.tick().unwrap();
    h.advance(60_000);
    search(&h, json!(["om_late"]));
    read(&h, hit("om_late", 1_200_000));
    assert!(v.collect_mentions(BASE).unwrap());
    let calls = h.calls("searchMentions");
    assert_eq!(calls[5]["startTimeSec"], n(&calls[0]["endTimeSec"]) - 600);
    assert!(calls[5]["pageToken"].is_null());
    assert_eq!(v.list_messages(CHAT, None).unwrap().len(), 1);
    // A new opt-in starts strictly after the new consent, not the old overlap.
    h.advance(30_000);
    let enabled = h.now() - 2_500;
    search(&h, json!([]));
    assert!(v.collect_mentions(enabled).unwrap());
    assert_eq!(h.calls("searchMentions")[6]["startTimeSec"], enabled / 1000);
}

#[test]
fn a_failed_item_does_not_block_others_or_certify_an_unread_interval() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let (mut v, _) = setup(&root, &h, "group");
    h.advance(1_200_000);
    search(&h, json!(["om_denied", "om_uncertain", "om_ok"]));
    h.reads.lock().unwrap().extend([
        json!({"ok":false,"kind":"permission","code":230073}),
        json!({"ok":false,"kind":"business","code":123}),
    ]);
    read(&h, hit("om_ok", 14_000));
    assert_eq!(v.collect_mentions(BASE).unwrap_err().kind, "business");
    assert_eq!(v.list_messages(CHAT, None).unwrap().len(), 1);
    h.advance(60_000);
    search(&h, json!(["om_uncertain", "om_ok"]));
    read(&h, hit("om_uncertain", 12_000));
    assert!(v.collect_mentions(BASE).unwrap());
    assert_eq!(h.calls("searchMentions")[1]["startTimeSec"], BASE / 1000);
    assert_eq!(h.calls("getMessage").len(), 4);
    assert_eq!(v.list_messages(CHAT, None).unwrap().len(), 2);
    assert_eq!(v.chats().unwrap()[0]["activity"]["unreadCount"], 2);
    next(&h, "loop");
    next(&h, "other");
    next(&h, "loop");
    assert_eq!(v.collect_mentions(BASE).unwrap_err().kind, "protocol");
    assert!(v.inbox.monitor.mentions.is_none());
}

#[test]
fn bad_id_chat_thread_identity_or_page_are_rejected_without_advancing_regular_collection() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let (mut v, g) = setup(&root, &h, "topic");
    for invalid in [
        ok(json!({"message":hit("om_wrong",2_000)})),
        ok(json!({"message":merged(hit("om_hit",2_000),&json!({"chatId":"oc_other"}))})),
        ok(json!({"message":merged(hit("om_hit",2_000),&json!({"threadId":"om_wrong"}))})),
        ok(json!({"message":merged(hit("om_hit",2_000),&json!({"threadId":null}))})),
        merged(
            ok(json!({"message":hit("om_hit",2_000)})),
            &json!({"identity":"bot"}),
        ),
    ] {
        search(&h, json!(["om_hit"]));
        h.reads.lock().unwrap().push_back(invalid);
        assert_eq!(v.collect_mentions(BASE).unwrap_err().kind, "protocol");
    }
    for invalid in [
        page(json!(["oc_wrong"])),
        ok(json!({"items":["om_hit"],"hasMore":true})),
        merged(page(json!(["om_hit"])), &json!({"identity":"bot"})),
        page(json!(vec!["om_hit"; 51])),
    ] {
        h.searches.lock().unwrap().push_back(invalid);
        assert_eq!(v.collect_mentions(BASE).unwrap_err().kind, "protocol");
    }
    assert!(v.current_store().unwrap().chat(CHAT).unwrap().is_none());
    h.push(page(json!([hit("om_hit", 2_000)])));
    h.push(page(json!([])));
    v.read_window(&g, CHAT).unwrap();
    search(&h, json!(["om_hit"]));
    assert!(v.collect_mentions(BASE).unwrap());
    let m = v.list_messages(CHAT, None).unwrap();
    assert_eq!(m.len(), 1);
    assert!(m[0].get("mentionBackfill").is_none());
    assert_eq!(h.calls("getMessage").len(), 5);
}

#[test]
fn search_batches_never_cross_the_live_inherited_groups_even_when_one_page_is_bad() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let (mut v, _) = setup(&root, &h, "topic");
    let mut groups = vec![oracle()["directory"][0].clone()];
    for i in 0..15 {
        groups.push(merged(
            oracle()["directory"][1].clone(),
            &json!({"chatId":format!("oc_{i:02}"),"groupMessageType":"chat"}),
        ));
    }
    *h.directory.lock().unwrap() = page(json!(groups));
    discover(&mut v);
    for (i, patch) in [
        json!({"selected":false}),
        json!({"paused":true}),
        json!({"expiresAtMs":BASE}),
        json!({"readMode":"custom"}),
        json!({"readMode":"off"}),
    ]
    .into_iter()
    .enumerate()
    {
        v.save_permission(
            &format!("oc_{i:02}"),
            &merged(
                json!({"selected":true,"readMode":"inherit","decision":"allowed"}),
                &patch,
            ),
        )
        .unwrap();
    }
    let allowed: Vec<_> = v
        .mention_groups()
        .unwrap()
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    assert_eq!(allowed.len(), 11);
    assert_eq!(allowed[0], "oc_05");
    assert_eq!(allowed.last().unwrap(), CHAT);
    // Valid in a different batch is still invalid for this result.
    search(&h, json!(["om_outside"]));
    read(&h, hit("om_outside", 13_000));
    search(&h, json!(["om_inside"]));
    read(&h, hit("om_inside", 14_000));
    assert_eq!(v.collect_mentions(BASE).unwrap_err().kind, "protocol");
    let calls = h.calls("searchMentions");
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0]["chatIds"], json!(&allowed[..10]));
    assert_eq!(calls[1]["chatIds"], json!([CHAT]));
    assert_eq!(calls[0]["endTimeSec"], calls[1]["endTimeSec"]);
    let rows = v.list_messages(CHAT, None).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["messageId"], "om_inside");
    search(&h, json!(["om_unthreaded"]));
    read(
        &h,
        merged(
            peer("om_unthreaded", 25_000),
            &json!({"chatId":"oc_05","mentionOpenIds":[OWNER]}),
        ),
    );
    search(&h, json!([]));
    assert!(v.collect_mentions(BASE).unwrap());
    let ordinary = v.list_messages("oc_05", None).unwrap();
    assert!(ordinary[0]["threadId"].is_null());
}

#[test]
fn cancelled_expired_or_revoked_search_cannot_handoff_unverified_ids() {
    for stop in ["cancel", "expire", "revoke", "pause", "lost_scope"] {
        let root = Scratch::new();
        let h = Mock::fixture();
        let (mut v, g) = setup(&root, &h, "topic");
        if stop == "expire" {
            let p = json!({"chatId":CHAT,"selected":true,"readMode":"inherit","paused":false,
              "marker":false,"actions":{},"decision":"allowed","expiresAtMs":h.now()+1_000});
            call(&mut v, "chats.update", p);
            h.advance_on_page.store(1_000, SeqCst);
        }
        if stop == "cancel" {
            h.cancel_on_page.store(true, SeqCst);
        }
        for token in ["q1", "q2", "q3"] {
            next(&h, token)
        }
        search(&h, json!(["om_must_not_read"]));
        if matches!(stop, "expire" | "cancel") {
            let error = v.collect_mentions(BASE).unwrap_err();
            assert_eq!(
                error.kind,
                if stop == "expire" {
                    "permission"
                } else {
                    "process"
                }
            );
        } else {
            assert!(!v.collect_mentions(BASE).unwrap());
            match stop {
                "revoke" => {
                    call(&mut v, "reading.revoke", json!({"grantId":g}));
                }
                "pause" => {
                    call(&mut v, "reading.pause", json!({"grantId":g,"paused":true}));
                }
                "lost_scope" => {
                    h.status.lock().unwrap()["data"]["scopes"] = json!(feishu::READ_SCOPES);
                }
                _ => unreachable!(),
            }
            assert_eq!(v.collect_mentions(BASE).unwrap_err().kind, "permission");
        }
        assert!(h.calls("getMessage").is_empty());
        assert!(v.inbox.monitor.mentions.is_none());
        assert!(v.list_messages(CHAT, None).unwrap().is_empty());
    }
}

#[test]
fn a_newly_mentioned_thread_is_revisited_first_and_a_failed_quote_never_blocks_the_hit() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let (mut v, g) = setup(&root, &h, "topic");
    let rows: Vec<_> = (0..4)
        .map(|i| {
            merged(
                peer(&format!("om_{i}"), 1000 + i),
                &json!({"threadId":format!("omt_{i}")}),
            )
        })
        .collect();
    h.push(page(json!(rows)));
    for _ in 0..3 {
        h.push(page(json!([])))
    }
    v.read_window(&g, CHAT).unwrap();
    h.advance(31_000);
    search(&h, json!(["om_hit"]));
    let m = merged(
        hit("om_hit", 32_000),
        &json!({"parentId":"om_parent","rootId":"om_root"}),
    );
    read(&h, m.clone());
    h.reads
        .lock()
        .unwrap()
        .push_back(json!({"ok":false,"kind":"network"}));
    assert!(v.collect_mentions(BASE + 29_000).unwrap());
    let store = v.current_store().unwrap();
    assert!(store.known_message("om_hit").unwrap());
    assert!(!store.known_message("om_parent").unwrap());
    h.push(page(json!([])));
    h.push(page(json!([m])));
    h.push(page(json!([])));
    h.push(page(json!([])));
    v.read_window(&g, CHAT).unwrap();
    assert_eq!(h.calls("listMessages")[5]["threadId"], "omt_old");
    assert_eq!(v.list_messages(CHAT, None).unwrap().len(), 5);
    assert_eq!(v.chats().unwrap()[0]["activity"]["unreadCount"], 5);
}

#[test]
fn quote_throttling_commits_the_verified_hit_and_retries_only_missing_candidates() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let (mut v, _) = setup(&root, &h, "topic");
    let ids = json!(["om_hit", "om_wait"]);
    search(&h, ids.clone());
    read(
        &h,
        merged(hit("om_hit", 21_000), &json!({"parentId":"om_parent"})),
    );
    h.reads
        .lock()
        .unwrap()
        .push_back(json!({"ok":false,"kind":"rate_limit"}));
    assert_eq!(v.collect_mentions(BASE).unwrap_err().kind, "rate_limit");
    assert_eq!(v.list_messages(CHAT, None).unwrap().len(), 1);
    h.advance(60_000);
    search(&h, ids);
    read(&h, hit("om_wait", 22_000));
    assert!(v.collect_mentions(BASE).unwrap());
    assert_eq!(h.calls("getMessage")[2]["messageId"], "om_wait");
    assert_eq!(v.list_messages(CHAT, None).unwrap().len(), 2);
}

#[test]
fn stale_in_memory_continuation_restarts_inside_retention_instead_of_fetching_old_ids() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let (mut v, _) = setup(&root, &h, "topic");
    for token in ["a", "b", "c"] {
        next(&h, token)
    }
    search(&h, json!(["om_unverified"]));
    assert!(!v.collect_mentions(BASE).unwrap());
    h.advance(8 * DAY);
    search(&h, json!(["om_recent"]));
    read(&h, hit("om_recent", 8 * DAY));
    assert!(v.collect_mentions(BASE).unwrap());
    assert_eq!(
        h.calls("searchMentions")[4]["startTimeSec"],
        (h.now() - 7 * DAY) / 1000
    );
    assert_eq!(
        h.calls("getMessage"),
        vec![json!({"messageId":"om_recent"})]
    );
}
