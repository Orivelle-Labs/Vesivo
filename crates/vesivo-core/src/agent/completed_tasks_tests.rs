use super::*;
use base64::{Engine as _, engine::general_purpose::STANDARD};

const DELETE: &str = "tasks.deleteCompleted";

fn finish(v: &mut Service, id: &V) -> V {
    let t = row(v, id);
    change(v, command(&t, "complete"))
}

#[test]
fn completed_deletion_crosses_only_empty_read_progress_and_keeps_the_confirmed_list_version() {
    for case in ["empty", "message", "write", "reopen", "stale-list"] {
        let (_root, h, mut v) = setup();
        let id = change(&mut v, create())["taskId"].clone();
        finish(&mut v, &id);
        let grant = v.grants().unwrap()[0]["grantId"].clone();
        let version = v.agent.work_version.get();
        let shown = v.revision().unwrap();
        let click = json!({"method":DELETE,"requestId":v.id(),"expectedRevision":shown,
            "params":{"workVersion":if case == "stale-list" {version-1} else {version},"taskIds":[id]}});
        for i in 0..2 {
            h.advance(31_000);
            if case == "message" && i == 0 {
                let mut message = incoming(PERSON, "om_arrived", "另一项工作");
                message["createTimeMs"] = json!(h.now() - 100);
                h.incoming.lock().unwrap().push(message);
            }
            v.read_window(s(&grant), PERSON).unwrap();
            if i == 0 {
                match case {
                    "write" => {
                        call(
                            &mut v,
                            "preferences.save",
                            json!({"appearance":"dark","defaultMarker":true}),
                        );
                    }
                    "reopen" => {
                        let reopened = command(&row(&mut v, &id), "reopen");
                        change(&mut v, reopened);
                    }
                    _ => {}
                }
            }
        }
        assert!(v.revision().unwrap() > shown);
        assert_eq!(v.agent.work_version.get() == version, case != "reopen");
        let reply = v.handle(&click, false);
        assert_eq!(reply["ok"], case == "empty", "{case}: {}", reply["error"]);
        match case {
            "empty" => {
                assert_eq!(reply["data"]["taskChange"]["deletedTaskIds"], json!([id]));
                assert_eq!(v.handle(&click, false)["duplicate"], true);
            }
            "stale-list" => {
                assert!(reply["error"]["code"].is_null());
                assert_eq!(
                    reply["error"]["message"],
                    "已完成任务已变化，请重新核对后再删除。"
                );
            }
            _ => assert_eq!(reply["error"]["code"], "stale_revision"),
        }
        assert_eq!(v.agent_task(s(&id)).unwrap().is_null(), case == "empty");
        assert_eq!((h.count(), h.writes()), (0, 0));
    }
}

#[test]
fn deletion_is_explicit_local_idempotent_and_permanent() {
    let (root, h, mut v) = setup();
    let mut source = incoming(PERSON, "om_remove", "原会话保留");
    source["sender"]["id"] = json!(OWNER);
    h.feed(&mut v, source);
    let capture = json!({"chatId":PERSON,"messageId":"om_remove","title":"删除这个标题"});
    call(&mut v, "tasks.capture", capture.clone());
    let saved = work(&mut v)[0]["taskId"].clone();
    finish(&mut v, &saved);
    let original = v
        .message_views(PERSON, Some(&json!(["om_remove"])), 0, 1)
        .unwrap();
    assert!(original.to_string().contains("原会话保留"));
    let keep = change(&mut v, create())["taskId"].clone();
    let own = change(&mut v, create())["taskId"].clone();
    let receipt = finish(&mut v, &own);
    let reopen = command(&row(&mut v, &own), "reopen");
    let before = v.snapshot().unwrap();
    v.save_context(s(&saved), &json!(["删除这个上下文"]))
        .unwrap();
    v.save_approval(
        &json!({"taskId":saved,"approvalId":"old","status":"approved","draft":"删除草稿"}),
        &v.active_key().unwrap(),
    )
    .unwrap();
    v.paused = true;
    let version = v.agent.work_version.get();
    let ids = json!([own, saved]);
    let rev = v.revision().unwrap();
    let req = json!({"requestId":v.id(),"expectedRevision":rev,"method":DELETE,
        "params":{"taskIds":ids,"workVersion":version}});
    let reply = v.handle(&req, false);
    assert_eq!(reply["ok"], true, "{reply}");
    // The generic request receipt and the committed task change each bump revision.
    assert_eq!(reply["revision"], rev + 2);
    assert_eq!(reply["data"]["taskChange"]["deletedTaskIds"], ids);
    assert_eq!(reply["data"]["agent"]["workVersion"], version + 1);
    assert_eq!(reply["data"]["data"]["workCount"], 1);
    let history = n(&before["data"]["taskCount"]) - 2;
    assert_eq!(reply["data"]["data"]["taskCount"], history);
    assert_eq!(call(&mut v, "tasks.list", json!({}))["total"], history);
    assert_eq!(v.handle(&req, false)["duplicate"], true);
    assert_eq!(v.revision().unwrap(), rev + 2);
    assert!(v.agent_task(s(&own)).unwrap().is_null());
    assert!(
        v.a_context(s(&saved))
            .unwrap()
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(
        v.approvals(&v.active_key().unwrap())
            .unwrap()
            .iter()
            .all(|a| a["taskId"] != saved)
    );
    let marker = v.agent_task(s(&saved)).unwrap();
    assert_eq!(marker["taskDeleted"], true);
    assert_eq!(marker["source"], json!({"messageIds":["om_remove"]}));
    for field in [
        "title",
        "note",
        "instruction",
        "result",
        "steps",
        "usage",
        "contextMessageIds",
    ] {
        assert!(marker.get(field).is_none(), "{field}");
    }
    assert!(v.agent.local_change.is_none());
    for p in [undo(&receipt), reopen] {
        assert_eq!(request(&mut v, "tasks.local", p)["ok"], false);
    }
    for id in items(&ids) {
        assert_eq!(
            request(&mut v, "tasks.get", json!({"taskId":id}))["ok"],
            false
        );
    }
    drop(v);
    let mut v = restore(&root, &h);
    assert_eq!(work(&mut v)[0]["taskId"], keep);
    assert_eq!(items(&work(&mut v)).len(), 1);
    assert_eq!(v.snapshot().unwrap()["data"]["taskCount"], history);
    assert!(!v.agent_snapshot().unwrap().to_string().contains(s(&saved)));
    assert_eq!(
        v.message_views(PERSON, Some(&json!(["om_remove"])), 0, 1)
            .unwrap(),
        original
    );
    call(
        &mut v,
        "tasks.capture",
        merged(capture, &json!({"title":"显式重新加入"})),
    );
    let fresh = work(&mut v)[0].clone();
    assert_ne!(fresh["taskId"], saved);
    assert_eq!(fresh["title"], "显式重新加入");
    assert_eq!(fresh["status"], "waiting_information");
    assert_eq!((h.count(), h.writes()), (0, 0));
}

#[test]
fn stale_mixed_and_failed_batches_never_partially_apply() {
    let (_root, h, mut v) = setup();
    let active = change(&mut v, create())["taskId"].clone();
    let done = change(&mut v, create())["taskId"].clone();
    let receipt = finish(&mut v, &done);
    let completed = v.agent_task(s(&done)).unwrap();
    for (id, patch) in [
        ("foreign", json!({"accountKey":"some-other-account"})),
        ("hidden", json!({"businessKey":"inbox:hidden"})),
        ("learning", json!({"learning":{"generation":1}})),
        ("body", json!({"bodyDeleted":true})),
    ] {
        let t = merged(
            merged(
                completed.clone(),
                &json!({"taskId":id,"businessKey":format!("test:{id}")}),
            ),
            &patch,
        );
        v.save_task(&t).unwrap();
    }
    let version = v.agent.work_version.get();
    let revision = v.revision().unwrap();
    for other in [
        active,
        json!("foreign"),
        json!("hidden"),
        json!("learning"),
        json!("body"),
        json!("missing"),
    ] {
        let reply = request(
            &mut v,
            DELETE,
            json!({"taskIds":[done,other],"workVersion":version}),
        );
        assert_eq!(reply["error"]["kind"], "conflict", "{other} {reply}");
    }
    for ids in [json!([]), json!([done, done]), json!([" "])] {
        assert_eq!(
            request(&mut v, DELETE, json!({"taskIds":ids,"workVersion":version}))["ok"],
            false
        );
    }
    let stale = json!({"taskIds":[done],"workVersion":version-1});
    assert_eq!(request(&mut v, DELETE, stale)["error"]["kind"], "conflict");
    let params = json!({"taskIds":[done],"workVersion":version});
    let stale_revision =
        json!({"method":DELETE,"requestId":v.id(),"expectedRevision":revision-1,"params":params});
    assert_eq!(v.handle(&stale_revision, false)["ok"], false);
    v.save_context(s(&done), &json!(["still here"])).unwrap();
    v.db.execute_batch(
        "CREATE TEMP TRIGGER fail_delete BEFORE DELETE ON agent_contexts
        BEGIN SELECT RAISE(ABORT,'fail'); END;",
    )
    .unwrap();
    let before_failure = v.revision().unwrap();
    assert_eq!(request(&mut v, DELETE, params)["ok"], false);
    assert_eq!(v.agent_task(s(&done)).unwrap(), completed);
    assert_eq!(v.a_context(s(&done)).unwrap(), json!(["still here"]));
    assert_eq!(v.agent.work_version.get(), version);
    assert_eq!(v.revision().unwrap(), before_failure + 1); // only the generic receipt
    v.db.execute_batch("DROP TRIGGER fail_delete").unwrap();
    change(&mut v, undo(&receipt));
    assert_eq!(row(&mut v, &done)["status"], "waiting_information");
    assert_eq!((h.count(), h.writes()), (0, 0));
}

#[test]
fn automatic_message_expiry_keeps_the_finished_task_until_manual_deletion() {
    let (root, h, mut v) = setup();
    let mut source = incoming(PERSON, "om_retained_task", "我明天把会议资料发给大家。");
    source["sender"]["id"] = json!(OWNER);
    h.feed(&mut v, source);
    call(
        &mut v,
        "tasks.capture",
        json!({"chatId":PERSON,"messageId":"om_retained_task","title":"发送会议资料"}),
    );
    let task = work(&mut v)[0].clone();
    let id = &task["taskId"];
    change(
        &mut v,
        merged(
            command(&task, "edit"),
            &json!({"title":"发送会议资料","note":"已核对名单","dueAtMs":null,"dueDay":null}),
        ),
    );
    finish(&mut v, id);
    extraction_tests::flush(&mut v, &h);
    h.advance(8 * DAY);
    v.expire_local_change();
    v.retention_tick().unwrap();
    assert!(v.list_messages(PERSON, None).unwrap().is_empty());
    drop(v);
    let mut v = restore(&root, &h);
    let kept = row(&mut v, id);
    assert_eq!(kept["title"], "发送会议资料");
    assert_eq!(kept["note"], "已核对名单");
    assert_eq!(kept["status"], "completed");
    assert_eq!(kept["instruction"], "");
    let version = v.agent.work_version.get();
    call(
        &mut v,
        DELETE,
        json!({"taskIds":[id],"workVersion":version}),
    );
    assert_eq!(work(&mut v), json!([]));
    assert_eq!((h.count(), h.writes()), (0, 0));
}

#[test]
fn repeated_tool_call_never_reports_a_deleted_commitment_as_created() {
    let (_root, h, mut v) = setup();
    let mut parent = json!({"accountKey":v.active_key().unwrap(),"chatId":PERSON,"taskId":"parent",
        "source":{"messageIds":["om_original"]}});
    let args = json!({"businessKey":"confirm","title":"确认回执","instruction":"确认客户回执",
        "completionCriteria":"已收到回执","dueAtMs":null});
    let child = v
        .local_tool(&mut parent, "tasks_create", &args, &V::Null)
        .unwrap();
    let id = child["data"]["taskId"].clone();
    let mut t = v.agent_task(s(&id)).unwrap();
    t["status"] = json!("completed");
    v.save_task(&t).unwrap();
    let version = v.agent.work_version.get();
    call(
        &mut v,
        DELETE,
        json!({"taskIds":[id],"workVersion":version}),
    );
    assert!(
        v.local_tool(&mut parent, "tasks_create", &args, &V::Null)
            .is_err()
    );
    assert_eq!(work(&mut v), json!([]));
    assert_eq!((h.count(), h.writes()), (0, 0));
}

#[test]
fn large_selection_is_bound_to_the_exact_work_order_across_pages() {
    let (_root, h, mut v) = setup();
    let account = v.active_key().unwrap();
    let mut ids = vec![];
    v.agent_tx(|| {
        for i in 0..1800 {
            let id = format!("task-{i:034}");
            let t = json!({"taskId":id,"accountKey":account,"businessKey":format!("personal:{id}"),
                "status":if i==0 {"waiting_information"}else{"completed"},"title":"待办",
                "chatId":"","usage":zero_usage(),"localOnly":true,"steps":[]});
            v.save_task(&t)?;
            if i > 1 {
                ids.push(id);
            }
        }
        Ok(())
    })
    .unwrap();
    let version = v.agent.work_version.get();
    ids.reverse();
    assert!(json!(ids).to_string().len() > 65536);
    assert!(!valid_completed_deletion(
        &json!({"workVersion":version,"taskIds":ids})
    ));
    let mut bits = [0xff; 225];
    bits[224] = 0b0011_1111;
    let mask = STANDARD.encode(bits);
    let digest = digest(&json!(ids));
    bits[224] = 0b0101_1111; // change one choice, retain the same count
    for bad in [STANDARD.encode(&bits[..224]), STANDARD.encode(bits)] {
        assert_eq!(
            request(
                &mut v,
                DELETE,
                json!({"workVersion":version,"selection":bad,"selectionDigest":digest})
            )["error"]["kind"],
            "conflict"
        );
    }
    let result = call(
        &mut v,
        DELETE,
        json!({"workVersion":version,"selection":mask,"selectionDigest":digest}),
    );
    assert_eq!(result["taskChange"]["deletedTaskIds"], json!(ids));
    assert_eq!(result["data"]["workCount"], 2);
    let rows = work(&mut v);
    assert_eq!(rows[0]["status"], "completed");
    assert_eq!(rows[1]["status"], "waiting_information");
    assert_eq!((h.count(), h.writes()), (0, 0));
}
