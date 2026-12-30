use super::*;

#[test]
fn an_ambiguous_mention_goes_to_one_ordinary_review_never_to_any_automatic_sender() {
    let (_d, h, mut v) = fixture();
    global(&mut v, "auto");
    let payment = start(&mut v, &h, GROUP);
    let order = additional(&mut v, &h);
    let mut mention = incoming(GROUP, "om_which", "改造延期了，有新时间吗？");
    mention["mentionOpenIds"] = json!([OWNER]);
    h.push(answer("想确认下，是哪个改造？"));
    h.feed(&mut v, mention);
    let reviewed = approval(&v);
    assert_eq!(reviewed["arguments"]["parentMessageId"], "om_which");
    let jobs = v
        .agent_tasks(&v.active_key().unwrap(), Some(GROUP))
        .unwrap();
    assert_eq!(jobs.iter().filter(|t| is_inbox(t)).count(), 1);
    for id in [order, payment] {
        let task = todo(&v, &id);
        assert_eq!(task["delegation"]["stage"], "waiting");
        assert!(items(&task["delegationState"]["pending"]).is_empty());
        assert_eq!(task["delegationState"]["clues"][0]["messageId"], "om_which");
    }
    assert_eq!((h.count(), h.writes()), (3, 2));
}

fn progress(summary: &str) -> V {
    json!({"action":"wait","summary":summary,"evidence":[1]})
}

fn additional(v: &mut Service, h: &Mock) -> V {
    let message = "订单改造的验收结果出来了吗？";
    respond(
        h,
        merged(
            suggestion("track"),
            &json!({"title":"订单改造验收","draft":message}),
        ),
    );
    let data = call(
        v,
        "tasks.delegate",
        json!({"action":"plan","instruction":"跟进订单改造直到交付。","chatId":GROUP}),
    );
    let id = data["taskChange"]["taskId"].clone();
    confirm(v, &id, message);
    id
}

#[test]
fn same_group_unmentioned_updates_use_subject_then_parent_and_a_tie_is_only_a_clue() {
    let (_d, h, mut v) = fixture();
    let payment = start(&mut v, &h, GROUP);
    h.advance(1000);
    let order = additional(&mut v, &h);
    assert_ne!(order, payment);
    h.feed(
        &mut v,
        incoming(GROUP, "om_shared", "改造有风险，可能要延期。"),
    );
    for id in [&payment, &order] {
        let t = detail(&mut v, id);
        assert_eq!(t["delegation"]["stage"], "waiting", "{t}");
        assert!(
            items(&t["delegation"]["events"])
                .iter()
                .any(|e| yes(&e["clue"]) && e["messageId"] == "om_shared"),
            "{t}"
        );
        assert!(t["delegation"]["summary"].is_null());
    }
    assert!(h.delegation_alerts.lock().unwrap().is_empty());
    consume(
        &mut v,
        &h,
        incoming(GROUP, "om_payment", "支付改造联调还差两个用例。"),
        progress("支付改造联调还差两个用例。"),
    );
    let t = todo(&v, &payment);
    assert_eq!(
        t["delegation"]["summary"], "支付改造联调还差两个用例。",
        "{t}"
    );
    assert!(todo(&v, &order)["delegation"]["summary"].is_null());
    consume(
        &mut v,
        &h,
        quote(
            GROUP,
            "om_order",
            "支付改造之后再说，订单改造已进入验收。",
            1,
        ),
        progress("订单改造已进入验收。"),
    );
    assert_eq!(
        todo(&v, &order)["delegation"]["summary"],
        "订单改造已进入验收。"
    );
    assert_eq!(
        todo(&v, &payment)["delegation"]["summary"],
        "支付改造联调还差两个用例。"
    );
    assert_eq!((h.count(), h.writes()), (4, 2));
    assert_eq!(
        *h.delegation_alerts.lock().unwrap(),
        vec![
            json!({"taskId":payment,"kind":"progress"}),
            json!({"taskId":order,"kind":"progress"})
        ]
    );
}

#[test]
fn owner_speaking_clears_stale_follow_up_and_the_next_question_stays_in_review() {
    let (_d, h, mut v) = fixture();
    let id = start(&mut v, &h, PERSON);
    consume(
        &mut v,
        &h,
        quote(PERSON, "om_delay", "支付改造可能延期。", 0),
        follow(),
    );
    let old = todo(&v, &id);
    assert_eq!(old["delegation"]["stage"], "follow");
    let mut mine = incoming(PERSON, "om_manual", "我来确认环境情况，稍后联系。");
    mine["sender"]["id"] = json!(OWNER);
    h.feed(&mut v, mine);
    let current = todo(&v, &id);
    assert_eq!(current["delegation"]["stage"], "waiting", "{current}");
    assert!(current["delegation"]["draft"].is_null());
    let p =
        json!({"action":"confirm","taskId":id,"version":old["informationVersion"],"text":FOLLOW});
    assert_eq!(request(&mut v, "tasks.delegate", p)["ok"], false);
    global(&mut v, "auto");
    // The owner's own message is independently eligible for local todos.
    h.expect_extraction();
    consume(
        &mut v,
        &h,
        quote(PERSON, "om_after", "支付改造仍然要晚。", 0),
        follow(),
    );
    let reviewed = todo(&v, &id);
    assert_eq!(reviewed["delegation"]["stage"], "follow", "{reviewed}");
    assert!(reviewed["autoRuleId"].is_null());
    assert_eq!(h.writes(), 1);
}

#[test]
fn unrelated_question_returns_to_inbox_once_with_review_even_when_auto_is_enabled() {
    let (_d, h, mut v) = fixture();
    global(&mut v, "auto");
    let id = start(&mut v, &h, PERSON);
    consume(
        &mut v,
        &h,
        incoming(PERSON, "om_other", "明天几点开例会？"),
        json!({"action":"ignore","summary":"无关问题","evidence":[]}),
    );
    h.push(answer("我看下日程再同步。"));
    v.agent_tick().unwrap();
    let jobs = v
        .agent_tasks(&v.active_key().unwrap(), Some(PERSON))
        .unwrap();
    let inbox = jobs.iter().filter(|t| is_inbox(t)).collect::<Vec<_>>();
    assert_eq!(inbox.len(), 1, "{jobs:?}");
    assert_eq!(approval(&v)["arguments"]["parentMessageId"], "om_other");
    assert!(inbox[0]["autoRuleId"].is_null());
    let t = todo(&v, &id);
    assert_eq!(t["delegation"]["stage"], "waiting");
    assert_eq!(items(&t["delegationState"]["history"]).len(), 1);
    v.agent_kick();
    v.agent_tick().unwrap();
    assert_eq!((h.count(), h.writes()), (3, 1));
}

#[test]
fn recalled_evidence_invalidates_the_draft_and_is_pruned_on_explicit_resume() {
    let (d, h, mut v) = fixture();
    let id = start(&mut v, &h, GROUP);
    let decision = merged(follow(), &json!({"blocker":"环境故障","estimate":"下周三"}));
    consume(
        &mut v,
        &h,
        quote(
            GROUP,
            "om_recalled",
            "支付改造因环境故障延期，估计下周三。",
            0,
        ),
        decision,
    );
    let pending = todo(&v, &id);
    assert_eq!(pending["delegation"]["estimate"], "下周三");
    let db = message_db(&d, &v);
    assert_eq!(db.execute("UPDATE messages SET message_json=json_set(message_json,'$.deleted',json('true')) WHERE message_id='om_recalled'",[]).unwrap(),1);
    let params = json!({"action":"confirm","taskId":id,"version":pending["informationVersion"],"text":FOLLOW});
    assert_eq!(request(&mut v, "tasks.delegate", params)["ok"], false);
    change(&mut v, &id, "pause", json!({}));
    change(&mut v, &id, "resume", json!({}));
    let next = detail(&mut v, &id);
    assert_eq!(next["delegation"]["stage"], "decision", "{next}");
    assert_eq!(next["delegation"]["originalDue"], "本周五");
    for field in ["blocker", "draft", "estimate", "summary"] {
        assert!(next["delegation"][field].is_null(), "{field}");
    }
    assert_eq!(items(&next["delegation"]["events"]).len(), 1);
    assert!(!next.to_string().contains("环境故障"));
    assert_eq!(h.writes(), 1);
}

fn nominate(v: &mut Service, h: &Mock, id: &V) {
    consume(
        v,
        h,
        quote(
            GROUP,
            "om_need_ops",
            "支付改造卡在环境恢复，需要运维确认。",
            0,
        ),
        json!({"action":"decision","summary":"存在跨组依赖。","question":"请指定协助处理的值班群。","evidence":[1]}),
    );
    let decision = detail(v, id);
    assert_eq!(
        decision["delegation"]["canSelectContact"], true,
        "{decision}"
    );
    for bad in [GROUP, "oc_unapproved"] {
        let invalid = json!({"action":"answer","chatId":bad,"note":"请协调","taskId":id,"version":decision["informationVersion"]});
        assert_eq!(request(v, "tasks.delegate", invalid)["ok"], false);
    }
    change(
        v,
        id,
        "answer",
        json!({"note":"请联系运维值班群。","chatId":OTHER_GROUP}),
    );
}

fn expansion(draft: &str) -> V {
    json!({"action":"expand","summary":"请运维核实环境恢复时间。","target":2,
        "reason":"项目组求助，询问环境排期。","draft":draft,"evidence":[]})
}

#[test]
fn owner_can_nominate_a_helper_and_recheck_the_proposal_after_the_destination_changes() {
    let (_d, h, mut v) = fixture();
    global(&mut v, "auto");
    let id = start(&mut v, &h, GROUP);
    nominate(&mut v, &h, &id);
    respond(&h, expansion("测试环境何时恢复？"));
    v.agent_tick().unwrap();
    let proposed = detail(&mut v, &id);
    assert_eq!(proposed["delegation"]["stage"], "expand", "{proposed}");
    assert_eq!(proposed["chatId"], OTHER_GROUP);
    assert_eq!(h.writes(), 1);
    let inputs = |i: usize| {
        serde_json::from_str::<V>(s(&h.requests.lock().unwrap()[i]["messages"][1]["content"]))
            .unwrap()
    };
    let evaluated = inputs(2);
    assert_eq!(evaluated["requestedContact"], 2);
    assert!(items(&evaluated["new"]).is_empty());
    assert!(s(&evaluated["basis"][0]["text"]).contains("需要运维确认"));
    h.feed(
        &mut v,
        incoming(OTHER_GROUP, "om_maintenance", "已确定今天的维护窗口。"),
    );
    assert_eq!(detail(&mut v, &id)["delegation"]["needsRefresh"], true);
    let stale = json!({"taskId":id,"action":"confirm","version":proposed["informationVersion"],"text":"测试环境何时恢复？"});
    assert_eq!(
        request(&mut v, "tasks.delegate", stale.clone())["ok"],
        false
    );
    change(&mut v, &id, "refresh", json!({}));
    let revised = "今天维护后测试环境能恢复吗？";
    respond(&h, expansion(revised));
    v.agent_tick().unwrap();
    let r = detail(&mut v, &id);
    assert_eq!(r["delegation"]["stage"], "expand", "{r}");
    assert_eq!(r["delegation"]["draft"], revised);
    assert_ne!(r["delegation"]["needsRefresh"], true);
    assert_eq!(
        inputs(3)["latest"]["messages"][0]["text"],
        "已确定今天的维护窗口。"
    );
    assert_eq!(request(&mut v, "tasks.delegate", stale)["ok"], false);
    assert_eq!(h.writes(), 1);
    confirm(&mut v, &id, revised);
    assert_eq!(h.writes(), 2);
    assert_eq!(h.sent.lock().unwrap()[1]["chatId"], OTHER_GROUP);
    let sent = todo(&v, &id);
    assert!(sent["delegationState"]["basis"].is_null());
    assert!(sent["delegationState"]["requestedContact"].is_null());
    assert_eq!(items(&sent["delegationState"]["history"]).len(), 3);
}

#[test]
fn selecting_a_helper_cannot_turn_into_a_reply_to_somebody_else() {
    let (_d, h, mut v) = fixture();
    let id = start(&mut v, &h, GROUP);
    nominate(&mut v, &h, &id);
    respond(
        &h,
        json!({"action":"follow","summary":"改发原群","target":1,"draft":FOLLOW,"evidence":[]}),
    );
    v.agent_tick().unwrap();
    let stopped = todo(&v, &id);
    assert_eq!(stopped["status"], "paused", "{stopped}");
    assert!(stopped["delegation"]["draft"].is_null());
    assert_eq!(h.writes(), 1);
}

#[test]
fn refresh_of_an_active_follow_up_is_one_use_and_never_promotes_it_to_auto() {
    let (_d, h, mut v) = fixture();
    let id = start(&mut v, &h, GROUP);
    consume(
        &mut v,
        &h,
        quote(GROUP, "om_late", "支付改造要晚。", 0),
        follow(),
    );
    global(&mut v, "auto");
    h.feed(&mut v, incoming(GROUP, "om_no_relation", "有人订咖啡吗？"));
    let t = detail(&mut v, &id);
    assert_eq!(t["delegation"]["needsRefresh"], true);
    let p = json!({"action":"refresh","taskId":id,"version":t["informationVersion"]});
    call(&mut v, "tasks.delegate", p.clone());
    assert_eq!(request(&mut v, "tasks.delegate", p)["ok"], false);
    respond(&h, merged(follow(), &json!({"evidence":[]})));
    v.agent_tick().unwrap();
    let revised = detail(&mut v, &id);
    assert_eq!(revised["delegation"]["stage"], "follow", "{revised}");
    assert_eq!(items(&revised["delegation"]["events"]).len(), 2);
    assert_ne!(revised["delegation"]["needsRefresh"], true);
    assert_eq!((h.count(), h.writes()), (3, 1));
}
