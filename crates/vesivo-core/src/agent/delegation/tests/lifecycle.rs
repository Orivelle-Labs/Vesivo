use super::*;

#[test]
fn replies_recovered_after_wake_or_a_long_backlog_can_only_generate_a_reviewed_draft() {
    for wake in [true, false] {
        let (_d, h, mut v) = fixture();
        global(&mut v, "auto");
        let id = start(&mut v, &h, PERSON);
        if wake {
            v.agent_stop();
        }
        h.advance(31_000);
        let mut delayed = quote(PERSON, "om_backlog", "支付改造可能延期。", 0);
        delayed["createTimeMs"] = json!(h.now() - 100);
        h.incoming.lock().unwrap().push(delayed);
        h.advance(if wake { 60_000 } else { 2 * HOUR });
        if wake {
            v.agent_kick();
        }
        collect(&mut v, PERSON);
        v.agent_tick().unwrap();
        respond(&h, follow());
        h.advance(3000);
        v.agent_tick().unwrap();
        let held = detail(&mut v, &id);
        assert_eq!(held["delegation"]["stage"], "follow", "{held}");
        assert_eq!(held["delegation"]["draft"], FOLLOW);
        assert_eq!((h.count(), h.writes()), (2, 1));
    }
}

fn collect(v: &mut Service, chat: &str) {
    let grant = v.grants().unwrap()[0]["grantId"].clone();
    v.read_window(s(&grant), chat).unwrap();
}

fn check_request(v: &mut Service, id: &V, action: &str) -> V {
    request(
        v,
        "tasks.delegate",
        json!({"taskId":id,"action":action,"version":todo(v,id)["informationVersion"]}),
    )
}

#[test]
fn replies_during_readback_wait_for_the_original_receipt_and_never_resend() {
    let (_d, h, mut v) = fixture();
    global(&mut v, "auto");
    let id = plan(&mut v, &h, GROUP, suggestion("track"));
    h.stale.store(true, SeqCst);
    confirm(&mut v, &id, DRAFT);
    let unknown = detail(&mut v, &id);
    assert_eq!(unknown["delegation"]["canRecheck"], true, "{unknown}");
    assert_eq!(check_request(&mut v, &id, "archive")["ok"], false);
    h.feed(&mut v, quote(GROUP, "om_early", "支付改造可能延期。", 0));
    let held = todo(&v, &id);
    assert_eq!(held["status"], "unknown");
    assert_eq!(
        held["delegationState"]["pending"][0]["messageId"], "om_early",
        "{held}"
    );
    assert_eq!((h.count(), h.writes()), (1, 1));
    h.stale.store(false, SeqCst);
    change(&mut v, &id, "recheck", json!({}));
    assert_eq!(todo(&v, &id)["delegation"]["stage"], "waiting");
    respond(&h, follow());
    v.agent_tick().unwrap();
    let next = detail(&mut v, &id);
    assert_eq!(next["delegation"]["stage"], "follow", "{next}");
    assert_eq!(items(&next["delegation"]["events"]).len(), 2);
    assert_eq!(check_request(&mut v, &id, "recheck")["ok"], false);
    assert_eq!((h.count(), h.writes()), (2, 1));
}

#[test]
fn readback_overflow_prompts_once_per_affected_send() {
    let (_d, h, mut v) = fixture();
    let id = plan(&mut v, &h, GROUP, suggestion("track"));
    for sent in [0, 2] {
        if sent > 0 {
            consume(
                &mut v,
                &h,
                quote(GROUP, "om_later", "支付改造可能延期。", sent - 1),
                follow(),
            );
        }
        h.stale.store(true, SeqCst);
        confirm(&mut v, &id, if sent == 0 { DRAFT } else { FOLLOW });
        assert_eq!(todo(&v, &id)["status"], "unknown");
        h.advance(31_000);
        for i in 0..13 {
            let mut m = quote(
                GROUP,
                &format!("om_early_{sent}_{i}"),
                "支付改造要延期。",
                sent,
            );
            m["createTimeMs"] = json!(h.now() - 100 + i);
            h.incoming.lock().unwrap().push(m);
        }
        collect(&mut v, GROUP);
        v.agent_tick().unwrap();
        let held = todo(&v, &id);
        assert_eq!(held["status"], "unknown");
        assert_eq!(items(&held["delegationState"]["pending"]).len(), 12);
        h.stale.store(false, SeqCst);
        change(&mut v, &id, "recheck", json!({}));
        let attention = todo(&v, &id);
        assert_eq!(attention["delegation"]["stage"], "decision");
        assert!(s(&attention["question"]).contains("较多新消息"));
        change(
            &mut v,
            &id,
            "answer",
            json!({"note":"已核对，请继续跟进。"}),
        );
        respond(&h, follow());
        v.agent_tick().unwrap();
        assert_eq!(todo(&v, &id)["delegation"]["stage"], "follow");
        assert_eq!(h.writes(), sent + 1);
        confirm(&mut v, &id, FOLLOW);
        let next = todo(&v, &id);
        assert_eq!(next["delegation"]["stage"], "waiting");
        assert!(next["question"].is_null());
        assert_eq!(h.writes(), sent + 2);
    }
}

#[test]
fn lost_receipt_can_only_be_archived_without_closing_the_operation() {
    let (d, h, mut v) = fixture();
    let id = plan(&mut v, &h, PERSON, suggestion("notify"));
    h.lose_reply.store(true, SeqCst);
    confirm(&mut v, &id, DRAFT);
    let t = detail(&mut v, &id);
    assert_eq!(t["delegation"]["canRecheck"], false, "{t}");
    let ops = v.uncertain_ids(s(&id)).unwrap();
    assert_eq!(ops.len(), 1);
    for action in ["resume", "complete", "cancel", "recheck"] {
        assert_eq!(check_request(&mut v, &id, action)["ok"], false);
    }
    change(&mut v, &id, "archive", json!({}));
    drop(v);
    let mut v = restore(&d, &h);
    v.agent_tick().unwrap();
    let archived = detail(&mut v, &id);
    assert_eq!(archived["status"], "completed", "{archived}");
    assert_eq!(
        archived["result"]["evidence"]["confirmedBy"],
        "owner_archive"
    );
    assert_eq!(v.uncertain_ids(s(&id)).unwrap(), ops);
    assert_eq!(v.agent_operation(&ops[0]).unwrap()["status"], "unknown");
    assert!(items(&archived["delegation"]["events"]).is_empty());
    assert_eq!(h.writes(), 1);

    // Deleting an archived task cannot erase or retry the uncertain send.
    let version = v.agent.work_version.get();
    call(
        &mut v,
        "tasks.deleteCompleted",
        json!({"workVersion":version,"taskIds":[id]}),
    );
    drop(v);
    let mut v = restore(&d, &h);
    v.agent_tick().unwrap();
    assert_eq!(
        request(&mut v, "tasks.get", json!({"taskId":id}))["ok"],
        false
    );
    assert_eq!(v.uncertain_ids(s(&id)).unwrap(), ops);
    assert_eq!(v.agent_operation(&ops[0]).unwrap()["status"], "unknown");
    assert_eq!(h.writes(), 1);
}

fn due(v: &mut Service, h: &Mock, limit: i64, minutes: i64, interval: i64) -> V {
    let p = merged(
        suggestion("track"),
        &json!({"dueAtMs":h.now()+minutes*60_000,"reminderLimit":limit,
        "reminderIntervalMinutes":interval}),
    );
    let id = plan(v, h, PERSON, p);
    confirm(v, &id, DRAFT);
    id
}

#[test]
fn no_reminder_means_a_single_private_alert_after_catch_up_and_no_model_call() {
    let (_d, h, mut v) = fixture();
    global(&mut v, "auto");
    let id = due(&mut v, &h, 0, 10, 240);
    h.advance(600_000);
    v.agent_tick().unwrap();
    let waiting = todo(&v, &id);
    assert_eq!(
        waiting["delegationState"]["syncSince"],
        h.now(),
        "{waiting}"
    );
    assert!(h.delegation_alerts.lock().unwrap().is_empty());
    h.advance(31_000);
    collect(&mut v, PERSON);
    v.agent_tick().unwrap();
    let t = detail(&mut v, &id);
    assert_eq!(t["delegation"]["stage"], "decision", "{t}");
    assert!(s(&t["question"]).contains("只提醒你"));
    v.agent_kick();
    v.agent_tick().unwrap();
    assert!(v.agent_snapshot().unwrap()["delegationAlert"].is_null());
    assert_eq!(
        *h.delegation_alerts.lock().unwrap(),
        vec![json!({"taskId":id,"kind":"attention"})]
    );
    assert_eq!((h.count(), h.writes()), (1, 1));
}

#[test]
fn review_and_auto_share_the_agreed_minimum_gap_and_verified_reminder_budget() {
    let (_d, h, mut v) = fixture();
    let id = due(&mut v, &h, 1, 5, 300);
    assert_eq!(todo(&v, &id)["dueAtMs"], h.now() + 5 * HOUR);
    h.advance(4 * HOUR);
    collect(&mut v, PERSON);
    v.agent_tick().unwrap();
    assert_eq!(h.count(), 1);
    h.advance(HOUR);
    collect(&mut v, PERSON);
    respond(
        &h,
        json!({"action":"follow","summary":"未收到进展","evidence":[],"target":1,"draft":FOLLOW}),
    );
    v.agent_tick().unwrap();
    let pending = todo(&v, &id);
    assert_eq!(pending["delegation"]["stage"], "follow", "{pending}");
    assert_eq!(n(&pending["delegationState"]["reminders"]), 0);
    confirm(&mut v, &id, FOLLOW);
    let sent = todo(&v, &id);
    assert_eq!(sent["delegationState"]["reminders"], 1, "{sent}");
    global(&mut v, "auto");
    h.advance(DAY);
    collect(&mut v, PERSON);
    v.agent_tick().unwrap();
    let end = todo(&v, &id);
    assert_eq!(end["delegation"]["stage"], "decision", "{end}");
    assert!(s(&end["question"]).contains("次数已用完"));
    assert_eq!((h.count(), h.writes()), (2, 2));
}

#[test]
fn weekend_and_offline_windows_never_trigger_backlogged_writes() {
    let (_d, h, mut v) = fixture();
    global(&mut v, "auto");
    let id = due(&mut v, &h, 2, 3 * 24 * 60, 240);
    h.advance(3 * DAY);
    v.agent_tick().unwrap();
    let monday = Local
        .with_ymd_and_hms(2026, 12, 28, 9, 0, 0)
        .unwrap()
        .timestamp_millis();
    assert_eq!(todo(&v, &id)["dueAtMs"], monday);
    v.agent_stop();
    h.advance(monday + 3 * HOUR - h.now());
    v.agent_kick();
    v.agent_tick().unwrap();
    assert!(todo(&v, &id)["delegationState"]["syncSince"].is_i64());
    h.advance(601_000);
    v.agent_tick().unwrap();
    let paused = todo(&v, &id);
    assert_eq!(paused["pauseSource"], "sync", "{paused}");
    collect(&mut v, PERSON);
    change(&mut v, &id, "resume", json!({}));
    respond(
        &h,
        json!({"action":"follow","summary":"还没有进度。","target":1,"draft":FOLLOW,"evidence":[]}),
    );
    v.agent_tick().unwrap();
    let pending = todo(&v, &id);
    assert_eq!(pending["delegation"]["stage"], "follow", "{pending}");
    assert_eq!((h.count(), h.writes()), (2, 1));
}

#[test]
fn resuming_before_due_does_not_generate_or_promote_an_old_draft() {
    let (_d, h, mut v) = fixture();
    let id = start(&mut v, &h, PERSON);
    consume(
        &mut v,
        &h,
        quote(PERSON, "om_delay", "支付改造可能延期。", 0),
        follow(),
    );
    change(&mut v, &id, "decline", json!({}));
    global(&mut v, "auto");
    change(&mut v, &id, "resume", json!({}));
    v.agent_tick().unwrap();
    let t = todo(&v, &id);
    assert_eq!(t["delegation"]["stage"], "waiting", "{t}");
    assert!(t["delegation"]["draft"].is_null());
    assert!(n(&t["dueAtMs"]) > h.now());
    assert_eq!((h.count(), h.writes()), (2, 1));
}

#[test]
fn weak_acknowledgements_do_not_reset_the_cap_and_only_evidenced_resolutions_clear_blockers() {
    let (_d, h, mut v) = fixture();
    let id = due(&mut v, &h, 1, 240, 240);
    h.advance(4 * HOUR);
    collect(&mut v, PERSON);
    respond(
        &h,
        json!({"action":"follow","summary":"等待反馈。","evidence":[],"target":1,"draft":FOLLOW}),
    );
    v.agent_tick().unwrap();
    confirm(&mut v, &id, FOLLOW);
    let alerts = h.delegation_alerts.lock().unwrap().len();
    consume(
        &mut v,
        &h,
        quote(PERSON, "om_ack", "好的，收到，我看看。", 1),
        json!({"action":"wait","summary":"已收到。","evidence":[1]}),
    );
    assert_eq!(todo(&v, &id)["delegationState"]["reminders"], 1);
    assert_eq!(h.delegation_alerts.lock().unwrap().len(), alerts);
    consume(
        &mut v,
        &h,
        quote(PERSON, "om_env", "因为环境故障，预计下周二提测。", 1),
        json!({"action":"wait","summary":"环境故障，推迟到下周二。","estimate":"下周二","blocker":"环境故障","evidence":[1]}),
    );
    assert_eq!(todo(&v, &id)["delegationState"]["reminders"], 0);
    consume(
        &mut v,
        &h,
        quote(PERSON, "om_negative", "环境尚未恢复，不能说已解决。", 1),
        json!({"action":"wait","summary":"仍在排查。","resolvedBy":"已解决","evidence":[1]}),
    );
    assert_eq!(todo(&v, &id)["delegation"]["blocker"], "环境故障");
    consume(
        &mut v,
        &h,
        quote(PERSON, "om_clear", "环境已恢复，继续做联调。", 1),
        json!({"action":"wait","summary":"环境已恢复，继续联调。","resolvedBy":"环境已恢复","evidence":[1]}),
    );
    let t = todo(&v, &id);
    assert!(t["delegation"]["blocker"].is_null());
    assert_eq!(t["delegation"]["originalDue"], "本周五");
    assert_eq!(t["delegation"]["estimate"], "下周二");
    assert_eq!(t["delegation"]["stage"], "waiting");
    assert_eq!(h.writes(), 2);
}

#[test]
fn explicit_no_nudge_limits_an_overeager_plan_and_cannot_be_changed_at_approval() {
    let (_d, h, mut v) = fixture();
    let proposal = merged(
        suggestion("track"),
        &json!({"reminderIntervalMinutes":20,"reminderLimit":2}),
    );
    respond(&h, proposal);
    let result = call(
        &mut v,
        "tasks.delegate",
        json!({"action":"plan","instruction":"跟进支付改造，没人答复只提醒我。","chatId":PERSON}),
    );
    let id = &result["taskChange"]["taskId"];
    let t = detail(&mut v, id);
    assert_eq!(t["delegation"]["reminderLimit"], 0);
    assert_eq!(t["delegation"]["reminderIntervalMinutes"], 240);
    assert_eq!(
        request(
            &mut v,
            "tasks.delegate",
            json!({"taskId":id,"version":t["informationVersion"],"action":"confirm","text":DRAFT,"reminderLimit":2})
        )["ok"],
        false
    );
    assert_eq!(h.writes(), 0);
}

#[test]
fn delete_bodies_scrubs_delegation_and_prevents_recovery_of_a_queued_send() {
    let (dir, h, mut v) = fixture();
    let id = start(&mut v, &h, GROUP);
    consume(
        &mut v,
        &h,
        quote(GROUP, "om_progress", "支付改造可能延期。", 0),
        follow(),
    );
    change(
        &mut v,
        &id,
        "confirm",
        json!({"text":"合成私密稿，发生了什么？"}),
    );
    let before = todo(&v, &id);
    assert_eq!(before["delegation"]["stage"], "sending");
    call(&mut v, "data.deleteBodies", json!({}));
    drop(v);
    let mut v = restore(&dir, &h);
    v.agent_tick().unwrap();
    let scrubbed = todo(&v, &id);
    assert!(yes(&scrubbed["bodyDeleted"]));
    for field in ["delegation", "delegationState", "delegationDelivery"] {
        assert!(scrubbed[field].is_null(), "{field}");
    }
    for needle in ["合成私密稿", INSTRUCTION, FOLLOW, DRAFT] {
        assert!(!scrubbed.to_string().contains(needle));
        assert!(!v.agent_snapshot().unwrap().to_string().contains(needle));
    }
    assert_eq!(check_request(&mut v, &id, "resume")["ok"], false);
    assert_eq!(h.writes(), 1);
}
