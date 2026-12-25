use super::*;

const WEEK: i64 = 7 * 86_400_000;

fn count(db: &Connection, sql: &str) -> i64 {
    db.query_row(sql, [], |r| r.get(0)).unwrap()
}

#[test]
fn retention_reclaims_large_stores_and_keeps_the_cursor_and_recent_rows() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let mut v = connected(&root, &h);
    let store = v.current_store().unwrap();
    let path = root
        .0
        .join("accounts")
        .join(&store.key)
        .join("messages.sqlite");
    let start = (BASE - WEEK) / 1000 - 60;
    store.select_chat(CHAT, "group", start).unwrap();
    store
        .commit_window(CHAT, (&[], &[]), start, true, &mut json!({}), BASE)
        .unwrap();
    store.db.execute(
        "WITH RECURSIVE nums(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM nums WHERE i<3200)
         INSERT INTO messages SELECT ?1,'om_bulk_'||i,?2,json_object('messageId','om_bulk_'||i,
          'chatId',?2,'createTimeMs',?3,'msgType','text','sender',json_object('type','user','id','ou_fixture'),
          'text',printf('%03500d',i)),?3,1,0 FROM nums",
        params![store.key,CHAT,BASE-WEEK-1]).unwrap();
    store
        .commit_window(
            CHAT,
            (&[peer("om_kept", -20)], &[]),
            BASE / 1000,
            false,
            &mut json!({}),
            BASE,
        )
        .unwrap();
    let cursor = store.chat(CHAT).unwrap();
    store
        .db
        .execute_batch("PRAGMA wal_checkpoint(TRUNCATE)")
        .unwrap();
    let original = path.metadata().unwrap().len();
    assert!(original > 8 * 1024 * 1024);
    v.retention_tick().unwrap();
    let after = path.metadata().unwrap().len();
    assert!(after < original / 2, "{original} -> {after}");
    println!("retention fixture messages.sqlite: {original} -> {after} bytes");
    drop(v);
    let v = Service::open(&root.0, h).unwrap();
    let store = v.current_store().unwrap();
    assert_eq!(store.chat(CHAT).unwrap(), cursor);
    assert_eq!(count(&store.db, "SELECT count(*) FROM messages"), 1);
    assert_eq!(
        store.stored_message(CHAT, "om_kept").unwrap().unwrap()["text"],
        "隔离测试"
    );
    assert_eq!(
        count(&store.db, "SELECT sum(messages) FROM inbox_traffic"),
        1
    );
}

#[test]
fn retention_backfills_once_and_counts_new_peers_independently_of_message_rows() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let mut v = connected(&root, &h);
    let grant = manual(&mut v);
    h.push(page(json!([peer("om_baseline", -1000)])));
    assert_eq!(run(&mut v, &grant)["ok"], true);
    let first = merged(
        peer("om_first", 1),
        &json!({"mentionOpenIds":["ou_fixture_owner"]}),
    );
    let second = merged(peer("om_second", 2), &json!({"mentionsAll":true}));
    h.advance(1000);
    h.push(page(json!([
        first,
        first,
        second,
        merged(
            peer("om_mine", 3),
            &json!({"sender":{"id":"ou_fixture_owner","type":"user"}})
        ),
        merged(peer("om_system", 4), &json!({"msgType":"system"})),
        merged(peer("om_recalled", 5), &json!({"deleted":true})),
        merged(peer("om_erased", 6), &json!({"bodyDeleted":true}))
    ])));
    assert_eq!(run(&mut v, &grant)["ok"], true);
    h.advance(1000);
    h.push(page(json!([first, peer("om_late", 7)])));
    assert_eq!(run(&mut v, &grant)["ok"], true);
    let expected = v.data_counts().unwrap()["traffic"].clone();
    assert_eq!(expected["days"][6]["group"], 3);
    assert_eq!(expected["days"][6]["mentions"], 2);
    assert_eq!(expected["activeToday"], 1);
    let db = &v.current_store().unwrap().db;
    assert_eq!(count(db, "SELECT count(*) FROM inbox_traffic"), 1);
    // Simulate the table set from before this feature.
    db.execute_batch("DROP TABLE inbox_traffic").unwrap();
    drop(v);
    for i in 0..3 {
        let mut v = Service::open(&root.0, h.clone()).unwrap();
        if i == 1 {
            // Prove the chart works without messages, including after restart.
            v.current_store()
                .unwrap()
                .db
                .execute_batch("DELETE FROM messages")
                .unwrap();
        }
        call(&mut v, "runtime.startup", json!({}));
        v.connection_tick().unwrap();
        assert_eq!(v.data_counts().unwrap()["traffic"], expected);
    }
}

#[test]
fn retention_uses_message_time_and_runs_offline_only_after_startup() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let mut v = connected(&root, &h);
    let grant = manual(&mut v);
    h.push(page(json!([])));
    assert_eq!(run(&mut v, &grant)["ok"], true);
    h.advance(1000);
    h.push(page(json!([
        peer("om_expired", 1),
        peer("om_edge", 2),
        peer("om_fresh", 3)
    ])));
    assert_eq!(run(&mut v, &grant)["ok"], true);
    let cursor = v.current_store().unwrap().chat(CHAT).unwrap().unwrap();
    call(&mut v, "runtime.pause", json!({"paused":true}));
    drop(v);
    h.at.store(BASE + WEEK + 2, SeqCst);
    let mut v = Service::open(&root.0, h.clone()).unwrap();
    v.tick().unwrap();
    assert_eq!(v.list_messages(CHAT, None).unwrap().len(), 3);
    call(&mut v, "runtime.startup", json!({}));
    v.connection_tick().unwrap();
    let calls = h.methods.lock().unwrap().len();
    v.tick().unwrap();
    let ids = |v: &Service| {
        v.list_messages(CHAT, None)
            .unwrap()
            .into_iter()
            .map(|m| s(&m["messageId"]).to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(&v), ["om_edge", "om_fresh"]);
    assert_eq!(v.chats().unwrap()[0]["activity"]["unreadCount"], 2);
    assert_eq!(count(&v.db, "SELECT count(*) FROM inbox_unread"), 2);
    assert_eq!(
        v.current_store().unwrap().chat(CHAT).unwrap().unwrap(),
        cursor
    );
    let revision = v.revision().unwrap();
    v.tick().unwrap();
    assert_eq!(v.revision().unwrap(), revision);
    h.advance(15 * 60_000);
    v.tick().unwrap();
    assert!(ids(&v).is_empty());
    assert_eq!(count(&v.db, "SELECT count(*) FROM inbox_unread"), 0);
    assert_eq!(h.methods.lock().unwrap().len(), calls);
    let store = v.current_store().unwrap();
    let fresh = store
        .commit_window(
            CHAT,
            (&[peer("om_fresh", 3)], &[]),
            h.now() / 1000,
            false,
            &mut json!({}),
            h.now(),
        )
        .unwrap();
    assert!(fresh.is_empty());
    assert_eq!(count(&store.db, "SELECT count(*) FROM messages"), 0);
    h.advance(2 * 86_400_000);
    v.tick().unwrap();
    assert_eq!(
        count(
            &v.current_store().unwrap().db,
            "SELECT count(*) FROM inbox_traffic"
        ),
        0
    );
}

#[test]
fn retention_rolls_back_both_stores_if_cleaning_an_index_fails() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let mut v = connected(&root, &h);
    let id = manual(&mut v);
    h.push(page(json!([])));
    assert_eq!(run(&mut v, &id)["ok"], true);
    h.advance(1000);
    h.push(page(json!([peer("om_old", 1)])));
    assert_eq!(run(&mut v, &id)["ok"], true);
    h.advance(9 * 86_400_000);
    v.db.execute_batch(
        "CREATE TEMP TRIGGER interrupt_expiry BEFORE DELETE ON inbox_unread
        BEGIN SELECT RAISE(ABORT,'test interruption'); END;",
    )
    .unwrap();
    assert!(v.retention_tick().is_err());
    assert_eq!(v.list_messages(CHAT, None).unwrap().len(), 1);
    assert_eq!(count(&v.db, "SELECT count(*) FROM runs"), 2);
    assert_eq!(count(&v.db, "SELECT count(*) FROM inbox_unread"), 1);
    assert_eq!(
        count(
            &v.current_store().unwrap().db,
            "SELECT count(*) FROM sync_runs"
        ),
        2
    );
    assert_eq!(
        count(
            &v.current_store().unwrap().db,
            "SELECT sum(messages) FROM inbox_traffic"
        ),
        1
    );
    v.db.execute_batch("DROP TRIGGER interrupt_expiry").unwrap();
    v.retention_tick().unwrap();
    assert!(v.list_messages(CHAT, None).unwrap().is_empty());
    assert_eq!(count(&v.db, "SELECT count(*) FROM runs"), 0);
    assert_eq!(count(&v.db, "SELECT count(*) FROM inbox_unread"), 0);
}

#[test]
fn retention_batches_sent_copies_and_only_prunes_settled_orphan_usage() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let mut v = connected(&root, &h);
    let store = v.current_store().unwrap();
    let old = BASE - WEEK - 1;
    store
        .db
        .execute(
            "WITH RECURSIVE nums(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM nums WHERE i<502)
         INSERT INTO operations SELECT ?1,'op'||i,'approval'||i,json_object('text','旧回复',
            'authorization',json_object('text','旧回复')),'uuid'||i,'verified','om_'||i,
            'response',CASE WHEN i=502 THEN ?3 ELSE ?2 END,?2 FROM nums",
            params![store.key, old, BASE],
        )
        .unwrap();
    for (id, usage) in [
        ("api", json!({"totalTokens":32})),
        ("codex", json!({"known":true,"totalTokens":51})),
        ("unknown", json!({"known":false})),
    ] {
        v.db.execute(
            "INSERT INTO agent_calls VALUES (?,'finished','policy',1,'completed',0,?,?)",
            params![id, usage.to_string(), old],
        )
        .unwrap();
    }
    v.retention_tick().unwrap();
    let db = &v.current_store().unwrap().db;
    assert_eq!(
        count(
            db,
            "SELECT count(*) FROM operations WHERE last_result_json IS NULL
                AND length(json_extract(operation_json,'$.contentSha256'))=64
                AND json_type(operation_json,'$.text') IS NULL
                AND json_type(operation_json,'$.authorization.text') IS NULL"
        ),
        501
    );
    assert!(
        db.exists(
            "SELECT 1 FROM operations WHERE operation_id='op502'
             AND json_extract(operation_json,'$.text')='旧回复'",
            []
        )
        .unwrap()
    );
    assert_eq!(count(&v.db, "SELECT count(*) FROM agent_calls"), 1);
    assert!(
        v.db.exists("SELECT 1 FROM agent_calls WHERE call_id='unknown'", [])
            .unwrap()
    );
}

#[test]
fn retention_bounds_both_run_logs_without_resetting_grants_or_live_runs() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let mut v = connected(&root, &h);
    let grant = manual(&mut v);
    let account = v.active_key().unwrap();
    let old = BASE - WEEK - 1;
    let store = v.current_store().unwrap();
    store
        .db
        .execute(
            "WITH RECURSIVE nums(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM nums WHERE i<1005)
         INSERT INTO sync_runs(account_key,chat_id,summary_json)
         SELECT ?1,?2,json_object('completedAtMs',?3-1005+i) FROM nums",
            params![account, CHAT, BASE],
        )
        .unwrap();
    v.db.execute(
        "WITH RECURSIVE nums(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM nums WHERE i<1005)
         INSERT INTO runs(run_id,account_key,grant_id,chat_id,status,started_ms)
         SELECT 'r'||i,?1,?2,?3,'complete',?4-1005+i FROM nums",
        params![account, grant, CHAT, BASE],
    )
    .unwrap();
    v.db.execute(
        "INSERT INTO runs(run_id,account_key,grant_id,chat_id,status,started_ms)
         VALUES('live',?1,?2,?3,'running',?4)",
        params![account, grant, CHAT, old],
    )
    .unwrap();
    let grants = v.grants().unwrap();
    v.retention_tick().unwrap();
    assert_eq!(
        count(&v.db, "SELECT count(*) FROM runs WHERE status='complete'"),
        1000
    );
    assert_eq!(
        count(
            &v.current_store().unwrap().db,
            "SELECT min(id) FROM sync_runs"
        ),
        6
    );
    h.advance(WEEK + 1);
    v.retention_tick().unwrap();
    assert_eq!(count(&v.db, "SELECT count(*) FROM runs"), 1);
    assert!(
        v.db.exists("SELECT 1 FROM runs WHERE run_id='live'", [])
            .unwrap()
    );
    assert_eq!(
        count(
            &v.current_store().unwrap().db,
            "SELECT count(*) FROM sync_runs"
        ),
        0
    );
    assert_eq!(v.grants().unwrap()[0]["usage"], grants[0]["usage"]);
}
