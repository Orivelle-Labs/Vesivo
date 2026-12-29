//! The mock chat endpoint returns roots only. Child rows are available
//! exclusively to a correctly scoped thread request.
use super::*;
use std::collections::HashSet;

fn group(mode: &str) -> (Dir, Arc<Mock>, Service) {
    let (root, h, mut v) = setup();
    let fields = match mode {
        "topic" => json!({"chatMode":"topic"}),
        "thread" => json!({"chatMode":"group","groupMessageType":"thread"}),
        _ => unreachable!(),
    };
    *h.group_mode.lock().unwrap() = fields.clone();
    call(
        &mut v,
        "chats.discover",
        json!({"chatType":"all","recent":true}),
    );
    let c = v.agent_chat(GROUP).unwrap();
    assert_eq!(c["chatMode"], fields["chatMode"]);
    assert_eq!(c["groupMessageType"], fields["groupMessageType"]);
    assert!(topic::required(&c) && yes(&c["selectable"]) && yes(&c["actions"]["read_context"]));
    (root, h, v)
}

fn post(thread: &str, mid: &str, text: &str) -> V {
    merged(incoming(GROUP, mid, text), &json!({"threadId":thread}))
}

fn question(thread: &str, mid: &str, text: &str) -> V {
    merged(post(thread, mid, text), &json!({"mentionOpenIds":[OWNER]}))
}

#[test]
fn legacy_owner_question_is_retired_only_by_speech_in_its_original_thread() {
    for reconnect in [false, true] {
        let (root, h, mut v) = setup();
        h.push(answer(
            r#"{"decision":"安排在哪天？","suggestions":["周一","周二"]}"#,
        ));
        h.feed(&mut v, question("omt_A", "om_root", "何时可以安排？"));
        let mut t = first(&v);
        let id = s(&t["taskId"]).to_owned();
        assert!(t["question"].is_string());
        // v1.2.12 stored the incoming thread but not the task's thread.
        remove(&mut t, &["threadId"]);
        v.save_task(&t).unwrap();
        if reconnect {
            drop(v);
            v = restore(&root, &h);
        }
        let mine = |mid, text| {
            merged(
                incoming(GROUP, mid, text),
                &json!({"sender":{"type":"user","id":OWNER}}),
            )
        };
        h.feed(&mut v, mine("om_plain", "另一个项目已经发出。"));
        let still_open = v.agent_task(&id).unwrap();
        assert_eq!(still_open["status"], "waiting_owner");
        assert_eq!(still_open["question"], t["question"]);
        assert_eq!(still_open["suggestions"], t["suggestions"]);
        assert_eq!(still_open["threadId"], "omt_A");
        v.recheck_inbox().unwrap();
        assert_eq!(v.agent_task(&id).unwrap(), still_open);
        h.expect_extraction();
        h.feed(
            &mut v,
            merged(
                mine("om_answer", "安排在周一。"),
                &json!({"threadId":"omt_A","rootId":"om_root","parentId":"om_root"}),
            ),
        );
        assert_eq!(v.agent_task(&id).unwrap()["status"], "cancelled");
        assert_eq!(h.writes(), 0);
    }
}

#[test]
fn promoting_a_pending_root_expires_the_unscoped_approval_and_allows_a_new_draft() {
    let (_dir, h, mut v) = setup();
    h.push(answer("我核对后答复。"));
    h.feed(
        &mut v,
        merged(
            incoming(GROUP, "om_origin", "排期定了吗？"),
            &json!({"mentionOpenIds":[OWNER]}),
        ),
    );
    let old = approval(&v);
    let id = s(&old["taskId"]);
    assert!(old["arguments"]["threadId"].is_null());
    // Only the root is repeated in the overlap, with no new message ID.
    h.incoming.lock().unwrap()[0]["threadId"] = json!("omt_A");
    h.advance(31_000);
    let grant = v.grants().unwrap()[0]["grantId"].clone();
    v.read_window(s(&grant), GROUP).unwrap();
    let held = v.agent_task(id).unwrap();
    assert_eq!(held["threadId"], "omt_A");
    assert_eq!(held["status"], "waiting_owner");
    assert!(items(&held["pendingCalls"]).is_empty());
    assert!(items(&v.a_context(id).unwrap()).is_empty());
    assert_eq!(
        request(
            &mut v,
            "approvals.decide",
            json!({"approvalId":old["approvalId"],"decision":"approve"})
        )["ok"],
        false
    );
    assert_eq!((h.count(), h.writes()), (1, 0));
    h.push(answer("核对排期后再答复。"));
    call(
        &mut v,
        "tasks.inbox",
        json!({"action":"redraft","taskId":id,
        "version":held["informationVersion"],"note":""}),
    );
    v.agent_tick().unwrap();
    let fresh = approval(&v);
    assert_ne!(fresh["approvalId"], old["approvalId"]);
    assert_eq!(fresh["arguments"]["threadId"], "omt_A");
    assert_eq!(fresh["arguments"]["parentMessageId"], "om_origin");
    assert_eq!((h.count(), h.writes()), (2, 0));
}

#[test]
fn mention_backfill_needs_the_regular_window_before_an_automatic_send() {
    for (threaded, owner_replied) in [(true, true), (true, false), (false, true), (false, false)] {
        let (dir, h, mut v) = if threaded { group("topic") } else { setup() };
        call(
            &mut v,
            "agent.replies",
            json!({"scope":"both","delivery":"auto"}),
        );
        *h.mention_hits.lock().unwrap() = Some(vec!["om_hit".to_owned()]);
        v.assert_current_binding().unwrap();
        call(&mut v, "reading.mentions", json!({"enabled":true}));
        h.advance(31_000);
        let mut hit = merged(
            incoming(GROUP, "om_hit", "什么时候寄出？"),
            &json!({"mentionOpenIds":[OWNER],"createTimeMs":h.now()-2_000}),
        );
        if threaded {
            hit["threadId"] = json!("omt_A");
        }
        h.incoming.lock().unwrap().push(hit);
        if owner_replied {
            let mut reply = merged(
                incoming(GROUP, "om_mine", "已经寄出了。"),
                &json!({"sender":{"type":"user","id":OWNER},"createTimeMs":h.now()-1_000}),
            );
            if threaded {
                extend(
                    &mut reply,
                    json!({"threadId":"omt_A","parentId":"om_hit","rootId":"om_hit"}),
                );
            }
            h.incoming.lock().unwrap().push(reply);
        }
        h.push(answer("今天寄出。"));
        v.mention_tick().unwrap();
        if !threaded {
            drop(v);
            v = restore(&dir, &h);
        }
        v.agent_kick();
        v.agent_tick().unwrap();
        assert_eq!(h.count(), 0);
        assert_eq!(
            h.writes(),
            0,
            "a search hit cannot rule out later owner speech"
        );
        h.advance(31_000);
        let grant = v.grants().unwrap()[0]["grantId"].clone();
        v.read_window(s(&grant), GROUP).unwrap();
        v.agent_tick().unwrap();
        assert_eq!(h.writes(), usize::from(!owner_replied));
        v.agent_kick();
        v.agent_tick().unwrap();
        assert_eq!(h.writes(), usize::from(!owner_replied));
    }
}

#[test]
fn both_modes_separate_nested_replies_from_other_topics_through_review_and_readback() {
    for mode in ["topic", "thread"] {
        let (_dir, h, mut v) = group(mode);
        h.feed(&mut v, post("omt_A", "om_root", "甲方的合同时间"));
        h.push(answer("乙方报价还在核实。"));
        h.feed(&mut v, question("omt_B", "om_other", "乙方的报价金额"));
        let b = approval(&v);
        assert_eq!(b["arguments"]["threadId"], "omt_B");
        h.push(answer("周五前确认时间。"));
        let child = merged(
            question("omt_A", "om_child", "具体是周几？"),
            &json!({"parentId":"om_root","rootId":"om_root"}),
        );
        h.feed(&mut v, child);
        let requests = h.requests.lock().unwrap().clone();
        assert_eq!(requests.len(), 2);
        assert!(!requests[0].to_string().contains("甲方的合同时间"));
        assert!(requests[1].to_string().contains("甲方的合同时间"));
        assert!(!requests[1].to_string().contains("乙方的报价金额"));
        let approvals = v.agent_snapshot().unwrap()["approvals"].clone();
        assert_eq!(items(&approvals).len(), 2);
        let a = items(&approvals)
            .iter()
            .find(|a| a["arguments"]["threadId"] == "omt_A")
            .unwrap();
        assert_eq!(a["arguments"]["parentMessageId"], "om_child");
        approve(&mut v, &a["approvalId"]);
        assert_eq!(approval(&v), b);
        approve(&mut v, &b["approvalId"]);
        let sent = h.sent.lock().unwrap();
        assert_eq!(sent.len(), 2);
        for (i, receipt) in [a, &b].into_iter().enumerate() {
            assert_eq!(sent[i]["threadId"], receipt["arguments"]["threadId"]);
            assert_eq!(
                sent[i]["parentId"],
                if i == 0 { "om_root" } else { "om_other" }
            );
            assert_eq!(sent[i]["parentId"], sent[i]["rootId"]);
            let op = &v.known_ops(s(&receipt["taskId"])).unwrap()[0];
            assert_eq!(op["status"], "verified");
            assert_eq!(
                op["arguments"]["parentMessageId"],
                receipt["arguments"]["parentMessageId"]
            );
        }
    }
}

#[test]
fn a_direct_mention_in_an_unseen_old_topic_keeps_its_route_through_review_and_send() {
    for mode in ["topic", "thread"] {
        let (_dir, h, mut v) = group(mode);
        h.feed(&mut v, post("omt_other", "om_other", "另一话题的采购合同"));
        *h.mention_hits.lock().unwrap() = Some(vec!["om_new".to_owned()]);
        v.assert_current_binding().unwrap();
        call(&mut v, "reading.mentions", json!({"enabled":true}));
        h.advance(31_000);
        h.incoming.lock().unwrap().extend([
            merged(
                post("omt_old", "om_old", "已过期的原帖内容"),
                &json!({"createTimeMs":h.now()-8*86_400_000}),
            ),
            merged(
                question("omt_old", "om_new", "第一批灰度什么时候开始？"),
                &json!({"createTimeMs":h.now()-1_000,"rootId":"om_old","parentId":"om_old"}),
            ),
        ]);
        h.push(answer("本周五开始。"));
        v.mention_tick().unwrap();
        v.agent_tick().unwrap();
        assert_eq!(h.count(), 1);
        assert_eq!(h.writes(), 0);
        let prompt = h.requests.lock().unwrap()[0].to_string();
        assert!(prompt.contains("第一批灰度"));
        assert!(!prompt.contains("采购合同") && !prompt.contains("已过期的原帖内容"));
        let a = approval(&v);
        assert_eq!(a["arguments"]["threadId"], "omt_old");
        assert_eq!(a["arguments"]["parentMessageId"], "om_new");
        let topics = call(
            &mut v,
            "data.topics",
            json!({"chatId":GROUP,"query":"灰度","filter":"pending"}),
        );
        assert_eq!(topics["total"], 1);
        assert_eq!(topics["topics"][0]["threadId"], "omt_old");
        assert_eq!(topics["topics"][0]["threadTitle"], "");
        assert_eq!(h.count(), 1);
        approve(&mut v, &a["approvalId"]);
        assert_eq!(h.writes(), 1);
        assert_eq!(h.sent.lock().unwrap()[0]["threadId"], "omt_old");
        assert_eq!(
            v.known_ops(s(&a["taskId"])).unwrap()[0]["status"],
            "verified"
        );
    }
}

#[test]
fn automatic_dispatch_requires_a_topic_and_respects_explicit_group_handoff() {
    for mode in ["topic", "thread"] {
        let (_dir, h, mut v) = group(mode);
        call(
            &mut v,
            "agent.replies",
            json!({"scope":"both","delivery":"auto"}),
        );
        let unroutable = merged(
            incoming(GROUP, "om_missing", "缺少话题编号的消息"),
            &json!({"mentionOpenIds":[OWNER]}),
        );
        h.feed(&mut v, unroutable);
        assert_eq!((h.count(), h.writes()), (0, 0));
        h.feed(&mut v, post("omt_a", "om_a", "甲组进度"));
        h.push(answer("今天发出。"));
        h.feed(
            &mut v,
            merged(
                question("omt_a", "om_due", "何时寄出？"),
                &json!({"rootId":"om_a","parentId":"om_a"}),
            ),
        );
        assert_eq!(h.writes(), 1);
        assert!(
            !h.requests.lock().unwrap()[0]
                .to_string()
                .contains("缺少话题编号的消息")
        );
        assert_eq!(h.sent.lock().unwrap()[0]["threadId"], "omt_a");
        assert_eq!(h.sent.lock().unwrap()[0]["rootId"], "om_a");
        call(
            &mut v,
            "agent.takeover",
            json!({"chatId":GROUP,"takenOver":true}),
        );
        h.feed(&mut v, question("omt_b", "om_b", "另一个问题？"));
        assert_eq!((h.count(), h.writes()), (1, 1));
    }
}

#[test]
fn learning_splits_interleaved_topics_and_an_unknown_send_only_holds_its_own_echo() {
    let (_dir, h, mut v) = group("topic");
    call(
        &mut v,
        "agent.learning",
        json!({"enabled":true,"scheduled":false,"hour":22,"weekDay":0,"modelFingerprint":fp()}),
    );
    let account = v.active_key().unwrap();
    let policy = v.policy(&account, GROUP).unwrap();
    let grant = s(&policy["readGrantId"]);
    h.advance(31_000);
    for (i, key) in ["A", "B"].iter().enumerate() {
        let thread = format!("omt_{key}");
        let root = format!("om_root_{key}");
        let question = merged(
            post(&thread, &root, &format!("问题{key}")),
            &json!({"createTimeMs":NOW+1000+i as i64}),
        );
        let reply = merged(
            post(&thread, &format!("om_mine_{key}"), "明天给结论。"),
            &json!({"parentId":root,"rootId":root,
                "sender":{"type":"user","id":OWNER},"createTimeMs":NOW+2000+i as i64}),
        );
        h.incoming.lock().unwrap().extend([question, reply]);
    }
    v.read_window(grant, GROUP).unwrap();
    let plan = v.learning_plan(true).unwrap();
    assert_eq!(plan.len(), 2);
    let mut seen = HashSet::new();
    for mut job in plan {
        job["accountKey"] = json!(account);
        let examples = v.learning_examples(&job, &policy).unwrap();
        assert_eq!(items(&examples).len(), 1);
        let row = &examples[0];
        let thread = s(&row["threadId"]);
        assert!(seen.insert(thread.to_owned()));
        assert_eq!(
            row["sample"]["incoming"],
            format!("问题{}", thread.trim_start_matches("omt_")),
            "{row}"
        );
    }
    v.db.execute("INSERT INTO agent_operations VALUES('op','t',?,?,'auto:1','messages_reply','hash',?,'unknown',NULL,'p',1,?,?)",
        params![account,GROUP,json!({"chatId":GROUP,"threadId":"omt_A","text":"明天给结论。"}).to_string(),NOW,NOW]).unwrap();
    let messages = v.list_messages(GROUP, None).unwrap();
    let echoes = v
        .possible_reply_echoes(&account, GROUP, messages.iter())
        .unwrap();
    assert_eq!(echoes, HashSet::from(["om_mine_A".to_owned()]));
    assert_eq!(v.learning_plan(true).unwrap().len(), 1);
    assert_eq!((h.count(), h.writes()), (0, 0));
}

#[test]
fn history_counts_and_learning_evidence_stay_within_one_topic() {
    let (_dir, h, mut v) = group("topic");
    h.feed(&mut v, post("omt_A", "om_root", "甲方讨论"));
    h.feed(&mut v, post("omt_B", "om_other", "乙方讨论"));
    h.feed(
        &mut v,
        merged(
            post("omt_A", "om_child", "补充信息"),
            &json!({"rootId":"om_root","parentId":"om_root"}),
        ),
    );
    for (offset, id) in [(0, "om_child"), (1, "om_root")] {
        let page = call(
            &mut v,
            "data.messages",
            json!({"chatId":GROUP,"threadId":"omt_A","offset":offset,"limit":1}),
        );
        assert_eq!(page["total"], 2);
        assert_eq!(page["messages"][0]["messageId"], id);
        assert_eq!(page["messages"][0]["threadTitle"], "甲方讨论");
    }
    for bad in [
        V::Null,
        json!(""),
        json!("oc_other"),
        json!("omt_A/invalid"),
    ] {
        assert_eq!(
            request(
                &mut v,
                "data.messages",
                json!({"chatId":GROUP,"threadId":bad})
            )["ok"],
            false
        );
    }
    for mode in ["context", "topic"] {
        let page = call(
            &mut v,
            "data.messages",
            json!({"chatId":GROUP,"summary":{"mode":mode,"anchorId":"om_root"}}),
        );
        assert_eq!(page["total"], 2);
        assert!(
            items(&page["messages"])
                .iter()
                .all(|m| m["threadId"] == "omt_A")
        );
    }
    let page = call(
        &mut v,
        "data.messages",
        json!({"chatId":GROUP,"summary":{"mode":"search","query":"讨论"}}),
    );
    assert_eq!(page["total"], 2);
    let samples: Vec<_> = items(&page["messages"])
        .iter()
        .map(|m| json!({"id":m["messageId"],"hash":m["hash"]}))
        .collect();
    let response = request(
        &mut v,
        "agent.learnNow",
        json!({"modelFingerprint":fp(),
        "selection":{"id":"mixed","chatId":GROUP,"grantId":page["grantId"],"scope":page["scope"],"samples":samples}}),
    );
    assert_eq!(response["ok"], false);
    assert!(
        s(&response["error"]["message"]).contains("话题"),
        "{response}"
    );
    assert_eq!((h.count(), h.writes()), (0, 0));
}

#[test]
fn thread_change_before_dispatch_stops_the_write_and_wrong_receipt_never_verifies() {
    for (before, wrong_root) in [(true, false), (false, false), (false, true)] {
        let (_dir, h, mut v) = group("thread");
        h.push(answer("明早回复。"));
        h.feed(&mut v, question("omt_A", "om_target", "什么时候能确认？"));
        let a = approval(&v);
        let mut other = h.incoming.lock().unwrap()[0].clone();
        if !wrong_root {
            other["threadId"] = json!("omt_B");
        }
        if !before {
            other["messageId"] = json!("om_sent_0");
            other["parentId"] = json!("om_target");
            other["rootId"] = json!(if wrong_root {
                "om_elsewhere"
            } else {
                "om_target"
            });
            other["text"] = a["arguments"]["text"].clone();
            other["sender"]["id"] = json!(OWNER);
        }
        h.direct_reads
            .lock()
            .unwrap()
            .insert(s(&other["messageId"]).into(), ok(json!({"message":other})));
        approve(&mut v, &a["approvalId"]);
        assert_eq!(h.writes(), usize::from(!before));
        assert_ne!(
            v.agent_task(s(&a["taskId"])).unwrap()["status"],
            "completed"
        );
        assert!(
            v.known_ops(s(&a["taskId"]))
                .unwrap()
                .iter()
                .all(|op| op["status"] != "verified")
        );
        v.agent_kick();
        v.agent_tick().unwrap();
        assert_eq!(h.writes(), usize::from(!before));
    }
}
