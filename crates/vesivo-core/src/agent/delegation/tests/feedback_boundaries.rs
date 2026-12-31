//! Evidence isolation, bounded inference and the lifecycle of queued messages.
use super::*;

#[test]
fn unassigned_later_release_disambiguates_a_generic_reply_but_not_a_direct_quote() {
    let (_dir, h, mut v) = fixture();
    let id = notify(&mut v, &h, GROUP, "Vesivo 1.2.16");
    h.advance(14 * DAY);
    h.feed(
        &mut v,
        incoming(GROUP, "om_newer", "Vesivo 1.2.17 今天也发布了。"),
    );
    h.advance(3000);
    v.agent_tick().unwrap();
    assert_eq!(h.count(), 1);
    let vague = "Vesivo 这边更新好了";
    consume(
        &mut v,
        &h,
        incoming(GROUP, "om_unspecified", vague),
        matched("reported", vague),
    );
    let uncertain = detail(&mut v, &id);
    assert_eq!(
        uncertain["delegation"]["feedback"]["state"], "clue",
        "{uncertain}"
    );
    assert_eq!(uncertain["delegation"]["feedback"]["unread"], false);
    let fixed = "我这台电脑已经装好了";
    consume(
        &mut v,
        &h,
        quote(GROUP, "om_exact", fixed, 0),
        matched("reported", fixed),
    );
    let updated = detail(&mut v, &id);
    assert_eq!(updated["delegation"]["feedback"]["state"], "reported");
    assert!(s(&updated["delegation"]["feedback"]["summary"]).contains(fixed));
    assert_eq!((h.count(), h.writes()), (3, 1));
}

#[test]
fn feedback_is_scoped_to_its_thread_and_contact_even_if_the_message_claims_to_quote_the_send() {
    let (_dir, h, mut v) = fixture();
    let id = notify(&mut v, &h, GROUP, "Vesivo");
    let text = "Vesivo 更新已完成";
    let other = merged(
        quote(GROUP, "om_other_thread", text, 0),
        &json!({"threadId":"omt_unrelated"}),
    );
    h.feed(&mut v, other);
    change(&mut v, &id, "reviewFeedback", json!({}));
    v.agent_tick().unwrap();
    assert!(feedback_ids(&detail(&mut v, &id)).is_empty());
    assert_eq!((h.count(), h.writes()), (1, 1));

    let (_dir, h, mut v) = fixture();
    call(
        &mut v,
        "agent.replies",
        json!({"scope":"mentioned","delivery":"review"}),
    );
    let id = notify(&mut v, &h, PERSON, "Vesivo");
    let mut m = quote(PERSON, "om_impostor", text, 0);
    m["sender"]["id"] = json!("ou_other_person");
    h.feed(&mut v, m);
    change(&mut v, &id, "reviewFeedback", json!({}));
    v.agent_tick().unwrap();
    assert!(feedback_ids(&detail(&mut v, &id)).is_empty());
    assert_eq!((h.count(), h.writes()), (1, 1));
}

#[test]
fn queued_feedback_keeps_only_references_and_cannot_run_after_deletion() {
    let (_dir, h, mut v) = fixture();
    let id = notify(&mut v, &h, GROUP, "Vesivo");
    let account = v.active_key().unwrap();
    let raw = "Vesivo 遇到故障 private-7691";
    h.feed(&mut v, quote(GROUP, "om_late_delete", raw, 0));
    let state = todo(&v, &id);
    assert_eq!(
        state["delegationState"]["feedback"]["queue"][0]["messageId"],
        "om_late_delete"
    );
    assert!(!state.to_string().contains(raw));
    assert!(
        v.retained_sources(&account)
            .unwrap()
            .messages
            .contains("om_late_delete")
    );
    let version = v.agent.work_version.get();
    call(
        &mut v,
        "tasks.deleteCompleted",
        json!({"workVersion":version,"taskIds":[id]}),
    );
    h.advance(3000);
    v.agent_tick().unwrap();
    assert_eq!(h.count(), 1);
    assert_eq!(h.writes(), 1);
    assert!(
        !v.retained_sources(&account)
            .unwrap()
            .messages
            .contains("om_late_delete")
    );
    assert!(
        !v.agent_snapshot()
            .unwrap()
            .to_string()
            .contains("private-7691")
    );
}

#[test]
fn long_feedback_keeps_the_correction_at_the_end_and_splits_oversized_batches() {
    let (_dir, h, mut v) = fixture();
    let id = notify(&mut v, &h, GROUP, "Vesivo");
    let correction = "更正，更新失败已回滚";
    let body = format!(
        "Vesivo 安装完成。{}。{correction}",
        "一段核对记录。".repeat(100)
    );
    consume(
        &mut v,
        &h,
        quote(GROUP, "om_long", &body, 0),
        matched("blocked", correction),
    );
    let view = detail(&mut v, &id);
    assert_eq!(view["delegation"]["feedback"]["state"], "blocked", "{view}");
    assert_eq!(latest_input(&h)["messages"][0]["text"], body);
    assert!(
        !v.retained_sources(&v.active_key().unwrap())
            .unwrap()
            .messages
            .contains("om_long")
    );

    let mut all = vec![];
    for i in 0..8 {
        let text = format!("Vesivo {}。第{i}次复测失败", "核对记录。".repeat(224));
        previous_event(&mut v, &h, &format!("om_extra_{i}"), &text);
        all.push(text);
    }
    change(&mut v, &id, "reviewFeedback", json!({}));
    let mut seen = vec![];
    for _ in 0..8 {
        respond(&h, json!({"matches":[]}));
        h.advance(10);
        v.agent_tick().unwrap();
        let body = latest_input(&h);
        for m in items(&body["messages"]) {
            seen.push(s(&m["text"]).to_owned());
        }
        if !yes(&detail(&mut v, &id)["delegation"]["feedback"]["pending"]) {
            break;
        }
    }
    assert_eq!(seen, all);
    assert!(h.count() > 3);
    assert_eq!(h.writes(), 1);
    assert_ne!(detail(&mut v, &id)["delegation"]["feedback"]["error"], true);
}

#[test]
fn rejected_analysis_requires_backfill_and_does_not_mutate_the_verified_receipt() {
    let (_dir, h, mut v) = fixture();
    let id = notify(&mut v, &h, GROUP, "Vesivo");
    let before = detail(&mut v, &id);
    let raw = "Vesivo 安装报错";
    let mut invalid = matched("blocked", raw);
    invalid["action"] = json!("follow");
    consume(&mut v, &h, quote(GROUP, "om_bad", raw, 0), invalid);
    let failed = detail(&mut v, &id);
    assert_eq!(failed["delegation"]["feedback"]["error"], true);
    assert!(feedback_ids(&failed).is_empty());
    assert_eq!(failed["result"], before["result"]);
    v.agent_kick();
    v.agent_tick().unwrap();
    assert_eq!(h.count(), 2);
    respond(&h, matched("blocked", raw));
    change(&mut v, &id, "reviewFeedback", json!({}));
    v.agent_tick().unwrap();
    let after = detail(&mut v, &id);
    assert_eq!(feedback_ids(&after), ["om_bad"]);
    assert_ne!(after["delegation"]["feedback"]["error"], true);
    assert_eq!((h.count(), h.writes()), (3, 1));
}

#[test]
fn a_late_installation_status_can_return_to_the_release_without_the_product_name() {
    let (_dir, h, mut v) = fixture();
    call(
        &mut v,
        "agent.replies",
        json!({"scope":"mentioned","delivery":"review"}),
    );
    let id = notify(&mut v, &h, PERSON, "Vesivo");
    h.feed(
        &mut v,
        incoming(PERSON, "om_incident", "先看下线上支付报警。"),
    );
    h.feed(
        &mut v,
        incoming(PERSON, "om_ops", "已经把支付日志给运维了。"),
    );
    h.advance(5 * DAY);
    let issue = "安装失败，磁盘空间不足。";
    consume(
        &mut v,
        &h,
        incoming(PERSON, "om_disk", issue),
        matched("blocked", issue),
    );
    let failed = detail(&mut v, &id);
    assert_eq!(failed["delegation"]["feedback"]["state"], "blocked");
    assert!(
        latest_input(&h)["messages"][0]["context"]
            .to_string()
            .contains("支付日志")
    );
    let resolved = "清理空间后，已经安装成功。";
    consume(
        &mut v,
        &h,
        incoming(PERSON, "om_repaired", resolved),
        matched("reported", resolved),
    );
    let after = detail(&mut v, &id);
    assert_eq!(after["delegation"]["feedback"]["state"], "reported");
    assert_eq!(feedback_ids(&after), ["om_disk", "om_repaired"]);
    assert_eq!((h.count(), h.writes()), (3, 1));
}

#[test]
fn another_issues_resolution_in_the_same_message_cannot_close_the_release() {
    let (_dir, h, mut v) = fixture();
    let id = notify(&mut v, &h, GROUP, "Vesivo");
    let outage = "生产支付故障已经恢复";
    let planned = "Vesivo 明天再升级";
    let body = format!("{outage}。{planned}。");
    consume(
        &mut v,
        &h,
        incoming(GROUP, "om_two_topics", &body),
        matched("reported", outage),
    );
    let view = detail(&mut v, &id);
    assert!(
        feedback_ids(&view).is_empty(),
        "{}",
        view["delegation"]["feedback"]
    );
    change(&mut v, &id, "reviewFeedback", json!({}));
    respond(&h, matched("planned", planned));
    v.agent_tick().unwrap();
    let after = detail(&mut v, &id);
    assert_eq!(after["delegation"]["feedback"]["state"], "planned");
    assert!(!s(&after["delegation"]["feedback"]["summary"]).contains("支付"));
    assert_eq!(h.writes(), 1);
}

#[test]
fn withdrawn_outgoing_body_cannot_be_used_for_backfill_analysis_or_continuation() {
    let (dir, h, mut v) = fixture();
    let id = notify(&mut v, &h, GROUP, "Vesivo");
    let sent = h.sent.lock().unwrap()[0].clone();
    h.feed(&mut v, sent);
    let receipt = detail(&mut v, &id)["result"].clone();
    let db = message_db(&dir, &v);
    assert_eq!(db.execute("UPDATE messages SET message_json=json_set(message_json,'$.deleted',json('true')) WHERE message_id='om_sent_0'",[]).unwrap(),1);
    h.feed(&mut v, quote(GROUP, "om_removed", "Vesivo 更新完成", 0));
    h.advance(3000);
    v.agent_tick().unwrap();
    let after = detail(&mut v, &id);
    assert_eq!(after["result"], receipt);
    assert_eq!(after["delegation"]["feedback"]["canReview"], false);
    for action in ["reviewFeedback", "continue"] {
        let mut args = json!({"action":action,"taskId":id,"version":after["informationVersion"]});
        if action == "continue" {
            args["note"] = json!("问问安装情况。");
        }
        assert_eq!(request(&mut v, "tasks.delegate", args)["ok"], false);
    }
    assert_eq!((h.count(), h.writes()), (1, 1));
}
