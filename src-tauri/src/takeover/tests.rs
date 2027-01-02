use super::*;
use serde_json::json;
use std::os::unix::fs::{DirBuilderExt, symlink};
mod accounts;
mod history;

fn scratch() -> files::Work {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../.local");
    fs::DirBuilder::new()
        .mode(0o700)
        .recursive(true)
        .create(&root)
        .unwrap();
    files::Work::new(&root.canonicalize().unwrap()).unwrap()
}
// The disk tests run the service in our own process, with no worker
// subprocess to inherit the reservation. Cross-process handover has a
// separate test below and is also exercised by the package upgrade tests.
fn local_begin(data: &Path, version: &str, tx: Option<Uuid>) -> NativeResult<Takeover> {
    let mut guard = Takeover::begin(data, version, tx)?;
    guard.owners.clear();
    Ok(guard)
}
fn rw(data: &Path, id: &str) -> Connection {
    Connection::open(files::database(data, id).unwrap()).unwrap()
}
fn read_registration(data: &Path) -> Option<Registration> {
    Registration::read(&rw(data, "client")).unwrap()
}
fn complete(data: &Path, v: &str) -> Registration {
    let boot = local_begin(data, v, None).unwrap();
    catalog::trial(data).unwrap();
    boot.checked().unwrap();
    boot.commit().unwrap();
    boot.cleanup().unwrap();
    assert!(!Journal::path(data).exists());
    registered(data, v).unwrap();
    read_registration(data).unwrap()
}
fn legacy(data: &Path) -> String {
    catalog::trial(data).unwrap();
    rw(data, "native")
        .execute(
            "UPDATE active_model SET protocol='openai-chat-completions'",
            [],
        )
        .unwrap();
    let client = rw(data, "client");
    let bound = json!({"platform":"feishu","tenantId":"tenant1","appId":"cli_fixture","userOpenId":"ou_fixture","configInstance":"v1:🫖Ée\u{301}测试"});
    let key = vesivo_core::binding_key(&bound).unwrap();
    client
        .execute(
            "INSERT INTO accounts VALUES (?,?)",
            params![key, bound.to_string()],
        )
        .unwrap();
    client
        .execute(
            "INSERT INTO requests VALUES ('legacy','test','digest','started',NULL,123)",
            [],
        )
        .unwrap();
    let dir = data.join("accounts").join(&key);
    fs::DirBuilder::new()
        .mode(0o700)
        .recursive(true)
        .create(&dir)
        .unwrap();
    let messages = rw(data, &key);
    messages
        .execute_batch(include_str!(
            "../../../crates/vesivo-core/src/inbox/messages.sql"
        ))
        .unwrap();
    messages
        .execute(
            "INSERT INTO bindings VALUES (?,?)",
            params![key, bound.to_string()],
        )
        .unwrap();
    messages
        .execute(
            "INSERT INTO chats VALUES (?,'oc_test','group',1,20,1)",
            [&key],
        )
        .unwrap();
    messages.execute("INSERT INTO operations VALUES (?,'op','approval','{}','original-uuid','sending',NULL,NULL,123,123)",[&key]).unwrap();
    messages
        .execute(
            "INSERT INTO messages VALUES (?,'om_test','oc_test',?,123,1,0)",
            params![
                key,
                json!({"messageId":"om_test","text":"private payload","extension":"🌐"})
                    .to_string()
            ],
        )
        .unwrap();
    key
}
fn backup(data: &Path, tx: Uuid) -> PathBuf {
    let inputs = files::Inputs::inspect(data).unwrap();
    let root = data.join("updates");
    files::directory(&root, true).unwrap();
    let target = root.join(format!("backup-{tx}"));
    files::directory(&target, true).unwrap();
    for id in inputs.files.keys() {
        let db = inputs.probe(data, id).unwrap();
        files::copy_database(&db, &target.join(format!("{id}.sqlite"))).unwrap();
    }
    target
}
#[test]
fn memory_upgrade_matches_the_trial_and_rolls_back_to_the_exact_old_rows() {
    let dir = scratch();
    let data = &dir.0;
    let original = complete(data, "1.2.11");
    let saved = json!({"memoryId":"note","accountKey":"owner","chatId":"oc_a","trust":"owner",
        "category":"experience","kind":"owner_preference","scope":"chat","allowedChatIds":["oc_b","oc_a"],
        "text":"先核对记录","source":{"type":"scheduled","messageIds":["om_one"]},"expiresAtMs":null});
    let pending = json!({"memoryId":"draft","accountKey":"owner","chatId":"oc_a","trust":"third_party",
        "category":"style","kind":"owner_preference","scope":"chat","allowedChatIds":[],
        "pending":true,"text":"先讲结论","source":{"type":"reply_review","messageIds":["om_two"]}});
    let db = rw(data, "client");
    db.execute(
        "INSERT INTO agent_memories VALUES ('note','owner','oc_a',?,0)",
        [saved.to_string()],
    )
    .unwrap();
    db.execute(
        "INSERT INTO agent_memory_proposals VALUES ('draft','owner','oc_a',?)",
        [pending.to_string()],
    )
    .unwrap();
    drop(db);
    let rows = || {
        let db = rw(data, "client");
        ["agent_memories", "agent_memory_proposals"].map(|table| {
            db.query_row(&format!("SELECT memory_json FROM {table}"), [], |r| {
                r.get::<_, String>(0)
            })
            .unwrap()
        })
    };
    let before = rows();
    let tx = Uuid::new_v4();
    backup(data, tx);
    let boot = local_begin(data, "1.2.12", Some(tx)).unwrap();
    assert_eq!(rows(), before);
    catalog::trial(data).unwrap();
    boot.checked().unwrap();
    let migrated = rows();
    let mut knowledge = saved;
    knowledge["category"] = json!("knowledge");
    knowledge["kind"] = json!("fact");
    let mut preference = pending;
    preference["category"] = json!("preference");
    assert_eq!(migrated, [knowledge.to_string(), preference.to_string()]);
    rollback(data, "1.2.12", Some(tx)).unwrap();
    assert_eq!(rows(), before);
    assert_eq!(read_registration(data), Some(original));
    complete(data, "1.2.12");
    assert_eq!(rows(), migrated);
}

#[test]
fn upgrade_recovers_an_interrupted_focus_batch_without_changing_the_trial_seal() {
    let dir = scratch();
    let data = &dir.0;
    complete(data, "1.2.10");
    rw(data, "client")
        .execute_batch(
            r#"INSERT INTO focus_rules VALUES ('owner','oc_chat','{"ruleId":"watch"}');
               INSERT INTO focus_pending VALUES ('owner','oc_chat','om_msg',100,90,'running');"#,
        )
        .unwrap();
    complete(data, "1.2.11");
    let state: String = rw(data, "client")
        .query_row(
            "SELECT state FROM focus_pending WHERE account='owner' AND chat='oc_chat' AND mid='om_msg'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(state, "failed");
}
#[test]
fn development_cannot_claim_release_data_or_authorize_v5() {
    let dev = scratch();
    let registration = complete(&dev.0, "0.0.7");
    assert_eq!(registration.from, "fresh");
    assert_eq!(registration.target, DEVELOPMENT);
    assert_eq!(complete(&dev.0, "0.0.105"), registration);
    for release in [BRIDGE, "1.2.0"] {
        assert!(registered(&dev.0, release).is_err());
        assert!(local_begin(&dev.0, release, None).is_err());
        assert!(!Journal::path(&dev.0).exists());
    }
    let old = scratch();
    legacy(&old.0);
    let before = fs::read(old.0.join("client.sqlite")).unwrap();
    assert!(local_begin(&old.0, "0.0.101", None).is_err());
    assert_eq!(fs::read(old.0.join("client.sqlite")).unwrap(), before);
    assert_eq!(read_registration(&old.0), None);
    assert!(!Journal::path(&old.0).exists());
    let bridge = complete(&old.0, BRIDGE);
    assert!(local_begin(&old.0, "0.0.101", None).is_err());
    assert_eq!(read_registration(&old.0), Some(bridge));
}
#[test]
fn fresh_bridge_to_v5_and_repeat() {
    let dir = scratch();
    let data = &dir.0;
    let t = complete(data, BRIDGE);
    assert_eq!(t.from, "fresh");
    assert_eq!(t.target, "1.1.0");
    assert_eq!(complete(data, "1.1.0"), t);
    assert!(registered(data, "1.2.0").is_err());
    let r = complete(data, "1.2.0");
    assert_eq!(r.from, "1.1.0");
    assert_eq!(r.manifest_version, 5);
    assert_ne!(r.migration_id, t.migration_id);
    assert_eq!(complete(data, "1.2.0"), r);
    assert!(local_begin(data, "1.1.0", None).is_err());
    let other = scratch();
    assert_eq!(complete(&other.0, "1.2.0").from, "fresh");
}
#[test]
fn interrupted_bridge_prompts_for_the_same_version_before_v5() {
    for committed in [false, true] {
        let dir = scratch();
        let data = &dir.0;
        legacy(data);
        let boot = local_begin(data, BRIDGE, None).unwrap();
        if committed {
            catalog::trial(data).unwrap();
            boot.checked().unwrap();
            boot.commit().unwrap();
        }
        let journal = fs::read(Journal::path(data)).unwrap();
        let err = local_begin(data, "1.2.0", None).err().unwrap();
        assert_eq!(
            (err.kind, err.message),
            ("unsupported", updates::BRIDGE_REQUIRED)
        );
        assert_eq!(fs::read(Journal::path(data)).unwrap(), journal);
        assert_eq!(complete(data, BRIDGE).target, BRIDGE);
        assert_eq!(complete(data, "1.2.0").from, BRIDGE);
    }
}

#[test]
fn interrupted_scratch_publication_does_not_block_recovery_or_delete_unknown_data() {
    let dir = scratch();
    let data = &dir.0;
    fs::write(
        data.join("client.owner"),
        br#"{"pid":2147483646,"token":"obsolete"}"#,
    )
    .unwrap();
    let original = complete(data, BRIDGE);
    let updates = data.join("updates");
    let abandoned = updates.join(format!(".takeover-check-{}", Uuid::new_v4()));
    files::directory(&abandoned, true).unwrap();
    let pending = abandoned.join(format!(".takeover-write-{}", Uuid::new_v4()));
    files::create(&pending).unwrap();
    for _ in 0..2 {
        assert_eq!(complete(data, BRIDGE), original);
    }
    let marker = abandoned.join("scratch-owner.json");
    fs::rename(pending, &marker).unwrap();
    for partial in ["", "[{"] {
        fs::write(&marker, partial).unwrap();
        assert_eq!(complete(data, BRIDGE), original);
        assert_eq!(fs::read_to_string(&marker).unwrap(), partial);
    }
    let unknown = abandoned.join("unknown");
    fs::write(&unknown, "keep").unwrap();
    assert!(local_begin(data, BRIDGE, None).is_err());
    assert_eq!(fs::read_to_string(unknown).unwrap(), "keep");
}
#[test]
fn legacy_skip_refused_and_v0_account_migrates_in_place() {
    let dir = scratch();
    let data = &dir.0;
    let key = legacy(data);
    let originals = ["native", "client", &key].map(|id| {
        let path = files::database(data, id).unwrap();
        (
            Node::from(&path.metadata().unwrap()),
            fs::read(&path).unwrap(),
            path,
        )
    });
    let err = local_begin(data, "1.2.0", None).err().unwrap();
    assert_eq!(
        (err.kind, err.message),
        ("unsupported", updates::BRIDGE_REQUIRED)
    );
    assert!(!Journal::path(data).exists());
    let t = local_begin(data, BRIDGE, None).unwrap();
    for (_, bytes, path) in &originals {
        assert_eq!(&fs::read(path).unwrap(), bytes);
    }
    let content = fs::read_to_string(Journal::path(data)).unwrap();
    assert!(!content.contains("private payload"));
    assert!(!content.contains("original-uuid"));
    assert!(t.commit().is_err());
    let log = t.journal().unwrap();
    assert_eq!(log.files[&key].backup.as_ref().unwrap().version, 0);
    assert_eq!(log.files[&key].migrated.version, 1);
    log.inspect_backups(data).unwrap();
    catalog::trial(data).unwrap();
    t.checked().unwrap();
    assert_eq!(read_registration(data), None);
    t.commit().unwrap();
    t.cleanup().unwrap();
    assert_eq!(read_registration(data).unwrap().from, "legacy");
    for (node, _, path) in originals {
        assert_eq!(Node::from(&path.metadata().unwrap()), node);
    }
    let db = rw(data, &key);
    let (uuid, status): (String, String) = db
        .query_row("SELECT uuid,status FROM operations", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .unwrap();
    assert_eq!(
        (uuid.as_str(), status.as_str()),
        ("original-uuid", "unknown")
    );
    assert_eq!(
        db.query_row(
            "SELECT json_extract(message_json,'$.extension') FROM messages",
            [],
            |r| r.get::<_, String>(0)
        )
        .unwrap(),
        "🌐"
    );
    assert_eq!(
        db.query_row("SELECT checkpoint_sec FROM chats", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        20
    );
}

#[test]
fn prepared_boot_restores_all_changed_dbs_before_confirm_only() {
    let dir = scratch();
    let data = &dir.0;
    let key = legacy(data);
    let tx = Uuid::new_v4();
    backup(data, tx);
    let boot = local_begin(data, BRIDGE, Some(tx)).unwrap();
    let original = boot.journal().unwrap();
    assert!(local_begin(data, BRIDGE, Some(Uuid::new_v4())).is_err());
    assert!(rollback(data, BRIDGE, Some(Uuid::new_v4())).is_err());
    catalog::trial(data).unwrap();
    boot.checked().unwrap();
    assert!(boot.commit().is_err());
    rollback(data, BRIDGE, Some(tx)).unwrap();
    assert!(!Journal::path(data).exists());
    assert_eq!(read_registration(data), None);
    for (id, entry) in original.files {
        assert_eq!(
            catalog::seal(&rw(data, &id), &id).unwrap(),
            entry.backup.unwrap()
        );
    }
    let msg = rw(data, &key);
    assert_eq!(
        msg.query_row("SELECT status FROM operations", [], |r| r
            .get::<_, String>(0))
            .unwrap(),
        "sending"
    );
    assert_eq!(
        msg.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        0
    );
    drop(msg);
    rollback(data, BRIDGE, Some(tx)).unwrap();
}

#[test]
fn resumes_at_confirmation_registration_and_removed_pending() {
    let dir = scratch();
    let data = &dir.0;
    legacy(data);
    let tx = Uuid::new_v4();
    let updater = backup(data, tx);
    let boot = local_begin(data, BRIDGE, Some(tx)).unwrap();
    catalog::trial(data).unwrap();
    boot.checked().unwrap();
    files::create(&updater.join("confirmed")).unwrap();
    assert!(rollback(data, BRIDGE, Some(tx)).is_err());
    assert!(local_begin(data, "1.2.0", Some(tx)).is_err());
    let resume = local_begin(data, BRIDGE, Some(tx)).unwrap();
    assert_eq!(resume.migration, boot.migration);
    catalog::trial(data).unwrap();
    resume.checked().unwrap();
    resume.commit().unwrap();
    let registration = read_registration(data).unwrap();
    assert_eq!(resume.migration, Some(registration.migration_id));
    resume.commit().unwrap();
    fs::remove_dir_all(&updater).unwrap();
    assert!(rollback(data, BRIDGE, Some(tx)).is_err());
    assert_eq!(complete(data, BRIDGE), registration);
}

#[test]
fn restore_refuses_new_writes_and_corrupted_snapshots() {
    let dir = scratch();
    let data = &dir.0;
    let key = legacy(data);
    let boot = local_begin(data, BRIDGE, None).unwrap();
    catalog::trial(data).unwrap();
    let write = "INSERT INTO requests VALUES ('new','test','digest','completed',NULL,1234)";
    rw(data, "client").execute(write, []).unwrap();
    assert!(boot.checked().is_err());
    assert!(rollback(data, BRIDGE, None).is_err());
    assert_eq!(
        rw(data, "client")
            .query_row("SELECT count(*) FROM requests", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        2
    );
    assert_eq!(
        rw(data, &key)
            .query_row("SELECT status FROM operations", [], |r| r
                .get::<_, String>(0))
            .unwrap(),
        "unknown"
    );
    rw(data, "client")
        .execute("DELETE FROM requests WHERE request_id='new'", [])
        .unwrap();
    let path = boot
        .journal()
        .unwrap()
        .path_for_backup(data)
        .join("client.sqlite");
    fs::write(path, b"broken").unwrap();
    assert!(rollback(data, BRIDGE, None).is_err());
    assert!(local_begin(data, BRIDGE, None).is_err());
    assert!(Journal::path(data).exists());
}

#[test]
fn updater_backup_compared_by_row_content() {
    let dir = scratch();
    let data = &dir.0;
    legacy(data);
    let tx = Uuid::new_v4();
    let updater = backup(data, tx);
    rw(&updater, "client")
        .execute("UPDATE requests SET digest='rewritten'", [])
        .unwrap();
    assert!(local_begin(data, BRIDGE, Some(tx)).is_err());
    assert!(!Journal::path(data).exists());
    assert_eq!(
        rw(data, "client")
            .query_row("SELECT digest FROM requests", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "digest"
    );
}

#[test]
fn wal_only_rows_are_included_without_touching_original_sidecars() {
    let src = scratch();
    catalog::trial(&src.0).unwrap();
    let db = rw(&src.0, "client");
    db.execute_batch(
        "PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0;
        INSERT INTO requests VALUES ('wal','test','digest','started',NULL,123);",
    )
    .unwrap();
    let dir = scratch();
    let data = &dir.0;
    let names = ["client.sqlite", "client.sqlite-wal", "native.sqlite"];
    for name in names {
        fs::copy(src.0.join(name), data.join(name)).unwrap();
    }
    drop(db);
    let before = names.map(|name| fs::read(data.join(name)).unwrap());
    let boot = local_begin(data, BRIDGE, None).unwrap();
    for (name, bytes) in names.into_iter().zip(before) {
        assert_eq!(fs::read(data.join(name)).unwrap(), bytes);
    }
    assert!(!data.join("client.sqlite-shm").exists());
    let rows = boot.journal().unwrap().files["client"]
        .backup
        .as_ref()
        .unwrap()
        .counts["requests"];
    assert_eq!(rows, 1);
    catalog::trial(data).unwrap();
    boot.checked().unwrap();
    boot.commit().unwrap();
    boot.cleanup().unwrap();
    assert_eq!(
        rw(data, "client")
            .query_row(
                "SELECT status FROM requests WHERE request_id='wal'",
                [],
                |r| r.get::<_, String>(0)
            )
            .unwrap(),
        "interrupted"
    );
}

#[test]
fn fail_closed_on_missing_or_forged_databases_locks_and_space() {
    assert!(files::check_budget(1, 1024, 4).is_err());
    assert!(files::check_budget(u64::MAX, u64::MAX, 4).is_err());
    assert!(files::check_budget(9 * 1024 * 1024, 1024, 4).is_ok());
    let dir = scratch();
    let data = &dir.0;
    files::directory(&data.join("external"), true).unwrap();
    assert_eq!(
        local_begin(data, "1.2.0", None).err().unwrap().message,
        missing().message
    );
    assert!(!data.join("client.sqlite").exists());
    let key = legacy(data);
    for path in [
        data.join("client.owner"),
        data.join("accounts")
            .join(&key)
            .join("messages.sqlite.lock"),
    ] {
        let active = vesivo_core::Owner::acquire(path.clone()).unwrap();
        assert_eq!(
            local_begin(data, BRIDGE, None).err().unwrap().kind,
            "conflict"
        );
        drop(active);
        fs::write(&path, b"not-a-lock").unwrap();
        assert!(local_begin(data, BRIDGE, None).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"not-a-lock");
        fs::remove_file(path).unwrap();
    }
    let messages = files::database(data, &key).unwrap();
    let saved = data.join("saved.sqlite");
    fs::rename(&messages, &saved).unwrap();
    assert!(local_begin(data, BRIDGE, None).is_err());
    symlink(&saved, &messages).unwrap();
    assert!(local_begin(data, BRIDGE, None).is_err());
    fs::remove_file(&messages).unwrap();
    fs::rename(&saved, &messages).unwrap();
    rw(data, &key)
        .execute_batch("PRAGMA user_version=2")
        .unwrap();
    assert_eq!(
        local_begin(data, BRIDGE, None).err().unwrap().kind,
        "unsupported"
    );
    rw(data,&key).execute_batch("PRAGMA user_version=0; DROP INDEX messages_chat; CREATE INDEX messages_chat ON messages(chat_id);").unwrap();
    assert!(local_begin(data, BRIDGE, None).is_err());
    assert!(!Journal::path(data).exists());
}

#[test]
fn same_version_rebuilds_a_missing_unread_index() {
    let dir = scratch();
    complete(&dir.0, BRIDGE);
    rw(&dir.0, "client")
        .execute_batch("DROP TABLE inbox_unread")
        .unwrap();
    complete(&dir.0, BRIDGE);
    let db = rw(&dir.0, "client");
    assert!(db.table_exists(None, "inbox_unread").unwrap());
}

#[test]
fn same_version_upgrades_without_a_model_name_cache() {
    let dir = scratch();
    let data = &dir.0;
    complete(data, BRIDGE);
    rw(data, "native")
        .execute_batch("DROP TABLE model_display_names")
        .unwrap();
    complete(data, BRIDGE);
    let db = rw(data, "native");
    assert!(db.table_exists(None, "model_display_names").unwrap());
}

#[test]
fn model_metadata_published_offline_with_existing_key_reference_and_interrupted_jobs() {
    let dir = scratch();
    let data = &dir.0;
    let account = legacy(data);
    rw(data,"native").execute_batch("
        INSERT INTO model_config VALUES (1,'https://example.invalid/v1','offline-fixture','key-reference');
        INSERT INTO model_credentials VALUES ('key-reference','current');
        INSERT INTO native_receipts VALUES ('recover-me','model.save','started');
        DROP TABLE model_routes; DROP TABLE model_display_names; DROP TABLE key_protocol; DROP TABLE login_host; PRAGMA user_version=4;
    ").unwrap();
    let client = rw(data, "client");
    let task = json!({"accountKey":account,"chatId":"oc_test","taskId":"job","status":"running",
        "steps":[{"name":"model","status":"running"}],"opaqueExtension":"😀"});
    client
        .execute(
            "INSERT INTO agent_tasks VALUES ('job',?,'oc_test','original','running',?)",
            params![account, task.to_string()],
        )
        .unwrap();
    client
        .execute(
            "INSERT INTO agent_calls VALUES ('call','job','policy',1,'running',999,NULL,123)",
            [],
        )
        .unwrap();
    drop(client);
    let boot = local_begin(data, BRIDGE, None).unwrap();
    let log = boot.journal().unwrap();
    assert_eq!(log.files["native"].backup.as_ref().unwrap().version, 4);
    assert_eq!(log.files["native"].migrated.version, 6);
    catalog::trial(data).unwrap();
    boot.checked().unwrap();
    boot.commit().unwrap();
    boot.cleanup().unwrap();
    let native = rw(data, "native");
    assert_eq!(
        native
            .query_row("SELECT key_account FROM model_config", [], |r| r
                .get::<_, String>(0))
            .unwrap(),
        "key-reference"
    );
    assert_eq!(
        native
            .query_row("SELECT protocol FROM key_protocol", [], |r| r
                .get::<_, String>(0))
            .unwrap(),
        "openai-chat-completions"
    );
    assert_eq!(
        native
            .query_row("SELECT status FROM native_receipts", [], |r| r
                .get::<_, String>(0))
            .unwrap(),
        "started"
    );
    let client = rw(data, "client");
    assert!(
        client
            .query_row(
                "SELECT CAST(value AS INTEGER)>0 FROM settings WHERE key='revision'",
                [],
                |r| r.get::<_, bool>(0)
            )
            .unwrap()
    );
    assert!(client.query_row("SELECT status='interrupted' AND reserved_tokens=999 AND usage_json IS NULL FROM agent_calls",[],|r|r.get::<_,bool>(0)).unwrap());
    let raw = client
        .query_row("SELECT task_json FROM agent_tasks", [], |r| {
            r.get::<_, String>(0)
        })
        .unwrap();
    let task: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(task["opaqueExtension"], "😀");
    assert_eq!(task["status"], "waiting_owner");
    assert_eq!(task["steps"][0]["status"], "interrupted");
}

#[test]
fn invalid_legacy_task_blocks_migration_before_live_constructor() {
    let dir = scratch();
    let data = &dir.0;
    let account = legacy(data);
    rw(data, "client")
        .execute(
            "INSERT INTO agent_tasks VALUES ('broken',?,'oc_test','original','running','{}')",
            [&account],
        )
        .unwrap();
    let before = fs::read(data.join("client.sqlite")).unwrap();
    assert!(local_begin(data, BRIDGE, None).is_err());
    assert_eq!(fs::read(data.join("client.sqlite")).unwrap(), before);
    assert!(!Journal::path(data).exists());
    assert_eq!(
        rw(data, &account)
            .query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        0
    );
}

#[test]
fn mixed_database_restart_and_restore_are_idempotent() {
    let dir = scratch();
    let data = &dir.0;
    let key = legacy(data);
    let tx = Uuid::new_v4();
    backup(data, tx);
    let boot = local_begin(data, BRIDGE, Some(tx)).unwrap();
    let mut log = boot.journal().unwrap();
    // Leave the complete account transaction (including counter import) in
    // place, as if the client transaction had rolled back immediately after.
    catalog::trial(data).unwrap();
    rw(data, "client")
        .restore(
            "main",
            log.path_for_backup(data).join("client.sqlite"),
            None::<fn(rusqlite::backup::Progress)>,
        )
        .unwrap();
    assert_eq!(
        catalog::seal(&rw(data, "client"), "client").unwrap(),
        log.files["client"].backup.clone().unwrap()
    );
    assert!(
        log.files[&key]
            .migrated
            .equivalent(&catalog::seal(&rw(data, &key), &key).unwrap())
    );
    let resume = local_begin(data, BRIDGE, Some(tx)).unwrap();
    assert_eq!(resume.migration, boot.migration);
    catalog::trial(data).unwrap();
    log.phase = Phase::Restoring;
    log.persist(data).unwrap();
    let path = log.path_for_backup(data).join(format!("{key}.sqlite"));
    rw(data, &key)
        .restore("main", path, None::<fn(rusqlite::backup::Progress)>)
        .unwrap();
    assert!(local_begin(data, BRIDGE, Some(tx)).is_err());
    rollback(data, BRIDGE, Some(tx)).unwrap();
    for (id, entry) in log.files {
        assert_eq!(
            catalog::seal(&rw(data, &id), &id).unwrap(),
            entry.backup.unwrap()
        );
    }
}

#[test]
fn frozen_js_service_database_has_same_keys_grants_messages_and_unspent_authority() {
    let dir = scratch();
    let data = &dir.0;
    rw(data,"native").execute_batch("
        CREATE TABLE model_config(id INTEGER PRIMARY KEY CHECK(id=1),endpoint TEXT NOT NULL,model TEXT NOT NULL,key_account TEXT NOT NULL);
        INSERT INTO model_config VALUES(1,'https://offline.invalid/v1','fixture','existing-key');
        CREATE TABLE native_receipts(request_id TEXT PRIMARY KEY,method TEXT NOT NULL,status TEXT NOT NULL);
        INSERT INTO native_receipts VALUES('previous-request','model.save','started');
        PRAGMA user_version=2;").unwrap();
    let client = rw(data, "client");
    client
        .execute_batch(include_str!("tests/legacy-client.sql"))
        .unwrap();
    let (key, binding): (String, String) = client
        .query_row("SELECT account_key,binding_json FROM accounts", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .unwrap();
    assert_eq!(
        vesivo_core::binding_key(&serde_json::from_str(&binding).unwrap()).unwrap(),
        key
    );
    let grant = client
        .query_row("SELECT grant_json FROM grants", [], |r| {
            r.get::<_, String>(0)
        })
        .unwrap();
    let profile = client
        .query_row(
            "SELECT value FROM settings WHERE key='externalProfileInstance'",
            [],
            |r| r.get::<_, String>(0),
        )
        .unwrap();
    drop(client);
    fs::DirBuilder::new()
        .mode(0o700)
        .recursive(true)
        .create(data.join("accounts").join(&key))
        .unwrap();
    rw(data, &key)
        .execute_batch(include_str!("tests/legacy-messages.sql"))
        .unwrap();
    let original = catalog::seal(&rw(data, &key), &key).unwrap();
    let mut upgraded = None;
    for version in [BRIDGE, "1.2.0"] {
        complete(data, version);
        let client = rw(data, "client");
        assert_eq!(
            client
                .query_row(
                    "SELECT value FROM settings WHERE key='externalProfileInstance'",
                    [],
                    |r| r.get::<_, String>(0)
                )
                .unwrap(),
            profile
        );
        assert_eq!(
            client
                .query_row("SELECT value FROM settings WHERE key='paused'", [], |r| {
                    r.get::<_, String>(0)
                })
                .unwrap(),
            "false"
        );
        assert_eq!(client.query_row("SELECT json_extract(value,'$.identityState') FROM settings WHERE key='connection'",[],|r|r.get::<_,String>(0)).unwrap(),"unverified");
        assert_eq!(
            client
                .query_row("SELECT grant_json FROM grants", [], |r| r
                    .get::<_, String>(0))
                .unwrap(),
            grant
        );
        assert!(
            client
                .query_row(
                    "SELECT windows_used=2 AND requests_used=2 FROM usage",
                    [],
                    |r| r.get::<_, bool>(0)
                )
                .unwrap()
        );
        assert_eq!(
            client
                .query_row(
                    "SELECT binding_json FROM accounts WHERE account_key=?",
                    [&key],
                    |r| r.get::<_, String>(0)
                )
                .unwrap(),
            binding
        );
        let db = rw(data, &key);
        let seal = catalog::seal(&db, &key).unwrap();
        assert_eq!(seal.counts["inbox_traffic"], 1);
        assert_eq!(seal.counts["message_quotes"], 0);
        assert_eq!(seal.counts["data_counters"], 1);
        assert!(
            db.query_row(
                "SELECT reset_at_ms IS NULL AND prior_operations=0 AND messages=2 AND bodies=2
                 FROM data_counters WHERE account_key=?",
                [&key],
                |row| row.get::<_, bool>(0),
            )
            .unwrap()
        );
        assert_eq!(
            db.query_row(
                "SELECT partial FROM pragma_index_list('messages') WHERE name='mentions_by_thread'",
                [],
                |row| row.get::<_, i64>(0),
            )
            .unwrap(),
            1
        );
        assert_eq!(db.query_row(
            "SELECT messages,mentions FROM inbox_traffic WHERE account_key=? AND chat_id='oc_fixture_group'",
            [&key], |r| Ok((r.get::<_,i64>(0)?,r.get::<_,i64>(1)?))
        ).unwrap(), (1,0));
        assert_eq!(upgraded.get_or_insert_with(|| seal.clone()), &seal);
        // Remove only the additive structures in a rollback-only transaction.
        // Compare the full original schema, indexes and every old row.
        let tx = db.unchecked_transaction().unwrap();
        tx.execute_batch(
            "DROP TABLE inbox_traffic; DROP TABLE message_quotes; DROP TABLE data_counters;
            DROP INDEX messages_by_thread; DROP INDEX mentions_by_thread; DROP INDEX thread_scans",
        )
        .unwrap();
        assert_eq!(catalog::seal(&tx, &key).unwrap(), original);
        tx.rollback().unwrap();
        assert_eq!(catalog::seal(&db, &key).unwrap(), seal);
    }
}

#[test]
fn same_version_upgrades_the_quote_cache_and_preserves_it_on_restart() {
    let dir = scratch();
    let data = &dir.0;
    let key = legacy(data);
    complete(data, BRIDGE);
    rw(data, &key)
        .execute_batch("DROP TABLE message_quotes")
        .unwrap();
    complete(data, BRIDGE);
    let db = rw(data, &key);
    let before = catalog::seal(&db, &key).unwrap();
    assert_eq!(before.counts["message_quotes"], 0);
    db.execute(
        "INSERT INTO message_quotes VALUES (?1,'oc_test','om_parent',?2)",
        params![
            key,
            json!({"messageId":"om_parent","chatId":"oc_test","text":"历史问题"}).to_string()
        ],
    )
    .unwrap();
    let saved = catalog::seal(&db, &key).unwrap();
    drop(db);
    complete(data, BRIDGE);
    assert_eq!(catalog::seal(&rw(data, &key), &key).unwrap(), saved);
}

#[test]
fn same_version_backfills_traffic_before_the_first_retention_sweep() {
    let dir = scratch();
    let data = &dir.0;
    let key = legacy(data);
    complete(data, BRIDGE);
    let db = rw(data, &key);
    db.execute_batch("DROP TABLE inbox_traffic").unwrap();
    db.execute("INSERT INTO messages VALUES (?1,'om_peer','oc_test',?2,123,0,1)",
        params![key,json!({"messageId":"om_peer","chatId":"oc_test","msgType":"text","sender":{"type":"user","id":"ou_peer"},"createTimeMs":123,"text":"测试来信"}).to_string()]).unwrap();
    drop(db);
    complete(data, BRIDGE);
    let db = rw(data, &key);
    assert_eq!(
        db.query_row("SELECT sum(messages) FROM inbox_traffic", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        1
    );
    assert_eq!(
        db.query_row("SELECT count(*) FROM messages", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        2
    );
}

#[test]
fn migration_trial_leaves_new_account_bindings_to_runtime_startup() {
    let dir = scratch();
    let data = &dir.0;
    let key = legacy(data);
    let policy = json!({"accountKey":key,"enabled":true,"modelConsent":true,"draftOnly":true,
        "modelFingerprint":"a".repeat(64),"readGrantId":"grant","actions":["reply"],"expiresAtMs":null});
    rw(data, "client")
        .execute(
            "INSERT INTO agent_settings VALUES (?,?)",
            params![format!("defaultPolicy:{key}"), policy.to_string()],
        )
        .unwrap();
    complete(data, BRIDGE);
    assert_eq!(
        rw(data, "client")
            .query_row(
                "SELECT count(*) FROM agent_settings WHERE key GLOB 'taskExtraction:*'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        0
    );
}

#[test]
fn reopens_prepared_manifest_and_reaps_only_own_unpublished_trials() {
    let dir = scratch();
    let data = &dir.0;
    legacy(data);
    let boot = local_begin(data, BRIDGE, None).unwrap();
    let target = boot.journal().unwrap().path_for_backup(data);
    fs::rename(Journal::path(data), target.join(JOURNAL)).unwrap();
    let updates = data.join("updates");
    let abandoned = files::Work::new(&updates).unwrap();
    fs::write(abandoned.0.join("test.sqlite"), b"private").unwrap();
    let other = updates.join(format!(".takeover-check-{}", Uuid::new_v4()));
    files::directory(&other, true).unwrap();
    fs::write(other.join("unrelated"), b"untouched").unwrap();
    let resume = local_begin(data, BRIDGE, None).unwrap();
    assert_eq!(resume.migration, boot.migration);
    assert!(Journal::path(data).exists());
    assert!(!abandoned.0.exists());
    assert_eq!(fs::read(other.join("unrelated")).unwrap(), b"untouched");
    catalog::trial(data).unwrap();
    resume.checked().unwrap();
    resume.commit().unwrap();
    resume.cleanup().unwrap();
}

#[test]
fn native_rollback_journal_is_recovered_in_a_private_copy_first() {
    let source = scratch();
    catalog::trial(&source.0).unwrap();
    let db = rw(&source.0, "native");
    db.execute_batch(
        "PRAGMA journal_mode=DELETE; PRAGMA cache_size=1;
        INSERT INTO native_receipts VALUES('old','model.save','started');
        BEGIN IMMEDIATE;
        UPDATE native_receipts SET status='completed';
        INSERT INTO native_receipts VALUES ('interrupted',hex(zeroblob(262144)),'started');",
    )
    .unwrap();
    let target = scratch();
    let data = &target.0;
    let names = ["client.sqlite", "native.sqlite", "native.sqlite-journal"];
    for name in names {
        fs::copy(source.0.join(name), data.join(name)).unwrap();
    }
    db.execute_batch("ROLLBACK").unwrap();
    let before = names.map(|name| fs::read(data.join(name)).unwrap());
    let boot = local_begin(data, BRIDGE, None).unwrap();
    for (name, bytes) in names.into_iter().zip(before) {
        assert_eq!(fs::read(data.join(name)).unwrap(), bytes);
    }
    let log = boot.journal().unwrap();
    assert_eq!(
        log.files["native"].backup.as_ref().unwrap().counts["native_receipts"],
        1
    );
    catalog::trial(data).unwrap();
    boot.checked().unwrap();
    boot.commit().unwrap();
    boot.cleanup().unwrap();
    assert_eq!(
        rw(data, "native")
            .query_row(
                "SELECT status FROM native_receipts WHERE request_id='old'",
                [],
                |r| r.get::<_, String>(0)
            )
            .unwrap(),
        "started"
    );
}

#[test]
fn feishu_profile_and_credential_inodes_are_read_only_during_migration() {
    let dir = scratch();
    let data = &dir.0;
    legacy(data);
    let config = data.join("external/v1/feishu/config");
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&config)
        .unwrap();
    let key = config.join("private.fixture");
    files::create(&key).unwrap();
    fs::write(&key, b"opaque synthetic content").unwrap();
    let initial = Node::from(&key.metadata().unwrap());
    symlink(&key, config.join("alias")).unwrap();
    let error = local_begin(data, BRIDGE, None).err().unwrap();
    assert_eq!(error.kind, "unsupported");
    assert!(!Journal::path(data).exists());
    fs::remove_file(config.join("alias")).unwrap();
    complete(data, BRIDGE);
    assert_eq!(Node::from(&key.metadata().unwrap()), initial);
    assert_eq!(fs::read(key).unwrap(), b"opaque synthetic content");
}

#[test]
fn real_process_lock_handoff_and_stale_owner_recovery() {
    use std::io::Read;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};
    const CHILD: &str = "VESIVO_TEST_TAKEOVER_CHILD_DIR";
    const MODE: &str = "VESIVO_TEST_TAKEOVER_CHILD_MODE";
    if let Some(path) = std::env::var_os(CHILD) {
        let data = PathBuf::from(path);
        let local = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../.local")
            .canonicalize()
            .unwrap();
        assert_eq!(data.parent(), Some(local.as_path()));
        assert!(
            data.file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .starts_with(".takeover-check-")
        );
        let _writer;
        let _service;
        if std::env::var(MODE).unwrap() == "other-writer" {
            _writer = rw(&data, "client");
            _writer.execute_batch("BEGIN IMMEDIATE").unwrap();
        } else {
            _service =
                vesivo_core::Service::open(&data, std::sync::Arc::new(catalog::Offline)).unwrap();
        }
        fs::write(data.join("ready"), b"ready").unwrap();
        let mut buf = [0; 1];
        let _ = std::io::stdin().read(&mut buf);
        return;
    }
    let dir = scratch();
    let data = &dir.0;
    let account = legacy(data);
    let run = |mode: &str| {
        let mut process = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "takeover::tests::real_process_lock_handoff_and_stale_owner_recovery",
                "--nocapture",
            ])
            .env(CHILD, data)
            .env(MODE, mode)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while !data.join("ready").exists() {
            assert!(Instant::now() < deadline && process.try_wait().unwrap().is_none());
            std::thread::sleep(Duration::from_millis(10));
        }
        fs::remove_file(data.join("ready")).unwrap();
        process
    };
    let mut writer = run("other-writer");
    assert_eq!(
        Takeover::begin(data, BRIDGE, None).err().unwrap().kind,
        "conflict"
    );
    drop(writer.stdin.take());
    assert!(writer.wait().unwrap().success());
    let guard = Takeover::begin(data, BRIDGE, None).unwrap();
    assert_eq!(guard.owners.len(), 2);
    assert!(guard.checked().is_err());
    let paths = [
        data.join("client.owner"),
        data.join("accounts")
            .join(&account)
            .join("messages.sqlite.lock"),
    ];
    for path in &paths {
        assert!(vesivo_core::Owner::acquire(path.clone()).is_err());
        assert_eq!(
            fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(path)
                .unwrap_err()
                .kind(),
            std::io::ErrorKind::AlreadyExists
        );
    }
    let mut child = run("worker");
    for owner in &guard.owners {
        assert_eq!(owner.successor().unwrap(), child.id() as i32);
    }
    guard.checked().unwrap();
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(guard.commit().is_err());
    drop(guard);
    for path in &paths {
        assert!(path.exists());
    }
    rollback_manual(data, BRIDGE).unwrap();
    for path in &paths {
        assert!(!path.exists());
    }
    let guard = Takeover::begin(data, BRIDGE, None).unwrap();
    let mut child = run("worker");
    guard.checked().unwrap();
    guard.commit().unwrap();
    guard.cleanup().unwrap();
    drop(guard);
    for path in &paths {
        assert!(path.exists());
    }
    drop(child.stdin.take());
    assert!(child.wait().unwrap().success());
    for path in &paths {
        assert!(!path.exists());
    }
    registered(data, BRIDGE).unwrap();
}

#[test]
fn old_erase_keeps_legacy_eligibility_instead_of_becoming_fresh() {
    let dir = scratch();
    let data = &dir.0;
    let key = legacy(data);
    rw(data,"client").execute_batch("DELETE FROM accounts;DELETE FROM grants;DELETE FROM usage;DELETE FROM runs;DELETE FROM discovered;DELETE FROM permissions;").unwrap();
    let path = files::database(data, &key).unwrap();
    fs::remove_file(&path).unwrap();
    fs::write(path.parent().unwrap().join(".DS_Store"), b"fixture").unwrap();
    assert_eq!(
        Takeover::begin(data, "1.2.0", None).err().unwrap().message,
        updates::BRIDGE_REQUIRED
    );
    assert_eq!(complete(data, BRIDGE).from, "legacy");
    assert!(!path.exists());
    assert_eq!(complete(data, "1.2.0").from, BRIDGE);
    assert!(!path.exists());
}

#[test]
fn first_launch_survives_empty_files_only_with_its_own_prepared_manifest() {
    let dir = scratch();
    let data = &dir.0;
    let initial = local_begin(data, BRIDGE, None).unwrap();
    files::create(&data.join("native.sqlite")).unwrap();
    rw(data, "client")
        .execute_batch("PRAGMA journal_mode=WAL")
        .unwrap();
    rollback_manual(data, BRIDGE).unwrap();
    let resumed = local_begin(data, BRIDGE, None).unwrap();
    assert_eq!(resumed.migration, initial.migration);
    catalog::trial(data).unwrap();
    resumed.checked().unwrap();
    resumed.commit().unwrap();
    rollback_manual(data, BRIDGE).unwrap();
    assert_eq!(read_registration(data).unwrap().from, "fresh");
    resumed.cleanup().unwrap();
    let broken = scratch();
    files::create(&broken.0.join("native.sqlite")).unwrap();
    assert!(Takeover::begin(&broken.0, BRIDGE, None).is_err());
    assert_eq!(broken.0.join("native.sqlite").metadata().unwrap().len(), 0);
}

#[test]
fn changed_rows_after_local_check_abort_commit_and_automatic_restore() {
    let dir = scratch();
    let data = &dir.0;
    let account = legacy(data);
    let boot = local_begin(data, BRIDGE, None).unwrap();
    catalog::trial(data).unwrap();
    boot.checked().unwrap();
    rw(data, &account)
        .execute("UPDATE operations SET updated_at_ms=updated_at_ms+1", [])
        .unwrap();
    assert!(boot.commit().is_err());
    assert!(rollback_manual(data, BRIDGE).is_err());
    assert_eq!(read_registration(data), None);
    assert!(Takeover::begin(data, BRIDGE, None).is_err());
    assert!(Journal::path(data).exists());
}

#[test]
fn repeated_model_publication_before_registration_preserves_the_same_migration() {
    let dir = scratch();
    let data = &dir.0;
    legacy(data);
    rw(data,"native").execute_batch("
        INSERT INTO model_config VALUES (1,'https://offline.invalid/v1','offline-fixture','key-reference');
        INSERT INTO model_credentials VALUES ('key-reference','current');
        INSERT INTO key_protocol VALUES (1,'openai-chat-completions');
    ").unwrap();
    let first = local_begin(data, BRIDGE, None).unwrap();
    catalog::trial(data).unwrap();
    first.checked().unwrap();
    for _ in 0..3 {
        let retry = local_begin(data, BRIDGE, None).unwrap();
        assert_eq!(retry.migration, first.migration);
        catalog::trial(data).unwrap();
        assert_eq!(read_registration(data), None);
    }
    let last = complete(data, BRIDGE);
    assert_eq!(Some(last.migration_id), first.migration);
}
