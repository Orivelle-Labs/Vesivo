//! End-to-end checks through tasks.delegate, the normal inbox and agent_tick.
//! Only the conversation, clock, and model responses are synthetic.
use super::*;

#[path = "feedback_boundaries.rs"]
mod boundaries;

fn notify(v: &mut Service, h: &Mock, chat: &str, product: &str) -> V {
    let text = format!("{product} 新版本发布啦，可以更新了。");
    respond(
        h,
        json!({"stage":"first","kind":"notify","title":format!("通知 {product} 新版本可更新"),
            "completionCriteria":"完成通知","draft":text,"plan":"发送后留意反馈，不催促。",
            "target":1,"candidates":[{"index":1,"reason":"本人指定会话。"}]}),
    );
    let id = call(
        v,
        "tasks.delegate",
        json!({"action":"plan","chatId":chat,"instruction":format!("通知对方 {product} 发布了新版本。")}),
    )["taskChange"]["taskId"]
        .clone();
    let before = h.writes();
    confirm(v, &id, &text);
    assert_eq!(h.writes(), before + 1);
    id
}

fn matched(state: &str, proof: &str) -> V {
    json!({"matches":[{"task":1,"message":1,"state":state,"proof":proof}]})
}

fn feedback_ids(t: &V) -> Vec<&str> {
    items(&t["delegation"]["events"])
        .iter()
        .filter(|event| yes(&event["feedback"]))
        .map(|event| s(&event["messageId"]))
        .collect()
}

fn latest_input(h: &Mock) -> V {
    let calls = h.requests.lock().unwrap();
    let call = calls.last().unwrap();
    assert_eq!(call["tools"], json!([]));
    let body = s(&call["messages"][1]["content"]);
    for hidden in [PERSON, GROUP, PEER, OWNER] {
        assert!(!body.contains(hidden), "{body}");
    }
    serde_json::from_str(body).unwrap()
}

#[test]
fn interrupted_notice_picks_up_late_feedback_and_corrections_without_reopening_or_sending() {
    let (dir, h, mut v) = fixture();
    global(&mut v, "auto");
    let id = notify(&mut v, &h, GROUP, "Vesivo");
    let sent = detail(&mut v, &id);
    assert_eq!(sent["status"], "completed");
    assert_eq!(
        sent["result"]["evidence"]["confirmedBy"],
        "platform_readback"
    );
    assert_eq!(sent["delegation"]["feedback"]["unread"], false);
    assert!(feedback_ids(&sent).is_empty());

    consume(
        &mut v,
        &h,
        quote(GROUP, "om_ack", "好的，收到。", 0),
        matched("acknowledged", "收到"),
    );
    let ack = detail(&mut v, &id);
    assert_eq!(
        ack["delegation"]["feedback"]["state"], "acknowledged",
        "{ack}"
    );
    assert_eq!(ack["delegation"]["feedback"]["unread"], true);
    change(&mut v, &id, "readFeedback", json!({}));
    assert_eq!(
        detail(&mut v, &id)["delegation"]["feedback"]["unread"],
        false
    );

    // The next exchanges are about an outage. Resolving it says nothing
    // about the software, even though this is the same chat and sender.
    h.feed(
        &mut v,
        incoming(GROUP, "om_incident", "紧急，线上支付故障！"),
    );
    h.feed(&mut v, incoming(GROUP, "om_log", "日志发到排障群了。"));
    h.feed(&mut v, incoming(GROUP, "om_fix", "支付通道已经恢复了。"));
    h.advance(3000);
    v.agent_tick().unwrap();
    let unchanged = detail(&mut v, &id);
    assert_eq!(feedback_ids(&unchanged), ["om_ack"]);
    assert_eq!(unchanged["delegation"]["feedback"]["unread"], false);
    assert_eq!(h.count(), 2);

    let plan = "Vesivo 那个新版我明天再更新";
    consume(
        &mut v,
        &h,
        incoming(GROUP, "om_later", &format!("我先盯着支付，{plan}。")),
        matched("planned", plan),
    );
    let planned = detail(&mut v, &id);
    assert_eq!(
        planned["delegation"]["feedback"]["state"], "planned",
        "{planned}"
    );
    assert_eq!(planned["delegation"]["feedback"]["unread"], true);
    assert!(s(&planned["delegation"]["feedback"]["summary"]).contains(plan));
    assert!(!s(&planned["delegation"]["feedback"]["summary"]).contains("支付"));

    drop(v);
    h.advance(8 * DAY);
    let mut v = restore(&dir, &h);
    let success = "Vesivo 新版本我更新好了";
    consume(
        &mut v,
        &h,
        incoming(GROUP, "om_success", success),
        matched("reported", success),
    );
    let done = detail(&mut v, &id);
    assert_eq!(
        done["delegation"]["feedback"]["state"], "reported",
        "{done}"
    );
    assert!(s(&done["delegation"]["feedback"]["summary"]).contains(success));
    let late = json!({"action":"readFeedback","taskId":id,"version":done["informationVersion"]});
    let correction = "Vesivo 实际更新失败，已经回滚";
    consume(
        &mut v,
        &h,
        incoming(GROUP, "om_correct", &format!("更正一下，{correction}。")),
        matched("blocked", correction),
    );
    assert_eq!(request(&mut v, "tasks.delegate", late)["ok"], false);
    let revised = detail(&mut v, &id);
    let feedback = &revised["delegation"]["feedback"];
    assert_eq!(feedback["state"], "blocked", "{revised}");
    assert!(s(&feedback["summary"]).contains(correction));
    assert!(!s(&feedback["summary"]).contains(success));
    assert_eq!(feedback["unread"], true);
    assert_eq!(
        feedback_ids(&revised),
        ["om_ack", "om_later", "om_success", "om_correct"]
    );
    assert_eq!(revised["result"], sent["result"]);
    assert_eq!(revised["status"], "completed");
    assert_eq!(revised["delegation"]["stage"], "completed");
    assert!(revised["dueAtMs"].is_null());
    assert_eq!(
        h.delegation_alerts.lock().unwrap().last().unwrap(),
        &json!({"taskId":id,"kind":"attention","feedback":true})
    );
    let work = call(&mut v, "tasks.work", json!({}));
    let row = items(&work["tasks"])
        .iter()
        .find(|t| t["taskId"] == id)
        .unwrap();
    assert_eq!(row["delegation"]["feedback"]["unread"], true);
    assert!(row["delegation"]["feedback"]["summary"].is_null());
    assert!(!row.to_string().contains(correction));
    h.advance(30 * DAY);
    v.agent_kick();
    v.agent_tick().unwrap();
    assert_eq!((h.count(), h.writes()), (5, 1));
    assert!(h.reaction_writes.lock().unwrap().is_empty());
}

#[test]
fn direct_question_keeps_one_ordinary_inbox_owner_and_one_passive_reference() {
    let (_d, h, mut v) = fixture();
    let id = notify(&mut v, &h, PERSON, "Vesivo");
    let question = "这个 Vesivo 版本更新了什么？";
    h.push(answer("我找一下这版的更新记录。"));
    h.feed(&mut v, quote(PERSON, "om_question", question, 0));
    let draft = approval(&v);
    assert_eq!(draft["arguments"]["parentMessageId"], "om_question");
    assert_ne!(draft["taskId"], id);
    respond(&h, matched("question", question));
    h.advance(3000);
    v.agent_tick().unwrap();
    let view = detail(&mut v, &id);
    assert_eq!(
        view["delegation"]["feedback"]["state"], "question",
        "{view}"
    );
    assert_eq!(feedback_ids(&view), ["om_question"]);
    let account = v.active_key().unwrap();
    let inbox = v.agent_tasks(&account, Some(PERSON)).unwrap();
    assert_eq!(inbox.iter().filter(|t| is_inbox(t)).count(), 1);
    assert_eq!(approval(&v), draft);
    assert_eq!(items(&v.agent_snapshot().unwrap()["approvals"]).len(), 1);
    assert_eq!((h.count(), h.writes()), (3, 1));
}

#[test]
fn a_private_conversation_can_return_to_an_older_subject_without_quoting_or_naming_it() {
    let (_d, h, mut v) = fixture();
    // Keep normal private reply drafts outside this test. The task itself
    // is still approved for the specified contact.
    call(
        &mut v,
        "agent.replies",
        json!({"scope":"mentioned","delivery":"review"}),
    );
    let id = notify(&mut v, &h, PERSON, "Vesivo");
    h.feed(&mut v, incoming(PERSON, "om_payment", "有个紧急支付故障。"));
    h.feed(
        &mut v,
        incoming(PERSON, "om_logs", "详细日志已经贴到故障群里了。"),
    );
    let later = "对了，刚刚那个新版本我晚点更新";
    consume(
        &mut v,
        &h,
        incoming(PERSON, "om_plan", later),
        matched("planned", later),
    );
    let planned = detail(&mut v, &id);
    assert_eq!(
        planned["delegation"]["feedback"]["state"], "planned",
        "{planned}"
    );

    h.advance(4 * DAY);
    let installed = "上次那个更新装好了，挺好用的";
    consume(
        &mut v,
        &h,
        incoming(PERSON, "om_installed", installed),
        matched("reported", installed),
    );
    let view = detail(&mut v, &id);
    assert_eq!(feedback_ids(&view), ["om_plan", "om_installed"], "{view}");
    assert_eq!(view["delegation"]["feedback"]["state"], "reported");
    assert_eq!((h.count(), h.writes()), (3, 1));
}

#[test]
fn being_the_next_message_is_not_evidence_that_a_different_issue_was_the_update() {
    let (_d, h, mut v) = fixture();
    call(
        &mut v,
        "agent.replies",
        json!({"scope":"mentioned","delivery":"review"}),
    );
    let id = notify(&mut v, &h, PERSON, "Vesivo");
    let outage = "线上支付故障已经恢复";
    consume(
        &mut v,
        &h,
        incoming(PERSON, "om_payment_fixed", outage),
        matched("reported", outage),
    );
    let view = detail(&mut v, &id);
    assert_ne!(
        view["delegation"]["feedback"]["state"], "reported",
        "{view}"
    );
    assert_eq!(view["delegation"]["feedback"]["unread"], false);
    assert_eq!(h.writes(), 1);
}

#[test]
fn one_group_message_can_update_two_notices_with_distinct_grounded_results() {
    let (_d, h, mut v) = fixture();
    let first = notify(&mut v, &h, GROUP, "Vesivo");
    h.advance(1000);
    let second = notify(&mut v, &h, GROUP, "Orbit");
    let done = "Vesivo 已经更新成功";
    let delayed = "Orbit 晚点再更新";
    consume(
        &mut v,
        &h,
        incoming(GROUP, "om_two", &format!("{done}，{delayed}。")),
        json!({"matches":[
            {"task":1,"message":1,"state":"reported","proof":done},
            {"task":2,"message":1,"state":"planned","proof":delayed}
        ]}),
    );
    let input = latest_input(&h);
    assert_eq!(items(&input["tasks"]).len(), 2, "{input}");
    assert_eq!(items(&input["messages"]).len(), 1);
    assert!(!input.to_string().contains("om_two"));
    for (id, state, proof, other) in [
        (first, "reported", done, delayed),
        (second, "planned", delayed, done),
    ] {
        let t = detail(&mut v, &id);
        let feedback = &t["delegation"]["feedback"];
        assert_eq!(feedback["state"], state, "{t}");
        assert!(s(&feedback["summary"]).contains(proof));
        assert!(!s(&feedback["summary"]).contains(other));
        assert_eq!(feedback_ids(&t), ["om_two"]);
        assert_eq!(t["status"], "completed");
    }
    assert_eq!((h.count(), h.writes()), (3, 2));
}

#[test]
fn proof_identifying_one_product_is_not_evidence_for_the_other_product() {
    let (_d, h, mut v) = fixture();
    notify(&mut v, &h, GROUP, "Vesivo");
    h.advance(1000);
    let second = notify(&mut v, &h, GROUP, "Orbit");
    let success = "Vesivo 已经更新成功";
    consume(
        &mut v,
        &h,
        incoming(
            GROUP,
            "om_wrong_product",
            &format!("{success}，Orbit 晚点再更新。"),
        ),
        json!({"matches":[
            {"task":1,"message":1,"state":"reported","proof":success},
            {"task":2,"message":1,"state":"reported","proof":success}
        ]}),
    );
    let other = detail(&mut v, &second);
    assert_ne!(
        other["delegation"]["feedback"]["state"], "reported",
        "{other}"
    );
    assert!(!s(&other["delegation"]["feedback"]["summary"]).contains(success));
    assert_eq!(h.writes(), 2);
}

// Recreate the old client's ledger: this event has already passed
// through the ordinary inbox before passive analysis existed.
fn previous_event(v: &mut Service, h: &Mock, message: &str, text: &str) {
    v.db.execute(
        "INSERT INTO agent_events VALUES (?,?,?,?,NULL,'ignored',?)",
        params![v.id(), v.active_key().unwrap(), GROUP, message, h.now()],
    )
    .unwrap();
    h.feed(v, quote(GROUP, message, text, 0));
}

#[test]
fn old_inbox_event_can_be_reviewed_and_continued_without_replaying_the_send() {
    let (_d, h, mut v) = fixture();
    global(&mut v, "auto");
    let id = notify(&mut v, &h, GROUP, "Vesivo");
    let sent = detail(&mut v, &id);
    let proof = "Vesivo 更新失败，报错 E42";
    previous_event(&mut v, &h, "om_legacy", proof);
    assert!(feedback_ids(&detail(&mut v, &id)).is_empty());
    assert_eq!(h.count(), 1);
    respond(&h, matched("blocked", proof));
    change(&mut v, &id, "reviewFeedback", json!({}));
    v.agent_tick().unwrap();
    let found = detail(&mut v, &id);
    assert_eq!(feedback_ids(&found), ["om_legacy"], "{found}");
    assert_eq!(found["result"], sent["result"]);
    assert_eq!(found["delegation"]["feedback"]["state"], "blocked");
    assert_eq!(h.writes(), 1);
    let note = "问问对方能否发来报错截图。";
    let malformed = json!({"action":"continue","taskId":id,"version":found["informationVersion"],
        "note":note,"chatId":OTHER_GROUP});
    assert_eq!(request(&mut v, "tasks.delegate", malformed)["ok"], false);
    respond(
        &h,
        json!({"stage":"first","kind":"ask","title":"索取更新报错截图",
        "completionCriteria":"收到截图","plan":"询问报错详情。","draft":"可以发下更新失败的截图吗？",
        "target":1,"candidates":[{"index":1,"reason":"原会话。"}]}),
    );
    let next =
        change(&mut v, &id, "continue", json!({"note":note}))["taskChange"]["taskId"].clone();
    assert!(stable_id(&next));
    assert_ne!(next, id);
    let input = latest_input(&h).to_string();
    assert!(input.contains(note) && input.contains("Vesivo"), "{input}");
    v.agent_tick().unwrap();
    let pending = detail(&mut v, &next);
    assert_eq!(pending["status"], "waiting_owner", "{pending}");
    assert_eq!(pending["delegation"]["stage"], "first");
    assert_eq!(pending["delegation"]["confirmed"], false);
    assert_eq!(pending["chatId"], GROUP);
    assert_eq!(detail(&mut v, &id)["result"], sent["result"]);
    // An unconfirmed continuation cannot be sent after its source disappears.
    let version = v.agent.work_version.get();
    call(
        &mut v,
        "tasks.deleteCompleted",
        json!({"workVersion":version,"taskIds":[id]}),
    );
    let confirm = json!({"action":"confirm","taskId":next,"version":pending["informationVersion"],
        "text":pending["delegation"]["draft"]});
    assert_eq!(request(&mut v, "tasks.delegate", confirm)["ok"], false);
    assert_eq!((h.count(), h.writes()), (3, 1));
}

#[test]
fn earlier_pages_can_add_history_but_cannot_replace_a_later_correction() {
    let (_d, h, mut v) = fixture();
    let id = notify(&mut v, &h, GROUP, "Vesivo");
    let proof = |n| format!("Vesivo 更新失败，错误码 E{n}");
    for n in 1..=9 {
        previous_event(&mut v, &h, &format!("om_page_{n}"), &proof(n));
    }
    let matches: Vec<_> = (1..=8)
        .map(|i| json!({"task":1,"message":i,"state":"blocked","proof":proof(i+1)}))
        .collect();
    respond(&h, json!({"matches":matches}));
    change(&mut v, &id, "reviewFeedback", json!({}));
    v.agent_tick().unwrap();
    let page = detail(&mut v, &id);
    assert_eq!(feedback_ids(&page).len(), 8, "{page}");
    assert_eq!(page["delegation"]["feedback"]["more"], true);
    assert!(s(&page["delegation"]["feedback"]["summary"]).contains("E9"));

    respond(&h, matched("blocked", &proof(1)));
    change(&mut v, &id, "reviewFeedback", json!({}));
    v.agent_tick().unwrap();
    let all = detail(&mut v, &id);
    assert_eq!(feedback_ids(&all).len(), 9);
    assert_eq!(feedback_ids(&all)[0], "om_page_1");
    assert_ne!(all["delegation"]["feedback"]["more"], true);
    assert!(s(&all["delegation"]["feedback"]["summary"]).contains("E9"));

    change(&mut v, &id, "reviewFeedback", json!({}));
    v.agent_tick().unwrap();
    assert_eq!(feedback_ids(&detail(&mut v, &id)).len(), 9);
    assert_eq!((h.count(), h.writes()), (3, 1));
}

#[test]
fn later_corrections_can_update_a_completed_query_without_rewriting_its_receipt() {
    let (_d, h, mut v) = fixture();
    let id = plan(&mut v, &h, GROUP, suggestion("ask"));
    confirm(&mut v, &id, DRAFT);
    let answer = "支付改造联调已完成 70%，还差两个用例。";
    consume(
        &mut v,
        &h,
        quote(GROUP, "om_progress", answer, 0),
        json!({"action":"complete","summary":answer,"proof":answer,"evidence":[1]}),
    );
    let prior = detail(&mut v, &id);
    assert_eq!(prior["result"]["evidence"]["confirmedBy"], "peer_evidence");
    h.advance(3 * DAY);
    let corrected = "支付改造联调实际只完成 40%";
    consume(
        &mut v,
        &h,
        incoming(GROUP, "om_revised", &format!("更正，{corrected}。")),
        matched("update", corrected),
    );
    let latest = detail(&mut v, &id);
    assert_eq!(latest["result"], prior["result"]);
    assert_eq!(feedback_ids(&latest), ["om_revised"]);
    assert!(s(&latest["delegation"]["feedback"]["summary"]).contains("40%"));
    assert_eq!((h.count(), h.writes()), (3, 1));
}

#[test]
fn revoked_message_or_consent_cannot_keep_feedback_visible_or_start_a_follow_up() {
    for revoke in [false, true] {
        let (dir, h, mut v) = fixture();
        let id = notify(&mut v, &h, GROUP, "Vesivo");
        let text = "Vesivo 更新失败，错误码 R41";
        consume(
            &mut v,
            &h,
            quote(GROUP, "om_hide", text, 0),
            matched("blocked", text),
        );
        let before = detail(&mut v, &id);
        assert_eq!(feedback_ids(&before), ["om_hide"]);
        assert!(s(&before["delegation"]["feedback"]["summary"]).contains("R41"));
        if revoke {
            let policy = v.policy(&v.active_key().unwrap(), GROUP).unwrap();
            call(
                &mut v,
                "agent.policy.revoke",
                json!({"policyId":policy["policyId"]}),
            );
        } else {
            let db = message_db(&dir, &v);
            let recalled = db.execute(
                "UPDATE messages SET message_json=json_set(message_json,'$.deleted',json('true'))
                 WHERE message_id='om_hide'", [],
            ).unwrap();
            assert_eq!(recalled, 1);
        }
        let after = detail(&mut v, &id);
        assert!(feedback_ids(&after).is_empty(), "{after}");
        assert!(!after.to_string().contains("R41"));
        assert_ne!(after["delegation"]["feedback"]["state"], "blocked");
        if revoke {
            for action in ["reviewFeedback", "continue"] {
                let mut args =
                    json!({"action":action,"taskId":id,"version":after["informationVersion"]});
                if action == "continue" {
                    args["note"] = json!("再问一次。");
                }
                assert_eq!(request(&mut v, "tasks.delegate", args)["ok"], false);
            }
        }
        assert_eq!((h.count(), h.writes()), (2, 1));
    }
}

#[test]
fn ungrounded_receipts_cannot_become_success_even_when_the_model_claims_it() {
    for (text, proof) in [
        ("收到。", "收到"),
        ("Vesivo 更新通知收到了。", "Vesivo 更新通知收到了"),
        ("计划明天更新。", "计划明天更新"),
        ("没有更新成功。", "更新成功"),
        ("还在下载。", "已安装新版"),
    ] {
        let (_d, h, mut v) = fixture();
        let id = notify(&mut v, &h, GROUP, "Vesivo");
        consume(
            &mut v,
            &h,
            quote(GROUP, "om_weak", text, 0),
            matched("reported", proof),
        );
        let shown = detail(&mut v, &id);
        assert_ne!(
            shown["delegation"]["feedback"]["state"], "reported",
            "{shown}"
        );
        assert!(!shown.to_string().contains("已安装新版"));
        assert_eq!(
            shown["result"]["evidence"]["messageIds"],
            json!(["om_sent_0"])
        );
        assert_eq!((h.count(), h.writes()), (2, 1));
    }
}

#[test]
fn source_edit_during_feedback_inference_cancels_the_result_and_alert() {
    let (dir, h, mut v) = fixture();
    let id = notify(&mut v, &h, GROUP, "Vesivo");
    let db = message_db(&dir, &v);
    *h.before_model_return.lock().unwrap() = Some(Box::new(move || {
        let changed = db.execute(
            "UPDATE messages SET message_json=json_set(message_json,'$.text','另一个项目已部署')
             WHERE message_id='om_edit'", [],
        ).unwrap();
        assert_eq!(changed, 1);
    }));
    let text = "Vesivo 更新失败，报错 X24";
    consume(
        &mut v,
        &h,
        quote(GROUP, "om_edit", text, 0),
        matched("blocked", text),
    );
    let view = detail(&mut v, &id);
    assert!(feedback_ids(&view).is_empty(), "{view}");
    assert_ne!(view["delegation"]["feedback"]["unread"], true);
    assert!(!view.to_string().contains("X24"));
    assert!(
        !h.delegation_alerts
            .lock()
            .unwrap()
            .iter()
            .any(|a| a["kind"] == "attention")
    );
    assert_eq!((h.count(), h.writes()), (2, 1));
}

#[test]
fn peer_reply_during_uncertain_notify_waits_for_existing_receipt_and_survives_completion() {
    let (_d, h, mut v) = fixture();
    h.stale.store(true, SeqCst);
    let id = notify(&mut v, &h, GROUP, "Vesivo");
    assert_eq!(todo(&v, &id)["status"], "unknown");
    let proof = "Vesivo 更新成功";
    h.feed(&mut v, quote(GROUP, "om_before_receipt", proof, 0));
    assert_eq!(
        todo(&v, &id)["delegationState"]["pending"][0]["messageId"],
        "om_before_receipt"
    );
    assert_eq!((h.count(), h.writes()), (1, 1));
    h.stale.store(false, SeqCst);
    respond(&h, matched("reported", proof));
    change(&mut v, &id, "recheck", json!({}));
    h.advance(3000);
    v.agent_tick().unwrap();
    let done = detail(&mut v, &id);
    assert_eq!(done["status"], "completed");
    assert_eq!(
        done["result"]["evidence"]["confirmedBy"],
        "platform_readback"
    );
    assert_eq!(feedback_ids(&done), ["om_before_receipt"], "{done}");
    assert_eq!((h.count(), h.writes()), (2, 1));
}

#[test]
fn a_generic_update_cannot_pick_a_release_by_recency_only() {
    let (_d, h, mut v) = fixture();
    let old = notify(&mut v, &h, GROUP, "Vesivo v1.2.16");
    h.advance(7 * DAY);
    let new = notify(&mut v, &h, GROUP, "Vesivo v1.2.17");
    h.advance(7 * DAY);
    let proof = "Vesivo 更新好了";
    consume(
        &mut v,
        &h,
        incoming(GROUP, "om_which_release", proof),
        matched("reported", proof),
    );
    for id in [old, new] {
        let view = detail(&mut v, &id);
        assert_ne!(
            view["delegation"]["feedback"]["state"], "reported",
            "{view}"
        );
        assert_eq!(view["status"], "completed");
    }
    assert_eq!(h.writes(), 2);
}
