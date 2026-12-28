//! Seed the previous on-disk format, bypassing today's save and review checks.
use super::*;

fn insert_old(v: &Service, m: &V) {
    let sql = if yes(&m["pending"]) {
        "INSERT INTO agent_memory_proposals VALUES (?,?,?,?)"
    } else {
        "INSERT INTO agent_memories VALUES (?,?,?,?,0)"
    };
    v.db.execute(
        sql,
        params![
            s(&m["memoryId"]),
            s(&m["accountKey"]),
            s(&m["chatId"]),
            m.to_string()
        ],
    )
    .unwrap();
}

#[test]
fn two_categories_preserve_every_record_and_the_actual_audience_across_restarts() {
    let (dir, h, mut v) = setup_with_second_group(true);
    let owner = v.active_key().unwrap();
    let knowledge = json!({"category":"knowledge","kind":"fact"});
    let preference = json!({"category":"preference","kind":"owner_preference"});
    let mut expected = Vec::new();
    // The same text and scope must not cause an implicit merge. In particular,
    // old experience rows carried the same kind as global-capable preferences.
    for (id, original, target) in [
        (
            "rule",
            json!({"category":"knowledge","kind":"fact"}),
            &knowledge,
        ),
        ("case", json!({"category":"experience"}), &knowledge),
        (
            "selected",
            json!({
                "category":"experience","allowedChatIds":[OTHER_GROUP,GROUP],
                "source":{"type":"merged","messageIds":["om_old"],"origins":[
                    {"type":"scheduled","chatId":PERSON,"messageIds":["om_old"],"updatedAtMs":NOW-DAY},
                    {"type":"owner_gui","chatId":GROUP,"messageIds":[],"updatedAtMs":NOW}
                ]}
            }),
            &knowledge,
        ),
        (
            "local",
            json!({"category":"habit","allowedChatIds":[]}),
            &preference,
        ),
        (
            "all",
            json!({"category":"style","scope":"global","allowedChatIds":[GROUP,PERSON]}),
            &preference,
        ),
        (
            "off",
            json!({"category":"habit","scope":"global","disabled":true}),
            &preference,
        ),
        (
            "expired",
            json!({"category":"experience","expiresAtMs":NOW}),
            &knowledge,
        ),
        ("relation", json!({"kind":"relationship"}), &knowledge),
        (
            "review",
            json!({"source":{"type":"reply_review","messageIds":["om_review"]}}),
            &knowledge,
        ),
        (
            "manual",
            json!({"source":{"type":"owner_gui","messageIds":[]}}),
            &preference,
        ),
        (
            "waiting",
            json!({
                "category":"experience","trust":"third_party","pending":true,
                "conflict":true,"observations":2,"allowedChatIds":[GROUP],
                "source":{"type":"scheduled","messageIds":["om_waiting","om_other"],
                    "feedback":{"ref":"om_waiting","at":NOW}}
            }),
            &knowledge,
        ),
        (
            "other",
            json!({"accountKey":"second","category":"habit","allowedChatIds":[GROUP]}),
            &preference,
        ),
        (
            "queued",
            json!({
                "accountKey":"second","category":"style","trust":"third_party",
                "pending":true,"allowedChatIds":[],"disabled":true
            }),
            &preference,
        ),
    ] {
        let mut row = confirmed_row(&v, id, "先核实范围。");
        if original.get("category").is_none() {
            remove(&mut row, &["category", "scope"]);
        }
        extend(&mut row, original);
        insert_old(&v, &row);
        expected.push(merged(row, target));
    }
    v.db.execute(
        "INSERT INTO agent_memories VALUES ('deleted',?,?,'{}',1)",
        params![owner, PERSON],
    )
    .unwrap();
    for _ in 0..2 {
        drop(v);
        v = restore(&dir, &h);
        for account in [owner.as_str(), "second"] {
            let rows = |pending: bool| {
                expected
                    .iter()
                    .filter(|m| m["accountKey"] == account && yes(&m["pending"]) == pending)
                    .cloned()
                    .collect::<Vec<_>>()
            };
            let mut saved = rows(false);
            saved.reverse();
            assert_eq!(v.memories(account).unwrap(), saved);
            assert_eq!(v.proposals(account, None).unwrap(), rows(true));
        }
        assert!(v.db.exists(
            "SELECT 1 FROM agent_memories WHERE memory_id='deleted' AND deleted=1 AND memory_json='{}'",
            [],
        ).unwrap());
        for (chat, permitted) in [
            (
                PERSON,
                vec!["all", "case", "manual", "relation", "review", "rule"],
            ),
            (GROUP, vec!["all", "selected"]),
            (OTHER_GROUP, vec!["all", "selected"]),
            ("oc_unlisted", vec!["all"]),
        ] {
            let visible = learning::applicable(v.memories(&owner).unwrap(), chat, v.now());
            let mut ids: Vec<_> = visible.iter().map(|m| s(&m["memoryId"])).collect();
            ids.sort_unstable();
            assert_eq!(ids, permitted, "{chat}");
        }
    }
    call(
        &mut v,
        "memory.manage",
        json!({"memoryId":"all","action":"chat"}),
    );
    let restored = v
        .memories(&owner)
        .unwrap()
        .into_iter()
        .find(|m| m["memoryId"] == "all")
        .unwrap();
    assert_eq!(restored["scope"], "chat");
    assert_eq!(restored["allowedChatIds"], json!([GROUP, PERSON]));
    assert_eq!((h.count(), h.writes()), (0, 0));
}

#[test]
fn a_legacy_kind_only_edit_cannot_gain_access_to_additional_chats() {
    let (dir, h, v) = setup();
    let owner = v.active_key().unwrap();
    for (kind, ids) in [("fact", json!([GROUP])), ("relationship", json!([]))] {
        let mut m = confirmed_row(&v, kind, "先说明结论");
        extend(
            &mut m,
            json!({"category":"style","kind":kind,"scope":"global","allowedChatIds":ids}),
        );
        insert_old(&v, &m);
    }
    drop(v);
    let v = restore(&dir, &h);
    let rows = v.memories(&owner).unwrap();
    assert!(rows.iter().all(|m| m["scope"] == "chat"
        && m["category"] == "preference"
        && m["kind"] == "owner_preference"));
    assert_eq!(rows[0]["allowedChatIds"], json!([]));
    assert_eq!(rows[1]["allowedChatIds"], json!([GROUP]));
    assert_eq!(
        learning::applicable(rows.clone(), GROUP, v.now()),
        [rows[1].clone()]
    );
    assert!(learning::applicable(rows, PERSON, v.now()).is_empty());
}

#[test]
fn a_mismatched_legacy_id_cannot_overwrite_another_memory() {
    let (dir, h, v) = setup();
    let intact = confirmed_row(&v, "intact", "只属于这条记忆。");
    insert_old(&v, &intact);
    let mut broken = confirmed_row(&v, "intact", "旧版记录。");
    broken["category"] = json!("style");
    v.db.execute(
        "INSERT INTO agent_memories VALUES('different',?,?,?,0)",
        params![s(&broken["accountKey"]), PERSON, broken.to_string()],
    )
    .unwrap();
    drop(v);
    assert!(Service::open(&dir.0, h).is_err());
    let db = Connection::open(dir.0.join("client.sqlite")).unwrap();
    let preserved: String = db
        .query_row(
            "SELECT memory_json FROM agent_memories WHERE memory_id='intact'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(preserved, intact.to_string());
}

#[test]
fn interrupted_category_upgrade_rolls_back_both_tables_and_can_retry() {
    let (dir, h, v) = setup();
    let owner = v.active_key().unwrap();
    let saved = merged(
        confirmed_row(&v, "saved", "说明依据"),
        &json!({"category":"experience"}),
    );
    let pending = merged(
        confirmed_row(&v, "pending", "简洁"),
        &json!({"category":"style","trust":"third_party","pending":true}),
    );
    insert_old(&v, &saved);
    insert_old(&v, &pending);
    v.db.execute_batch(
        "CREATE TRIGGER interrupt_upgrade AFTER UPDATE ON agent_memory_proposals
        BEGIN SELECT RAISE(ABORT, 'fixture'); END;",
    )
    .unwrap();
    drop(v);
    assert!(Service::open(&dir.0, h.clone()).is_err());
    let db = Connection::open(dir.0.join("client.sqlite")).unwrap();
    for (table, original) in [
        ("agent_memories", saved),
        ("agent_memory_proposals", pending),
    ] {
        let raw: String = db
            .query_row(&format!("SELECT memory_json FROM {table}"), [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(raw, original.to_string());
    }
    db.execute_batch("DROP TRIGGER interrupt_upgrade").unwrap();
    drop(db);
    let v = restore(&dir, &h);
    assert_eq!(v.memories(&owner).unwrap()[0]["category"], "knowledge");
    assert_eq!(
        v.proposals(&owner, None).unwrap()[0]["category"],
        "preference"
    );
}

#[test]
fn migration_rebinds_only_current_suggestions_and_keep_decisions() {
    let (dir, h, v) = setup();
    let account = v.active_key().unwrap();
    let key = format!("organization:{account}");
    let pair = |prefix: &str, category: &str, scope: V| {
        ["a", "b"].map(|id| {
            let mut m = confirmed_row(&v, &format!("{prefix}-{id}"), "先记录错误信息。");
            m["category"] = json!(category);
            m["allowedChatIds"] = scope.clone();
            insert_old(&v, &m);
            m
        })
    };
    let [a, b] = pair("draft", "experience", json!([PERSON, GROUP]));
    let [c, d] = pair("kept", "habit", json!([PERSON]));
    let [mut e, f] = pair("stale", "style", json!([]));
    let title = "记录问题";
    let body = "先记录错误信息。";
    let draft = |x: &V, y: &V| {
        json!({
            "groupId":digest(&json!(["duplicate",x,y,title,body])),
            "kind":"duplicate","memoryIds":[x["memoryId"],y["memoryId"]],
            "title":title,"suggestedText":body
        })
    };
    let original = draft(&a, &b);
    e["text"] = json!("这条记录已经被编辑。");
    let stale = draft(&e, &f);
    let kept = json!({"groupId":digest(&json!(["conflict", c, d])),
        "kind":"conflict","memoryIds":[c["memoryId"], d["memoryId"]]});
    v.aset(&key, &json!({"groups":[original,stale],"kept":[kept]}))
        .unwrap();
    drop(v);
    let v = restore(&dir, &h);
    let migrated = v.aget(&key, V::Null).unwrap();
    let suggestions = v.agent_snapshot().unwrap()["memorySuggestions"].clone();
    assert_eq!(items(&suggestions).len(), 1);
    let group = &suggestions[0];
    assert_ne!(group["groupId"], original["groupId"]);
    assert_eq!(group["memoryIds"], original["memoryIds"]);
    assert_eq!(group["suggestedText"], body);
    assert_ne!(migrated["kept"][0]["groupId"], kept["groupId"]);
    drop(v);
    let mut v = restore(&dir, &h);
    assert_eq!(v.aget(&key, V::Null).unwrap(), migrated);
    assert_eq!(
        v.agent_snapshot().unwrap()["memorySuggestions"],
        suggestions
    );
    for rejected in [&original, &stale] {
        assert_eq!(
            request(
                &mut v,
                "memory.resolve",
                json!({"action":"keep","groupId":rejected["groupId"]})
            )["error"]["kind"],
            "conflict"
        );
    }
    call(
        &mut v,
        "memory.resolve",
        json!({"action":"merge","groupId":group["groupId"],"text":body}),
    );
    let saved = v.memories(&account).unwrap();
    let merged = saved.iter().find(|m| m["memoryId"] == "draft-a").unwrap();
    assert_eq!(merged["category"], "knowledge");
    assert_eq!(merged["kind"], "fact");
    assert_eq!(merged["allowedChatIds"], json!([PERSON, GROUP]));
    // The retained pair does not get proposed again. Only the edited
    // pair can be compared on a subsequent, explicitly requested scan.
    let scan = scan_with(&mut v, &h, &["duplicate"]);
    let ids = &scan["agent"]["memorySuggestions"][0]["memoryIds"];
    assert_eq!(ids, &json!(["stale-b", "stale-a"]));
    assert_eq!((h.count(), h.writes()), (1, 0));
}

#[test]
fn old_subtypes_can_be_compared_only_inside_the_same_category_and_scope() {
    let (dir, h, v) = setup();
    for (id, kind, ids) in [
        ("knowledge", "fact", json!([GROUP, PERSON])),
        ("experience", "owner_preference", json!([PERSON, GROUP])),
        ("habit", "owner_preference", json!([PERSON, GROUP])),
        ("style", "owner_preference", json!([PERSON, GROUP])),
        ("other", "owner_preference", json!([GROUP])),
    ] {
        let mut row = confirmed_row(&v, id, "先明确时间。");
        row["category"] = json!(if id == "other" { "habit" } else { id });
        row["kind"] = json!(kind);
        row["allowedChatIds"] = ids;
        insert_old(&v, &row);
    }
    drop(v);
    let mut v = restore(&dir, &h);
    let snapshot = scan_with(&mut v, &h, &["duplicate", "complement"]);
    let suggestions = &snapshot["agent"]["memorySuggestions"];
    assert_eq!(items(suggestions).len(), 2);
    assert_eq!(
        suggestions[0]["memoryIds"],
        json!(["experience", "knowledge"])
    );
    assert_eq!(suggestions[1]["memoryIds"], json!(["style", "habit"]));
    assert_eq!(v.memories(&v.active_key().unwrap()).unwrap().len(), 5);
}
