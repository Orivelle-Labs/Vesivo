use super::*;
use chrono::{Local, TimeZone};

fn add(store: &Store, at: i64, rows: &[V], quotes: &[V]) {
    let first = store.chat(CHAT).unwrap().is_none();
    if first {
        store.select_chat(CHAT, "group", at / 1000 - 60).unwrap();
    }
    store
        .commit_window(CHAT, (rows, quotes), at / 1000, first, &mut json!({}), at)
        .unwrap();
}

fn pending(store: &Store, id: &str, at: i64) -> V {
    let proposal =
        json!({"operationId":id,"chatId":CHAT,"text":"测试记录","authorization":{"approvalId":id}});
    let op = store.prepare_send(&proposal, id, at).unwrap();
    store.claim_send(&op, at).unwrap();
    store
        .finish_send(&op, "unknown", None, &V::Null, at)
        .unwrap()
}

fn check(v: &V, expected: [i64; 4]) {
    assert_eq!(
        *v,
        json!({"messageCount":expected[0],"bodyCount":expected[1],
        "operationCount":expected[2],"unknownCount":expected[3]})
    );
}

fn reset(v: &mut Service) -> V {
    call(
        v,
        "data.resetCounts",
        json!({"confirm":"RESET_DATA_COUNTS"}),
    )["data"]
        .clone()
}

#[test]
fn exact_counters_cross_the_javascript_integer_boundary_without_rounding() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let mut v = connected(&root, &h);
    v.current_store()
        .unwrap()
        .db
        .execute(
            "UPDATE data_counters SET messages=9007199254740993,bodies=9007199254740991,
            month_messages=9007199254740992,month_bodies=9007199254740990",
            [],
        )
        .unwrap();
    let snap = v.snapshot().unwrap();
    let stats = &snap["data"]["counts"];
    assert_eq!(stats["total"]["messageCount"], "9007199254740993");
    assert_eq!(stats["period"]["messageCount"], "9007199254740992");
    assert_eq!(stats["total"]["bodyCount"], 9007199254740991_i64);
    assert_eq!(snap["data"]["messageCount"], 0);
    check(&reset(&mut v)["counts"]["total"], [0; 4]);
}

#[test]
fn reset_zeros_both_views_preserves_records_and_survives_restart() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let mut v = connected(&root, &h);
    let store = v.current_store().unwrap();
    let msg = peer("om_before", -1);
    add(store, BASE, std::slice::from_ref(&msg), &[]);
    let old = pending(store, "op_before", BASE);
    let before = v.data_counts().unwrap();
    check(&before["counts"]["total"], [1, 1, 1, 1]);
    let empty = reset(&mut v);
    for view in ["total", "period"] {
        check(&empty["counts"][view], [0; 4]);
    }
    assert_eq!(empty["counts"]["resetAtMs"], BASE);
    assert_eq!(empty["counts"]["periodStartMs"], BASE);
    for key in [
        "messageCount",
        "bodyCount",
        "operationCount",
        "unknownCount",
        "traffic",
    ] {
        assert_eq!(empty[key], before[key]);
    }
    let store = v.current_store().unwrap();
    assert_eq!(
        store.stored_message(CHAT, "om_before").unwrap().unwrap()["text"],
        msg["text"]
    );
    assert_eq!(store.operation("op_before").unwrap().unwrap(), old);
    // The clock has not advanced. Only the new message and operation count.
    add(store, BASE, &[msg, peer("om_after", 0)], &[]);
    pending(store, "op_after", BASE);
    let fresh = v.data_counts().unwrap();
    check(&fresh["counts"]["total"], [1, 1, 1, 1]);
    check(&fresh["counts"]["period"], [1, 1, 1, 1]);
    assert_eq!(fresh["unknownCount"], 2);
    store
        .finish_send(&old, "verified", Some("om_out"), &V::Null, BASE)
        .unwrap();
    assert_eq!(v.data_counts().unwrap()["unknownCount"], 1);
    assert_eq!(v.data_counts().unwrap()["counts"], fresh["counts"]);
    drop(v);
    let mut v = Service::open(&root.0, h).unwrap();
    assert_eq!(v.data_counts().unwrap()["counts"], fresh["counts"]);
    let cleared = call(&mut v, "data.deleteBodies", json!({}));
    assert_eq!(cleared["data"]["bodyCount"], 0);
    assert_eq!(cleared["data"]["counts"], fresh["counts"]);
    check(&reset(&mut v)["counts"]["total"], [0; 4]);
    assert_eq!(v.data_counts().unwrap()["unknownCount"], 1);
}

#[test]
fn monthly_additions_roll_over_and_ignore_duplicate_or_promoted_quotes() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let v = connected(&root, &h);
    let next = Local
        .with_ymd_and_hms(2027, 1, 1, 0, 0, 0)
        .earliest()
        .unwrap()
        .timestamp_millis();
    let store = v.current_store().unwrap();
    h.at.store(next - 1, SeqCst);
    let quote = peer("om_parent", next - BASE - 2000);
    let child = peer("om_child", next - BASE - 1000);
    add(store, next - 1, &[child], &[quote.clone(), quote.clone()]);
    pending(store, "op_previous", next - 1);
    check(&v.data_counts().unwrap()["counts"]["period"], [1, 2, 1, 1]);
    h.at.store(next, SeqCst);
    let data = v.data_counts().unwrap();
    check(&data["counts"]["total"], [1, 2, 1, 1]);
    check(&data["counts"]["period"], [0; 4]);
    assert_eq!(data["counts"]["periodStartMs"], next);
    let mut image = peer("om_pic", next - BASE);
    image.as_object_mut().unwrap().remove("text");
    image["imageKeys"] = json!(["img_sample"]);
    add(store, next, &[quote, image], &[]);
    pending(store, "op_jan", next);
    let data = v.data_counts().unwrap();
    check(&data["counts"]["total"], [3, 3, 2, 2]);
    check(&data["counts"]["period"], [2, 1, 1, 1]);
}

#[test]
fn earlier_database_is_imported_once_and_retention_does_not_reverse_additions() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let v = connected(&root, &h);
    let db = v.current_store().unwrap();
    add(db, BASE, &[peer("om_history", -10)], &[peer("om_ref", -20)]);
    db.db.execute_batch("DROP TABLE data_counters").unwrap();
    drop(v);
    let mut v = Service::open(&root.0, h.clone()).unwrap();
    let known = v.data_counts().unwrap();
    check(&known["counts"]["total"], [1, 2, 0, 0]);
    check(&known["counts"]["period"], [1, 2, 0, 0]);
    h.advance(8 * 86_400_000);
    v.retention_tick().unwrap();
    let after = v.data_counts().unwrap();
    assert_eq!(after["messageCount"], 0);
    assert_eq!(after["bodyCount"], 0);
    assert_eq!(after["counts"]["total"], known["counts"]["total"]);
    drop(v);
    let v = Service::open(&root.0, h).unwrap();
    assert_eq!(v.data_counts().unwrap()["counts"], after["counts"]);
}

#[test]
fn legacy_counter_import_uses_the_latest_quote_then_rolls_over_on_first_addition() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let v = connected(&root, &h);
    let store = v.current_store().unwrap();
    let jan = Local
        .with_ymd_and_hms(2027, 1, 1, 0, 0, 0)
        .earliest()
        .unwrap()
        .timestamp_millis();
    add(store, jan - 1, &[peer("om_dec", jan - 1 - BASE)], &[]);
    add(store, jan + 1, &[], &[peer("om_jan_quote", jan - BASE)]);
    store.db.execute_batch("DROP TABLE data_counters").unwrap();
    drop(v);

    h.at.store(jan + 1, SeqCst);
    let v = Service::open(&root.0, h.clone()).unwrap();
    let stats = &v.data_counts().unwrap()["counts"];
    check(&stats["total"], [1, 2, 0, 0]);
    check(&stats["period"], [0, 1, 0, 0]);
    assert_eq!(stats["periodStartMs"], jan);
    h.advance(35 * 86_400_000);
    check(&v.data_counts().unwrap()["counts"]["period"], [0; 4]);
    let feb = h.now();
    add(
        v.current_store().unwrap(),
        feb,
        &[peer("om_feb", feb - BASE)],
        &[],
    );
    let stats = &v.data_counts().unwrap()["counts"];
    check(&stats["total"], [2, 3, 0, 0]);
    check(&stats["period"], [1, 1, 0, 0]);
}

#[test]
fn legacy_counter_import_accepts_empty_stores_and_undated_or_future_quotes() {
    for (body, total, period) in [
        (None, 0, 0),
        (Some(json!({"text":"缺少日期"})), 1, 0),
        (
            Some(json!({"text":"设备时间异常","createTimeMs":i64::MAX})),
            1,
            1,
        ),
    ] {
        let root = Scratch::new();
        let h = Mock::fixture();
        let v = connected(&root, &h);
        let store = v.current_store().unwrap();
        if let Some(quote) = body {
            store
                .db
                .execute(
                    "INSERT INTO message_quotes VALUES (?,?, 'om_ref',?)",
                    params![store.key, CHAT, quote.to_string()],
                )
                .unwrap();
        }
        store.db.execute_batch("DROP TABLE data_counters").unwrap();
        drop(v);
        let v = Service::open(&root.0, h).unwrap();
        let stats = &v.data_counts().unwrap()["counts"];
        check(&stats["total"], [0, total, 0, 0]);
        check(&stats["period"], [0, period, 0, 0]);
    }
}

#[test]
fn reset_requires_current_owner_exact_revision_and_explicit_confirmation() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let mut logged_out = Service::open(&root.0, h.clone()).unwrap();
    let params = json!({"confirm":"RESET_DATA_COUNTS"});
    assert_eq!(
        request(&mut logged_out, "data.resetCounts", params.clone())["error"]["kind"],
        "auth"
    );
    drop(logged_out);
    let mut v = connected(&root, &h);
    let first = v.active_key().unwrap();
    add(
        v.current_store().unwrap(),
        BASE,
        &[peer("om_first", -1)],
        &[],
    );
    let original = v.data_counts().unwrap()["counts"].clone();
    let stale = json!({"method":"data.resetCounts","params":params,"requestId":v.id(),
        "expectedRevision":v.revision().unwrap()});
    for invalid in [
        json!({}),
        json!({"confirm":"ERASE_ALL_LOCAL_DATA"}),
        json!({"confirm":"RESET_DATA_COUNTS","account":"other"}),
    ] {
        assert_eq!(request(&mut v, "data.resetCounts", invalid)["ok"], false);
    }
    assert_eq!(v.data_counts().unwrap()["counts"], original);
    let second = accounts::prepare_second(&mut v);
    call(&mut v, "connection.confirmIdentity", json!({}));
    assert_eq!(v.active_key().unwrap(), second);
    add(
        v.current_store().unwrap(),
        BASE,
        &[peer("om_second", -1)],
        &[],
    );
    assert_eq!(v.handle(&stale, false)["error"]["kind"], "conflict");
    check(&v.data_counts().unwrap()["counts"]["total"], [1, 1, 0, 0]);
    check(&reset(&mut v)["counts"]["total"], [0; 4]);
    let other = &v.inbox.stores[&first];
    assert_eq!(
        other
            .db
            .query_row(
                "SELECT messages,bodies,reset_at_ms FROM data_counters WHERE account_key=?",
                [&first],
                |r| Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, Option<i64>>(2)?
                ))
            )
            .unwrap(),
        (1, 1, None)
    );
}
