use super::*;

fn create() -> V {
    json!({"action":"create","title":"整理周报","note":"补充说明","dueAtMs":null,"dueDay":"2027-01-09"})
}
fn change(v: &mut Service, p: V) -> V {
    call(v, "tasks.local", p)["taskChange"].clone()
}
fn work(v: &mut Service) -> V {
    call(v, "tasks.work", json!({}))["tasks"].clone()
}
fn row(v: &mut Service, id: &V) -> V {
    items(&work(v))
        .iter()
        .find(|t| t["taskId"] == *id)
        .unwrap()
        .clone()
}
fn command(t: &V, action: &str) -> V {
    json!({"taskId":t["taskId"], "version":t["localVersion"],"action":action})
}
fn undo(receipt: &V) -> V {
    json!({"action":"undo","changeId":receipt["changeId"]})
}

#[test]
fn personal_tasks_survive_restart_never_call_a_model_and_can_reopen() {
    let (root, h, mut v) = setup();
    let receipt = change(&mut v, create());
    let id = &receipt["taskId"];
    let t = row(&mut v, id);
    assert_eq!(t["status"], "waiting_information");
    assert_eq!(t["chatId"], "");
    assert_eq!(t["localOnly"], true);
    assert_eq!(t["dueDay"], "2027-01-09");
    assert_eq!(t["note"], "补充说明");
    assert!(t["localVersion"].is_string());
    assert_eq!(v.agent_snapshot().unwrap()["overview"]["openCount"], 1);
    let edit = merged(
        command(&t, "edit"),
        &json!({"title":"修改周报","note":"下午","dueAtMs":NOW-1,"dueDay":null}),
    );
    change(&mut v, edit.clone());
    assert_eq!(
        request(&mut v, "tasks.local", edit)["error"]["kind"],
        "conflict"
    );
    v.agent_tick().unwrap();
    drop(v);
    let mut v = restore(&root, &h);
    let mut t = row(&mut v, id);
    assert_eq!(t["title"], "修改周报");
    assert_eq!(t["note"], "下午");
    assert!(t["dueDay"].is_null());
    for (action, state) in [
        ("pause", "paused"),
        ("resume", "waiting_information"),
        ("complete", "completed"),
        ("reopen", "waiting_information"),
    ] {
        change(&mut v, command(&t, action));
        t = row(&mut v, id);
        assert_eq!(t["status"], state);
        assert_eq!(t["result"].is_object(), state == "completed");
    }
    let remove = change(&mut v, command(&t, "remove"));
    assert_eq!(v.agent_snapshot().unwrap()["overview"]["openCount"], 0);
    change(&mut v, undo(&remove));
    assert_eq!(row(&mut v, id), t);
    assert_eq!(
        request(&mut v, "tasks.local", undo(&remove))["error"]["kind"],
        "conflict"
    );
    v.agent_tick().unwrap();
    assert_eq!((h.count(), h.writes()), (0, 0));
}

fn legacy(v: &Service, id: &str) -> V {
    let mut t=v.new_task(&json!({"businessKey":format!("local:{id}"),"chatId":PERSON,"title":"发对我原先的工位誓",
        "instruction":"我对我原先的工位发誓，不是我干的","completionCriteria":"本人确认完成",
        "source":{"type":"owner_gui","messageIds":[format!("om_{id}")]}})).unwrap();
    extend(
        &mut t,
        json!({"localOnly":true,"owner":"我","status":"waiting_information","topic":"工位","verb":"发"}),
    );
    v.save_task(&t).unwrap();
    t["taskId"].clone()
}
fn decision(t: &V, choice: &str) -> V {
    json!({"taskId":t["taskId"],"version":t["localVersion"],"choice":choice})
}
#[test]
fn changing_memory_does_not_edit_personal_work_or_accept_legacy_tasks() {
    let (_root, _, mut v) = setup();
    let old = legacy(&v, "old");
    let receipt = change(&mut v, create());
    let task = row(&mut v, &receipt["taskId"]);
    let saved = call(
        &mut v,
        "memory.save",
        json!({"chatId":PERSON,"category":"habit",
        "text":"每周五核对进度","expiresAtMs":null,"allowedChatIds":[PERSON]}),
    );
    call(
        &mut v,
        "memory.manage",
        json!({"action":"global","memoryVersion":saved["data"]["memoryVersion"],
        "memoryId":saved["agent"]["memories"][0]["memoryId"]}),
    );
    assert_eq!(row(&mut v, &old)["legacyCandidate"], true);
    assert_eq!(row(&mut v, &receipt["taskId"]), task);
    change(&mut v, undo(&receipt));
    assert_eq!(items(&work(&mut v)).len(), 1);
}

#[test]
fn legacy_review_is_explicit_atomic_and_excludes_manual_or_already_edited_tasks() {
    let (_root, h, mut v) = setup();
    let a = legacy(&v, "a");
    let b = legacy(&v, "b");
    let c = legacy(&v, "c");
    let manual = change(&mut v, create());
    let d = legacy(&v, "d");
    call(
        &mut v,
        "tasks.update",
        json!({"taskId":d,"title":"我已修改","completionCriteria":"本人确认完成","dueAtMs":null}),
    );
    let original = work(&mut v);
    assert_eq!(
        items(&original)
            .iter()
            .filter(|t| yes(&t["legacyCandidate"]))
            .count(),
        3
    );
    assert_eq!(v.agent_snapshot().unwrap()["overview"]["openCount"], 2);
    let ta = row(&mut v, &a);
    let tb = row(&mut v, &b);
    let tc = row(&mut v, &c);
    let remove = decision(&ta, "remove");
    for invalid in [
        decision(&row(&mut v, &d), "keep"),
        decision(&row(&mut v, &manual["taskId"]), "remove"),
        merged(decision(&tc, "keep"), &json!({"version":"e".repeat(64)})),
    ] {
        let p = json!({"action":"review","entries":[remove,invalid]});
        assert_eq!(
            request(&mut v, "tasks.local", p)["error"]["kind"],
            "conflict"
        );
        assert_eq!(work(&mut v), original);
    }
    let entries = json!([
        remove,
        decision(&tb, "keep"),
        merged(decision(&tc, "edit"), &json!({"title":"归还物品"}))
    ]);
    let p = json!({"action":"review","entries":entries});
    let receipt = change(&mut v, p.clone());
    assert_eq!(row(&mut v, &a)["status"], "cancelled");
    assert_eq!(row(&mut v, &b)["title"], tb["instruction"]);
    let renamed = row(&mut v, &c);
    assert_eq!(renamed["title"], "归还物品");
    assert_eq!(renamed["instruction"], tc["instruction"]);
    assert_eq!(renamed["source"], tc["source"]);
    assert!(
        items(&work(&mut v))
            .iter()
            .all(|t| !yes(&t["legacyCandidate"]))
    );
    assert_eq!(v.agent_snapshot().unwrap()["overview"]["openCount"], 4);
    change(&mut v, undo(&receipt));
    assert_eq!(work(&mut v), original);
    let receipt = change(&mut v, p);
    call(
        &mut v,
        "tasks.control",
        json!({"taskId":c,"action":"complete"}),
    );
    assert_eq!(
        request(&mut v, "tasks.local", undo(&receipt))["error"]["kind"],
        "conflict"
    );
    assert_eq!(row(&mut v, &a)["status"], "cancelled");
    assert_eq!(row(&mut v, &c)["status"], "completed");
    assert_eq!((h.count(), h.writes()), (0, 0));
}
#[test]
fn undo_is_short_lived_bound_to_the_record_and_cannot_restore_deleted_content() {
    let (_root, h, mut v) = setup();
    let r = change(&mut v, create());
    change(&mut v, undo(&r));
    assert_eq!(work(&mut v), json!([]));
    let r = change(&mut v, create());
    v.paused = true;
    h.advance(31_000);
    v.tick().unwrap();
    assert!(v.agent.local_change.is_none());
    assert_eq!(
        request(&mut v, "tasks.local", undo(&r))["error"]["kind"],
        "conflict"
    );
    let t = row(&mut v, &r["taskId"]);
    let c = change(&mut v, command(&t, "complete"));
    change(&mut v, undo(&c));
    assert_eq!(row(&mut v, &r["taskId"]), t);
    let updated = change(&mut v, command(&t, "complete"));
    v.agent_delete_bodies().unwrap();
    assert_eq!(
        request(&mut v, "tasks.local", undo(&updated))["error"]["kind"],
        "conflict"
    );
    let deleted = row(&mut v, &r["taskId"]);
    assert!(deleted.get("note").is_none() && deleted.get("localVersion").is_none());
    assert_eq!(deleted["bodyDeleted"], true);
    assert!(
        call(&mut v, "tasks.get", json!({"taskId":t["taskId"]}))
            .get("sourceMessages")
            .is_none()
    );
}

#[test]
fn undo_and_reopen_preserve_learning_consent_and_only_live_completions() {
    let (_root, h, mut v) = setup();
    let id = legacy(&v, "outcome");
    let review = decision(&row(&mut v, &id), "keep");
    change(&mut v, json!({"action":"review","entries":[review]}));
    let apply = |v: &mut Service, action: &str| {
        let cmd = command(&row(v, &id), action);
        change(v, cmd)
    };
    apply(&mut v, "complete");
    call(
        &mut v,
        "agent.learning",
        json!({"enabled":true,"scheduled":false,"hour":22,"weekDay":0,"modelFingerprint":fp()}),
    );
    let reopened = apply(&mut v, "reopen");
    change(&mut v, undo(&reopened));
    assert_eq!(
        v.learning_view().unwrap()["outcomes"],
        0,
        "undo must not retroactively create a sample"
    );
    apply(&mut v, "reopen");
    let completed = apply(&mut v, "complete");
    assert_eq!(v.learning_view().unwrap()["outcomes"], 1);
    change(&mut v, undo(&completed));
    assert_eq!(v.learning_view().unwrap()["outcomes"], 0);
    apply(&mut v, "complete");
    let reopened = apply(&mut v, "reopen");
    assert_eq!(v.learning_view().unwrap()["outcomes"], 0);
    change(&mut v, undo(&reopened));
    assert_eq!(v.learning_view().unwrap()["outcomes"], 1);
    assert_eq!((h.count(), h.writes()), (0, 0));
}

#[test]
fn rejects_ambiguous_payloads_delegated_work_and_cross_account_updates() {
    let (_root, _, mut v) = setup();
    for invalid in [
        merged(create(), &json!({"chatId":PERSON})),
        merged(create(), &json!({"dueAtMs":NOW})),
        merged(create(), &json!({"dueDay":"2026-02-30"})),
        merged(create(), &json!({"title":"简".repeat(81)})),
        json!({"action":"review","entries":[]}),
        json!({"action":"undo","changeId":"id","before":{}}),
    ] {
        assert!(!valid_local_task_change(&invalid));
        assert_eq!(
            request(&mut v, "tasks.local", invalid)["error"]["kind"],
            "validation"
        );
    }
    let id = call(&mut v, "tasks.create", owner_task())["taskChange"]["taskId"].clone();
    let mut delegated = v.agent_task(s(&id)).unwrap();
    assert!(id.is_string());
    for other in [false, true] {
        if other {
            extend(
                &mut delegated,
                json!({"accountKey":"another","localOnly":true,"status":"waiting_information"}),
            );
            v.save_task(&delegated).unwrap();
        }
        assert_eq!(
            request(
                &mut v,
                "tasks.local",
                json!({"taskId":id,"version":digest(&delegated),"action":"complete"})
            )["error"]["kind"],
            "conflict"
        );
    }
}
