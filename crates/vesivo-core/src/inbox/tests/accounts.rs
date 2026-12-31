use super::*;

pub(super) fn prepare_second(service: &mut Service) -> String {
    let mut b = service.binding().unwrap();
    b["userOpenId"] = json!("ou_second");
    let key = binding_key(&b).unwrap();
    service.connection["pendingBinding"] = b;
    service.connection["identityState"] = json!("awaiting_confirmation");
    service.paused = true;
    service.set("paused", &json!(true)).unwrap();
    service.changed().unwrap();
    key
}

#[test]
fn retention_is_scoped_even_when_two_accounts_receive_the_same_id() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let mut v = connected(&root, &h);
    let first = v.active_key().unwrap();
    let other = prepare_second(&mut v);
    call(&mut v, "connection.confirmIdentity", json!({}));
    for key in [&first, &other] {
        let store = &v.inbox.stores[key];
        store.select_chat(CHAT, "group", BASE / 1000 - 1).unwrap();
        store
            .commit_window(
                CHAT,
                (&[], &[]),
                BASE / 1000 - 1,
                true,
                &mut json!({}),
                BASE,
            )
            .unwrap();
        store
            .commit_window(
                CHAT,
                (&[peer("om_shared", -1)], &[]),
                BASE / 1000,
                false,
                &mut json!({}),
                BASE,
            )
            .unwrap();
    }
    v.db.execute(
        "INSERT INTO focus_pending VALUES(?1,?2,'om_shared',?3,?3,'failed')",
        params![first, CHAT, BASE],
    )
    .unwrap();
    h.advance(8 * 86_400_000);
    v.retention_tick().unwrap();
    assert!(
        v.inbox.stores[&first]
            .stored_message(CHAT, "om_shared")
            .unwrap()
            .is_some()
    );
    assert!(
        v.inbox.stores[&other]
            .stored_message(CHAT, "om_shared")
            .unwrap()
            .is_none()
    );
    v.db.execute("DELETE FROM focus_pending WHERE account=?", [&first])
        .unwrap();
    h.advance(15 * 60_000);
    v.retention_tick().unwrap();
    assert!(
        v.inbox.stores[&first]
            .stored_message(CHAT, "om_shared")
            .unwrap()
            .is_none()
    );
}

#[test]
fn failed_registration_after_publish_reconciles_without_changing_identity() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let mut service = connected(&root, &h);
    let original = service.active_key().unwrap();
    let key = prepare_second(&mut service);
    service
        .db
        .execute_batch(
            "CREATE TEMP TRIGGER fail_registration BEFORE INSERT ON accounts
        BEGIN SELECT RAISE(ABORT, 'test interruption'); END;",
        )
        .unwrap();
    let response = request(&mut service, "connection.confirmIdentity", json!({}));
    assert_eq!(response["error"]["kind"], "storage");
    assert!(service.account_change_pending().unwrap());
    assert!(service.maintenance);
    let dir = root.0.join("accounts").join(&key);
    assert!(dir.join("messages.sqlite").metadata().unwrap().len() > 0);
    drop(service);
    for _ in 0..2 {
        let restored = Service::open(&root.0, h.clone()).unwrap();
        assert!(!restored.account_change_pending().unwrap());
        assert_eq!(restored.active_key().unwrap(), original);
        assert!(!restored.verified_connection());
        assert!(restored.paused);
        assert_eq!(restored.inbox.stores.len(), 2);
        assert_eq!(restored.inbox.stores[&key].owner, "ou_second");
    }
    assert!(Service::open_migration_trial(&root.0, &root.0, h).is_err());
}

#[test]
fn failed_account_removal_after_unlink_preserves_the_other_store() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let mut service = connected(&root, &h);
    let one = service.active_key().unwrap();
    let two = prepare_second(&mut service);
    call(&mut service, "connection.confirmIdentity", json!({}));
    let (erased, kept) = if one < two { (one, two) } else { (two, one) };
    service.inbox.stores[&kept]
        .select_chat(CHAT, "group", 42)
        .unwrap();
    service
        .db
        .execute_batch(
            "CREATE TEMP TRIGGER fail_removal BEFORE DELETE ON accounts
        BEGIN SELECT RAISE(ABORT, 'test interruption'); END;",
        )
        .unwrap();
    let erase = json!({"method":"data.eraseAll","requestId":h.id(),"params":{"confirm":"ERASE_ALL_LOCAL_DATA"},"expectedRevision":service.revision().unwrap()});
    assert_eq!(service.handle(&erase, false)["error"]["kind"], "storage");
    assert!(service.account_change_pending().unwrap());
    assert!(service.maintenance);
    assert!(
        !root
            .0
            .join("accounts")
            .join(erased)
            .join("messages.sqlite")
            .exists()
    );
    drop(service);
    for _ in 0..2 {
        let mut restored = Service::open(&root.0, h.clone()).unwrap();
        assert!(!restored.account_change_pending().unwrap());
        assert!(restored.paused && restored.active_key().unwrap().is_empty());
        assert_eq!(restored.inbox.stores.len(), 1);
        assert_eq!(restored.handle(&erase, false)["ok"], false);
        assert_eq!(
            restored.inbox.stores[&kept].chat(CHAT).unwrap().unwrap()["historyStartSec"],
            42
        );
        assert!(
            restored.connection["reason"]
                .as_str()
                .unwrap()
                .contains("清除中断")
        );
    }
}

#[test]
fn no_account_creation_for_already_registered_missing_or_empty_store() {
    for empty in [false, true] {
        let root = Scratch::new();
        let h = Mock::fixture();
        let service = connected(&root, &h);
        let key = service.active_key().unwrap();
        drop(service);
        let path = root.0.join("accounts").join(key).join("messages.sqlite");
        if empty {
            fs::write(&path, b"").unwrap();
        } else {
            fs::remove_file(&path).unwrap();
        }
        assert!(Service::open(&root.0, h).is_err());
        assert_eq!(path.metadata().ok().map(|m| m.len()), empty.then_some(0));
    }
}
