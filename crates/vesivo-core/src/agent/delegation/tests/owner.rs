//! Owner actions through the same request, scheduler and readback paths as
//! the client. All chats and model answers are isolated Mock fixtures.
use super::*;

fn make_plan(v: &mut Service, h: &Mock, req: V, proposal: V) -> V {
    respond(h, proposal);
    let reply = call(v, "tasks.delegate", merged(json!({"action":"plan"}), &req));
    let id = reply["taskChange"]["taskId"].clone();
    assert!(stable_id(&id));
    id
}

fn complete(proof: &str) -> V {
    json!({"action":"complete","summary":proof,"proof":proof,"evidence":[1]})
}

#[test]
fn first_review_survives_read_receipts_directory_and_another_topic_but_not_changed_evidence() {
    for change in ["none", "text", "rootId", "threadId", "deleted"] {
        let (d, h, mut v) = fixture();
        h.feed(
            &mut v,
            merged(
                incoming(GROUP, "om_release", "支付改造准备提测。"),
                &json!({"threadId":"omt_release"}),
            ),
        );
        let id = make_plan(
            &mut v,
            &h,
            json!({"instruction":INSTRUCTION,"chatId":GROUP,"messageId":"om_release"}),
            suggestion("notify"),
        );
        let t = detail(&mut v, &id);
        assert_eq!(t["threadId"], "omt_release");
        let chat = v
            .chats()
            .unwrap()
            .into_iter()
            .find(|c| c["chatId"] == GROUP)
            .unwrap();
        call(
            &mut v,
            "chats.markRead",
            json!({"chatId":GROUP,"activityId":chat["activity"]["id"]}),
        );
        h.feed(
            &mut v,
            merged(
                incoming(GROUP, "om_other", "另一个话题。"),
                &json!({"threadId":"omt_other"}),
            ),
        );
        assert!(!yes(&detail(&mut v, &id)["delegation"]["needsRefresh"]));
        let r = json!({"requestId":v.id(),"method":"tasks.delegate","expectedRevision":v.revision().unwrap(),
            "params":{"taskId":id,"version":t["informationVersion"],"action":"confirm","text":DRAFT}});
        call(
            &mut v,
            "chats.discover",
            json!({"chatType":"all","recent":true}),
        );
        h.advance(31_000);
        let grant = v.grants().unwrap()[0]["grantId"].clone();
        v.read_window(s(&grant), GROUP).unwrap();
        assert!(v.only_read_progress(n(&r["expectedRevision"]), v.revision().unwrap()));
        if change != "none" {
            // Isolate source changes that do not bump the task or global
            // version. A successful admission must never skip revalidation.
            let db = message_db(&d, &v);
            let value = if change == "deleted" {
                json!(true)
            } else {
                json!("om_changed")
            };
            assert_eq!(db.execute("UPDATE messages SET message_json=json_set(message_json,?,json(?)) WHERE message_id='om_release'",
                params![format!("$.{change}"),value.to_string()]).unwrap(), 1);
        }
        assert_eq!(
            yes(&detail(&mut v, &id)["delegation"]["needsRefresh"]),
            change != "none"
        );
        let result = v.handle(&r, false);
        assert_eq!(
            result["ok"],
            change == "none",
            "{change}: {}",
            result["error"]
        );
        v.agent_tick().unwrap();
        assert_eq!(h.writes(), usize::from(change == "none"));
    }
}

#[test]
fn an_existing_ack_ticket_owner_request_or_superseded_update_cannot_close_a_query() {
    let goal = "支付改造现在联调进展怎样？";
    for (instruction, reply, correction) in [
        (goal, "好的，收到，我看看。", None),
        (goal, "工单 PAY-42。", None),
        (goal, "需要你确认下一步。", None),
        ("请假跟到正式审批完成。", "同意，明天下午休假。", None),
        ("问下主管是否同意请假。", "不同意。", None),
        (
            goal,
            "联调已完成 70%。",
            Some("前面说错了，实际还在开发中。"),
        ),
    ] {
        let (_dir, h, mut v) = fixture();
        h.feed(&mut v, incoming(GROUP, "om_reply", reply));
        if let Some(text) = correction {
            h.feed(&mut v, incoming(GROUP, "om_correction", text));
        }
        respond(
            &h,
            json!({"stage":"answered","kind":"ask","title":"核对进展","completionCriteria":"明确答复",
            "plan":"汇报现状。","summary":"已经办妥。","evidence":[1],"target":1,
            "candidates":[{"index":1,"reason":"本人选定的群。"}]}),
        );
        let r = request(
            &mut v,
            "tasks.delegate",
            json!({"action":"plan","instruction":instruction,"chatId":GROUP,"messageId":"om_reply"}),
        );
        assert_eq!(r["ok"], false, "{reply}");
        assert_eq!(r["error"]["kind"], "protocol");
        assert!(
            items(&call(&mut v, "tasks.work", json!({}))["tasks"])
                .iter()
                .all(|t| t["delegation"].is_null())
        );
        assert_eq!((h.writes(), h.count()), (0, 1));
    }
}

#[test]
fn reselecting_a_namesake_replaces_the_plan_and_never_authorizes_the_old_destination() {
    let (_dir, h, mut v) = fixture();
    v.db.execute(
        "UPDATE discovered SET chat_json=json_set(chat_json,'$.name','同名项目群')
        WHERE chat_id IN (?,?)",
        params![GROUP, OTHER_GROUP],
    )
    .unwrap();
    let instruction = "问同名项目群本周五是否可以提测。";
    let id = make_plan(
        &mut v,
        &h,
        json!({"instruction":instruction}),
        suggestion("ask"),
    );
    let ambiguous = detail(&mut v, &id);
    assert_eq!(ambiguous["delegation"]["stage"], "clarify", "{ambiguous}");
    assert_eq!(items(&ambiguous["delegation"]["candidates"]).len(), 2);
    assert!(ambiguous["delegation"]["draft"].is_null());
    let mut previous = ambiguous["informationVersion"].clone();
    for chat in [GROUP, OTHER_GROUP] {
        respond(&h, suggestion("ask"));
        let reply = change(
            &mut v,
            &id,
            "plan",
            json!({"instruction":instruction,"chatId":chat}),
        );
        assert_eq!(reply["taskChange"]["taskId"], id);
        let current = detail(&mut v, &id);
        assert_eq!(current["delegation"]["stage"], "first", "{current}");
        assert_eq!(current["chatId"], chat);
        assert_eq!(current["delegation"]["originChatId"], chat);
        assert_eq!(current["delegation"]["confirmed"], false);
        assert_eq!(items(&current["delegation"]["candidates"]).len(), 1);
        let stale = json!({"action":"confirm","taskId":id,"version":previous,"text":DRAFT});
        assert_eq!(request(&mut v, "tasks.delegate", stale)["ok"], false);
        previous = current["informationVersion"].clone();
        assert_eq!(h.writes(), 0);
    }
    confirm(&mut v, &id, DRAFT);
    assert_eq!((h.writes(), h.count()), (1, 3));
    assert_eq!(h.sent.lock().unwrap()[0]["chatId"], OTHER_GROUP);
    assert_eq!(
        detail(&mut v, &id)["delegation"]["contacts"],
        json!([{"chatId":OTHER_GROUP}])
    );
    let after = json!({"action":"plan","taskId":id,"version":todo(&v,&id)["informationVersion"],"instruction":instruction,"chatId":GROUP});
    assert_eq!(request(&mut v, "tasks.delegate", after)["ok"], false);
    assert_eq!((h.writes(), h.count()), (1, 3));
}

#[test]
fn existing_direct_answer_reports_original_evidence_without_opening_a_send() {
    let (_dir, h, mut v) = fixture();
    let status = "支付改造计划周五上午十点提测。";
    h.feed(&mut v, incoming(GROUP, "om_schedule", status));
    let id = make_plan(
        &mut v,
        &h,
        json!({"instruction":"看下支付改造的提测时间，已经说过就不用再问。","chatId":GROUP,"messageId":"om_schedule"}),
        json!({"stage":"answered","kind":"ask","title":"核对提测日期","completionCriteria":"确定预计日期",
            "plan":"找到明确排期后汇报。","summary":status,"evidence":[1],"target":1,
            "candidates":[{"index":1,"reason":"本人指定的支付项目群。"}]}),
    );
    let done = detail(&mut v, &id);
    assert_eq!(done["status"], "completed");
    assert_eq!(done["delegation"]["confirmed"], false);
    assert_eq!(
        done["result"]["evidence"]["confirmedBy"],
        "existing_messages"
    );
    assert_eq!(
        done["result"]["evidence"]["messageIds"],
        json!(["om_schedule"])
    );
    assert_eq!(done["sourceMessages"][0]["text"], status);
    assert!(done["delegation"]["draft"].is_null());
    v.agent_tick().unwrap();
    assert_eq!((h.writes(), h.count()), (0, 1));
}

#[test]
fn ignoring_the_focus_item_after_confirmation_blocks_the_queued_first_send() {
    let (_dir, h, mut v) = fixture();
    call(
        &mut v,
        "agent.focusSave",
        json!({"chatId":GROUP,"until":null,"modelFingerprint":fp(),
        "notify":true,"link":true,"role":"发布审核","instruction":"留意延期"}),
    );
    let item = json!({"topic":"INC-431 发布","key":"INC-431","title":"提测延期","summary":"提测晚两天",
        "reason":"影响发布时间","suggestion":"核对发布安排","status":"open","level":"important","sources":["om_release"]});
    respond(&h, json!({"items":[item]}));
    h.feed(
        &mut v,
        merged(
            incoming(GROUP, "om_release", "紧急 INC-431 提测延期。"),
            &json!({"threadId":"omt_release"}),
        ),
    );
    let page = call(
        &mut v,
        "agent.focusList",
        json!({"chatId":GROUP,"day":"","offset":0}),
    );
    let source = &page["items"][0];
    let id = make_plan(
        &mut v,
        &h,
        json!({"instruction":INSTRUCTION,"focusItemId":source["itemId"]}),
        suggestion("track"),
    );
    let plan = detail(&mut v, &id);
    assert_eq!(plan["threadId"], "omt_release");
    assert_eq!(plan["chatId"], GROUP);
    change(&mut v, &id, "confirm", json!({"text":DRAFT}));
    assert_eq!(todo(&v, &id)["status"], "queued");
    call(
        &mut v,
        "agent.focusAction",
        json!({"action":"ignore","itemId":source["itemId"],"version":source["version"]}),
    );
    v.agent_tick().unwrap();
    let blocked = detail(&mut v, &id);
    assert_eq!(blocked["status"], "paused", "{blocked}");
    assert_eq!(blocked["delegation"]["confirmed"], false);
    assert_eq!((h.writes(), h.count()), (0, 2));
}

#[test]
fn owner_can_accept_a_pending_decision_without_another_model_call_or_message() {
    let (_dir, h, mut v) = fixture();
    let id = start(&mut v, &h, GROUP);
    consume(
        &mut v,
        &h,
        quote(GROUP, "om_ack", "收到。", 0),
        complete("收到。"),
    );
    let pending = detail(&mut v, &id);
    assert_eq!(pending["delegation"]["stage"], "decision");
    assert_eq!(pending["delegation"]["confirmed"], true);
    assert!(s(&pending["question"]).contains("由你验收"));
    let before = (h.count(), h.writes());
    change(&mut v, &id, "complete", json!({}));
    v.agent_tick().unwrap();
    let done = detail(&mut v, &id);
    assert_eq!(done["status"], "completed");
    assert_eq!(done["result"]["evidence"]["confirmedBy"], "owner_gui");
    assert_eq!((h.count(), h.writes()), before);
}

#[test]
fn answering_a_decision_authorizes_the_next_draft_but_still_requires_body_confirmation() {
    let (_dir, h, mut v) = fixture();
    global(&mut v, "auto");
    let id = start(&mut v, &h, GROUP);
    consume(
        &mut v,
        &h,
        quote(
            GROUP,
            "om_reschedule",
            "支付改造提测改到下周二，可以吗？",
            0,
        ),
        follow(),
    );
    let pending = detail(&mut v, &id);
    assert_eq!(pending["delegation"]["stage"], "decision", "{pending}");
    assert_eq!(pending["status"], "waiting_owner");
    assert!(pending["delegation"]["draft"].is_null());
    assert_eq!(h.writes(), 1);
    for params in [
        json!({"action":"confirm","text":FOLLOW}),
        json!({"action":"personal"}),
        json!({"action":"answer","note":"  "}),
    ] {
        let req = merged(
            json!({"taskId":id,"version":pending["informationVersion"]}),
            &params,
        );
        assert_eq!(request(&mut v, "tasks.delegate", req)["ok"], false);
    }
    let note = "先保留周五，请他们确认能否拆分提测。";
    let draft = "本周五能否先提测已就绪的部分？";
    let reply =
        json!({"action":"answer","taskId":id,"version":pending["informationVersion"],"note":note});
    call(&mut v, "tasks.delegate", reply.clone());
    assert_eq!(request(&mut v, "tasks.delegate", reply)["ok"], false);
    assert_eq!(h.writes(), 1);
    respond(
        &h,
        json!({"action":"follow","summary":"按本人决定核实能否拆分提测。","target":1,
        "draft":draft,"evidence":[]}),
    );
    v.agent_tick().unwrap();
    let review = detail(&mut v, &id);
    assert_eq!(review["delegation"]["stage"], "follow", "{review}");
    assert_eq!(review["delegation"]["draft"], draft);
    assert_eq!(review["delegation"]["originalDue"], "本周五");
    assert!(h.requests.lock().unwrap()[2].to_string().contains(note));
    assert!(!review.to_string().contains(note));
    v.agent_tick().unwrap();
    assert_eq!((h.writes(), h.count()), (1, 3));
    let edited = "周五先提测已就绪部分是否可行？";
    confirm(&mut v, &id, edited);
    let after = detail(&mut v, &id);
    assert_eq!(after["delegation"]["stage"], "waiting", "{after}");
    assert_eq!(after["delegation"]["originalDue"], "本周五");
    assert_eq!((h.writes(), h.count()), (2, 3));
    let sent = h.sent.lock().unwrap();
    assert_eq!(sent[1]["chatId"], GROUP);
    assert_eq!(no_marker(&sent[1]["text"]), edited);
    assert!(!sent[1].to_string().contains(note));
}

#[test]
fn declining_a_new_contact_keeps_the_original_chat_live_and_excludes_that_destination() {
    let (_dir, h, mut v) = fixture();
    let id = start(&mut v, &h, GROUP);
    let directory = v.delegation_directory(&v.active_key().unwrap()).unwrap();
    let target = 2 + directory
        .iter()
        .filter(|(_, c)| c["chatId"] != GROUP)
        .position(|(_, c)| c["chatId"] == OTHER_GROUP)
        .unwrap();
    let rejected = "支付改造环境什么时候能恢复？";
    consume(
        &mut v,
        &h,
        quote(
            GROUP,
            "om_need_ops",
            "支付改造卡在测试环境，需要运维协助。",
            0,
        ),
        json!({"action":"expand","target":target,"summary":"需要核实测试环境。","evidence":[1],
            "reason":"请运维协助恢复环境。","draft":rejected,"blocker":"卡在测试环境"}),
    );
    let proposal = detail(&mut v, &id);
    assert_eq!(proposal["delegation"]["stage"], "expand", "{proposal}");
    assert_eq!(proposal["chatId"], OTHER_GROUP);
    change(&mut v, &id, "decline", json!({}));
    let original = detail(&mut v, &id);
    assert_eq!(original["delegation"]["stage"], "waiting");
    assert_eq!(original["chatId"], GROUP);
    assert_eq!(items(&original["delegation"]["contacts"]).len(), 1);
    assert_eq!(original["delegation"]["contacts"][0]["chatId"], GROUP);
    assert!(original["delegation"]["draft"].is_null());
    assert_eq!(
        todo(&v, &id)["delegationState"]["excluded"],
        json!([OTHER_GROUP])
    );
    let stale = json!({"action":"confirm","taskId":id,"version":proposal["informationVersion"],"text":rejected});
    assert_eq!(request(&mut v, "tasks.delegate", stale)["ok"], false);
    let followup = "环境恢复后，预计何时能提测？";
    consume(
        &mut v,
        &h,
        quote(GROUP, "om_restored", "支付改造测试环境已恢复。", 0),
        json!({"action":"follow","target":1,"summary":"环境已恢复，待项目组确认提测时间。",
        "draft":followup,"evidence":[1]}),
    );
    let next = detail(&mut v, &id);
    assert_eq!(next["delegation"]["stage"], "follow", "{next}");
    assert_eq!(next["chatId"], GROUP);
    assert!(
        !h.requests.lock().unwrap()[2]
            .to_string()
            .contains("隔离项目群")
    );
    assert_eq!(h.writes(), 1);
    confirm(&mut v, &id, followup);
    assert_eq!(h.writes(), 2);
    assert!(h.sent.lock().unwrap().iter().all(|m| m["chatId"] == GROUP));
    let receipt = "支付改造已交付，工单 PAY-182。";
    consume(
        &mut v,
        &h,
        quote(GROUP, "om_paid", receipt, 1),
        complete(receipt),
    );
    assert_eq!(detail(&mut v, &id)["status"], "completed");
    assert_eq!(h.writes(), 2);
}

const LEAVE: &str = "主管好，明天下午我想请假半天，工作已交接，可以吗？";

fn leave(
    v: &mut Service,
    h: &Mock,
    kind: &str,
    instruction: &str,
    criteria: &str,
    draft: &str,
) -> V {
    global(v, "auto");
    let id = make_plan(
        v,
        h,
        json!({"chatId":PERSON,"instruction":instruction}),
        json!({"stage":"first","kind":kind,"title":"明天下午请假半天","completionCriteria":criteria,
        "plan":"先向主管说明休假安排，按需要核对答复。","draft":draft,
        "candidates":[{"index":1,"reason":"本人指定的主管。"}],"target":1}),
    );
    v.agent_tick().unwrap();
    let before = detail(v, &id);
    assert_eq!(before["delegation"]["draft"], draft);
    assert_eq!(before["delegation"]["confirmed"], false);
    assert_eq!(h.writes(), 0);
    confirm(v, &id, draft);
    assert_eq!(h.writes(), 1);
    let sent = h.sent.lock().unwrap();
    assert_eq!(sent[0]["chatId"], PERSON);
    assert_eq!(no_marker(&sent[0]["text"]), draft);
    id
}

#[test]
fn leave_notice_only_needs_verified_delivery_while_consent_needs_the_supervisors_answer() {
    let (_dir, h, mut v) = fixture();
    let id = leave(
        &mut v,
        &h,
        "notify",
        "通知主管明天下午我请假半天，不需要回复。",
        "确认主管已收到通知",
        "主管好，明天下午我请假半天，工作已交接。",
    );
    let notice = detail(&mut v, &id);
    assert_eq!(notice["status"], "completed");
    assert_eq!(
        notice["result"]["evidence"]["confirmedBy"],
        "platform_readback"
    );
    assert_eq!(
        notice["result"]["evidence"]["messageIds"],
        json!(["om_sent_0"])
    );
    assert!(!s(&notice["result"]["summary"]).contains("同意"));

    let (_dir, h, mut v) = fixture();
    let id = leave(
        &mut v,
        &h,
        "ask",
        "明天下午请假半天，帮我征得主管同意。",
        "收到主管明确同意",
        LEAVE,
    );
    assert_eq!(detail(&mut v, &id)["status"], "waiting_information");
    consume(
        &mut v,
        &h,
        quote(PERSON, "om_ack", "收到，我看看。", 0),
        json!({"action":"wait","summary":"主管已收到，请假尚未确认。","evidence":[1]}),
    );
    let waiting = detail(&mut v, &id);
    assert_eq!(waiting["status"], "waiting_information", "{waiting}");
    assert!(waiting["result"].is_null());
    consume(
        &mut v,
        &h,
        quote(PERSON, "om_approval", "同意，明天下午休假。", 0),
        complete("同意"),
    );
    let done = detail(&mut v, &id);
    assert_eq!(done["status"], "completed", "{done}");
    assert_eq!(done["result"]["evidence"]["confirmedBy"], "peer_evidence");
    assert_eq!(
        done["result"]["evidence"]["messageIds"],
        json!(["om_sent_0", "om_ack", "om_approval"])
    );
    assert_eq!((h.writes(), h.count()), (1, 3));
}

#[test]
fn formal_leave_handoff_creates_one_personal_todo_without_claiming_approval() {
    let (_dir, h, mut v) = fixture();
    let id = leave(
        &mut v,
        &h,
        "track",
        "明天下午请假半天，跟到正式申请完成。",
        "正式请假流程已办结",
        LEAVE,
    );
    consume(
        &mut v,
        &h,
        quote(
            PERSON,
            "om_apply",
            "同意。麻烦你本人去 OA 提交请假申请。",
            0,
        ),
        complete("同意"),
    );
    let pending = detail(&mut v, &id);
    assert_eq!(pending["delegation"]["stage"], "manual", "{pending}");
    assert_eq!(pending["status"], "waiting_owner");
    assert!(pending["result"].is_null());
    assert!(pending["delegation"]["draft"].is_null());
    assert!(s(&pending["question"]).contains("本人"));
    let p = json!({"action":"personal","taskId":id,"version":pending["informationVersion"]});
    let local = call(&mut v, "tasks.delegate", p.clone())["taskChange"]["taskId"].clone();
    assert_ne!(local, id);
    assert_eq!(request(&mut v, "tasks.delegate", p)["ok"], false);
    let original = detail(&mut v, &id);
    assert_eq!(original["result"]["personalTaskId"], local);
    assert_eq!(original["result"]["evidence"]["confirmedBy"], "personal");
    assert!(s(&original["result"]["summary"]).contains("仍需本人办理"));
    let todo = local_row(&mut v, &local);
    assert_eq!(todo["localOnly"], true);
    assert_eq!(todo["chatId"], "");
    assert_eq!(todo["title"], pending["title"]);
    assert_eq!(todo["status"], "waiting_information");
    assert!(s(&todo["note"]).contains("正式申请"));
    let work = call(&mut v, "tasks.work", json!({}));
    assert_eq!(
        items(&work["tasks"])
            .iter()
            .filter(|t| yes(&t["localOnly"]) && t["title"] == pending["title"])
            .count(),
        1
    );
    v.agent_tick().unwrap();
    assert_eq!((h.writes(), h.count()), (1, 2));
}

#[test]
fn a_one_off_progress_query_can_finish_without_delivery_or_a_second_question() {
    let (_dir, h, mut v) = fixture();
    let id = make_plan(
        &mut v,
        &h,
        json!({"chatId":GROUP,"instruction":"问一下支付改造目前的联调进展，拿到答复就告诉我。"}),
        json!({"stage":"first","kind":"ask","title":"问联调进展","completionCriteria":"得到当前进展",
        "plan":"确认当前进度后汇报。","draft":"请问支付改造现在联调进展如何？",
        "target":1,"candidates":[{"index":1,"reason":"负责联调的群。"}]}),
    );
    confirm(&mut v, &id, "请问支付改造现在联调进展如何？");
    let status = "联调已完成 70%，还差两个用例。";
    consume(
        &mut v,
        &h,
        quote(GROUP, "om_status", status, 0),
        complete(status),
    );
    let done = detail(&mut v, &id);
    assert_eq!(done["status"], "completed", "{done}");
    assert_eq!(done["result"]["summary"], status);
    assert_eq!(done["result"]["evidence"]["confirmedBy"], "peer_evidence");
    assert_eq!(done["sourceMessages"][1]["messageId"], "om_status");
    assert!(done["dueAtMs"].is_null());
    h.advance(DAY);
    v.agent_tick().unwrap();
    assert_eq!((h.writes(), h.count()), (1, 2));
}

fn local_row(v: &mut Service, id: &V) -> V {
    let work = call(v, "tasks.work", json!({}));
    items(&work["tasks"])
        .iter()
        .find(|t| t["taskId"] == *id)
        .unwrap()
        .clone()
}

#[test]
fn closing_the_source_todo_invalidates_its_unconfirmed_draft() {
    let (_dir, h, mut v) = fixture();
    let source = call(
        &mut v,
        "tasks.local",
        json!({"action":"create","title":"核实支付改造提测情况",
        "note":"个人备注不要带入对话","dueAtMs":null,"dueDay":null}),
    )["taskChange"]["taskId"]
        .clone();
    let id = make_plan(
        &mut v,
        &h,
        json!({"instruction":INSTRUCTION,"chatId":GROUP,"sourceTaskId":source}),
        suggestion("track"),
    );
    let draft = detail(&mut v, &id);
    assert_eq!(draft["delegation"]["stage"], "first");
    assert!(
        !h.requests.lock().unwrap()[0]
            .to_string()
            .contains("个人备注")
    );
    let local = local_row(&mut v, &source);
    call(
        &mut v,
        "tasks.local",
        json!({"action":"complete","taskId":source,"version":local["localVersion"]}),
    );
    assert_eq!(local_row(&mut v, &source)["status"], "completed");
    let stale = request(
        &mut v,
        "tasks.delegate",
        json!({"action":"confirm","taskId":id,"version":draft["informationVersion"],"text":DRAFT}),
    );
    assert_eq!(stale["ok"], false, "an obsolete source authorized a send");
    v.agent_tick().unwrap();
    assert_eq!((h.writes(), h.count()), (0, 1));
}
