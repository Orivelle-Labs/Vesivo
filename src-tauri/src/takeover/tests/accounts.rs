use super::*;

fn setting(db: &Connection, name: &str, value: Value) {
    db.execute(
        "INSERT OR REPLACE INTO settings VALUES (?,?)",
        params![name, value.to_string()],
    )
    .unwrap();
}
fn identity(path: &Path) -> (u64, u64) {
    let m = path.symlink_metadata().unwrap();
    (m.dev(), m.ino())
}

// One unrelated account always remains installed with its original message.
// The two files, marker and request use the same format as the real worker.
fn interrupted(data: &Path, add: bool, present: bool) -> (String, String, PathBuf) {
    let first = legacy(data);
    complete(data, BRIDGE);
    let db = rw(data, "client");
    let instance: String = db
        .query_row(
            "SELECT json_extract(value,'$') FROM settings WHERE key='configInstance'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let bound = json!({"platform":"feishu","tenantId":"fixture2","appId":"cli_offline","userOpenId":"ou_second","configInstance":instance});
    let key = vesivo_core::binding_key(&bound).unwrap();
    let dir = data.join("accounts").join(&key);
    files::directory(&dir, true).unwrap();
    let path = files::database(data, &key).unwrap();
    let stage = Uuid::new_v4();
    let temp = data.join(format!(".vesivo-new-account-{stage}"));
    let file = if add && !present {
        files::create(&temp).unwrap();
        fs::write(&temp, b"unfinished in private stage").unwrap();
        identity(&temp)
    } else {
        {
            let messages = rw(data, &key);
            messages
                .execute_batch(include_str!(
                    "../../../../crates/vesivo-core/src/inbox/messages.sql"
                ))
                .unwrap();
            messages
                .execute(
                    "INSERT INTO bindings VALUES (?,?)",
                    params![key, bound.to_string()],
                )
                .unwrap();
            messages.pragma_update(None, "user_version", 1).unwrap();
        }
        let node = identity(&path);
        if !present {
            fs::remove_file(&path).unwrap();
        }
        node
    };
    let (method, p, action) = if add {
        db.execute("UPDATE settings SET value=json_set(value,'$.identityState','awaiting_confirmation','$.pendingBinding',json(?)) WHERE key='connection'",[bound.to_string()]).unwrap();
        (
            "connection.confirmIdentity",
            json!({}),
            json!({"add":{"stage":stage}}),
        )
    } else {
        db.execute(
            "INSERT INTO accounts VALUES (?,?)",
            params![key, bound.to_string()],
        )
        .unwrap();
        setting(&db, "activeKey", Value::Null);
        setting(&db, "paused", json!(true));
        (
            "data.eraseAll",
            json!({"confirm":"ERASE_ALL_LOCAL_DATA"}),
            json!("erase"),
        )
    };
    let hash = vesivo_core::digest(&json!({"method":method,"params":p}));
    db.execute(
        "INSERT INTO requests VALUES ('in-flight',?,?,'started',NULL,1)",
        params![method, hash],
    )
    .unwrap();
    setting(
        &db,
        "accountChange.v1",
        json!({"key":key,"request":"in-flight","directory":identity(&dir),"file":file,"action":action}),
    );
    (first, key, temp)
}

#[test]
fn interruptions_are_recoverable_without_replaying_erasure_or_touching_others() {
    for version in [BRIDGE, "1.2.0"] {
        for (add, present) in [(true, false), (true, true), (false, false), (false, true)] {
            let root = scratch();
            let data = &root.0;
            let (first, key, temp) = interrupted(data, add, present);
            let client = files::database(data, "client").unwrap();
            let path = files::database(data, &key).unwrap();
            let initial = fs::read(&client).unwrap();
            let published = fs::read(&path).ok();
            let staged = fs::read(&temp).ok();
            let boot = local_begin(data, version, None).unwrap();
            assert_eq!(fs::read(&client).unwrap(), initial);
            assert_eq!(fs::read(&path).ok(), published);
            assert_eq!(fs::read(&temp).ok(), staged);
            catalog::trial(data).unwrap();
            boot.checked().unwrap();
            if version != BRIDGE {
                rollback_manual(data, version).unwrap();
                assert_eq!(read_registration(data).unwrap().target, BRIDGE);
            } else {
                boot.commit().unwrap();
                boot.cleanup().unwrap();
            }
            drop(boot);
            for _ in 0..2 {
                complete(data, version);
                let db = rw(data, "client");
                assert_eq!(
                    db.query_row(
                        "SELECT count(*) FROM settings WHERE key='accountChange.v1'",
                        [],
                        |r| r.get::<_, usize>(0)
                    )
                    .unwrap(),
                    0
                );
                assert_eq!(
                    db.query_row(
                        "SELECT count(*) FROM accounts WHERE account_key=?",
                        [&key],
                        |r| r.get::<_, usize>(0)
                    )
                    .unwrap(),
                    usize::from(present)
                );
                assert_eq!(
                    db.query_row(
                        "SELECT status FROM requests WHERE request_id='in-flight'",
                        [],
                        |r| r.get::<_, String>(0)
                    )
                    .unwrap(),
                    "interrupted"
                );
                assert_eq!(
                    rw(data, &first)
                        .query_row(
                            "SELECT count(*) FROM messages WHERE message_id='om_test'",
                            [],
                            |r| r.get::<_, usize>(0)
                        )
                        .unwrap(),
                    1
                );
                assert_eq!(path.exists(), present);
                assert!(!temp.exists());
            }
        }
    }
}

#[test]
fn stale_or_tampered_intents_never_grant_recovery() {
    for fault in [
        "unknown",
        "wrong_method",
        "wrong_digest",
        "complete",
        "moved",
        "replaced",
        "stage",
        "unexpected_binding",
        "empty",
        "other",
    ] {
        let root = scratch();
        let data = &root.0;
        let (first, key, temp) = interrupted(
            data,
            matches!(fault, "stage" | "unexpected_binding"),
            matches!(fault, "replaced" | "empty" | "unexpected_binding"),
        );
        let path = files::database(data, &key).unwrap();
        let dir = path.parent().unwrap();
        let db = rw(data, "client");
        match fault {
            "unknown" => {
                db.execute("DELETE FROM settings WHERE key='accountChange.v1'", [])
                    .unwrap();
            }
            "wrong_method" => {
                db.execute("UPDATE requests SET method='connection.confirmIdentity' WHERE request_id='in-flight'",[]).unwrap();
            }
            "wrong_digest" => {
                db.execute(
                    "UPDATE requests SET digest='bogus' WHERE request_id='in-flight'",
                    [],
                )
                .unwrap();
            }
            "complete" => {
                db.execute(
                    "UPDATE requests SET status='complete' WHERE request_id='in-flight'",
                    [],
                )
                .unwrap();
            }
            "moved" => {
                fs::rename(dir, data.join("saved")).unwrap();
                files::directory(dir, true).unwrap();
            }
            "replaced" => {
                let old = data.join("saved");
                fs::rename(&path, &old).unwrap();
                fs::copy(old, &path).unwrap();
            }
            "stage" => {
                fs::rename(&temp, data.join("saved")).unwrap();
                files::create(&temp).unwrap();
                fs::write(&temp, b"unrelated").unwrap();
            }
            "unexpected_binding" => {
                db.execute("UPDATE settings SET value=json_set(value,'$.pendingBinding.userOpenId','ou_mismatch') WHERE key='connection'",[]).unwrap();
            }
            "empty" => fs::write(&path, b"").unwrap(),
            "other" => fs::remove_file(files::database(data, &first).unwrap()).unwrap(),
            _ => unreachable!(),
        }
        drop(db);
        let before = fs::read(&path).ok();
        let before_stage = fs::read(&temp).ok();
        for version in [BRIDGE, "1.2.0"] {
            assert!(local_begin(data, version, None).is_err(), "{fault}");
            assert_eq!(fs::read(&path).ok(), before);
            assert_eq!(fs::read(&temp).ok(), before_stage);
            assert!(!Journal::path(data).exists());
        }
    }
}
