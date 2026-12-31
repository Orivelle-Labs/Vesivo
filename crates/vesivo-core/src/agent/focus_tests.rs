//! Group observations are read-only. Every assertion uses a local SQLite
//! fixture and a deterministic host with no CLI or provider access.
use super::*;

#[path = "focus_diagnostic_tests.rs"]
mod diagnostic_tests;

fn rule(c: &str) -> V {
    json!({"chatId":c,"until":null,"modelFingerprint":fp(),"notify":true,"link":true,"role":"发布审核","instruction":"留意延期"})
}
fn watch(v: &mut Service, c: &str) {
    call(v, "agent.focusSave", rule(c));
}
fn report(id: &str) -> V {
    json!({"topic":"INC-426 发布风险","key":"INC-426","title":"发布需要复核","summary":"发布检查未通过","reason":"本人负责发布审核","suggestion":"核对发布检查项","status":"open","level":"important","sources":[id]})
}
fn reports(items: &[V]) -> V {
    answer(&json!({"items":items}).to_string())
}
fn send_report(v: &mut Service, h: &Mock, c: &str, id: &str, body: &str, patch: V) {
    h.push(reports(&[merged(report(id), &patch)]));
    h.feed(v, incoming(c, id, body));
}
fn list(v: &mut Service, day: &str) -> V {
    call(v, "agent.focusList", json!({"day":day,"offset":0}))
}
fn active(v: &mut Service, chat: &str) -> V {
    let data = call(
        v,
        "agent.focusList",
        json!({"chatId":chat,"day":"","offset":0}),
    );
    assert_eq!(items(&data["items"]).len(), 1, "{data}");
    data["items"][0].clone()
}
fn act(v: &mut Service, x: &V, action: &str) {
    call(
        v,
        "agent.focusAction",
        json!({"itemId":x["itemId"],"version":x["version"],"action":action}),
    );
}
fn denied(v: &mut Service, x: &V, action: &str) {
    let r = request(
        v,
        "agent.focusAction",
        json!({"itemId":x["itemId"],"version":x["version"],"action":action}),
    );
    assert_eq!(r["ok"], false, "{r}");
}
fn stats(v: &Service) -> V {
    v.agent_snapshot().unwrap()["focus"].clone()
}
fn input(h: &Mock, i: usize) -> V {
    let payload = &h.requests.lock().unwrap()[i];
    assert_eq!(items(&payload["tools"]).len(), 1);
    assert_eq!(payload["tools"][0]["name"], "memory_search");
    parse(s(&payload["messages"][1]["content"])).unwrap()
}
fn alerts(h: &Mock, kind: &str) -> usize {
    h.events
        .lock()
        .unwrap()
        .iter()
        .filter(|e| *e == kind)
        .count()
}

#[test]
fn peer_statements_and_mentions_do_not_assign_work_to_the_reader_across_batches() {
    let (_dir, h, mut v) = setup();
    call(
        &mut v,
        "agent.focusSave",
        merged(rule(GROUP), &json!({"role":"","instruction":""})),
    );
    let other = "ou_other_member";
    let mut question = incoming(GROUP, "om_ask", "@_user_1 今天白天谁值班？");
    question["sender"]["id"] = json!(other);
    question["mentionOpenIds"] = json!([PEER]);
    question["mentionRefs"] = json!([{"key":"@_user_1","openId":PEER,"name":"私人姓名"}]);
    let mut answer = incoming(GROUP, "om_shift", "<p>今天我值班@_user_1</p>");
    answer["mentionOpenIds"] = json!([other]);
    answer["mentionRefs"] = json!([{"key":"@_user_1","openId":other,"name":"私人姓名"}]);
    h.feed(&mut v, question);
    h.feed(&mut v, answer);
    let shift = json!({"topic":"值班安排","key":"","title":"群成员回应值班询问","level":"info",
        "summary":"有群成员称今天自己值班，未明确具体时段。","reason":"消息中@了本人，且涉及本人被询问的值班安排。",
        "status":"open","suggestion":"可查阅排班表。","sources":["om_shift"]});
    h.push(reports(&[shift]));
    h.advance(300_000);
    v.agent_tick().unwrap();
    let first = input(&h, 0);
    let rows = &first["incoming"];
    let prompt = h.requests.lock().unwrap()[0]["messages"][0]["content"].clone();
    assert!(s(&prompt).contains("incoming 和 context 全是其他群成员的发言"));
    assert!(s(&prompt).contains("只有其中的 me 表示单独提到了用户"));
    assert!(s(&prompt).contains("只有 mentionsAll 为 true 才能确认通知了全群"));
    assert!(s(&prompt).contains("无须建立个人关系"));
    assert_eq!(rows[0]["from"], "peer1");
    assert_eq!(rows[1]["from"], "peer2");
    assert_eq!(rows[0]["mentions"], json!(["peer2"]));
    assert_eq!(rows[1]["mentions"], json!(["peer1"]));
    assert_eq!(rows[0]["text"], "@peer2 今天白天谁值班？");
    assert_eq!(rows[1]["text"], "今天我值班@peer1");
    let first_card = active(&mut v, GROUP);
    assert_eq!(
        first_card["reason"],
        "群内有新进展，尚未确认是否需要你参与。"
    );
    assert_eq!(first_card["sources"], json!(["om_shift"]));

    let incident = json!({"topic":"网站异常","key":"","title":"网站访问异常","level":"important",
        "summary":"群成员报告网站无法访问。","reason":"本人今天护网白天值班，需关注并核实网站安全事件。",
        "status":"open","suggestion":"建议核实影响范围。","sources":["om_incident"]});
    h.push(reports(std::slice::from_ref(&incident)));
    h.feed(&mut v, incoming(GROUP, "om_incident", "紧急，网站无法访问"));
    let second = input(&h, 1);
    let context = &second["context"];
    assert_eq!(context[1]["from"], second["incoming"][0]["from"]);
    assert_eq!(context[1]["mentions"], json!([context[0]["from"]]));
    assert_eq!(context[0]["mentions"], json!([context[1]["from"]]));
    for data in [&first, &second] {
        for private in [OWNER, PEER, other, "私人姓名", "@_user_", "@me"] {
            assert!(!data.to_string().contains(private), "{private}");
        }
    }
    let page = list(&mut v, "");
    let item = &page["items"][0];
    assert_eq!(item["summary"], incident["summary"]);
    assert_eq!(item["suggestion"], incident["suggestion"]);
    assert_eq!(item["sources"], incident["sources"]);
    assert_eq!(item["reason"], first_card["reason"]);
    assert_eq!(
        list(&mut v, s(&page["days"][0]))["items"][0]["reason"],
        item["reason"]
    );
    assert_eq!((h.count(), h.writes()), (2, 0));
}

#[test]
fn focus_reasons_use_only_their_own_direct_mentions_or_broadcasts() {
    let (_dir, h, mut v) = setup();
    watch(&mut v, GROUP);
    call(
        &mut v,
        "agent.takeover",
        json!({"chatId":GROUP,"takenOver":true}),
    );
    let mut ids: Vec<_> = (0..16).map(|i| format!("ou_peer_{i}")).collect();
    ids.push(OWNER.to_owned());
    h.feed(
        &mut v,
        merged(
            incoming(GROUP, "om_direct", "@_user_17 我来跟进。"),
            &json!({"mentionOpenIds":ids,"mentionRefs":[{"key":"@_user_17","openId":OWNER}]}),
        ),
    );
    h.feed(
        &mut v,
        merged(
            incoming(GROUP, "om_all", "@_all 我来复核。"),
            &json!({"mentionsAll":true}),
        ),
    );
    h.feed(
        &mut v,
        incoming(GROUP, "om_unverified", "请 @_user_1 核对。"),
    );
    h.feed(
        &mut v,
        merged(
            incoming(GROUP, "om_placeholder", "@_all 请确认排班。"),
            &json!({"mentionsAll":true,"unverifiedAll":true}),
        ),
    );
    let updates = [
        (
            "om_direct",
            "分工",
            "你已答应跟进。",
            "群成员在原文中直接提到了你。",
        ),
        (
            "om_all",
            "复核",
            "本人负责复核。",
            "这条进展通知了群内所有人。",
        ),
        (
            "om_unverified",
            "核对",
            "原文@me要求核对。",
            "群内有新进展，尚未确认是否需要你参与。",
        ),
        (
            "om_placeholder",
            "排班",
            "本人负责排班。",
            "群内有新进展，尚未确认是否需要你参与。",
        ),
        ("om_direct", "发布", "发布可能延期。", "发布可能延期。"),
    ];
    h.push(reports(
        &updates
            .iter()
            .map(|(id, topic, reason, _)| {
                merged(report(id), &json!({"topic":topic,"reason":reason,"key":""}))
            })
            .collect::<Vec<_>>(),
    ));
    h.advance(300_000);
    v.agent_tick().unwrap();
    let data = input(&h, 0);
    let rows = &data["incoming"];
    assert_eq!(rows[0]["text"], "@me 我来跟进。");
    assert!(items(&rows[0]["mentions"]).contains(&json!("me")));
    assert_eq!(rows[1]["mentionsAll"], true);
    assert!(rows[1]["mentions"].is_null());
    assert_eq!(rows[2]["text"], "请 @群成员 核对。");
    assert!(rows[2]["mentions"].is_null());
    assert_eq!(rows[3]["id"], "om_placeholder");
    assert!(rows[3]["mentionsAll"].is_null());
    assert!(!data.to_string().contains(OWNER));
    let page = list(&mut v, "");
    for (id, topic, _, reason) in updates {
        let item = items(&page["items"])
            .iter()
            .find(|i| i["topic"] == topic)
            .unwrap();
        assert_eq!(item["reason"], reason);
        assert_eq!(item["sources"], json!([id]));
    }
    assert_eq!((h.count(), h.writes()), (1, 0));
}

#[test]
fn same_issue_key_in_two_threads_has_independent_analysis_tracking_and_review() {
    let (_dir, h, mut v) = setup();
    watch(&mut v, GROUP);
    for (id, thread, body) in [
        ("om_one", "omt_a", "紧急 INC-426 甲项目延期"),
        ("om_two", "omt_b", "紧急 INC-426 乙项目延期"),
    ] {
        h.push(reports(&[report(id)]));
        h.feed(
            &mut v,
            merged(incoming(GROUP, id, body), &json!({"threadId":thread})),
        );
    }
    assert_eq!(h.count(), 2);
    let second = input(&h, 1);
    assert!(second.to_string().contains("乙项目"));
    assert!(!second.to_string().contains("甲项目"));
    assert!(items(&second["prior"]).is_empty());
    let page = list(&mut v, "");
    let rows = items(&page["items"]);
    assert_eq!(rows.len(), 2);
    assert_ne!(rows[0]["itemId"], rows[1]["itemId"]);
    let x = rows
        .iter()
        .find(|x| x["sources"] == json!(["om_one"]))
        .unwrap();
    h.push(answer("我来跟进甲项目。"));
    act(&mut v, x, "draft");
    v.agent_tick().unwrap();
    let a = approval(&v);
    assert_eq!(a["arguments"]["threadId"], "omt_a");
    assert_eq!(a["arguments"]["parentMessageId"], "om_one");
    h.feed(
        &mut v,
        merged(
            incoming(GROUP, "om_three", "乙项目进展"),
            &json!({"threadId":"omt_b"}),
        ),
    );
    assert_eq!(approval(&v), a);
    approve(&mut v, &a["approvalId"]);
    assert_eq!(h.writes(), 1);
    assert_eq!(h.sent.lock().unwrap()[0]["threadId"], "omt_a");
}

#[test]
fn group_watch_validates_settings_and_message_eligibility() {
    let (_dir, h, mut v) = setup_with_second_group(true);
    for patch in [
        json!({"confirm":false}),
        json!({"confirm":true}),
        json!({"keywords":["延期"]}),
        json!({"chatId":PERSON}),
        json!({"until":NOW}),
        json!({"until":-1}),
        json!({"modelFingerprint":"stale"}),
        json!({"role":"  "}),
        json!({"instruction":"\u{1}"}),
        json!({"link":1}),
        json!({"notify":null}),
        json!({"unchecked":true}),
    ] {
        assert_eq!(
            request(&mut v, "agent.focusSave", merged(rule(GROUP), &patch))["ok"],
            false
        );
    }
    assert!(items(&stats(&v)["rules"]).is_empty());
    watch(&mut v, GROUP);
    let before = stats(&v);
    for key in ["accountKey", "policyId", "grantId"] {
        assert!(before["rules"][0].get(key).is_none());
    }
    let a = v.active_key().unwrap();
    let p = v.policy(&a, GROUP).unwrap();
    let c = v.agent_chat(GROUP).unwrap();
    let g = v.grants().unwrap()[0].clone();
    h.advance(100);
    let m = merged(
        incoming(GROUP, "om_no", "P0"),
        &json!({"createTimeMs":h.now(),"source":"peer"}),
    );
    for patch in [
        json!({"baseline":true}),
        json!({"deleted":true}),
        json!({"bodyDeleted":true}),
        json!({"source":"agent_echo"}),
        json!({"source":"self_unattributed"}),
        json!({"sender":{"type":"app"}}),
        json!({"createTimeMs":NOW}),
        json!({"firstSeenMs":NOW}),
        json!({"createTimeMs":h.now()+1}),
        json!({"chatId":OTHER_GROUP}),
        json!({"msgType":"system"}),
        json!({"text":" "}),
    ] {
        assert!(
            !v.focus_enqueue(&c, &p, &merged(m.clone(), &patch), &g)
                .unwrap()
        );
    }
    assert!(
        !v.focus_enqueue(&c, &p, &m, &merged(g, &json!({"collectionPaused":true})))
            .unwrap()
    );
    h.feed(&mut v, incoming(OTHER_GROUP, "om_unwatched", "P0"));
    h.advance(7 * DAY);
    v.agent_tick().unwrap();
    assert_eq!(stats(&v), before);
    assert_eq!(list(&mut v, ""), json!({"days":[],"items":[],"more":false}));
    assert_eq!((h.count(), h.writes()), (0, 0));
}

#[test]
fn existing_watch_keeps_its_scope_but_legacy_keywords_do_not_accelerate_analysis() {
    let (dir, h, mut v) = setup();
    watch(&mut v, GROUP);
    let before = stats(&v);
    v.db.execute(
        "UPDATE focus_rules SET data=json_set(data,'$.confirm',json('true'),'$.keywords',json_array('AB-20')) WHERE chat=?",
        [GROUP],
    ).unwrap();
    drop(v);
    let mut v = restore(&dir, &h);
    assert_eq!(stats(&v)["rules"], before["rules"]);
    h.feed(&mut v, incoming(GROUP, "om_legacy", "ＡＢ－２０ 进展"));
    h.advance(299_999);
    v.agent_tick().unwrap();
    assert_eq!(h.count(), 0);
    assert_eq!(stats(&v)["rules"][0]["pending"], 1);
    h.push(reports(&[]));
    h.advance(1);
    v.agent_tick().unwrap();
    assert_eq!(input(&h, 0)["incoming"][0]["id"], "om_legacy");
    assert_eq!(stats(&v)["rules"][0]["pending"], 0);
}

#[test]
fn takeover_keeps_group_watch_and_tasks_live_without_replying() {
    let (dir, h, mut v) = setup();
    call(
        &mut v,
        "agent.replies",
        json!({"scope":"both","delivery":"auto"}),
    );
    call(
        &mut v,
        "agent.takeover",
        json!({"chatId":GROUP,"takenOver":true}),
    );
    watch(&mut v, GROUP);
    assert_eq!(stats(&v)["rules"][0]["active"], true);
    send_report(
        &mut v,
        &h,
        GROUP,
        "om_first",
        "紧急 INC-426 检查未通过",
        json!({"level":"urgent"}),
    );
    assert_eq!(alerts(&h, "urgent"), 1);
    let x = active(&mut v, GROUP);
    denied(&mut v, &x, "draft");
    act(&mut v, &x, "track");
    call(
        &mut v,
        "tasks.capture",
        json!({"chatId":GROUP,"messageId":"om_first","title":"核对发布进度"}),
    );
    assert_eq!(call(&mut v, "tasks.work", json!({}))["total"], 1);
    let mut mine = incoming(GROUP, "om_mine", "我来回复");
    mine["sender"]["id"] = json!(OWNER);
    h.feed(&mut v, mine);
    drop(v);
    let mut v = restore(&dir, &h);
    h.expect_extraction();
    extraction_tests::flush(&mut v, &h);
    let p = v.policy(&v.active_key().unwrap(), GROUP).unwrap();
    assert_eq!(p["takenOver"], true);
    assert!(p["autoUntil"].is_null());
    send_report(
        &mut v,
        &h,
        GROUP,
        "om_next",
        "INC-426 检查未通过",
        json!({"summary":"仍在复核"}),
    );
    assert_eq!(stats(&v)["rules"][0]["pending"], 1);
    h.advance(300_000);
    v.agent_tick().unwrap();
    let updated = active(&mut v, GROUP);
    assert_eq!(updated["summary"], "仍在复核");
    assert_eq!(updated["tracking"], true);
    assert!(!items(&list(&mut v, "")["days"]).is_empty());
    denied(&mut v, &updated, "draft");
    assert!(items(&v.agent_snapshot().unwrap()["approvals"]).is_empty());
    assert_eq!((h.count(), h.writes()), (3, 0));
    call(
        &mut v,
        "agent.takeover",
        json!({"chatId":GROUP,"takenOver":false}),
    );
    h.push(answer("我再确认一下。"));
    act(&mut v, &updated, "draft");
    v.agent_tick().unwrap();
    assert_eq!(approval(&v)["arguments"]["parentMessageId"], "om_next");
    assert_eq!(h.writes(), 0);
}

#[test]
fn explicit_handoff_routes_watched_mentions_to_analysis_only() {
    let (_dir, h, mut v) = setup();
    watch(&mut v, GROUP);
    call(
        &mut v,
        "agent.replies",
        json!({"scope":"both","delivery":"auto"}),
    );
    call(
        &mut v,
        "agent.takeover",
        json!({"chatId":GROUP,"takenOver":true}),
    );
    for (id, fields, text) in [
        (
            "om_me",
            json!({"mentionOpenIds":[OWNER]}),
            "紧急 INC-426 检查未通过",
        ),
        (
            "om_all",
            json!({"mentionsAll":true}),
            "紧急 INC-426 发布已延期",
        ),
    ] {
        h.push(reports(&[merged(report(id), &json!({"summary":text}))]));
        h.feed(&mut v, merged(incoming(GROUP, id, text), &fields));
    }
    assert_eq!(input(&h, 0)["incoming"][0]["id"], "om_me");
    assert_eq!(input(&h, 1)["incoming"][0]["id"], "om_all");
    assert_eq!(active(&mut v, GROUP)["sources"], json!(["om_me", "om_all"]));
    assert!(items(&v.agent_snapshot().unwrap()["tasks"]).is_empty());
    assert_eq!(h.writes(), 0);
}

#[test]
fn a_new_watched_item_after_owner_speech_can_be_drafted_without_enabling_auto_send() {
    let (_dir, h, mut v) = setup();
    watch(&mut v, GROUP);
    let mut mine = incoming(GROUP, "om_me", "我核对另一件事。");
    mine["sender"]["id"] = json!(OWNER);
    h.feed(&mut v, mine);
    h.expect_extraction();
    extraction_tests::flush(&mut v, &h);
    send_report(&mut v, &h, GROUP, "om_report", "P0 INC-426", json!({}));
    let account = v.active_key().unwrap();
    let before = v.policy(&account, GROUP).unwrap();
    assert!(before["autoUntil"].is_i64());
    let item = active(&mut v, GROUP);
    act(&mut v, &item, "draft");
    h.push(answer("我先确认影响范围。"));
    v.agent_tick().unwrap();
    let after = v.policy(&account, GROUP).unwrap();
    assert_eq!(after["takenOver"], false);
    assert_eq!(after["autoUntil"], before["autoUntil"]);
    assert_eq!(approval(&v)["arguments"]["parentMessageId"], "om_report");
    assert_eq!(h.writes(), 0);
}

#[test]
fn human_handling_keeps_the_watched_request_when_a_new_update_retires_assistance() {
    let (_dir, h, mut v) = setup();
    watch(&mut v, GROUP);
    send_report(
        &mut v,
        &h,
        GROUP,
        "om_check",
        "P0 INC-426 需要本人核验",
        json!({}),
    );
    let item = active(&mut v, GROUP);
    h.decide(answer(r#"{"basis":"humanRequired","kind":"ownerVerification","necessity":"required","summary":"请核验发布检查项","reason":"需要你亲自查看发布记录。"}"#));
    act(&mut v, &item, "draft");
    v.agent_tick().unwrap();
    let t = first(&v);
    assert_eq!(t["ownerReview"], "human", "{t}");
    assert_eq!(t["focusDraft"]["target"], "om_check");
    denied(&mut v, &item, "draft");
    let action = |t: &V, name: &str| {
        json!({"taskId":t["taskId"],
        "version":t["informationVersion"],"action":name,"note":""})
    };
    call(&mut v, "tasks.inbox", action(&t, "takeover"));
    let accepted = v.agent_task(s(&t["taskId"])).unwrap();
    h.push(answer("请把记录链接发来。"));
    call(&mut v, "tasks.inbox", action(&accepted, "redraft"));
    v.agent_tick().unwrap();
    let old = approval(&v);
    send_report(
        &mut v,
        &h,
        GROUP,
        "om_new",
        "P0 INC-426 检查有更新",
        json!({"summary":"新增一项待核验记录"}),
    );
    let held = v.agent_task(s(&t["taskId"])).unwrap();
    assert_eq!(held["ownerReview"], "handling");
    assert_eq!(held["humanHandling"], t["humanHandling"]);
    assert_eq!(held["focusDraft"], t["focusDraft"]);
    assert_eq!(held["source"], t["source"]);
    assert_eq!(
        request(
            &mut v,
            "approvals.decide",
            json!({"approvalId":old["approvalId"],
        "decision":"approve"})
        )["ok"],
        false
    );
    call(&mut v, "tasks.inbox", action(&held, "handled"));
    assert_eq!(
        v.agent_task(s(&t["taskId"])).unwrap()["status"],
        "completed"
    );
    assert_eq!(h.writes(), 0);
}

#[test]
fn speaking_in_a_watched_group_retires_the_draft_but_keeps_the_analysis_batch() {
    let (_dir, h, mut v) = setup();
    watch(&mut v, GROUP);
    send_report(&mut v, &h, GROUP, "om_report", "P0 INC-426", json!({}));
    let item = active(&mut v, GROUP);
    h.push(answer("我再确认。"));
    act(&mut v, &item, "draft");
    v.agent_tick().unwrap();
    let a = approval(&v);
    let mut mine = incoming(GROUP, "om_self", "我已在看了");
    mine["sender"]["id"] = json!(OWNER);
    h.feed(&mut v, mine);
    let policy = v.policy(&v.active_key().unwrap(), GROUP).unwrap();
    assert_eq!(policy["takenOver"], true);
    assert!(!policy["autoUntil"].is_null());
    assert_eq!(stats(&v)["rules"][0]["active"], true);
    assert_eq!(
        request(
            &mut v,
            "approvals.decide",
            json!({"approvalId":a["approvalId"],"decision":"approve"})
        )["ok"],
        false
    );
    let retired = v.agent_task(s(&a["taskId"])).unwrap();
    assert_eq!(retired["status"], "cancelled");
    assert!(retired["ownerReview"].is_null());
    denied(&mut v, &item, "draft");
    h.expect_extraction();
    h.feed(&mut v, incoming(GROUP, "om_later", "INC-426 仍在复核"));
    assert_eq!(stats(&v)["rules"][0]["pending"], 1);
    h.push(reports(&[report("om_later")]));
    h.advance(300_000);
    v.agent_tick().unwrap();
    assert_eq!(input(&h, 3)["incoming"][0]["id"], "om_later");
    assert_eq!(stats(&v)["rules"][0]["failed"], 0);
    assert_eq!(h.writes(), 0);
}

#[test]
fn first_arrival_keeps_its_deadline_across_restarts_and_ordinary_messages_do_not_recur() {
    let (dir, h, mut v) = setup();
    watch(&mut v, GROUP);
    h.feed(&mut v, incoming(GROUP, "om_1", "第一条"));
    let first_due = h.now() + 300000;
    h.advance(119000);
    h.feed(&mut v, incoming(GROUP, "om_2", "第二条"));
    assert_eq!(stats(&v)["rules"][0]["pending"], 2);
    drop(v);
    let mut v = restore(&dir, &h);
    h.advance(first_due - h.now() - 1);
    v.agent_tick().unwrap();
    assert_eq!(h.count(), 0);
    h.push(reports(&[merged(
        report("om_1"),
        &json!({"level":"ordinary"}),
    )]));
    h.advance(1);
    v.agent_tick().unwrap();
    assert_eq!(h.count(), 1);
    assert_eq!(
        input(&h, 0)["incoming"],
        json!([
            {"from":"peer1","at":first_due-300100,"id":"om_1","text":"第一条"},
            {"from":"peer1","at":first_due-150100,"id":"om_2","text":"第二条"}
        ])
    );
    assert_eq!(stats(&v)["rules"][0]["pending"], 0);
    drop(v);
    let mut v = restore(&dir, &h);
    h.advance(DAY);
    v.agent_tick().unwrap();
    assert_eq!(h.count(), 1);
    assert_eq!(v.agent_snapshot().unwrap()["workCount"], 0);
    assert!(
        v.agent_tasks(&v.active_key().unwrap(), None)
            .unwrap()
            .is_empty()
    );
    assert!(items(&list(&mut v, "")["days"]).is_empty());
}

#[test]
fn global_knowledge_needs_a_relevant_group_topic_and_never_carries_source_identifiers() {
    let (_dir, h, mut v) = setup();
    watch(&mut v, GROUP);
    let rule = "IR 漏洞由供应商负责修复。";
    for text in [rule, "HR 漏洞由内部负责修复。", "财务系统按季度结算。"] {
        call(
            &mut v,
            "memory.save",
            json!({"chatId":PERSON,"category":"knowledge",
            "text":text,"expiresAtMs":null,"scope":"global","allowedChatIds":[]}),
        );
    }
    send_report(
        &mut v,
        &h,
        GROUP,
        "om_report",
        "P0 IR 漏洞谁处理？",
        json!({}),
    );
    let data = input(&h, 0);
    assert_eq!(
        data["memories"],
        json!([{"category":"knowledge","text":rule}])
    );
    assert_eq!(h.writes(), 0);
}

#[test]
fn group_watch_sends_only_typed_excerpts_of_applicable_confirmed_memories() {
    let (_dir, h, mut v) = setup();
    watch(&mut v, GROUP);
    let account = v.active_key().unwrap();
    let selected = json!({
        "memoryId":"selected","accountKey":account,"chatId":PERSON,"trust":"owner",
        "scope":"chat","allowedChatIds":[GROUP],"expiresAtMs":null,"updatedAtMs":NOW,
        "category":"knowledge","kind":"fact","text":"上线时间已调整。",
        "knowledgeType":"fact","verification":"verified",
        "source":{"type":"scheduled","messageIds":["om_private"]}
    });
    v.save_memory(&selected).unwrap();
    let prefix = format!("发布延期{}", "甲".repeat(136));
    let mut preference = merged(
        selected.clone(),
        &json!({
            "memoryId":"global","scope":"global","allowedChatIds":[],"category":"preference",
            "kind":"owner_preference","text":format!("{prefix}不应出现在截取结果中")
        }),
    );
    remove(&mut preference, &["knowledgeType", "verification"]);
    v.save_memory(&preference).unwrap();
    for patch in [
        json!({"memoryId":"saved","allowedChatIds":[],"text":"发布仅保存"}),
        json!({"memoryId":"other","allowedChatIds":[PERSON],"text":"发布仅私聊"}),
        json!({"memoryId":"expired","expiresAtMs":NOW,"text":"发布已过期"}),
        json!({"memoryId":"off","disabled":true,"text":"发布已禁用"}),
        json!({"memoryId":"invalidated","verification":"invalidated","text":"发布已失效"}),
        json!({"memoryId":"different","text":"流程　费用审批\n发布时按规定处理"}),
    ] {
        v.save_memory(&merged(selected.clone(), &patch)).unwrap();
    }
    v.save_proposal(&merged(
        selected,
        &json!({
            "memoryId":"pending","trust":"third_party","pending":true,"text":"发布待确认"
        }),
    ))
    .unwrap();
    send_report(&mut v, &h, GROUP, "om_report", "P0 INC-426", json!({}));
    let data = input(&h, 0);
    assert_eq!(
        data["memories"],
        json!([
            {"category":"preference","text":prefix},
            {"category":"knowledge","text":"上线时间已调整。","knowledgeType":"fact","verification":"verified"}
        ])
    );
    let requests = h.requests.lock().unwrap();
    let prompt = s(&requests[0]["messages"][0]["content"]);
    for term in [
        "category",
        "knowledge",
        "知识库",
        "preference",
        "个人偏好",
        "verified 只支持原条件下明确核验的结果",
    ] {
        assert!(prompt.contains(term), "{term}");
    }
}

#[test]
fn unseen_info_and_resolved_updates_count_without_urgent_notifications() {
    let (_dir, h, mut v) = setup();
    watch(&mut v, GROUP);
    let check = |v: &Service, count: i64| {
        let view = stats(v);
        assert_eq!(view["rules"][0]["count"], count);
        assert_eq!(view["count"], count);
        assert_eq!(alerts(&h, "urgent"), 0);
    };
    send_report(
        &mut v,
        &h,
        GROUP,
        "om_info",
        "P0 INC-426 已安排复核",
        json!({"level":"info"}),
    );
    let first = active(&mut v, GROUP);
    check(&v, 1);
    act(&mut v, &first, "seen");
    check(&v, 0);
    send_report(
        &mut v,
        &h,
        GROUP,
        "om_resolved",
        "P0 INC-426 复核通过",
        json!({"level":"urgent","status":"resolved","summary":"复核通过"}),
    );
    let resolved = active(&mut v, GROUP);
    assert_eq!(resolved["itemId"], first["itemId"]);
    assert_eq!(resolved["level"], "info");
    check(&v, 1);
    act(&mut v, &resolved, "ignore");
    check(&v, 0);
    let ignored = active(&mut v, GROUP);
    act(&mut v, &ignored, "restore");
    check(&v, 1);
    let restored = active(&mut v, GROUP);
    act(&mut v, &restored, "delete");
    check(&v, 0);
}

#[test]
fn focus_badges_exclude_cards_hidden_after_read_access_is_revoked() {
    let (_dir, h, mut v) = setup();
    watch(&mut v, GROUP);
    send_report(
        &mut v,
        &h,
        GROUP,
        "om_info",
        "P0 INC-426",
        json!({"level":"info"}),
    );
    assert_eq!(stats(&v)["count"], 1);
    let grant = v.grants().unwrap()[0]["grantId"].clone();
    call(&mut v, "reading.revoke", json!({"grantId":grant}));
    assert_eq!(list(&mut v, "")["items"], json!([]));
    assert_eq!(stats(&v)["count"], 0);
}

#[test]
fn cross_group_association_never_leaks_to_models_and_daily_history_is_immutable() {
    let (_dir, h, mut v) = setup_with_second_group(true);
    watch(&mut v, GROUP);
    watch(&mut v, OTHER_GROUP);
    for (text, category) in [
        ("负责审核上线时间", "knowledge"),
        ("语言风格", "preference"),
        ("发布延期时先确认影响", "preference"),
    ] {
        call(
            &mut v,
            "memory.save",
            json!({"chatId":GROUP,"text":text,"category":category,"allowedChatIds":[GROUP],"expiresAtMs":null}),
        );
    }
    send_report(
        &mut v,
        &h,
        GROUP,
        "om_1",
        "紧急 ＩＮＣ－４２６ 检查未通过",
        json!({"level":"urgent"}),
    );
    let x = active(&mut v, GROUP);
    assert_eq!(x["level"], "urgent");
    assert_eq!(x["key"], "inc-426");
    assert_eq!(stats(&v)["count"], 1);
    assert_eq!(alerts(&h, "urgent"), 1);
    assert_eq!(
        input(&h, 0)["memories"],
        json!([
            {"category":"preference","text":"发布延期时先确认影响"},
            {"category":"knowledge","text":"负责审核上线时间"}
        ])
    );
    let src = call(
        &mut v,
        "agent.focusSource",
        json!({"day":"","itemId":x["itemId"]}),
    );
    assert_eq!(src["messages"][0]["messageId"], "om_1");
    assert_eq!(src["messages"][0]["truncated"], false);
    assert!(!src.to_string().contains(PEER));
    act(&mut v, &x, "track");
    let tracked = active(&mut v, GROUP);
    act(&mut v, &tracked, "useful");
    denied(&mut v, &x, "seen");
    send_report(
        &mut v,
        &h,
        OTHER_GROUP,
        "om_b",
        "P0 INC-426",
        json!({"summary":"隔离群独有信息"}),
    );
    let remote = active(&mut v, OTHER_GROUP);
    assert_eq!(
        remote["related"],
        json!([{"chatId":GROUP,"itemId":x["itemId"],"title":x["title"],"status":"open"}])
    );
    for private in [
        "负责审核上线时间",
        "发布延期时先确认影响",
        "发布检查未通过",
        "om_1",
        GROUP,
    ] {
        assert!(!input(&h, 1).to_string().contains(private));
    }
    h.advance(DAY + HOUR);
    send_report(
        &mut v,
        &h,
        GROUP,
        "om_2",
        "INC-426 紧急故障已恢复",
        json!({"level":"urgent","status":"resolved","topic":"新话题","summary":"已经解决"}),
    );
    let payload = input(&h, 2);
    assert_eq!(payload["feedback"][0]["result"], "useful");
    assert_eq!(payload["prior"][0]["tracking"], true);
    assert!(!payload.to_string().contains("隔离群独有信息"));
    let updated = active(&mut v, GROUP);
    assert_eq!(updated["itemId"], x["itemId"]);
    assert_eq!(updated["status"], "resolved");
    assert_eq!(updated["level"], "info");
    assert_eq!(updated["tracking"], false);
    assert_eq!(updated["sources"], json!(["om_1", "om_2"]));
    let days = call(
        &mut v,
        "agent.focusList",
        json!({"day":"","chatId":GROUP,"offset":0}),
    )["days"]
        .clone();
    assert_eq!(items(&days).len(), 2);
    let old = call(
        &mut v,
        "agent.focusSource",
        json!({"day":days[1],"itemId":x["itemId"]}),
    );
    assert_eq!(old["item"]["status"], "open");
    assert_eq!(old["messages"], src["messages"]);
    assert_eq!(alerts(&h, "urgent"), 1);
    act(&mut v, &updated, "ignore");
    assert_eq!(active(&mut v, OTHER_GROUP)["related"], json!([]));
    assert_eq!(h.writes(), 0);
    assert!(items(&v.agent_snapshot().unwrap()["approvals"]).is_empty());
}

#[test]
fn delete_only_current_update_keeps_history_and_new_urgent_alerts_across_restart() {
    let (dir, h, mut v) = setup();
    watch(&mut v, GROUP);
    send_report(&mut v, &h, GROUP, "om_first", "P0 INC-426", json!({}));
    let first = active(&mut v, GROUP);
    h.advance(DAY);
    let urgent = json!({"level":"urgent","summary":"检查再次失败"});
    send_report(&mut v, &h, GROUP, "om_now", "P0 INC-426", urgent.clone());
    let current = active(&mut v, GROUP);
    let days = list(&mut v, "")["days"].clone();
    assert_eq!(items(&days).len(), 2);
    assert_eq!(alerts(&h, "urgent"), 1);
    denied(&mut v, &first, "delete");
    assert_eq!(stats(&v)["count"], 1);
    // A batch already waiting for its normal deadline must survive deletion.
    h.feed(
        &mut v,
        incoming(GROUP, "om_next", "INC-426 新一轮检查仍未通过"),
    );
    act(&mut v, &current, "delete");
    assert_eq!(stats(&v)["count"], 0);
    assert_eq!(stats(&v)["rules"][0]["pending"], 1);
    assert_eq!(h.count(), 2);
    assert_eq!(alerts(&h, "urgent"), 1);
    drop(v);
    let mut v = restore(&dir, &h);
    assert_eq!(
        list(&mut v, ""),
        json!({"items":[],"more":false,"days":[days[1]]})
    );
    assert_eq!(list(&mut v, s(&days[1]))["items"][0], first);
    assert_eq!(list(&mut v, s(&days[0]))["items"], json!([]));
    for day in ["", s(&days[0])] {
        let source = request(
            &mut v,
            "agent.focusSource",
            json!({"itemId":current["itemId"],"day":day}),
        );
        assert_eq!(source["ok"], false);
    }
    for action in ["delete", "draft", "restore", "irrelevant"] {
        denied(&mut v, &current, action);
    }
    h.push(reports(&[merged(report("om_next"), &urgent)]));
    h.advance(300_000);
    v.agent_tick().unwrap();
    let payload = input(&h, 2);
    assert_eq!(payload["feedback"], json!([]));
    assert_eq!(payload["prior"][0]["summary"], current["summary"]);
    let next = active(&mut v, GROUP);
    assert_eq!(next["itemId"], current["itemId"]);
    assert!(n(&next["version"]) > n(&current["version"]));
    assert_eq!(next["sources"], json!(["om_next"]));
    assert_eq!(next["seen"], false);
    assert_eq!(next["ignored"], false);
    assert_eq!(next["feedback"], V::Null);
    assert_eq!(stats(&v)["count"], 1);
    assert_eq!(alerts(&h, "urgent"), 2);
    denied(&mut v, &current, "delete");
    assert_eq!(active(&mut v, GROUP), next);
    assert_eq!(h.writes(), 0);
}

#[test]
fn delete_is_atomic_and_scoped_to_one_of_two_updates_in_the_same_batch() {
    let (_dir, h, mut v) = setup();
    watch(&mut v, GROUP);
    h.push(reports(&[
        report("om_pair"),
        merged(
            report("om_pair"),
            &json!({"topic":"验收排期","key":"","title":"验收窗口变更"}),
        ),
    ]));
    h.feed(
        &mut v,
        incoming(GROUP, "om_pair", "P0 INC-426，验收也要改期"),
    );
    let page = list(&mut v, "");
    let day = s(&page["days"][0]);
    let target = &page["items"][0];
    let other = &page["items"][1];
    assert_eq!(stats(&v)["count"], 2);
    assert_eq!(target["at"], other["at"]);
    v.db.execute_batch(
        "CREATE TEMP TRIGGER fail_delete BEFORE INSERT ON focus_items
         WHEN json_extract(NEW.data,'$.deleted')=1 BEGIN SELECT RAISE(ABORT,'fixture'); END;",
    )
    .unwrap();
    denied(&mut v, target, "delete");
    assert_eq!(list(&mut v, ""), page);
    assert_eq!(list(&mut v, day), page);
    v.db.execute_batch("DROP TRIGGER fail_delete").unwrap();
    act(&mut v, target, "delete");
    assert_eq!(active(&mut v, GROUP), *other);
    assert_eq!(list(&mut v, day)["items"], json!([other]));
    assert_eq!(stats(&v)["count"], 1);
}

#[test]
fn delete_keeps_other_cards_tracking_and_explicit_feedback_but_drops_related_link() {
    let (_dir, h, mut v) = setup_with_second_group(true);
    watch(&mut v, GROUP);
    watch(&mut v, OTHER_GROUP);
    send_report(&mut v, &h, GROUP, "om_a", "P0 INC-426", json!({}));
    send_report(&mut v, &h, OTHER_GROUP, "om_b", "P0 INC-426", json!({}));
    let a = active(&mut v, GROUP);
    assert_eq!(
        active(&mut v, OTHER_GROUP)["related"][0]["itemId"],
        a["itemId"]
    );
    act(&mut v, &a, "track");
    let tracked = active(&mut v, GROUP);
    act(&mut v, &tracked, "useful");
    let marked = active(&mut v, GROUP);
    act(&mut v, &marked, "delete");
    let b = active(&mut v, OTHER_GROUP);
    assert_eq!(b["related"], json!([]));
    assert_eq!(b["seen"], false);
    assert_eq!(stats(&v)["count"], 1);
    let page = list(&mut v, "");
    assert_eq!(page["items"], json!([b]));
    assert_eq!(list(&mut v, s(&page["days"][0]))["items"], page["items"]);
    send_report(
        &mut v,
        &h,
        GROUP,
        "om_c",
        "P0 INC-426",
        json!({"level":"info","topic":"新进展"}),
    );
    let payload = input(&h, 2);
    assert_eq!(
        payload["feedback"],
        json!([{"topic":a["topic"],"reason":a["reason"],"result":"useful"}])
    );
    assert_eq!(payload["prior"][0]["tracking"], true);
    let next = active(&mut v, GROUP);
    assert_eq!(next["itemId"], a["itemId"]);
    assert_eq!(next["tracking"], true);
    assert_eq!(next["level"], "important");
    assert_eq!(next["feedback"], "useful");
}

#[test]
fn delete_does_not_cancel_an_existing_draft_or_task_or_remove_its_message() {
    let (_dir, h, mut v) = setup();
    watch(&mut v, GROUP);
    send_report(&mut v, &h, GROUP, "om_watch", "P0 INC-426", json!({}));
    let item = active(&mut v, GROUP);
    call(
        &mut v,
        "tasks.capture",
        json!({"chatId":GROUP,"messageId":"om_watch","title":"核对发布进度"}),
    );
    act(&mut v, &item, "draft");
    h.push(answer("我来核对。"));
    v.agent_tick().unwrap();
    let draft = approval(&v);
    let tasks = call(&mut v, "tasks.work", json!({}));
    act(&mut v, &item, "delete");
    assert_eq!(call(&mut v, "tasks.work", json!({})), tasks);
    assert_eq!(approval(&v), draft);
    assert_eq!(draft["arguments"]["parentMessageId"], "om_watch");
    assert_eq!(h.writes(), 0);
    approve(&mut v, &draft["approvalId"]);
    assert_eq!(h.writes(), 1);
    assert_eq!(h.sent.lock().unwrap()[0]["parentId"], "om_watch");
}

#[test]
fn bilateral_linking_requires_matching_literal_in_cited_source_and_reply_scope_is_independent() {
    let (_dir, h, mut v) = setup_with_second_group(true);
    watch(&mut v, GROUP);
    call(
        &mut v,
        "agent.focusSave",
        merged(rule(OTHER_GROUP), &json!({"link":false})),
    );
    call(
        &mut v,
        "agent.replies",
        json!({"scope":"direct","delivery":"review"}),
    );
    for (c, id) in [(GROUP, "om_a"), (OTHER_GROUP, "om_b")] {
        send_report(&mut v, &h, c, id, "重大故障 INC-426", json!({}));
    }
    let x = active(&mut v, GROUP);
    assert!(items(&x["related"]).is_empty());
    assert_eq!(active(&mut v, OTHER_GROUP)["related"], json!([]));
    denied(&mut v, &x, "draft");
    watch(&mut v, OTHER_GROUP);
    send_report(
        &mut v,
        &h,
        OTHER_GROUP,
        "om_c",
        "生产事故 INC-426-other",
        json!({"topic":"编号未核实"}),
    );
    let y = items(&list(&mut v, "")["items"])
        .iter()
        .find(|x| x["topic"] == "编号未核实")
        .unwrap()
        .clone();
    assert_eq!(y["key"], "");
    assert_eq!(y["related"], json!([]));
    assert_eq!(h.writes(), 0);
}

#[test]
fn unchanged_findings_deduplicate_and_only_a_new_urgent_transition_alerts() {
    let (_dir, h, mut v) = setup();
    watch(&mut v, GROUP);
    for id in ["om_1", "om_2"] {
        send_report(
            &mut v,
            &h,
            GROUP,
            id,
            "SEV-1 INC-426",
            json!({"level":"urgent"}),
        );
    }
    let x = active(&mut v, GROUP);
    assert_eq!(x["version"], 1);
    assert_eq!(x["sources"], json!(["om_1"]));
    assert_eq!(alerts(&h, "urgent"), 1);
    act(&mut v, &x, "track");
    send_report(
        &mut v,
        &h,
        GROUP,
        "om_3",
        "ＡＢ－２０ INC-426",
        json!({"level":"info","summary":"跟踪中"}),
    );
    h.advance(300_000);
    v.agent_tick().unwrap();
    let tracked = active(&mut v, GROUP);
    assert_eq!(tracked["level"], "important");
    assert_eq!(stats(&v)["count"], 1);
    act(&mut v, &tracked, "irrelevant");
    assert_eq!(stats(&v)["count"], 0);
    let last = active(&mut v, GROUP);
    act(&mut v, &last, "ignore");
    let ignored = active(&mut v, GROUP);
    denied(&mut v, &ignored, "draft");
    send_report(
        &mut v,
        &h,
        GROUP,
        "om_4",
        "P0 INC-426",
        json!({"level":"urgent","summary":"忽略期间"}),
    );
    assert_eq!(input(&h, 3)["feedback"][0]["result"], "ignore");
    assert_eq!(active(&mut v, GROUP), ignored);
    assert_eq!(alerts(&h, "urgent"), 1);
    act(&mut v, &ignored, "restore");
    send_report(
        &mut v,
        &h,
        GROUP,
        "om_5",
        "P0 INC-426",
        json!({"level":"urgent","summary":"恢复后"}),
    );
    assert_eq!(alerts(&h, "urgent"), 2);
    assert_eq!(active(&mut v, GROUP)["ignored"], false);
    let x = active(&mut v, GROUP);
    act(&mut v, &x, "seen");
    assert_eq!(stats(&v)["count"], 0);
}

#[test]
fn invalid_answers_are_parked_no_tool_can_execute_and_owner_retry_reuses_verified_input() {
    let (_dir, h, mut v) = setup();
    watch(&mut v, GROUP);
    let x = report("om_yes");
    let wrong = merged(x.clone(), &json!({"topic":"ｉＮＣ-４２６ 发布风险"}));
    let mut bad_tool = reports(std::slice::from_ref(&x));
    bad_tool["toolCalls"] =
        json!([{"id":"injected","name":"messages_reply","arguments":{"text":"不允许"}}]);
    let invalid = [
        reports(&[report("om_forged")]),
        bad_tool,
        reports(&[x.clone(), wrong]),
        reports(&[merged(x.clone(), &json!({"sources":["om_yes","om_yes"]}))]),
        reports(&[merged(x.clone(), &json!({"level":"elevated"}))]),
        reports(&[merged(x.clone(), &json!({"extra":true}))]),
        answer(r#"{"items":[],"extra":0}"#),
        answer("{bad json"),
    ];
    for (i, reply) in invalid.into_iter().enumerate() {
        h.push(reply);
        if i == 0 {
            h.feed(&mut v, incoming(GROUP, "om_yes", "P0 INC-426"));
        } else {
            call(
                &mut v,
                "agent.focusManage",
                json!({"action":"retry","chatId":GROUP}),
            );
            v.agent_tick().unwrap();
        }
        let st = stats(&v);
        assert_eq!(st["rules"][0]["failed"], 1);
        assert_eq!(st["rules"][0]["pending"], 1);
        h.advance(900000);
        v.agent_tick().unwrap();
        assert_eq!(h.count(), i + 1);
        assert_eq!(h.writes(), 0);
        assert_eq!(list(&mut v, "")["items"], json!([]));
    }
    let wrapped = format!("\x60\x60\x60JSON\n{}\n\x60\x60\x60", json!({"items":[x]}));
    h.push(answer(&wrapped));
    call(
        &mut v,
        "agent.focusManage",
        json!({"action":"retry","chatId":GROUP}),
    );
    v.agent_tick().unwrap();
    assert_eq!(active(&mut v, GROUP)["sources"], json!(["om_yes"]));
    assert_eq!(stats(&v)["rules"][0]["pending"], 0);
    call(&mut v, "data.deleteBodies", json!({}));
    for table in ["focus_rules", "focus_pending", "focus_items", "focus_daily"] {
        assert!(!v.db.exists(&format!("SELECT 1 FROM {table}"), []).unwrap());
    }
    assert_eq!(list(&mut v, "")["items"], json!([]));
}

#[test]
fn temporary_watch_deadline_leaves_model_time_and_mentions_follow_reply_route() {
    let (_dir, h, mut v) = setup();
    call(
        &mut v,
        "agent.focusSave",
        merged(rule(GROUP), &json!({"until":NOW+100000})),
    );
    h.feed(&mut v, incoming(GROUP, "om_temp", "短暂关注"));
    assert_eq!(
        v.db.query_row("SELECT due FROM focus_pending", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        NOW + 35000
    );
    h.advance(70000);
    v.agent_tick().unwrap();
    assert_eq!(h.count(), 0);
    assert_eq!(stats(&v)["rules"][0]["active"], false);
    assert_eq!(
        request(
            &mut v,
            "agent.focusManage",
            json!({"chatId":GROUP,"action":"retry"})
        )["ok"],
        false
    );
    watch(&mut v, GROUP);
    let mut mention = incoming(GROUP, "om_me", "P0 @本人");
    mention["mentionOpenIds"] = json!([OWNER]);
    h.push(answer(r#"{"skip":true}"#));
    h.feed(&mut v, mention);
    v.agent_tick().unwrap();
    assert_eq!(h.count(), 1);
    assert_eq!(
        h.requests.lock().unwrap()[0]["tools"][0]["name"],
        "messages_reply"
    );
    assert_eq!(
        first(&v)["reason"],
        "模型建议无需回复，请确认是否结束此事项。"
    );
    assert_eq!(first(&v)["status"], "waiting_owner");
    assert_eq!(stats(&v)["rules"][0]["pending"], 0);
    assert_eq!(h.writes(), 0);
}

#[test]
fn broadcast_in_watched_group_is_not_an_unaddressed_focus_event() {
    let (_dir, h, mut v) = setup();
    watch(&mut v, GROUP);
    h.push(answer(r#"{"skip":true}"#));
    h.feed(
        &mut v,
        merged(
            incoming(GROUP, "om_notice", "@_all 检查未通过"),
            &json!({"mentionsAll":true}),
        ),
    );
    assert_eq!(h.count(), 1);
    assert_eq!(
        h.requests.lock().unwrap()[0]["tools"][0]["name"],
        "messages_reply"
    );
    assert_eq!(first(&v)["ownerReview"], "skip");
    assert_eq!(stats(&v)["rules"][0]["pending"], 0);
    assert_eq!(h.writes(), 0);
}

#[test]
fn release_updated_focus_item_can_redraft_from_either_surface_but_never_send_the_old_plan() {
    for via_focus in [true, false] {
        let (_dir, h, mut v) = setup();
        watch(&mut v, GROUP);
        send_report(&mut v, &h, GROUP, "om_1", "P0 INC-426", json!({}));
        let original = active(&mut v, GROUP);
        act(&mut v, &original, "draft");
        h.push(answer("我先记录。"));
        v.agent_tick().unwrap();
        let prior = approval(&v);
        send_report(
            &mut v,
            &h,
            GROUP,
            "om_2",
            "P0 INC-426 更新",
            json!({"summary":"已有新进展"}),
        );
        let updated = active(&mut v, GROUP);
        assert_eq!(updated["itemId"], original["itemId"]);
        assert_ne!(updated["at"], original["at"]);
        denied(&mut v, &original, "draft");
        assert_eq!(
            request(
                &mut v,
                "approvals.decide",
                json!({"decision":"approve","approvalId":prior["approvalId"]})
            )["ok"],
            false
        );
        let held = v.agent_task(s(&prior["taskId"])).unwrap();
        assert_eq!(held["status"], "waiting_owner");
        if via_focus {
            act(&mut v, &updated, "draft");
        } else {
            call(
                &mut v,
                "tasks.inbox",
                json!({"taskId":prior["taskId"],"version":held["informationVersion"],"action":"redraft","note":""}),
            );
        }
        denied(&mut v, &updated, "draft");
        h.push(answer("我来核对新的进展。"));
        v.agent_tick().unwrap();
        let fresh = approval(&v);
        assert_eq!(fresh["taskId"], prior["taskId"]);
        assert_ne!(fresh["approvalId"], prior["approvalId"]);
        assert_eq!(fresh["arguments"]["parentMessageId"], "om_2");
        assert_eq!(h.writes(), 0);
    }
}

#[test]
fn edited_focus_source_requires_a_fresh_draft_from_either_surface() {
    for from_focus in [false, true] {
        let (_dir, h, mut v) = setup();
        watch(&mut v, GROUP);
        send_report(&mut v, &h, GROUP, "om_1", "P0 INC-426", json!({}));
        let x = active(&mut v, GROUP);
        act(&mut v, &x, "draft");
        h.push(answer("我来核对。"));
        v.agent_tick().unwrap();
        let a = approval(&v);
        h.incoming
            .lock()
            .unwrap()
            .iter_mut()
            .find(|m| m["messageId"] == "om_1")
            .unwrap()["text"] = json!("INC-426 已恢复");
        approve(&mut v, &a["approvalId"]);
        assert_eq!(h.writes(), 0);
        let held = v.agent_task(s(&a["taskId"])).unwrap();
        assert_eq!(held["status"], "waiting_owner");
        if from_focus {
            act(&mut v, &x, "draft");
        } else {
            call(
                &mut v,
                "tasks.inbox",
                json!({"taskId":held["taskId"],"version":held["informationVersion"],"action":"redraft","note":""}),
            );
        }
        h.push(answer("收到，已经恢复了。"));
        v.agent_tick().unwrap();
        let draft = approval(&v);
        assert_ne!(draft["approvalId"], a["approvalId"]);
        assert_eq!(draft["incoming"], "INC-426 已恢复");
        assert_eq!(draft["arguments"]["parentMessageId"], "om_1");
        assert_eq!(h.writes(), 0);
        approve(&mut v, &draft["approvalId"]);
        assert_eq!(h.writes(), 1);
        assert_eq!(
            v.agent_task(s(&a["taskId"])).unwrap()["status"],
            "completed"
        );
    }
}

#[test]
fn ignoring_a_watched_item_drops_its_pending_rewrite() {
    let (_dir, h, mut v) = setup();
    watch(&mut v, GROUP);
    send_report(&mut v, &h, GROUP, "om_watch", "P0 INC-426", json!({}));
    let item = active(&mut v, GROUP);
    act(&mut v, &item, "draft");
    h.push(answer("我来看看。"));
    v.agent_tick().unwrap();
    let old = approval(&v);
    call(
        &mut v,
        "approvals.decide",
        json!({"approvalId":old["approvalId"],"decision":"rewrite",
        "replyText":"本人手改","instruction":"这条先问同事"}),
    );
    act(&mut v, &item, "ignore");
    let t = v.agent_task(s(&old["taskId"])).unwrap();
    assert_eq!(t["status"], "cancelled");
    assert!(t.get("rewrite").is_none());
    assert!(items(&v.a_context(s(&old["taskId"])).unwrap()).is_empty());
    assert_eq!(h.writes(), 0);
}

#[test]
fn stale_or_removed_group_item_cannot_release_an_old_draft() {
    for cause in ["new_message", "change", "ignore", "remove", "revoke"] {
        let (_dir, h, mut v) = setup();
        watch(&mut v, GROUP);
        send_report(&mut v, &h, GROUP, "om_1", "P0 INC-426", json!({}));
        let x = active(&mut v, GROUP);
        act(&mut v, &x, "draft");
        denied(&mut v, &x, "draft");
        h.push(answer("我来核对。"));
        v.agent_tick().unwrap();
        let a = approval(&v);
        match cause {
            "new_message" => h.feed(&mut v, incoming(GROUP, "om_2", "已有其他人接手。")),
            "change" => {
                watch(&mut v, GROUP);
                denied(&mut v, &x, "draft");
                assert_eq!(alerts(&h, "request"), 1);
            }
            "ignore" => act(&mut v, &x, "ignore"),
            "remove" => {
                call(
                    &mut v,
                    "agent.focusManage",
                    json!({"chatId":GROUP,"action":"remove"}),
                );
                assert_eq!(list(&mut v, "")["days"], json!([]));
            }
            "revoke" => {
                let id = v.grants().unwrap()[0]["grantId"].clone();
                call(&mut v, "reading.revoke", json!({"grantId":id}));
                assert_eq!(list(&mut v, "")["items"], json!([]));
                assert_eq!(
                    request(
                        &mut v,
                        "agent.focusSource",
                        json!({"day":"","itemId":x["itemId"]})
                    )["ok"],
                    false
                );
            }
            _ => unreachable!(),
        }
        assert_eq!(
            request(
                &mut v,
                "approvals.decide",
                json!({"decision":"approve","approvalId":a["approvalId"]})
            )["ok"],
            false,
            "{cause}"
        );
        v.agent_tick().unwrap();
        assert_eq!((h.count(), h.writes()), (2, 0));
    }
}

#[test]
fn watch_rule_change_prevents_backfill_and_tool_cannot_target_another_chat() {
    let (_dir, h, mut v) = setup_with_second_group(true);
    watch(&mut v, GROUP);
    h.feed(&mut v, incoming(GROUP, "om_old", "历史内容"));
    assert_eq!(stats(&v)["rules"][0]["pending"], 1);
    call(
        &mut v,
        "agent.focusSave",
        merged(rule(GROUP), &json!({"instruction":"只关注发布"})),
    );
    assert_eq!(stats(&v)["rules"][0]["pending"], 0);
    send_report(&mut v, &h, GROUP, "om_fresh", "P0 INC-426", json!({}));
    assert!(!input(&h, 0).to_string().contains("om_old"));
    let x = active(&mut v, GROUP);
    h.push(tool("messages_reply",json!({"chatId":OTHER_GROUP,"text":"越界","parentMessageId":"om_fresh","sourceDocumentIds":[]})));
    act(&mut v, &x, "draft");
    v.agent_tick().unwrap();
    assert_eq!(v.agent_snapshot().unwrap()["approvals"], json!([]));
    assert_eq!(first(&v)["status"], "waiting_owner");
    assert_eq!((h.count(), h.writes()), (2, 0));
}

#[test]
fn failed_local_read_stays_parked_until_retry_and_deleted_sources_disappear() {
    let (dir, h, mut v) = setup();
    watch(&mut v, GROUP);
    h.feed(&mut v, incoming(GROUP, "om_bad", "普通新消息"));
    v.agent_tick().unwrap();
    let db = message_db(&dir, &v);
    let original: String = db
        .query_row(
            "SELECT message_json FROM messages WHERE message_id='om_bad'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    db.execute("UPDATE messages SET message_json='{bad'", [])
        .unwrap();
    h.advance(300000);
    assert!(v.focus_take().unwrap().is_none());
    assert_eq!(stats(&v)["rules"][0]["failed"], 1);
    db.execute("UPDATE messages SET message_json=?", [original])
        .unwrap();
    diagnostic_tests::linked_failure(&mut v, "关注分析", "storage");
    h.advance(7 * DAY);
    v.agent_tick().unwrap();
    assert_eq!(h.count(), 0);
    h.push(reports(&[report("om_bad")]));
    call(
        &mut v,
        "agent.focusManage",
        json!({"chatId":GROUP,"action":"retry"}),
    );
    v.agent_tick().unwrap();
    assert_eq!(h.count(), 1);
    let x = active(&mut v, GROUP);
    let src = json!({"day":"","itemId":x["itemId"]});
    assert_eq!(
        items(&call(&mut v, "agent.focusSource", src.clone())["messages"]).len(),
        1
    );
    db.execute(
        "UPDATE messages SET message_json=json_set(message_json,'$.bodyDeleted',json('true'))",
        [],
    )
    .unwrap();
    assert!(items(&call(&mut v, "agent.focusSource", src)["messages"]).is_empty());
    denied(&mut v, &x, "draft");
    assert_eq!(h.writes(), 0);
}

#[test]
fn model_result_rechecks_originals_and_authority_and_only_consumes_its_own_batch() {
    for cause in ["edit", "remove", "replace", "revoke", "expire", "new"] {
        let (dir, h, mut v) = setup();
        call(
            &mut v,
            "agent.focusSave",
            merged(rule(GROUP), &json!({"until":NOW+HOUR})),
        );
        h.feed(&mut v, incoming(GROUP, "om_a", "更新 INC-426"));
        h.advance(300000);
        let (batch, mut trace) = v.focus_take().unwrap().unwrap();
        assert_eq!(batch["fresh"][0]["messageId"], "om_a");
        match cause {
            "edit" => {
                let db = message_db(&dir, &v);
                db.execute(
                    "UPDATE messages SET message_json=json_set(message_json,'$.text','新原文')",
                    [],
                )
                .unwrap();
            }
            "remove" => {
                call(
                    &mut v,
                    "agent.focusManage",
                    json!({"chatId":GROUP,"action":"remove"}),
                );
            }
            "replace" => watch(&mut v, GROUP),
            "revoke" => {
                let id = v.grants().unwrap()[0]["grantId"].clone();
                call(&mut v, "reading.revoke", json!({"grantId":id}));
            }
            "expire" => h.advance(HOUR),
            "new" => h.feed(&mut v, incoming(GROUP, "om_b", "随后到达")),
            _ => unreachable!(),
        }
        let result = v.focus_finish(
            &batch,
            &reports(&[merged(report("om_a"), &json!({"level":"urgent"}))]),
            &mut trace,
        );
        if cause == "new" {
            assert_eq!(result.unwrap()["notify"], true);
            assert_eq!(stats(&v)["rules"][0]["pending"], 1);
            assert_eq!(active(&mut v, GROUP)["sources"], json!(["om_a"]));
            assert_eq!(
                v.db.query_row("SELECT mid FROM focus_pending", [], |r| r
                    .get::<_, String>(0))
                    .unwrap(),
                "om_b"
            );
        } else {
            assert!(result.is_err(), "{cause}");
            assert_eq!(list(&mut v, "")["items"], json!([]));
            assert_eq!(alerts(&h, "urgent"), 0);
        }
        assert_eq!((h.count(), h.writes()), (0, 0));
    }
}

#[test]
fn pause_and_restart_keep_pending_work_and_crashes_do_not_restart_running_batches() {
    let (dir, h, mut v) = setup();
    watch(&mut v, GROUP);
    h.feed(&mut v, incoming(GROUP, "om_pending", "新进度"));
    call(&mut v, "agent.configure", json!({"enabled":false}));
    h.advance(500000);
    v.agent_tick().unwrap();
    assert_eq!(stats(&v)["rules"][0]["pending"], 1);
    assert_eq!(h.count(), 0);
    call(&mut v, "agent.configure", json!({"enabled":true}));
    let (batch, _) = v.focus_take().unwrap().unwrap();
    assert_eq!(batch["fresh"][0]["messageId"], "om_pending");
    let mut t=v.new_task(&json!({"chatId":GROUP,"businessKey":"focus-analysis:interrupted","source":{"type":"message","messageIds":[]}})).unwrap();
    t["focusAnalysis"] = batch["rule"]["ruleId"].clone();
    t["status"] = json!("running");
    v.save_task(&t).unwrap();
    drop(v);
    let mut v = restore(&dir, &h);
    v.agent_tick().unwrap();
    assert_eq!(stats(&v)["rules"][0]["failed"], 1);
    let failure = diagnostic_tests::linked_failure(&mut v, "关注分析", "process");
    drop(v);
    let mut v = restore(&dir, &h);
    assert_eq!(
        stats(&v)["rules"][0]["failure"]["diagnosticId"],
        failure["id"]
    );
    assert!(v.agent_task(s(&t["taskId"])).unwrap().is_null());
    assert_eq!(h.count(), 0);
    call(
        &mut v,
        "agent.focusManage",
        json!({"action":"retry","chatId":GROUP}),
    );
    h.push(reports(&[report("om_pending")]));
    v.agent_tick().unwrap();
    assert_eq!(h.count(), 1);
    h.feed(&mut v, incoming(GROUP, "om_next", "普通进展"));
    v.agent_clear(false).unwrap();
    assert_eq!(list(&mut v, "")["items"], json!([]));
    for table in ["focus_rules", "focus_pending"] {
        assert!(!v.db.exists(&format!("SELECT 1 FROM {table}"), []).unwrap());
    }
    for table in ["focus_items", "focus_daily"] {
        assert_eq!(
            v.db.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            1
        )
    }
    v.agent_clear(true).unwrap();
    for table in ["focus_items", "focus_daily"] {
        assert!(!v.db.exists(&format!("SELECT 1 FROM {table}"), []).unwrap());
    }
    assert_eq!(h.writes(), 0);
}
