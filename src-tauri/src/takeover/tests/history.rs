//! Synthetic v5 stores. The previous release had the same message schema
//! and user_version except for the additive Settings counters.
use super::*;

const PREVIOUS: &str = "1.2.17";
const TARGET: &str = "1.2.18";

fn previous_account(data: &Path) -> String {
    complete(data, PREVIOUS);
    let key = legacy(data);
    let db = rw(data, &key);
    db.execute_batch(
        "PRAGMA user_version=1; DROP TABLE data_counters;
         UPDATE operations SET status='unknown';",
    )
    .unwrap();
    db.execute(
        "INSERT INTO message_quotes VALUES (?1,'oc_test','om_ref',?2)",
        params![
            key,
            json!({"messageId":"om_ref","chatId":"oc_test","text":"原始引用","createTimeMs":100})
                .to_string()
        ],
    )
    .unwrap();
    key
}

#[test]
fn v5_account_import_survives_interruption_rollback_and_retry() {
    let dir = scratch();
    let data = &dir.0;
    let key = previous_account(data);
    let original = catalog::seal(&rw(data, &key), &key).unwrap();
    assert!(!original.counts.contains_key("data_counters"));
    let boot = local_begin(data, TARGET, None).unwrap();
    assert_eq!(catalog::seal(&rw(data, &key), &key).unwrap(), original);
    catalog::trial(data).unwrap();
    boot.checked().unwrap();
    let migrated = catalog::seal(&rw(data, &key), &key).unwrap();
    assert_eq!(migrated.counts["data_counters"], 1);
    assert!(
        rw(data, &key)
            .query_row(
                "SELECT reset_at_ms IS NULL AND prior_operations=0 AND messages=1 AND bodies=2
                    AND month_messages=1 AND month_bodies=2 AND month_ms<=100
                 FROM data_counters WHERE account_key=?",
                [&key],
                |row| row.get::<_, bool>(0),
            )
            .unwrap()
    );
    assert_eq!(
        local_begin(data, TARGET, None).unwrap().migration,
        boot.migration
    );
    rollback_manual(data, TARGET).unwrap();
    assert_eq!(read_registration(data).unwrap().target, PREVIOUS);
    assert_eq!(catalog::seal(&rw(data, &key), &key).unwrap(), original);
    let registration = complete(data, TARGET);
    assert_eq!(registration.from, PREVIOUS);
    assert_eq!(catalog::seal(&rw(data, &key), &key).unwrap(), migrated);
    assert_eq!(complete(data, TARGET), registration);
    assert_eq!(catalog::seal(&rw(data, &key), &key).unwrap(), migrated);
}

#[test]
fn v5_same_build_backfills_missing_counters_and_preserves_existing_reset() {
    let dir = scratch();
    let data = &dir.0;
    let key = previous_account(data);
    let original = read_registration(data).unwrap();
    assert_eq!(complete(data, PREVIOUS), original);
    // A reset changes only Settings. A pending operation still exists.
    let db = rw(data, &key);
    assert_eq!(
        db.execute(
            "UPDATE data_counters SET reset_at_ms=200,prior_operations=1,messages=0,bodies=0,
                month_messages=0,month_bodies=0
             WHERE account_key=? AND messages=1 AND bodies=2",
            [&key],
        )
        .unwrap(),
        1
    );
    let reset = catalog::seal(&db, &key).unwrap();
    drop(db);
    complete(data, TARGET);
    assert_eq!(catalog::seal(&rw(data, &key), &key).unwrap(), reset);
    assert_eq!(
        rw(data, &key)
            .query_row(
                "SELECT uuid FROM operations WHERE account_key=? AND status='unknown'",
                [&key],
                |row| row.get::<_, String>(0),
            )
            .unwrap(),
        "original-uuid"
    );
}

#[test]
fn malformed_counter_table_is_not_a_legacy_store() {
    let dir = scratch();
    let data = &dir.0;
    let key = previous_account(data);
    let db = rw(data, &key);
    db.execute_batch(
        "CREATE TABLE data_counters (
           account_key TEXT PRIMARY KEY, reset_at_ms INTEGER, prior_operations INTEGER NOT NULL,
           messages INTEGER NOT NULL, bodies TEXT NOT NULL, month_ms INTEGER NOT NULL,
           month_messages INTEGER NOT NULL, month_bodies INTEGER NOT NULL);",
    )
    .unwrap();
    let before = catalog::seal(&db, &key).unwrap();
    drop(db);
    for version in [PREVIOUS, TARGET] {
        assert_eq!(
            local_begin(data, version, None).err().unwrap().kind,
            "storage"
        );
        assert!(!Journal::path(data).exists());
        assert_eq!(catalog::seal(&rw(data, &key), &key).unwrap(), before);
    }
}

#[test]
fn v5_counter_import_is_identical_if_activation_resumes_next_month() {
    use std::sync::Arc;
    use vesivo_core::{Host, Service};

    struct Later(i64);
    impl Host for Later {
        fn now(&self) -> i64 {
            self.0
        }
        fn emit(&self, _: Value) {}
        fn call(&self, kind: &str, _: Value) -> vesivo_core::Result<Value> {
            panic!("unexpected external call: {kind}")
        }
    }

    let dir = scratch();
    let data = &dir.0;
    let key = previous_account(data);
    let now = catalog::Offline.now();
    rw(data, &key)
        .execute("UPDATE messages SET first_seen_ms=?", [now])
        .unwrap();
    let boot = local_begin(data, TARGET, None).unwrap();
    let later = now + 35 * 86_400_000;
    drop(Service::open(data, Arc::new(Later(later))).unwrap());
    let migrated = &boot.journal().unwrap().files[&key].migrated;
    let live = catalog::seal(&rw(data, &key), &key).unwrap();
    assert_eq!(live, *migrated);
    boot.checked().unwrap();
    boot.commit().unwrap();
    boot.cleanup().unwrap();
}
