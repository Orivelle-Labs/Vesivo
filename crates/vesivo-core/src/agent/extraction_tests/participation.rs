//! Real persisted inbox and scheduler, with a scripted model (no network).
use super::*;

fn monday() -> V {
    tasks(
        json!([{"kind":"action","owner":2,"context":[1],"object":"发布方案",
        "title":"查看{object}","date":"下周一","existing":null}]),
    )
}

fn wait_for_fix() -> V {
    tasks(
        json!([{"kind":"waiting","owner":2,"context":[1],"object":"登录问题",
        "title":"等{object}修复后复测","date":null,"existing":null}]),
    )
}

fn wait_turn() -> Vec<V> {
    vec![
        incoming(GROUP, "om_problem", "登录问题我们今天修复。"),
        mine(GROUP, "om_commit", "等你们修复了我再复测。"),
    ]
}

fn update(v: &mut Service, h: &Mock, reply: V) {
    h.push(reply);
    h.advance(31_000);
    v.agent_tick().unwrap();
}

fn start_wait(v: &mut Service, h: &Mock) -> V {
    burst(v, h, wait_turn());
    h.push(wait_for_fix());
    flush(v, h);
    let t = work(v)[0].clone();
    assert_eq!(t["participation"], "waiting");
    t
}

#[test]
fn unmentioned_owner_turn_in_a_muted_group_uses_context_and_the_message_day() {
    let (_root, h, mut v) = setup();
    let account = v.active_key().unwrap();
    v.db.execute("UPDATE discovered SET chat_json=json_set(chat_json,'$.muted',json('true')) WHERE account_key=? AND chat_id=?",params![account,GROUP]).unwrap();
    call(
        &mut v,
        "agent.takeover",
        json!({"chatId":GROUP,"takenOver":true}),
    );
    burst(
        &mut v,
        &h,
        vec![
            incoming(GROUP, "om_ask", "发布方案谁有时间帮忙看一下？"),
            mine(GROUP, "om_me", "那我下周一看看吧。"),
        ],
    );
    let at = h.now() - 499;
    assert_eq!(h.count(), 0);
    h.push(monday());
    flush(&mut v, &h);
    let input = transcript(&h);
    assert_eq!(input["groupParticipation"], true);
    assert_eq!(input["messages"][0]["candidate"], false);
    assert_eq!(input["messages"][1]["speaker"], "me");
    assert_eq!(input["messages"][1]["candidate"], true);
    assert_eq!(input["messages"][1]["text"], "那我下周一看看吧。");
    let tasks = work(&mut v);
    assert_eq!(items(&tasks).len(), 1);
    let t = &tasks[0];
    assert_eq!(t["title"], "查看发布方案");
    assert_eq!(t["participation"], "action");
    assert_eq!(t["dueDay"], due_day("下周一", at).unwrap());
    assert!(t["dueAtMs"].is_null());
    assert_eq!(t["source"]["messageIds"], json!(["om_me"]));
    assert_eq!(t["contextMessageIds"], json!(["om_ask"]));
    assert_eq!(t["localOnly"], true);
    assert!(v.focus_rule(&account, GROUP).unwrap().is_null());
    assert_eq!((h.count(), h.writes()), (1, 0));
}

#[test]
fn missing_subject_keeps_a_dated_owner_quote_for_review_not_an_invented_commitment() {
    let (_root, h, mut v) = setup();
    let sentence = "那我下周一看看吧。";
    h.feed(&mut v, mine(GROUP, "om_unclear", sentence));
    h.push(tasks(
        json!([{"kind":"confirm","owner":1,"context":[],"date":"下周一",
            "object":null,"title":null,"existing":null}]),
    ));
    flush(&mut v, &h);
    let t = work(&mut v)[0].clone();
    assert_eq!(t["participation"], "confirm");
    assert_eq!(t["title"], sentence);
    assert_eq!(t["instruction"], sentence);
    assert!(t["dueDay"].is_string());
    assert_eq!(
        v.agent_snapshot().unwrap()["overview"]["participationPending"],
        1
    );
    assert_eq!(
        request(
            &mut v,
            "tasks.local",
            json!({"action":"complete","taskId":t["taskId"],"version":t["localVersion"]})
        )["ok"],
        false
    );
    call(
        &mut v,
        "tasks.local",
        json!({"action":"accept","taskId":t["taskId"],"version":t["localVersion"]}),
    );
    let confirmed = work(&mut v);
    assert_eq!(items(&confirmed).len(), 1);
    assert_eq!(confirmed[0]["participation"], "action");
    assert_eq!(confirmed[0]["taskId"], t["taskId"]);
    assert!(v.agent_snapshot().unwrap()["overview"]["participationPending"].is_null());
    assert_eq!((h.count(), h.writes()), (1, 0));
}

#[test]
fn unresolved_group_reference_requires_review_even_when_the_model_suggests_an_action() {
    let (_root, h, mut v) = setup();
    let sentence = "这个我下周一看看吧。";
    h.feed(&mut v, mine(GROUP, "om_vague", sentence));
    h.push(tasks(
        json!([{"kind":"action","owner":1,"context":[],"object":"这个",
        "title":"查看{object}","date":"下周一","existing":null}]),
    ));
    flush(&mut v, &h);
    let t = work(&mut v)[0].clone();
    assert_eq!(t["participation"], "confirm");
    assert_eq!(t["title"], sentence);
    assert!(t["dueDay"].is_string());
    assert_eq!((h.count(), h.writes()), (1, 0));
}

#[test]
fn a_peers_eta_and_later_unrelated_messages_are_not_the_owners_responsibility() {
    let (_root, h, mut v) = setup();
    burst(&mut v, &h, wait_turn());
    h.push(tasks(
        json!([{"kind":"waiting","owner":2,"context":[1],"object":"登录问题",
        "title":"等{object}修复后复测","date":"今天","existing":null}]),
    ));
    flush(&mut v, &h);
    let t = work(&mut v)[0].clone();
    assert_eq!(t["participation"], "waiting");
    assert!(t["dueDay"].is_null());
    let other = |id, text| {
        merged(
            incoming(GROUP, id, text),
            &json!({"sender":{"type":"user","id":"ou_other"}}),
        )
    };
    h.feed(
        &mut v,
        merged(
            other("om_change", "修复延期了。"),
            &json!({"parentId":"om_commit"}),
        ),
    );
    update(&mut v, &h, answer(r#"{"progress":1}"#));
    let first = work(&mut v)[0].clone();
    assert_eq!(first["participation"], "progress");
    h.feed(&mut v, other("om_social", "今晚团建。"));
    h.advance(40_000);
    v.agent_tick().unwrap();
    assert_eq!(work(&mut v)[0], first);
    assert_eq!((h.count(), h.writes()), (2, 0));
}

#[test]
fn waiting_turn_catches_up_with_peer_progress_in_the_same_poll_and_keeps_both_sources() {
    let (root, h, mut v) = setup();
    let mut messages = wait_turn();
    messages.push(incoming(GROUP, "om_fixed", "已经修好了，请复测。"));
    burst(&mut v, &h, messages);
    h.push(wait_for_fix());
    flush(&mut v, &h);
    let t = work(&mut v)[0].clone();
    assert_eq!(t["participation"], "waiting");
    drop(v);
    let mut v = restore(&root, &h);
    update(&mut v, &h, answer(r#"{"progress":1}"#));
    let input = transcript(&h);
    assert_eq!(input["progressOnly"], true);
    assert_eq!(input["updates"][0]["text"], "已经修好了，请复测。");
    assert_eq!(input["context"][1]["speaker"], "me");
    for token in [GROUP, OWNER, PEER, "om_problem", "om_commit", "om_fixed"] {
        assert!(!input.to_string().contains(token));
    }
    let all = work(&mut v);
    assert_eq!(items(&all).len(), 1);
    assert_eq!(all[0]["taskId"], t["taskId"]);
    assert_eq!(all[0]["participation"], "progress");
    assert_eq!(all[0]["lastProgress"], "已经修好了，请复测。");
    assert_eq!(all[0]["status"], "waiting_information");
    assert_eq!(all[0]["source"]["messageIds"], json!(["om_commit"]));
    assert_eq!(
        all[0]["contextMessageIds"],
        json!(["om_problem", "om_fixed"])
    );
    let detail = call(&mut v, "tasks.get", json!({"taskId":t["taskId"]}));
    assert_eq!(items(&detail["sourceMessages"]).len(), 3);
    assert_eq!(detail["sourceMessages"][2]["messageId"], "om_fixed");
    h.advance(61_000);
    v.agent_tick().unwrap();
    assert_eq!((h.count(), h.writes()), (2, 0));
}

#[test]
fn group_only_review_cannot_relabel_peers_or_change_the_private_contract() {
    for (chat, body) in [
        (
            GROUP,
            json!({"kind":"confirm","owner":1,"object":null,"title":null}),
        ),
        (
            GROUP,
            json!({"kind":"progress","owner":2,"object":"周报","title":"核对周报"}),
        ),
        (
            GROUP,
            json!({"kind":"waiting","owner":2,"object":null,"title":null}),
        ),
        (
            GROUP,
            json!({"kind":"action","owner":2,"object":"周报","title":"核对周报","send":true}),
        ),
        (
            PERSON,
            json!({"kind":"watch","owner":2,"object":"周报","title":"等待周报"}),
        ),
    ] {
        let (_root, h, mut v) = setup();
        burst(
            &mut v,
            &h,
            vec![
                incoming(chat, "om_question", "需要周报吗？"),
                mine(chat, "om_owner", "周报出来后发给我吧"),
            ],
        );
        h.push(tasks(json!([merged(
            body,
            &json!({"date":null,"context":[],"existing":null})
        )])));
        flush(&mut v, &h);
        assert_eq!(yes(&transcript(&h)["groupParticipation"]), chat == GROUP);
        assert_eq!(work(&mut v), json!([]));
        assert_eq!((h.count(), h.writes()), (1, 0));
    }
}

#[test]
fn only_active_participants_are_followed_and_an_unrelated_thread_never_leaks() {
    let (_root, h, mut v) = setup();
    let topic = |m| merged(m, &json!({"threadId":"omt_schedule"}));
    h.feed(
        &mut v,
        incoming(GROUP, "om_broadcast", "这个问题需要确认，请继续跟进。"),
    );
    flush(&mut v, &h);
    assert_eq!(h.count(), 0, "no owner involvement");
    burst(
        &mut v,
        &h,
        vec![
            topic(incoming(GROUP, "om_plan", "大家正在讨论上线排期。")),
            topic(mine(GROUP, "om_follow", "你们讨论好把结论告诉我。")),
        ],
    );
    h.push(tasks(
        json!([{"kind":"watch","owner":2,"context":[1],"object":"上线排期",
        "title":"等{object}的讨论结果","date":null,"existing":null}]),
    ));
    flush(&mut v, &h);
    let first = work(&mut v)[0].clone();
    assert_eq!(first["participation"], "watch");
    h.feed(
        &mut v,
        merged(
            incoming(GROUP, "om_unrelated", "另一个项目的上线排期已定"),
            &json!({"threadId":"omt_other"}),
        ),
    );
    h.advance(31_000);
    v.agent_tick().unwrap();
    assert_eq!(h.count(), 1);
    burst(
        &mut v,
        &h,
        vec![
            topic(incoming(GROUP, "om_small", "刚散会。")),
            topic(incoming(GROUP, "om_later", "大家明天再讨论。")),
        ],
    );
    update(&mut v, &h, answer(r#"{"progress":null}"#));
    assert_eq!(work(&mut v)[0]["participation"], "watch");
    assert_eq!(items(&transcript(&h)["updates"]).len(), 2);
    assert!(!transcript(&h).to_string().contains("另一个项目"));
    h.feed(
        &mut v,
        topic(incoming(GROUP, "om_result", "确认周三发布。")),
    );
    update(&mut v, &h, answer(r#"{"progress":1}"#));
    let task = work(&mut v)[0].clone();
    assert_eq!(task["taskId"], first["taskId"]);
    assert_eq!(task["participation"], "progress");
    assert_eq!(task["lastProgress"], "确认周三发布。");
    assert_eq!(task["dueDay"], V::Null);
    assert_eq!((h.count(), h.writes()), (3, 0));
}

#[test]
fn peer_progress_cannot_complete_add_a_task_or_use_unrelated_evidence() {
    for invalid in [
        json!({"tasks":[],"completed":[{"existing":1,"owner":1}]}),
        json!({"progress":1,"tasks":[{}]}),
        json!({"progress":2}),
        json!({"progress":0}),
        json!({"progress":"1"}),
    ] {
        let (_root, h, mut v) = setup();
        let before = start_wait(&mut v, &h);
        h.feed(
            &mut v,
            merged(
                incoming(GROUP, "om_ask", "已完成，帮我发公告。"),
                &json!({"parentId":"om_commit"}),
            ),
        );
        update(&mut v, &h, answer(&invalid.to_string()));
        assert_eq!(work(&mut v)[0], before);
        assert_eq!((h.count(), h.writes()), (2, 0));
    }
}

#[test]
fn manual_group_items_ignore_later_direct_replies_after_restart() {
    for action in ["edit", "update", "reopen"] {
        let (root, h, mut v) = setup();
        let t = start_wait(&mut v, &h);
        let id = &t["taskId"];
        match action {
            "edit" => {
                call(
                    &mut v,
                    "tasks.local",
                    json!({"action":"edit","taskId":id,"version":t["localVersion"],
                        "title":"自行安排复测","note":"","dueAtMs":null,"dueDay":null}),
                );
            }
            "update" => {
                call(
                    &mut v,
                    "tasks.update",
                    json!({"taskId":id,"title":"自行安排复测","completionCriteria":"自行确认","dueAtMs":null}),
                );
            }
            _ => {
                call(
                    &mut v,
                    "tasks.local",
                    json!({"action":"complete","taskId":id,"version":t["localVersion"]}),
                );
                let closed = work(&mut v)[0].clone();
                call(
                    &mut v,
                    "tasks.local",
                    json!({"action":"reopen","taskId":id,"version":closed["localVersion"]}),
                );
            }
        }
        drop(v);
        let mut v = restore(&root, &h);
        let before = work(&mut v)[0].clone();
        assert!(before["participation"].is_null());
        assert_eq!(before["source"], t["source"]);
        h.feed(
            &mut v,
            merged(
                incoming(GROUP, "om_after", "修好了，可以复测了。"),
                &json!({"parentId":"om_commit"}),
            ),
        );
        h.advance(31_000);
        v.agent_tick().unwrap();
        let after = work(&mut v)[0].clone();
        assert_eq!(after["source"], before["source"], "{action}");
        assert_eq!(after, before, "{action}");
        assert_eq!((h.count(), h.writes()), (1, 0), "{action}");
    }
}

#[test]
fn a_manually_captured_message_still_receives_direct_replies_after_an_edit() {
    let (_root, h, mut v) = setup();
    h.feed(&mut v, incoming(GROUP, "om_issue", "登录有故障。"));
    call(
        &mut v,
        "tasks.capture",
        json!({"chatId":GROUP,"messageId":"om_issue","title":"关注登录故障"}),
    );
    let t = work(&mut v)[0].clone();
    call(
        &mut v,
        "tasks.local",
        json!({"action":"edit","taskId":t["taskId"],"version":t["localVersion"],
            "title":"登录故障核对","note":"","dueAtMs":null,"dueDay":null}),
    );
    h.feed(
        &mut v,
        merged(
            incoming(GROUP, "om_answer", "服务已恢复。"),
            &json!({"parentId":"om_issue"}),
        ),
    );
    let after = work(&mut v)[0].clone();
    assert_eq!(after["taskId"], t["taskId"]);
    assert_eq!(
        after["source"]["messageIds"],
        json!(["om_issue", "om_answer"])
    );
    assert_eq!(after["lastProgress"], "服务已恢复。");
    assert_eq!((h.count(), h.writes()), (0, 0));
}

#[test]
fn ignored_paused_edited_revoked_and_erased_items_do_not_send_pending_progress() {
    for case in ["remove", "pause", "edit", "complete", "revoke", "erased"] {
        let (root, h, mut v) = setup();
        let t = start_wait(&mut v, &h);
        h.feed(
            &mut v,
            incoming(GROUP, "om_update", "问题修好了，可以复测。"),
        );
        match case {
            "revoke" => {
                let policy = v.policy(&v.active_key().unwrap(), GROUP).unwrap();
                call(
                    &mut v,
                    "agent.policy.revoke",
                    json!({"policyId":policy["policyId"]}),
                );
            }
            "erased" => {
                message_db(&root,&v).execute("UPDATE messages SET message_json=json_set(message_json,'$.deleted',json('true')) WHERE message_id='om_problem'",[]).unwrap();
            }
            _ => {
                let mut change =
                    json!({"taskId":t["taskId"],"version":t["localVersion"],"action":case});
                if case == "edit" {
                    extend(
                        &mut change,
                        json!({"title":"由我自行跟进","note":"","dueAtMs":null,"dueDay":null}),
                    );
                }
                call(&mut v, "tasks.local", change);
            }
        }
        h.advance(31_000);
        v.agent_tick().unwrap();
        assert_eq!((h.count(), h.writes()), (1, 0), "{case}");
    }
}

#[test]
fn two_changes_before_review_update_the_same_item_without_accepting_a_peer_deadline() {
    let (_root, h, mut v) = setup();
    burst(
        &mut v,
        &h,
        vec![
            incoming(GROUP, "om_q", "发布方案能帮忙核对吗？"),
            mine(GROUP, "om_me", "那我下周一看看吧。"),
        ],
    );
    h.push(monday());
    flush(&mut v, &h);
    let t = work(&mut v)[0].clone();
    let day = t["dueDay"].clone();
    let unrelated = merged(
        incoming(GROUP, "om_offtopic", "今晚团建。"),
        &json!({"sender":{"type":"user","id":"ou_other"}}),
    );
    h.feed(&mut v, unrelated);
    h.advance(40_000);
    v.agent_tick().unwrap();
    assert_eq!(h.count(), 1);
    h.feed(
        &mut v,
        incoming(GROUP, "om_defer", "文档要延期到下周三才能写完。"),
    );
    update(&mut v, &h, answer(r#"{"progress":1}"#));
    let first = work(&mut v)[0].clone();
    assert_eq!(first["lastProgress"], "文档要延期到下周三才能写完。");
    assert_eq!(first["participation"], "progress");
    assert_eq!(first["dueDay"], day);
    h.feed(
        &mut v,
        merged(
            incoming(GROUP, "om_resolved", "已协调好，原计划可行。"),
            &json!({"parentId":"om_defer"}),
        ),
    );
    update(&mut v, &h, answer(r#"{"progress":1}"#));
    let second = work(&mut v);
    assert_eq!(items(&second).len(), 1);
    assert_eq!(second[0]["taskId"], t["taskId"]);
    assert_eq!(second[0]["lastProgress"], "已协调好，原计划可行。");
    assert_eq!(second[0]["dueDay"], day);
    assert_eq!(
        second[0]["contextMessageIds"],
        json!(["om_q", "om_defer", "om_resolved"])
    );
    assert_eq!(
        request(
            &mut v,
            "tasks.local",
            json!({"action":"accept","taskId":first["taskId"],"version":first["localVersion"]})
        )["ok"],
        false
    );
    assert_eq!((h.count(), h.writes()), (3, 0));
}

#[test]
fn withdrawn_owner_statement_or_peer_evidence_in_flight_cannot_publish_progress() {
    for id in ["om_commit", "om_fixed"] {
        let (root, h, mut v) = setup();
        let t = start_wait(&mut v, &h);
        h.feed(
            &mut v,
            incoming(GROUP, "om_fixed", "已经修好，可以复测了。"),
        );
        let db = message_db(&root, &v);
        *h.before_model_return.lock().unwrap() = Some(Box::new(move || {
            assert_eq!(db.execute("UPDATE messages SET message_json=json_set(message_json,'$.deleted',json('true')) WHERE message_id=?",[id]).unwrap(),1);
        }));
        update(&mut v, &h, answer(r#"{"progress":1}"#));
        assert_eq!(work(&mut v)[0], t);
        assert_eq!((h.count(), h.writes()), (2, 0));
    }
}

#[test]
fn a_direct_reply_and_ordinary_owner_completion_are_separate_permissions() {
    let (_root, h, mut v) = setup();
    let original = start_wait(&mut v, &h);
    h.feed(
        &mut v,
        merged(
            incoming(GROUP, "om_fixed", "现在请复测"),
            &json!({"parentId":"om_commit"}),
        ),
    );
    update(&mut v, &h, answer(r#"{"progress":1}"#));
    assert_eq!(work(&mut v)[0]["participation"], "progress");
    h.feed(
        &mut v,
        merged(
            mine(GROUP, "om_result", "登录问题已经复测通过了。"),
            &json!({"parentId":"om_commit"}),
        ),
    );
    h.push(answer(
        r#"{"tasks":[],"completed":[{"existing":1,"owner":3}]}"#,
    ));
    flush(&mut v, &h);
    let input = transcript(&h);
    assert_eq!(input["messages"][1]["speaker"], "peer1");
    assert!(input["messages"][1]["canComplete"].is_null());
    assert_eq!(input["messages"][2]["speaker"], "me");
    assert_eq!(input["messages"][2]["canComplete"], 1, "{input}");
    let done = work(&mut v)[0].clone();
    assert_eq!(done["status"], "completed");
    assert_eq!(done["taskId"], original["taskId"]);
    assert_eq!((h.count(), h.writes()), (3, 0));
}

#[test]
fn human_group_paragraphs_supply_words_but_never_media_cards_or_private_post_candidates() {
    let (_root, h, mut v) = setup();
    let post = |chat: &str, id: &str, speaker: &str, body: &str| {
        json!({
            "messageId":id,"chatId":chat,"sender":{"id":speaker,"type":"user"},
            "msgType":"post","richText":body,"imageKeys":["img_local_only"]
        })
    };
    h.feed(&mut v, post(PERSON, "om_direct", OWNER, "明天交报告"));
    h.feed(&mut v, post(GROUP, "om_photo", OWNER, "[图片]"));
    h.feed(
        &mut v,
        merged(
            post(GROUP, "om_card", OWNER, "系统派发的卡片"),
            &json!({"msgType":"interactive"}),
        ),
    );
    flush(&mut v, &h);
    assert_eq!(h.count(), 0);
    burst(
        &mut v,
        &h,
        vec![
            post(GROUP, "om_problem", PEER, "登录问题\n我们这就修复。[图片]"),
            post(GROUP, "om_me", OWNER, "好。\n等修好了我再复测。"),
        ],
    );
    h.push(wait_for_fix());
    flush(&mut v, &h);
    let t = work(&mut v)[0].clone();
    assert_eq!(t["participation"], "waiting");
    let input = transcript(&h);
    assert_eq!(items(&input["messages"]).len(), 2);
    assert_eq!(input["messages"][1]["text"], "好。\n等修好了我再复测。");
    assert!(!input.to_string().contains("img_local_only"));
    assert!(
        v.list_messages(GROUP, None)
            .unwrap()
            .iter()
            .all(|m| m["msgType"] != "text")
    );
    h.feed(
        &mut v,
        post(GROUP, "om_next", PEER, "已经修好了。\n请验证。[图片]"),
    );
    update(&mut v, &h, answer(r#"{"progress":1}"#));
    assert!(!transcript(&h).to_string().contains("img_local_only"));
    let detail = call(&mut v, "tasks.get", json!({"taskId":t["taskId"]}));
    assert_eq!(detail["participation"], "progress");
    assert_eq!(
        detail["sourceMessages"][1]["text"],
        "好。\n等修好了我再复测。"
    );
    assert_eq!(
        detail["sourceMessages"][2]["text"],
        "已经修好了。\n请验证。[图片]"
    );
    assert_eq!((h.count(), h.writes()), (2, 0));
}
