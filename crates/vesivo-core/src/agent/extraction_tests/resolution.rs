use super::*;

fn quote(chat: &str, id: &str, parent: &str, body: &str) -> V {
    merged(
        mine(chat, id, body),
        &json!({"parentId":parent,"rootId":parent}),
    )
}

fn complete(existing: usize, owner: usize) -> V {
    answer(&json!({"tasks":[],"completed":[{"existing":existing,"owner":owner}]}).to_string())
}

fn promise(v: &mut Service, h: &Mock, chat: &str) -> V {
    collected_promise(v, h, chat, None)
}

fn collected_promise(v: &mut Service, h: &Mock, chat: &str, followup: Option<V>) -> V {
    let mut rows = vec![
        incoming(chat, "om_request", "这个工单的归属要调整吗？"),
        mine(chat, "om_promise", "好像搞错了，我看看"),
    ];
    rows.extend(followup);
    burst(v, h, rows);
    h.push(tasks(json!([{"owner":2,"context":[1],"object":"工单","title":"核对工单归属","date":null,"existing":null}])));
    flush(v, h);
    work(v)[0].clone()
}

#[test]
fn late_sync_includes_the_owners_actual_answer_to_the_first_request_only() {
    let (_dir, h, mut v) = setup();
    h.advance(4_200_000);
    let start = h.now() - 4_000_000;
    let rows = [
        (0, incoming(PERSON, "om_A", "这个工单的归属要调整吗？")),
        (105, mine(PERSON, "om_promise", "好像搞错了，我看看")),
        (126, incoming(PERSON, "om_B", "另一个问题也帮忙看看吧")),
        (159, quote(PERSON, "om_answer", "om_A", "这个已更新了")),
        (
            209,
            quote(PERSON, "om_question", "om_B", "这个指派的人对吗？"),
        ),
        (221, incoming(PERSON, "om_C", "把这两项的进度更新一下")),
        (306, quote(PERSON, "om_yes", "om_C", "好嘞")),
        (354, quote(PERSON, "om_handled", "om_C", "已办理")),
    ];
    for (offset, mut row) in rows {
        row["createTimeMs"] = json!(start + offset * 1000);
        h.incoming.lock().unwrap().push(row);
    }
    let grant = v.grants().unwrap()[0]["grantId"].clone();
    v.read_window(s(&grant), PERSON).unwrap();
    v.agent_tick().unwrap();
    for _ in 0..4 {
        h.expect_extraction();
        flush(&mut v, &h);
    }
    let requests = h.requests.lock().unwrap();
    let inputs: Vec<_> = requests
        .iter()
        .map(|r| parse(s(&r["messages"][1]["content"])).unwrap())
        .collect();
    let find = |line: &str| {
        inputs
            .iter()
            .find(|body| {
                items(&body["messages"])
                    .iter()
                    .any(|m| m["text"] == line && yes(&m["candidate"]))
            })
            .unwrap()
    };
    let first = find("好像搞错了，我看看");
    assert_eq!(items(&first["messages"]).len(), 3, "{first}");
    assert_eq!(first["messages"][2]["speaker"], "me");
    assert_eq!(first["messages"][2]["text"], "这个已更新了");
    assert_eq!(first["messages"][2]["replyTo"], 1);
    assert_eq!(first["messages"][2]["candidate"], false);
    assert!(!find("这个指派的人对吗？").to_string().contains("工单"));
    let last = find("好嘞");
    assert_eq!(last["messages"][2]["text"], "已办理");
    assert_eq!(last["messages"][2]["replyTo"], 1);
    assert!(
        inputs
            .iter()
            .all(|input| !input.to_string().contains("om_"))
    );
    drop(requests);
    assert_eq!(work(&mut v), json!([]));
    assert_eq!((h.count(), h.writes()), (4, 0));
}

#[test]
fn a_later_quote_of_the_request_closes_only_its_automatic_task_and_can_be_reopened() {
    for chat in [PERSON, GROUP] {
        let (dir, h, mut v) = setup();
        let prior = promise(&mut v, &h, chat);
        assert_eq!(prior["status"], "waiting_information");
        drop(v);
        let mut v = restore(&dir, &h);
        h.feed(&mut v, quote(chat, "om_done", "om_request", "这个已更新了"));
        h.push(complete(1, 3));
        flush(&mut v, &h);
        let body = transcript(&h);
        assert_eq!(body["open"][0]["title"], "核对工单归属", "{body}");
        assert_eq!(body["messages"][1]["text"], "好像搞错了，我看看");
        assert_eq!(body["messages"][2]["replyTo"], 1);
        assert_eq!(body["messages"][2]["canComplete"], 1);
        let done = work(&mut v);
        assert_eq!(items(&done).len(), 1);
        let t = &done[0];
        assert_eq!(t["taskId"], prior["taskId"]);
        assert_eq!(t["status"], "completed", "{t}");
        assert_eq!(t["instruction"], prior["instruction"]);
        assert_eq!(t["lastProgress"], "这个已更新了");
        assert_eq!(t["result"]["evidence"]["messageIds"], json!(["om_done"]));
        assert_ne!(t["result"]["evidence"]["confirmedBy"], "owner_gui");
        assert_eq!(v.agent_snapshot().unwrap()["overview"]["openCount"], 0);
        let detail = call(&mut v, "tasks.get", json!({"taskId":t["taskId"]}));
        let refs: Vec<_> = items(&detail["sourceMessages"])
            .iter()
            .map(|m| s(&m["messageId"]))
            .collect();
        assert_eq!(refs, ["om_request", "om_promise", "om_done"]);
        assert_eq!(
            t["result"]["evidence"]["atMs"],
            detail["sourceMessages"][2]["createTimeMs"]
        );
        assert!(n(&t["result"]["evidence"]["atMs"]) < n(&t["updatedAtMs"]));
        assert_eq!(
            v.db.query_row(
                "SELECT count(*) FROM agent_samples WHERE source='outcome'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            0
        );
        call(
            &mut v,
            "tasks.local",
            json!({"taskId":t["taskId"],"version":t["localVersion"],"action":"reopen"}),
        );
        let reopened = work(&mut v);
        assert_eq!(reopened[0]["status"], "waiting_information");
        assert!(reopened[0]["result"].is_null());
        h.feed(
            &mut v,
            quote(chat, "om_again", "om_request", "这次也处理好了"),
        );
        h.expect_extraction();
        flush(&mut v, &h);
        assert!(items(&transcript(&h)["open"]).is_empty());
        assert_eq!(work(&mut v), reopened);
        assert_eq!(h.writes(), 0);
    }
}

fn legacy(v: &Service, task: &V) {
    let key = format!("taskExtraction:{}", v.active_key().unwrap());
    let mut cfg = v.aget(&key, V::Null).unwrap();
    remove(&mut cfg, &["quoteReview"]);
    v.aset(&key, &cfg).unwrap();
    let mut t = v.agent_task(s(&task["taskId"])).unwrap();
    remove(&mut t, &["extractionObject"]);
    v.save_task(&t).unwrap();
}

#[test]
fn upgrade_does_not_retry_an_overdue_regular_analysis() {
    let (dir, h, mut v) = setup();
    let t = promise(&mut v, &h, PERSON);
    h.feed(
        &mut v,
        quote(PERSON, "om_done", "om_request", "这个已更新了"),
    );
    legacy(&v, &t);
    drop(v);
    h.advance(60_000);
    let mut v = restore(&dir, &h);
    h.push(answer("not a valid result"));
    flush(&mut v, &h);
    assert_eq!(transcript(&h)["messages"][2]["canComplete"], 1);
    assert!(transcript(&h).get("reviewOnly").is_none());
    flush(&mut v, &h);
    assert_eq!((h.count(), h.writes()), (2, 0));
    assert_eq!(work(&mut v)[0]["status"], "waiting_information");
}

#[test]
fn a_receipted_owner_approved_promise_can_be_resolved_by_a_later_manual_quote() {
    for echoed in [true, false] {
        let (_dir, h, mut v) = setup();
        v.preferences["defaultMarker"] = json!(true);
        h.push(answer("我明天整理日报"));
        h.feed(&mut v, incoming(PERSON, "om_ask", "日报呢？"));
        let a = approval(&v);
        approve(&mut v, &a["approvalId"]);
        h.push(daily(2));
        flush(&mut v, &h);
        let prior = work(&mut v);
        assert_eq!(prior[0]["instruction"], "我明天整理日报");
        if echoed {
            let row = h.sent.lock().unwrap()[0].clone();
            h.incoming.lock().unwrap().push(row);
        }
        h.feed(&mut v, quote(PERSON, "om_done", "om_ask", "整理完了。"));
        h.push(complete(1, 3));
        flush(&mut v, &h);
        let body = transcript(&h);
        assert_eq!(
            body["messages"][1]["text"], "我明天整理日报",
            "echoed={echoed} {body}"
        );
        assert_eq!(body["messages"][1]["candidate"], false);
        assert_eq!(body["messages"][2]["canComplete"], 1);
        let resolved = work(&mut v);
        assert_eq!(resolved[0]["taskId"], prior[0]["taskId"]);
        assert_eq!(resolved[0]["status"], "completed");
        assert_eq!((h.count(), h.writes()), (3, 1));
    }
}

#[test]
fn a_named_item_can_be_finished_but_a_vague_or_partial_update_leaves_it_open() {
    let (_dir, h, mut v) = setup();
    h.feed(&mut v, mine(PERSON, "om_report", "我明天整理日报"));
    h.push(daily(1));
    flush(&mut v, &h);
    let original = work(&mut v);

    h.feed(&mut v, mine(PERSON, "om_vague", "这个弄好了。"));
    h.push(complete(1, 2));
    flush(&mut v, &h);
    assert!(transcript(&h)["messages"][1].get("canComplete").is_none());
    assert_eq!(work(&mut v), original);

    h.feed(
        &mut v,
        mine(PERSON, "om_part", "日报只整理了一半，还没完成。"),
    );
    h.expect_extraction();
    flush(&mut v, &h);
    assert_eq!(transcript(&h)["messages"][2]["canComplete"], 1);
    assert_eq!(work(&mut v), original);

    h.feed(
        &mut v,
        mine(PERSON, "om_sent", "日报整理好了，已经发你了。"),
    );
    h.push(complete(1, 4));
    flush(&mut v, &h);
    let done = work(&mut v);
    assert_eq!(done[0]["status"], "completed");
    assert_eq!(
        done[0]["result"]["evidence"]["messageIds"],
        json!(["om_sent"])
    );
    assert_eq!(h.writes(), 0);
}

#[test]
fn two_tasks_with_the_same_parent_or_a_reply_to_an_unrelated_question_cannot_be_guessed() {
    let (_dir, h, mut v) = setup();
    burst(
        &mut v,
        &h,
        vec![
            incoming(GROUP, "om_both", "明天两个报表谁处理？"),
            quote(GROUP, "om_promise", "om_both", "我整理日报和月报。"),
        ],
    );
    h.push(tasks(json!([
        {"owner":2,"context":[],"object":"日报","title":"整理日报","date":null,"existing":null},
        {"owner":2,"context":[],"object":"月报","title":"整理月报","date":null,"existing":null}
    ])));
    flush(&mut v, &h);
    let prior = work(&mut v);
    assert_eq!(items(&prior).len(), 2);
    assert!(
        items(&prior)
            .iter()
            .all(|t| t["contextMessageIds"] == json!(["om_both"]))
    );
    for (index, parent) in ["om_both", "om_promise", "om_other"].iter().enumerate() {
        let reply = quote(GROUP, &format!("om_done{index}"), parent, "这个已更新了");
        if *parent == "om_other" {
            burst(
                &mut v,
                &h,
                vec![incoming(GROUP, "om_other", "另一个问题有进展吗？"), reply],
            );
        } else {
            h.feed(&mut v, reply);
        }
        h.push(complete(1, 2));
        flush(&mut v, &h);
        let body = transcript(&h);
        assert!(
            items(&body["messages"])
                .iter()
                .all(|m| m.get("canComplete").is_none())
        );
        if *parent == "om_other" {
            assert_eq!(body["open"], json!([]));
        }
        assert_eq!(work(&mut v), prior);
    }
    assert_eq!(h.writes(), 0);
}

#[test]
fn an_invalid_or_conflicting_completion_rejects_the_whole_result() {
    for invalid in [
        json!([{"existing":1,"owner":1}]), // peer
        json!([{"existing":1,"owner":2}]), // prior promise, not the current statement
        json!([{"existing":2,"owner":3}]),
        json!([{"existing":1,"owner":4}]),
        json!([{"existing":1,"owner":3,"taskId":"other"}]),
        json!([{"existing":1,"owner":3},{"existing":1,"owner":3}]),
        json!([{"existing":1,"owner":3}]), // same message also proposed as a task
        V::Null,
    ] {
        let (_dir, h, mut v) = setup();
        let original = promise(&mut v, &h, PERSON);
        h.feed(
            &mut v,
            quote(PERSON, "om_done", "om_request", "这个已更新了"),
        );
        let reply = json!({"tasks":[{"owner":3,"context":[],"title":"更新这个","object":"这个","date":null,"existing":null}],"completed":invalid});
        h.push(answer(&reply.to_string()));
        flush(&mut v, &h);
        assert_eq!(work(&mut v), json!([original]), "{invalid}");
        assert_eq!(h.writes(), 0);
    }
}

#[test]
fn deleting_either_end_of_the_quote_during_analysis_prevents_a_completion() {
    for id in ["om_request", "om_promise", "om_done"] {
        let (root, h, mut v) = setup();
        let original = promise(&mut v, &h, PERSON);
        h.feed(
            &mut v,
            quote(PERSON, "om_done", "om_request", "这个已更新了"),
        );
        let db = message_db(&root, &v);
        *h.before_model_return.lock().unwrap() = Some(Box::new(move || {
            assert_eq!(db.execute("UPDATE messages SET message_json=json_set(message_json,'$.deleted',json('true')) WHERE message_id=?",[id]).unwrap(),1);
        }));
        h.push(complete(1, 3));
        flush(&mut v, &h);
        assert_eq!(work(&mut v), json!([original]));
        assert_eq!((h.count(), h.writes()), (2, 0));
    }
}

#[test]
fn upgrade_checks_only_a_still_open_quoted_commitment_once_and_cannot_create_work() {
    for mode in ["completed", "not_found", "invalid", "paused", "unrelated"] {
        let (dir, h, mut v) = setup();
        let reply = if mode == "unrelated" {
            mine(PERSON, "om_done", "这个已更新了")
        } else {
            quote(PERSON, "om_done", "om_request", "这个已更新了")
        };
        let prior = if mode == "completed" {
            // In the reported case the worker created the task *after*
            // collecting the owner's answer in that very same poll.
            collected_promise(&mut v, &h, PERSON, Some(reply))
        } else {
            let task = promise(&mut v, &h, PERSON);
            h.feed(&mut v, reply);
            task
        };
        // The old worker consumed the quote without resolving a task.
        h.expect_extraction();
        flush(&mut v, &h);
        legacy(&v, &prior);
        let before = work(&mut v);
        let cfg = v.agent_snapshot().unwrap()["taskExtraction"].clone();
        drop(v);
        let mut v = restore(&dir, &h);
        assert_eq!(h.count(), 2);
        assert_eq!(v.agent_snapshot().unwrap()["taskExtraction"], cfg);
        match mode {
            "paused" => {
                call(&mut v,"tasks.local",json!({"taskId":prior["taskId"],"version":before[0]["localVersion"],"action":"pause"}));
            }
            "unrelated" => {}
            "invalid" => h.push(tasks(json!([{"owner":3,"context":[],"title":"更新这个","object":"这个","date":null,"existing":null}]))),
            "not_found" => h.expect_extraction(),
            _ => h.push(complete(1,3)),
        }
        flush(&mut v, &h);
        let after = work(&mut v);
        if mode == "paused" || mode == "unrelated" {
            assert_eq!(h.count(), 2);
            assert_eq!(
                after[0]["status"],
                if mode == "paused" {
                    "paused"
                } else {
                    "waiting_information"
                }
            );
        } else {
            assert_eq!(h.count(), 3, "{mode}");
            let body = transcript(&h);
            assert_eq!(body["reviewOnly"], true);
            assert_eq!(body["messages"][2]["canComplete"], 1);
            assert_eq!(body["messages"][2]["replyTo"], 1);
            assert_eq!(items(&body["open"]).len(), 1);
            assert!(!body.to_string().contains("om_"));
            if mode == "completed" {
                assert_eq!(after[0]["status"], "completed");
                assert_eq!(after[0]["taskId"], prior["taskId"]);
                assert!(n(&after[0]["result"]["evidence"]["atMs"]) < n(&prior["createdAtMs"]));
                assert_eq!(
                    after[0]["result"]["evidence"]["messageIds"],
                    json!(["om_done"])
                );
            } else {
                assert_eq!(before, after);
            }
        }
        let calls = h.count();
        drop(v);
        let mut v = restore(&dir, &h);
        flush(&mut v, &h);
        assert_eq!(work(&mut v), after);
        assert_eq!((h.count(), h.writes()), (calls, 0));
    }
}
