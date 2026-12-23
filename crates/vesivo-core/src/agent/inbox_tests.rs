use super::*;

fn action(t: &V, action: &str, note: &str) -> V {
    json!({"action":action,"taskId":t["taskId"],"version":t["informationVersion"],"note":note})
}

fn broadcast(id: &str) -> V {
    merged(
        incoming(GROUP, id, "@_all 请核对验收日期"),
        &json!({"mentionsAll":true}),
    )
}

#[test]
fn transfer_is_atomic_local_and_cannot_reuse_the_old_approval() {
    let (root, h, mut v) = setup();
    h.push(answer("待确认的草稿"));
    h.feed(&mut v, broadcast("om_notice"));
    let a = approval(&v);
    let t = first(&v);
    let track = action(&t, "track", "核对验收日期");
    let id = s(&t["taskId"]);
    assert_eq!(a["incoming"], "@所有人 请核对验收日期");
    assert_eq!(
        request(&mut v, "tasks.inbox", action(&t, "track", " "))["ok"],
        false
    );
    assert_eq!(
        request(&mut v, "tasks.inbox", action(&t, "track", &"验".repeat(81)))["ok"],
        false
    );

    // Fail after the local task has been inserted and the approval revoked.
    v.db.execute_batch(
        "CREATE TEMP TRIGGER fail_transfer BEFORE UPDATE ON agent_tasks
        WHEN NEW.status='cancelled' BEGIN SELECT RAISE(ABORT, 'fixture'); END;",
    )
    .unwrap();
    assert_eq!(request(&mut v, "tasks.inbox", track.clone())["ok"], false);
    assert_eq!(v.agent_snapshot().unwrap()["workCount"], 0);
    assert_eq!(approval(&v), a);
    assert_eq!(v.agent_task(id).unwrap()["status"], "waiting_owner");
    v.db.execute_batch("DROP TRIGGER fail_transfer").unwrap();

    h.push(answer("另一个独立问题"));
    h.feed(&mut v, broadcast("om_sibling"));
    call(&mut v, "agent.configure", json!({"enabled":false}));
    call(&mut v, "tasks.inbox", track.clone());
    let finished = v.agent_task(id).unwrap();
    assert_eq!(finished["reason"], "已转为任务，未发送回复");
    assert_eq!(finished["status"], "cancelled");
    assert_eq!(finished["pendingCalls"], json!([]));
    assert_eq!(v.a_context(id).unwrap(), json!([]));
    assert_eq!(approval(&v)["arguments"]["parentMessageId"], "om_sibling");
    assert_eq!(request(&mut v, "tasks.inbox", track)["ok"], false);
    assert_eq!(
        request(
            &mut v,
            "approvals.decide",
            json!({"approvalId":a["approvalId"],"decision":"approve"})
        )["ok"],
        false
    );
    drop(v);
    let mut v = restore(&root, &h);
    let page = call(&mut v, "tasks.work", json!({}));
    assert_eq!(page["total"], 1);
    let job = &page["tasks"][0];
    assert_eq!(job["title"], "核对验收日期");
    assert_eq!(job["instruction"], "@所有人 请核对验收日期");
    assert_eq!(job["source"]["messageIds"], json!(["om_notice"]));
    assert_eq!(job["status"], "waiting_information");
    assert_eq!(job["localOnly"], true);
    assert_eq!(
        v.agent_snapshot().unwrap()["overview"]["upcoming"][0]["taskId"],
        job["taskId"]
    );
    assert_eq!((h.count(), h.writes()), (2, 0));
}

#[test]
fn transfer_handles_skip_decision_and_previously_captured_messages() {
    for prior in ["none", "open", "completed"] {
        let (_root, h, mut v) = setup();
        h.push(answer(if prior == "none" {
            r#"{"skip":true}"#
        } else {
            r#"{"decision":"哪天核对？","suggestions":["核对排期后再答复"]}"#
        }));
        h.feed(&mut v, incoming(PERSON, "om_capture", "验收前请核对排期"));
        let t = first(&v);
        if prior != "none" {
            call(
                &mut v,
                "tasks.capture",
                json!({"chatId":PERSON,"messageId":"om_capture","title":"手工记录"}),
            );
            if prior == "completed" {
                let job = first(&v);
                call(
                    &mut v,
                    "tasks.control",
                    json!({"taskId":job["taskId"],"action":"complete"}),
                );
            }
        }
        call(&mut v, "tasks.inbox", action(&t, "track", "核对排期"));
        v.agent_tick().unwrap();
        let snap = v.agent_snapshot().unwrap();
        assert_eq!(snap["overview"]["openCount"], 1);
        assert_eq!(snap["workCount"], if prior == "completed" { 2 } else { 1 });
        assert_eq!(
            snap["overview"]["upcoming"][0]["title"],
            if prior == "open" {
                "手工记录"
            } else {
                "核对排期"
            }
        );
        let closed = v.agent_task(s(&t["taskId"])).unwrap();
        assert_eq!(closed["status"], "cancelled");
        assert!(closed.get("suggestions").is_none());
        assert_eq!((h.count(), h.writes()), (1, 0));
    }
}

#[test]
fn decision_suggestions_are_not_sent_and_the_turn_stays_pending_while_drafting() {
    let (_dir, h, mut v) = setup();
    call(
        &mut v,
        "agent.replies",
        json!({"scope":"both","delivery":"auto"}),
    );
    let choices = json!(["先核对测试进度再定上线时间", "改为分批上线"]);
    h.push(answer(
        &json!({"decision":"这周如何上线？","suggestions":choices}).to_string(),
    ));
    h.feed(
        &mut v,
        incoming(PERSON, "om_choice", "验收还有两项没通过，这周怎么安排？"),
    );
    let t = first(&v);
    assert_eq!(t["suggestions"], choices);
    assert_eq!(t["status"], "waiting_owner");
    assert_eq!(h.count(), 1);
    assert_eq!(h.writes(), 0);
    assert!(items(&v.agent_snapshot().unwrap()["approvals"]).is_empty());
    let chosen = "先核对测试进度，暂不确认上线时间";
    h.inbox_updates.lock().unwrap().clear();
    call(&mut v, "tasks.inbox", action(&t, "answer", chosen));
    let queued = first(&v);
    assert_eq!(queued["taskId"], t["taskId"]);
    assert_eq!(queued["status"], "queued");
    assert_eq!(queued["renewedAtMs"], h.now());
    assert!(queued.get("question").is_none() && queued.get("suggestions").is_none());
    assert!(queued.get("autoRuleId").is_none());
    assert_eq!(
        request(&mut v, "tasks.inbox", action(&t, "track", "过期操作"))["ok"],
        false
    );
    h.push(answer("我先核对下测试进度，再确认上线时间。"));
    v.agent_tick().unwrap();
    let a = approval(&v);
    assert_eq!(a["taskId"], t["taskId"]);
    assert_eq!(a["arguments"]["parentMessageId"], "om_choice");
    assert_eq!((h.count(), h.writes()), (2, 0));
    let requests = h.requests.lock().unwrap();
    let input = parse(s(&requests[1]["messages"][1]["content"])).unwrap();
    assert_eq!(input["ownerNote"], chosen);
    assert!(!input.to_string().contains("改为分批上线"));
    let updates = h.inbox_updates.lock().unwrap();
    let states = updates
        .iter()
        .map(|rows| {
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].0, t["taskId"]);
            s(&rows[0].1)
        })
        .collect::<Vec<_>>();
    assert_eq!(states.first(), Some(&"queued"));
    assert!(states.contains(&"running"));
    assert_eq!(states.last(), Some(&"waiting_owner"));
    assert!(
        states
            .iter()
            .all(|status| matches!(*status, "queued" | "running" | "waiting_owner"))
    );
}

#[test]
fn mentions_all_count_once_respect_scope_and_survive_review() {
    let (_dir, h, mut v) = setup();
    h.feed(&mut v, incoming(GROUP, "om_fake", "@所有人 @我"));
    h.feed(
        &mut v,
        merged(
            incoming(GROUP, "om_else", "@其他人"),
            &json!({"mentionOpenIds":["ou_other"]}),
        ),
    );
    assert_eq!(h.count(), 0);
    h.push(answer("我核对一下。"));
    h.feed(&mut v, broadcast("om_all"));
    v.recheck_inbox().unwrap();
    let a = approval(&v);
    let snap = v.snapshot().unwrap();
    let chat = items(&snap["chats"])
        .iter()
        .find(|c| c["chatId"] == GROUP)
        .unwrap();
    assert_eq!(chat["activity"]["mentionedMe"], true);
    assert_eq!(chat["activity"]["mentionsAll"], true);
    let rows = call(&mut v, "data.messages", json!({"chatId":GROUP,"limit":3}));
    let latest = &rows["messages"][0];
    assert_eq!(latest["eligibleForReply"], true);
    assert_eq!(latest["mentionedMe"], true);
    assert_eq!(latest["text"], "@所有人 请核对验收日期");
    assert_eq!(rows["messages"][1]["eligibleForReply"], false);
    assert_eq!(rows["messages"][2]["mentionedMe"], false);
    assert_eq!(a["arguments"]["parentMessageId"], "om_all");
    assert_eq!(h.writes(), 0);
    approve(&mut v, &a["approvalId"]);
    assert_eq!(h.writes(), 1);
    call(
        &mut v,
        "agent.replies",
        json!({"scope":"direct","delivery":"review"}),
    );
    h.feed(
        &mut v,
        merged(broadcast("om_both"), &json!({"mentionOpenIds":[OWNER]})),
    );
    assert_eq!(h.count(), 1);
    assert_eq!(
        v.snapshot().unwrap()["data"]["traffic"]["days"][6]["mentions"],
        2
    );
}

#[test]
fn rich_broadcast_follows_delivery_but_a_bare_placeholder_requires_review() {
    let (_dir, h, mut v) = setup();
    call(
        &mut v,
        "agent.replies",
        json!({"scope":"mentioned","delivery":"auto"}),
    );
    h.push(answer("可以。"));
    h.feed(
        &mut v,
        json!({"chatId":GROUP,"messageId":"om_post","msgType":"post",
        "sender":{"id":PEER,"type":"user"},"mentionsAll":true,"richText":"@_all 通知收到了吗？"}),
    );
    assert_eq!(h.writes(), 1);
    let input = parse(s(&h.requests.lock().unwrap()[0]["messages"][1]["content"])).unwrap();
    assert_eq!(input["messages"][0]["mentionsAll"], true);
    assert_eq!(input["messages"][0]["text"], "@_all 通知收到了吗？");
    h.push(answer("需核对。"));
    h.feed(
        &mut v,
        merged(broadcast("om_fallback"), &json!({"unverifiedAll":true})),
    );
    let a = approval(&v);
    assert_eq!(a["arguments"]["parentMessageId"], "om_fallback");
    assert_eq!((h.count(), h.writes()), (2, 1));
    // Even a previously assigned automatic rule must be checked against the
    // original mention again immediately before delivery.
    let mut t = v.agent_task(s(&a["taskId"])).unwrap();
    let account = s(&t["accountKey"]).to_owned();
    let policy = v.policy(&account, GROUP).unwrap();
    t["status"] = json!("running");
    t["autoRuleId"] = v.reply_settings(&account).unwrap()["id"].clone();
    v.save_task(&t).unwrap();
    let grant = v
        .authorize_tool(&t, "messages_reply", &a["arguments"], &policy)
        .unwrap();
    assert!(grant["needsApproval"].is_string() && grant["automatic"].is_null());
}

#[test]
fn decision_directions_survive_restart_and_clear_with_the_source() {
    let (dir, h, mut v) = setup();
    h.push(answer(
        r#"{"decision":"如何沟通？","suggestions":["先核实具体交付日期"]}"#,
    ));
    h.feed(&mut v, incoming(PERSON, "om_plan", "进度如何？"));
    drop(v);
    let mut v = restore(&dir, &h);
    let t = first(&v);
    assert_eq!(t["suggestions"], json!(["先核实具体交付日期"]));
    call(&mut v, "data.deleteBodies", json!({}));
    let cleared = v.agent_task(s(&t["taskId"])).unwrap();
    assert!(yes(&cleared["bodyDeleted"]));
    assert!(cleared.get("suggestions").is_none() && cleared.get("question").is_none());
    assert_eq!((h.count(), h.writes()), (1, 0));
}
