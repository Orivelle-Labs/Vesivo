use super::*;

#[path = "completed_tasks_tests.rs"]
mod completed_tasks_tests;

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

fn participation(v: &mut Service, kind: &str) -> V {
    let mut task = v
        .new_task(&json!({
            "chatId":GROUP,"businessKey":format!("local:{kind}"),"title":"查看排期表",
            "instruction":"那我下周一看看吧","completionCriteria":"本人确认完成",
            "source":{"type":"owner_gui","messageIds":[format!("om_{kind}")]}
        }))
        .unwrap();
    extend(
        &mut task,
        json!({
            "localOnly":true,"owner":"我","status":"waiting_information","participation":kind,
            "reason":"等你确认","dueDay":due_day("今天",v.now()),"contextMessageIds":["om_request"],
            "extractionGeneration":"fixture","extractionObject":"排期表"
        }),
    );
    v.save_task(&task).unwrap();
    row(v, &task["taskId"])
}

#[test]
fn accepting_participation_is_versioned_local_reversible_and_keeps_the_original_source() {
    for kind in ["confirm", "progress"] {
        let (_root, h, mut v) = setup();
        let before = participation(&mut v, kind);
        let id = &before["taskId"];
        let summary = v.agent_snapshot().unwrap()["overview"].clone();
        assert_eq!(summary["upcoming"][0]["participation"], kind);
        assert_eq!(summary["dueToday"], if kind == "confirm" { 0 } else { 1 });
        assert!(summary["upcoming"][0].get("instruction").is_none());
        let cmd = command(&before, "accept");
        let stale = merged(cmd.clone(), &json!({"version":"0".repeat(64)}));
        assert_eq!(
            request(&mut v, "tasks.local", stale)["error"]["kind"],
            "conflict"
        );
        let receipt = change(&mut v, cmd.clone());
        assert_eq!(receipt["taskId"], *id);
        let accepted = row(&mut v, id);
        assert_eq!(accepted["status"], "waiting_information");
        assert_eq!(accepted["participation"], "action");
        assert_eq!(accepted["informationVersion"], 1);
        for key in [
            "source",
            "contextMessageIds",
            "title",
            "instruction",
            "dueDay",
            "extractionGeneration",
            "extractionObject",
        ] {
            assert_eq!(accepted[key], before[key]);
        }
        assert_eq!(v.agent_snapshot().unwrap()["overview"]["dueToday"], 1);
        for invalid in [cmd, command(&accepted, "accept")] {
            assert_eq!(
                request(&mut v, "tasks.local", invalid)["error"]["kind"],
                "conflict"
            );
        }
        change(&mut v, undo(&receipt));
        assert_eq!(row(&mut v, id), before);
        let ignored = change(&mut v, command(&before, "remove"));
        assert_eq!(v.agent_snapshot().unwrap()["overview"]["openCount"], 0);
        change(&mut v, undo(&ignored));
        assert_eq!(row(&mut v, id), before);
        assert_eq!((h.count(), h.writes()), (0, 0));
    }
}

#[test]
fn only_pending_participation_can_be_accepted_and_unconfirmed_work_cannot_be_completed() {
    let (_root, h, mut v) = setup();
    let personal = change(&mut v, create());
    let ordinary = row(&mut v, &personal["taskId"]);
    for t in [
        ordinary,
        participation(&mut v, "waiting"),
        participation(&mut v, "watch"),
    ] {
        assert_eq!(
            request(&mut v, "tasks.local", command(&t, "accept"))["error"]["kind"],
            "conflict"
        );
    }
    let pending = participation(&mut v, "confirm");
    let id = &pending["taskId"];
    for (method, params) in [
        ("tasks.local", command(&pending, "complete")),
        ("tasks.control", json!({"action":"complete","taskId":id})),
    ] {
        assert_eq!(
            request(&mut v, method, params)["error"]["kind"],
            "permission"
        );
    }
    assert_eq!(row(&mut v, id), pending);
    let progress = participation(&mut v, "progress");
    let id = &progress["taskId"];
    change(&mut v, command(&progress, "complete"));
    let completed = row(&mut v, id);
    assert_eq!(completed["status"], "completed");
    change(&mut v, command(&completed, "reopen"));
    let reopened = row(&mut v, id);
    assert!(reopened.get("participation").is_none());
    assert_eq!(reopened["participationStopped"], true);
    assert_eq!(reopened["source"], progress["source"]);
    assert_eq!((h.count(), h.writes()), (0, 0));
}

#[test]
fn editing_or_erasing_participation_stops_tracking_and_erasure_invalidates_undo() {
    let (_root, h, mut v) = setup();
    let t = participation(&mut v, "confirm");
    let id = &t["taskId"];
    let fields = json!({"title":"阅读排期表","dueAtMs":null,"note":"","dueDay":null});
    let edited = change(&mut v, merged(command(&t, "edit"), &fields));
    let check_manual = |v: &mut Service| {
        let current = row(v, id);
        assert_eq!(current["reason"], "待跟进");
        assert_eq!(current["source"], t["source"]);
        assert_eq!(current["participationStopped"], true);
        for key in ["participation", "extractionGeneration", "extractionObject"] {
            assert!(current.get(key).is_none());
        }
    };
    check_manual(&mut v);
    change(&mut v, undo(&edited));
    assert_eq!(row(&mut v, id), t);
    call(
        &mut v,
        "tasks.update",
        json!({"taskId":id,"title":"阅读排期表","completionCriteria":"本人确认完成","dueAtMs":null}),
    );
    check_manual(&mut v);
    let progress = participation(&mut v, "progress");
    let accepted = change(&mut v, command(&progress, "accept"));
    v.agent_delete_bodies().unwrap();
    let deleted = row(&mut v, &progress["taskId"]);
    assert!(deleted.get("participation").is_none());
    assert!(
        v.agent_task(s(id))
            .unwrap()
            .get("participationStopped")
            .is_none()
    );
    assert_eq!(deleted["bodyDeleted"], true);
    assert_eq!(
        request(&mut v, "tasks.local", undo(&accepted))["error"]["kind"],
        "conflict"
    );
    assert_eq!((h.count(), h.writes()), (0, 0));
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

#[test]
fn explicit_recapture_restores_only_one_removed_local_task_after_restart() {
    let (root, h, mut v) = setup();
    let mut source = incoming(PERSON, "om_recapture", "我明天确认时间");
    source["sender"]["id"] = json!(OWNER);
    h.feed(&mut v, source);
    let capture = |v: &mut Service, title: &str| {
        call(
            v,
            "tasks.capture",
            json!({"chatId":PERSON,"messageId":"om_recapture","title":title}),
        );
    };
    capture(&mut v, "原来的标题");
    let original = work(&mut v)[0].clone();
    let receipt = change(&mut v, command(&original, "remove"));
    assert_eq!(v.agent_snapshot().unwrap()["overview"]["openCount"], 0);
    h.advance(31_000);
    drop(v);
    let mut v = restore(&root, &h);
    capture(&mut v, "重新确认时间");
    capture(&mut v, "不应覆盖已有待办");
    let rows = work(&mut v);
    assert_eq!(items(&rows).len(), 1);
    let active = &rows[0];
    assert_eq!(active["status"], "waiting_information");
    assert_eq!(active["taskId"], original["taskId"]);
    assert_ne!(active["localVersion"], original["localVersion"]);
    assert_eq!(active["title"], "重新确认时间");
    assert_eq!(active["source"]["messageIds"], json!(["om_recapture"]));
    assert_eq!(v.agent_snapshot().unwrap()["overview"]["openCount"], 1);
    assert_eq!(
        request(&mut v, "tasks.local", undo(&receipt))["error"]["kind"],
        "conflict"
    );
    assert_eq!((h.count(), h.writes()), (0, 0));
}

#[test]
fn cancelled_delegation_is_not_reported_as_a_visible_existing_task() {
    let (_root, h, mut v) = setup();
    let id = call(&mut v, "tasks.create", owner_task())["taskChange"]["taskId"].clone();
    let duplicate = call(&mut v, "tasks.create", owner_task());
    assert_eq!(
        duplicate["taskChange"],
        json!({"taskId":id,"existing":true})
    );
    call(
        &mut v,
        "tasks.control",
        json!({"taskId":id,"action":"cancel"}),
    );
    let reply = request(&mut v, "tasks.create", owner_task());
    assert_eq!(reply["error"]["kind"], "conflict");
    assert_eq!(
        reply["error"]["message"],
        "相同的委托已取消。请调整标题或要求后再创建。"
    );
    assert!(reply["error"]["code"].is_null());
    assert_eq!(items(&work(&mut v)).len(), 1);
    assert_eq!(v.agent_task(s(&id)).unwrap()["status"], "cancelled");
    v.agent_delete_bodies().unwrap();
    let deleted = request(&mut v, "tasks.create", owner_task());
    assert_eq!(
        deleted["error"]["message"],
        "已有同内容的委托记录，正文已清除。请先核对处理结果。"
    );
    assert_eq!(items(&work(&mut v)).len(), 1);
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
fn recapture_keeps_legacy_review_and_completion_explicit_and_invalidates_old_undo() {
    let (_root, h, mut v) = setup();
    let mut source = incoming(PERSON, "om_history", "明天核对任务");
    source["sender"]["id"] = json!(OWNER);
    h.feed(&mut v, source);
    let id = legacy(&v, "history");
    let capture = json!({"chatId":PERSON,"messageId":"om_history","title":"核对任务"});
    assert_eq!(
        request(&mut v, "tasks.capture", capture.clone())["error"]["message"],
        "这条消息在旧任务中，请到任务页点「核对旧任务」。"
    );
    let remove = decision(&row(&mut v, &id), "remove");
    let review = change(&mut v, json!({"action":"review","entries":[remove]}));
    call(&mut v, "tasks.capture", capture.clone());
    assert_eq!(
        request(&mut v, "tasks.local", undo(&review))["error"]["kind"],
        "conflict"
    );
    let task = work(&mut v)[0].clone();
    assert_ne!(task["taskId"], id);
    assert_eq!(task["status"], "waiting_information");
    let receipt = change(&mut v, command(&task, "remove"));
    call(&mut v, "tasks.capture", capture.clone());
    assert_eq!(
        request(&mut v, "tasks.local", undo(&receipt))["error"]["kind"],
        "conflict"
    );
    let current = row(&mut v, &task["taskId"]);
    change(&mut v, command(&current, "complete"));
    assert_eq!(
        request(&mut v, "tasks.capture", capture)["error"]["message"],
        "这条消息对应的待办已完成，可在「已完成」中重新打开。"
    );
    assert_eq!(row(&mut v, &id)["status"], "cancelled");
    assert_eq!(row(&mut v, &task["taskId"])["status"], "completed");
    assert_eq!((h.count(), h.writes()), (0, 0));
}

#[test]
fn only_a_matching_recapture_invalidates_the_whole_review_undo() {
    let (_root, h, mut v) = setup();
    let a = legacy(&v, "one");
    let b = legacy(&v, "two");
    let review = |v: &mut Service| {
        let entries = json!([
            decision(&row(v, &a), "keep"),
            decision(&row(v, &b), "remove")
        ]);
        change(v, json!({"action":"review","entries":entries}))
    };
    h.expect_extraction();
    for id in ["om_other", "om_two"] {
        let mut source = incoming(PERSON, id, "请核实时间");
        source["sender"]["id"] = json!(OWNER);
        h.feed(&mut v, source);
    }
    let add = |v: &mut Service, id: &str| {
        call(v, "tasks.capture", json!({"chatId":PERSON,"messageId":id}));
    };
    let receipt = review(&mut v);
    add(&mut v, "om_other");
    change(&mut v, undo(&receipt));
    assert_eq!(row(&mut v, &b)["legacyCandidate"], true);
    let receipt = review(&mut v);
    add(&mut v, "om_two");
    let before = work(&mut v);
    assert_eq!(
        request(&mut v, "tasks.local", undo(&receipt))["error"]["kind"],
        "conflict"
    );
    assert_eq!(work(&mut v), before);
    let kept = row(&mut v, &a);
    assert!(kept.get("legacyCandidate").is_none());
    assert_eq!(kept["title"], kept["instruction"]);
    assert_eq!(row(&mut v, &b)["status"], "cancelled");
    assert_eq!((h.count(), h.writes()), (1, 0));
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
        json!({"chatId":PERSON,"category":"preference",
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
    // Only a live linked source can make a mechanical close useful.
    h.advance(31_000);
    let mut source = incoming(PERSON, "om_outcome", "工位交接需要核对资产标签和设备编号。");
    source["createTimeMs"] = json!(h.now() - 1);
    h.incoming.lock().unwrap().push(source);
    let grant = v.grants().unwrap()[0]["grantId"].clone();
    v.read_window(s(&grant), PERSON).unwrap();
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
    let version = v.agent.work_version.get();
    call(
        &mut v,
        "tasks.deleteCompleted",
        json!({"workVersion":version,"taskIds":[id]}),
    );
    assert_eq!(v.learning_view().unwrap()["outcomes"], 0);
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
        json!({"action":"accept","taskId":"fixture"}),
        json!({"action":"accept","taskId":"fixture","version":"a".repeat(64),"participation":"action"}),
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
