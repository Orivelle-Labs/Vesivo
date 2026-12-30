use super::*;

#[path = "owner_fact_tests.rs"]
mod facts;
#[path = "human_handling_tests.rs"]
mod human_handling_tests;

const QUESTION: &str =
    r#"{"decision":"这次你希望怎么安排？","suggestions":["先保留原状","采用新方案","暂不决定"]}"#;
const NO_REPLY: &str = r#"{"basis":"noReply"}"#;

const SIGNUP: &str = r#"{"decision":"这次活动你打算报名吗？","suggestions":["参加","不参加"]}"#;

fn announcement(body: &str) -> V {
    merged(
        incoming(GROUP, "om_signup", body),
        &json!({"mentionsAll":true}),
    )
}

#[test]
fn equivalent_group_announcements_reach_the_first_pass_with_identical_paragraphs() {
    let plain = "春季内购来啦！ @_all\n名额抢完即止。\n确认收货后再评价 https://team.feishu.cn/wiki/Example123?from=from_copylink";
    let post = "<p>春季内购来啦！ @_all </p><p>名额抢完即止。</p><p>确认收货后再评价 https://team.feishu.cn/wiki/Example123?from=from_copylink</p>";
    let mut inputs = Vec::new();
    for body in [plain, post] {
        let (_dir, h, mut v) = setup();
        automatic(&mut v);
        h.decide(answer(NO_REPLY));
        h.feed(&mut v, announcement(body));
        let held = no_reply_suggestion(&v, &h, 1);
        assert_eq!(held["incoming"], plain.replace("@_all", "@所有人"));
        let req = h.decision_requests.lock().unwrap()[0].clone();
        let data = parse(s(&req["messages"][1]["content"])).unwrap();
        let row = &data["messages"][0];
        assert_eq!(row["text"], plain);
        assert_eq!(row["mentionsAll"], true);
        assert_eq!(row["current"], true);
        inputs.push(data);
    }
    assert_eq!(inputs[0], inputs[1]);
}

#[test]
fn optional_signup_can_end_without_drafting_even_after_an_owner_answer() {
    for stage in ["decision", "writer", "review"] {
        let (dir, h, mut v) = setup();
        automatic(&mut v);
        h.decide(answer(SIGNUP));
        h.feed(&mut v, announcement("@_all 周五活动，有意者请在群里报名。"));
        let old = pending(&v, &h);
        assert_eq!(old["canReconsiderReply"], true);
        assert_eq!(old["suggestions"], json!(["参加", "不参加"]));
        assert!(
            !h.decision_requests.lock().unwrap()[0]
                .to_string()
                .contains("noReplyOption")
        );
        let params = respond(&old, "不参加");
        call(&mut v, "tasks.inbox", params.clone());
        let queued = first(&v);
        assert_eq!(queued["status"], "queued");
        assert_eq!(queued["canReconsiderReply"], true);
        assert!(queued["decisionAnswerVersion"].is_null());
        drop(v);
        let mut v = restore(&dir, &h);
        if stage == "decision" {
            h.decide(answer(NO_REPLY));
        } else {
            h.decide(answer(r#"{"basis":"answered","facts":[]}"#));
            if stage == "writer" {
                h.push(answer(r#"{"skip":true}"#));
            } else {
                h.push(answer("这次不参加了。"));
                h.fact_answers.lock().unwrap().push_back(answer(NO_REPLY));
            }
        }
        v.agent_tick().unwrap();
        let t = waiting_for_owner(&v, &h);
        assert_eq!(t["ownerReview"], "skip", "{stage} {t}");
        assert_eq!(t["status"], "waiting_owner");
        for k in [
            "ownerNote",
            "ownerQuestion",
            "suggestions",
            "noReplyOption",
            "question",
            "renewedAtMs",
        ] {
            assert!(t[k].is_null(), "{k} {t}");
        }
        assert_eq!(
            (h.checks(), h.count()),
            (2, usize::from(stage != "decision"))
        );
        let input = parse(s(
            &h.decision_requests.lock().unwrap()[1]["messages"][1]["content"],
        ))
        .unwrap();
        assert_eq!(input["canSuggestNoReply"], true);
        assert_eq!(input["ownerNote"], "不参加");
        assert_eq!(input["ownerQuestion"], old["question"]);
        assert!(input.get("suggestions").is_none());
        assert_eq!(request(&mut v, "tasks.inbox", params)["ok"], false);
        call(&mut v, "tasks.inbox", inbox_choice(&t, "dismiss", ""));
        assert_eq!(first(&v)["status"], "cancelled");
        assert_eq!(h.writes(), 0);
    }
}

#[test]
fn optional_signup_only_drafts_when_a_response_is_due() {
    for (message, note, expected) in [
        ("有意参加周五活动的请在群里报名。", "参加", "我报名参加。"),
        ("参加与否每个人都请在群里回复。", "不参加", "这次不参加了。"),
        (
            "有意参加周五活动的请在群里报名。",
            "请告诉大家我不参加。",
            "这次不参加了。",
        ),
    ] {
        let (dir, h, mut v) = setup();
        automatic(&mut v);
        h.decide(answer(SIGNUP));
        h.feed(&mut v, announcement(&format!("@_all {message}")));
        drop(v);
        let mut v = restore(&dir, &h);
        let t = pending(&v, &h);
        assert_eq!(t["suggestions"], json!(["参加", "不参加"]));
        call(&mut v, "tasks.inbox", respond(&t, note));
        h.decide(answer(r#"{"basis":"answered","facts":[]}"#));
        h.push(answer(expected));
        v.agent_tick().unwrap();
        assert_eq!(approval(&v)["arguments"]["text"], expected);
        assert_eq!((h.checks(), h.count()), (2, 1));
        assert_eq!(h.writes(), 0);
    }
}

#[test]
fn optional_signup_can_be_declined_in_a_private_invitation_but_a_fact_is_not_a_decision() {
    for (choice, optional) in [
        (SIGNUP, true),
        (
            r#"{"fact":"你已经报名了吗？","suggestions":["报了","没有"]}"#,
            false,
        ),
    ] {
        let (_dir, h, mut v) = setup();
        h.decide(answer(choice));
        h.feed(
            &mut v,
            incoming(PERSON, "om_volunteer", "周五活动，想参加的话告诉我。"),
        );
        let asked = pending(&v, &h);
        assert_eq!(yes(&asked["canReconsiderReply"]), optional);
        if optional {
            h.decide(answer(NO_REPLY));
            call(&mut v, "tasks.inbox", respond(&asked, "这次不去了"));
            v.agent_tick().unwrap();
            no_reply_suggestion(&v, &h, 2);
        }
    }
}

#[test]
fn optional_signup_can_be_dismissed_directly_without_claiming_the_owner_declined() {
    let (_dir, h, mut v) = setup();
    h.decide(answer(SIGNUP));
    h.feed(&mut v, announcement("@_all 周五活动，有意者请在群里报名。"));
    let t = pending(&v, &h);
    call(&mut v, "tasks.inbox", inbox_choice(&t, "dismiss", ""));
    let done = first(&v);
    assert_eq!(done["status"], "cancelled");
    assert!(done["ownerNote"].is_null() && done["ownerQuestion"].is_null());
    assert_eq!((h.checks(), h.count(), h.writes()), (1, 0, 0));
}

#[test]
fn optional_signup_changed_to_mandatory_rsvp_invalidates_the_pending_confirmation() {
    let (_dir, h, mut v) = setup();
    automatic(&mut v);
    h.decide(answer(SIGNUP));
    h.feed(&mut v, announcement("@_all 周五活动，有意者请在群里报名。"));
    let question = pending(&v, &h);
    h.decide(answer(NO_REPLY));
    call(&mut v, "tasks.inbox", respond(&question, "不参加"));
    v.agent_tick().unwrap();
    let skip = no_reply_suggestion(&v, &h, 2);
    h.decide(answer(SIGNUP));
    h.feed(
        &mut v,
        merged(
            incoming(GROUP, "om_rsvp", "@_all 补充一下，不参加的同事也请回复。"),
            &json!({"mentionsAll":true,"parentId":"om_signup"}),
        ),
    );
    let fresh = pending(&v, &h);
    assert_eq!(fresh["taskId"], skip["taskId"]);
    assert_eq!(
        request(&mut v, "tasks.inbox", inbox_choice(&skip, "dismiss", ""))["ok"],
        false
    );
    assert_eq!((h.count(), h.writes()), (0, 0));
}

#[test]
fn optional_signup_restores_old_buttons_as_answers_without_running_or_dismissing() {
    let (dir, h, mut v) = setup();
    h.decide(answer(SIGNUP));
    h.feed(&mut v, announcement("@_all 有意参加者请报名。"));
    let mut old = v.agent_task(s(&first(&v)["taskId"])).unwrap();
    old["suggestions"] = json!(["参加"]);
    old["noReplyOption"] = json!("不参加");
    v.save_task(&old).unwrap();
    drop(v);
    let mut v = restore(&dir, &h);
    let pending_card = pending(&v, &h);
    assert_eq!(pending_card["suggestions"], json!(["参加", "不参加"]));
    assert!(pending_card.get("noReplyOption").is_none());
    assert_eq!(
        request(&mut v, "tasks.inbox", inbox_choice(&old, "dismiss", ""))["ok"],
        false
    );
    assert_eq!((h.checks(), h.count(), h.writes()), (1, 0, 0));
    drop(v);
    let mut v = restore(&dir, &h);
    assert_eq!(
        first(&v)["informationVersion"],
        pending_card["informationVersion"]
    );
    h.decide(answer(NO_REPLY));
    call(&mut v, "tasks.inbox", respond(&pending_card, "不参加"));
    v.agent_tick().unwrap();
    no_reply_suggestion(&v, &h, 2);
}

#[test]
fn optional_signup_with_an_outstanding_personal_step_is_not_finished_by_declining() {
    let (_dir, h, mut v) = setup();
    automatic(&mut v);
    h.decide(answer(SIGNUP));
    h.feed(
        &mut v,
        announcement("@_all 下次活动自愿报名。已领取试用品的同事仍需本人核验收货。"),
    );
    let t = pending(&v, &h);
    let note = "下次不参加。这次的试用品我已经领了，还没核验。";
    call(&mut v, "tasks.inbox", respond(&t, note));
    h.decide(answer(r#"{"basis":"humanRequired","kind":"ownerVerification","necessity":"required","summary":"核验已领取的试用品","reason":"需要本人核对实物。"}"#));
    v.agent_tick().unwrap();
    let held = waiting_for_owner(&v, &h);
    assert_eq!(held["ownerReview"], "human");
    assert_eq!(held["humanHandling"]["kind"], "ownerVerification");
    assert_eq!((h.checks(), h.count()), (2, 0));
}

#[test]
fn explicit_redraft_and_answering_its_question_never_enable_silent_disposal() {
    let (_dir, h, mut v) = setup();
    h.decide(answer(NO_REPLY));
    h.feed(&mut v, announcement("@_all 有意者请在群内报名。"));
    let held = no_reply_suggestion(&v, &h, 1);
    call(&mut v, "tasks.inbox", inbox_choice(&held, "redraft", ""));
    h.decide(answer(SIGNUP));
    v.agent_tick().unwrap();
    let question = pending(&v, &h);
    assert!(question["noReplyOption"].is_null() && question["canReconsiderReply"].is_null());
    call(
        &mut v,
        "tasks.inbox",
        respond(&question, "请告诉大家我不参加。"),
    );
    h.decide(answer(NO_REPLY));
    v.agent_tick().unwrap();
    let waiting = pending(&v, &h);
    assert!(waiting["ownerReview"].is_null());
    let input = parse(s(
        &h.decision_requests.lock().unwrap()[2]["messages"][1]["content"],
    ))
    .unwrap();
    assert!(input["canSuggestNoReply"].is_null());
    assert_eq!(h.writes(), 0);
}

#[test]
fn template_questions_are_repaired_without_guessing_or_replaying_old_broadcasts() {
    let (dir, h, mut v) = setup();
    automatic(&mut v);
    let template = "向本人提出具体问题";
    let options = json!(["要不要在群里简单回复不参加？", "要不要不回复，直接略过？"]);
    h.decide(answer(
        &json!({"decision":template,"suggestions":options}).to_string(),
    ));
    h.feed(&mut v, announcement("@_all 新品内购，名额抢完即止。"));
    let current = pending(&v, &h);
    assert_ne!(current["question"], template);
    assert!(current["suggestions"].is_null());
    let mut old = v.agent_task(s(&current["taskId"])).unwrap();
    extend(
        &mut old,
        json!({"question":template,"reason":template,"suggestions":options}),
    );
    v.save_task(&old).unwrap();
    drop(v);
    let mut v = restore(&dir, &h);
    v.agent_tick().unwrap();
    let safe = pending(&v, &h);
    assert_eq!(safe["question"], current["question"]);
    assert_eq!(safe["reason"], safe["question"]);
    assert!(safe["suggestions"].is_null());
    assert_eq!(
        request(&mut v, "tasks.inbox", respond(&old, "不参加"))["ok"],
        false
    );
    drop(v);
    let mut v = restore(&dir, &h);
    assert_eq!(first(&v)["informationVersion"], safe["informationVersion"]);
    h.decide(answer(NO_REPLY));
    call(&mut v, "tasks.inbox", respond(&safe, "不参加"));
    v.agent_tick().unwrap();
    no_reply_suggestion(&v, &h, 2);
    assert!(
        !h.decision_requests.lock().unwrap()[1]["messages"][1]
            .to_string()
            .contains(template)
    );
}

fn automatic(v: &mut Service) {
    call(
        v,
        "agent.replies",
        json!({"scope":"both","delivery":"auto"}),
    );
}

fn inbox_choice(t: &V, action: &str, note: &str) -> V {
    json!({"taskId":t["taskId"],"version":t["informationVersion"],"action":action,"note":note})
}

fn respond(t: &V, note: &str) -> V {
    inbox_choice(t, "answer", note)
}

fn waiting_for_owner(v: &Service, h: &Mock) -> V {
    let t = first(v);
    assert_eq!(t["status"], "waiting_owner");
    assert!(t["autoRuleId"].is_null() && items(&t["pendingCalls"]).is_empty());
    assert!(items(&v.agent_snapshot().unwrap()["approvals"]).is_empty());
    assert!(v.known_ops(s(&t["taskId"])).unwrap().is_empty());
    assert!(items(&v.a_context(s(&t["taskId"])).unwrap()).is_empty());
    assert_eq!(h.writes(), 0);
    assert!(h.reaction_writes.lock().unwrap().is_empty());
    t
}

fn pending(v: &Service, h: &Mock) -> V {
    let t = waiting_for_owner(v, h);
    assert!(text(&t["question"], 1000));
    t
}

fn no_reply_suggestion(v: &Service, h: &Mock, checks: usize) -> V {
    let t = waiting_for_owner(v, h);
    assert_eq!(t["ownerReview"], "skip");
    for field in ["question", "questionKind", "suggestions"] {
        assert!(t[field].is_null(), "{field}: {t}");
    }
    assert_eq!(t["usage"]["modelCalls"], checks);
    assert_eq!((h.checks(), h.count()), (checks, 0));
    assert!(h.fact_requests.lock().unwrap().is_empty());
    t
}

#[test]
fn no_reply_in_the_first_pass_waits_for_confirmation_without_drafting() {
    for (auto, custom, text) in [
        (false, false, "发错了"),
        (true, false, "不好意思，刚刚那条是给另一个组的。"),
        (true, true, "刚才的问题已经解决，多谢！"),
    ] {
        let (dir, h, mut v) = setup();
        if custom {
            let p = policy(&v);
            call(&mut v, "agent.policy.save", p);
        }
        if auto {
            automatic(&mut v);
        }
        h.decide(answer(NO_REPLY));
        h.feed(&mut v, incoming(PERSON, "om_end", text));
        let t = no_reply_suggestion(&v, &h, 1);
        let req = h.decision_requests.lock().unwrap()[0].clone();
        let data = parse(s(&req["messages"][1]["content"])).unwrap();
        assert_eq!(data["canSuggestNoReply"], true);
        assert_eq!(data["messages"][0]["text"], text);
        let prompt = s(&req["messages"][0]["content"]);
        assert!(prompt.find(NO_REPLY).unwrap() < prompt.find(r#"{"fact":"#).unwrap());
        drop(v);
        let mut v = restore(&dir, &h);
        assert_eq!(no_reply_suggestion(&v, &h, 1)["taskId"], t["taskId"]);
        call(&mut v, "tasks.inbox", inbox_choice(&t, "dismiss", ""));
        let done = first(&v);
        assert_eq!(done["status"], "cancelled");
        assert_eq!(done["reason"], "本人确认无需处理");
        assert_eq!((h.checks(), h.count(), h.writes()), (1, 0, 0));
    }
}

#[test]
fn withdrawing_a_pending_question_needs_the_current_follow_up_and_invalidates_old_choices() {
    for (text, question) in [
        ("本次安排按哪个方向走？", QUESTION),
        ("你见到小林了吗？", r#"{"fact":"你见到小林了吗？"}"#),
    ] {
        let (_dir, h, mut v) = setup();
        automatic(&mut v);
        h.decide(answer(question));
        h.feed(&mut v, incoming(PERSON, "om_first", text));
        let initial = pending(&v, &h);
        for (id, choice) in [
            ("om_nudge", NO_REPLY),
            ("om_more", r#"{"basis":"noReply","followUpId":"om_nudge"}"#),
        ] {
            h.decide(answer(choice));
            h.feed(&mut v, incoming(PERSON, id, "还在等你确认。"));
            let kept = pending(&v, &h);
            assert_eq!(kept["question"], initial["question"]);
            assert_eq!(kept["questionKind"], initial["questionKind"]);
        }
        let pending_turn = first(&v);
        h.decide(answer(r#"{"basis":"noReply","followUpId":"om_withdraw"}"#));
        h.feed(
            &mut v,
            incoming(PERSON, "om_withdraw", "发错人了，刚才的问题请忽略。"),
        );
        let t = no_reply_suggestion(&v, &h, 4);
        assert_eq!(t["taskId"], initial["taskId"]);
        assert!(v.agent_task(s(&t["taskId"])).unwrap()["openQuestion"].is_null());
        let check = h.decision_requests.lock().unwrap()[3].clone();
        let data = parse(s(&check["messages"][1]["content"])).unwrap();
        assert_eq!(data["openQuestion"]["followUpId"], "om_withdraw");
        assert_eq!(data["openQuestion"]["question"], initial["question"]);
        assert_eq!(
            items(&data["messages"])
                .iter()
                .filter(|m| yes(&m["current"]))
                .count(),
            4
        );
        assert_eq!(
            request(&mut v, "tasks.inbox", respond(&pending_turn, "过期的回答"))["ok"],
            false
        );
    }
}

#[test]
fn a_new_request_overrides_a_no_reply_suggestion_without_keyword_shortcuts() {
    let (_dir, h, mut v) = setup();
    automatic(&mut v);
    h.decide(answer(NO_REPLY));
    h.feed(&mut v, incoming(PERSON, "om_end", "发错了"));
    let old = no_reply_suggestion(&v, &h, 1);
    h.decide(answer(r#"{"fact":"你介意吗？"}"#));
    h.feed(&mut v, incoming(PERSON, "om_ask", "刚才发错了，你介意吗？"));
    let asked = pending(&v, &h);
    assert_eq!(asked["taskId"], old["taskId"]);
    assert_eq!(asked["questionKind"], "fact");
    assert_eq!(asked["question"], "你介意吗？");
    assert_eq!(asked["source"]["messageIds"], json!(["om_end", "om_ask"]));
    assert_eq!(
        request(&mut v, "tasks.inbox", inbox_choice(&old, "dismiss", ""))["ok"],
        false
    );
    assert_eq!((h.checks(), h.count(), h.writes()), (2, 0, 0));
}

#[test]
fn a_partial_correction_leaves_the_unrelated_request_in_the_same_turn() {
    let (_dir, h, mut v) = setup();
    let mut earlier = incoming(PERSON, "om_pair", "明天的会你参加吗？另外请确认附件。");
    earlier["createTimeMs"] = json!(h.now() + 100);
    h.incoming.lock().unwrap().push(earlier);
    h.decide(answer(r#"{"decision":"明天的会你参加吗？"}"#));
    h.feed(
        &mut v,
        incoming(PERSON, "om_correct", "附件发错了，忽略那个文件就行。"),
    );
    let check = h.decision_requests.lock().unwrap()[0].clone();
    let data = parse(s(&check["messages"][1]["content"])).unwrap();
    assert_eq!(data["messages"][0]["messageId"], "om_pair");
    assert_eq!(data["messages"][1]["messageId"], "om_correct");
    assert!(items(&data["messages"]).iter().all(|m| yes(&m["current"])));
    let t = pending(&v, &h);
    assert_eq!(t["question"], "明天的会你参加吗？");
    assert!(t["ownerReview"].is_null());
    assert_eq!((h.checks(), h.count()), (1, 0));
}

#[test]
fn a_no_reply_result_cannot_override_an_explicit_draft_or_delegated_work() {
    for delegated in [false, true] {
        let (_dir, h, mut v) = setup();
        if delegated {
            let p = policy(&v);
            call(&mut v, "agent.policy.save", p);
            call(&mut v, "tasks.create", owner_task());
        } else {
            h.decide(answer(NO_REPLY));
            h.feed(&mut v, incoming(PERSON, "om_end", "发错了"));
            let t = no_reply_suggestion(&v, &h, 1);
            call(&mut v, "tasks.inbox", inbox_choice(&t, "redraft", ""));
        }
        h.decide(answer(NO_REPLY));
        v.agent_tick().unwrap();
        let t = pending(&v, &h);
        assert!(t["ownerReview"].is_null());
        let req = h.decision_requests.lock().unwrap().last().unwrap().clone();
        let data = parse(s(&req["messages"][1]["content"])).unwrap();
        assert!(data.get("canSuggestNoReply").is_none());
        assert_eq!((h.checks(), h.count()), (if delegated { 1 } else { 2 }, 0));
    }
}

#[test]
fn first_pass_asks_before_any_draft_and_only_the_current_answer_can_continue() {
    for (auto, custom) in [(false, false), (true, false), (true, true)] {
        let (dir, h, mut v) = setup();
        if custom {
            let p = policy(&v);
            call(&mut v, "agent.policy.save", p);
        }
        if auto {
            automatic(&mut v);
        }
        h.decide(answer(QUESTION));
        h.feed(
            &mut v,
            incoming(PERSON, "om_choose", "这个方向就这样定了？"),
        );
        let t = pending(&v, &h);
        assert_eq!((h.checks(), h.count()), (1, 0));
        assert_eq!(t["usage"]["modelCalls"], 1);
        assert_eq!(t["usage"]["tokens"], 50);
        assert_eq!(
            t["suggestions"],
            json!(["先保留原状", "采用新方案", "暂不决定"])
        );
        let input = h.decision_requests.lock().unwrap()[0].clone();
        let data = parse(s(&input["messages"][1]["content"])).unwrap();
        assert_eq!(data["messages"][0]["current"], true);
        assert!(data.get("preferences").is_none() && data.get("memories").is_none());
        assert!(data.get("ownerNote").is_none() && data.get("policy").is_none());
        drop(v);
        let mut v = restore(&dir, &h);
        let waiting = pending(&v, &h);
        assert_eq!(waiting["question"], t["question"]);
        assert_eq!(waiting["suggestions"], t["suggestions"]);
        assert_eq!(h.checks(), 1);
        h.decide(answer(r#"{"basis":"answered","facts":[]}"#));
        h.push(answer("先维持原状吧。"));
        let params = respond(&waiting, "暂时维持现状");
        call(&mut v, "tasks.inbox", params.clone());
        assert_eq!(request(&mut v, "tasks.inbox", params)["ok"], false);
        v.agent_tick().unwrap();
        assert_eq!((h.checks(), h.count(), h.writes()), (2, 1, 0));
        for req in [
            &h.decision_requests.lock().unwrap()[1],
            &h.requests.lock().unwrap()[0],
        ] {
            let data = parse(s(&req["messages"][1]["content"])).unwrap();
            assert_eq!(data["ownerNote"], "暂时维持现状");
            assert_eq!(data["ownerQuestion"], waiting["question"]);
            assert!(!data.to_string().contains("采用新方案"));
        }
        let a = approval(&v);
        assert_eq!(a["arguments"]["text"], "先维持原状吧。");
        approve(&mut v, &a["approvalId"]);
        assert_eq!(h.writes(), 1);
        assert_eq!(h.sent.lock().unwrap()[0]["text"], "先维持原状吧。");
    }
}

#[test]
fn group_broadcast_followup_is_a_request_for_a_choice_not_the_owners_consent() {
    let (_dir, h, mut v) = setup();
    automatic(&mut v);
    h.decide(answer(
        r#"{"decision":"你明天中午参加聚餐吗？","suggestions":["参加","不参加","还没确定"]}"#,
    ));
    h.feed(
        &mut v,
        merged(
            incoming(GROUP, "om_invite", "@_all 明天中午一起吃饭，大家有时间吗？"),
            &json!({"mentionsAll":true}),
        ),
    );
    let first = pending(&v, &h);
    h.decide(answer(
        r#"{"decision":"明天中午的聚餐你打算参加吗？","suggestions":["参加","不参加","还没确定"]}"#,
    ));
    h.feed(
        &mut v,
        merged(
            incoming(GROUP, "om_nudge", "@_all 大家有无问题"),
            &json!({"mentionsAll":true,"parentId":"om_invite"}),
        ),
    );
    let second = pending(&v, &h);
    assert_eq!(second["taskId"], first["taskId"]);
    assert_eq!(
        second["source"]["messageIds"],
        json!(["om_invite", "om_nudge"])
    );
    assert_eq!(
        request(&mut v, "tasks.inbox", respond(&first, "参加"))["ok"],
        false
    );
    assert_eq!((h.checks(), h.count()), (2, 0));
    let data = parse(s(
        &h.decision_requests.lock().unwrap()[1]["messages"][1]["content"],
    ))
    .unwrap();
    assert!(
        items(&data["messages"])
            .iter()
            .all(|m| yes(&m["current"]) && yes(&m["mentionsAll"]))
    );
    assert_eq!(data["messages"][1]["replyTo"], "om_invite");
    assert_eq!(data["openQuestion"]["question"], first["question"]);
    assert!(!data.to_string().contains("还没确定"));
    assert!(data["ownerNote"].is_null());
    call(
        &mut v,
        "tasks.inbox",
        json!({"taskId":second["taskId"],"version":second["informationVersion"],"action":"takeover","note":""}),
    );
    assert_eq!((h.count(), h.writes()), (0, 0));
}

#[test]
fn a_plain_reply_tool_or_invalid_clearance_cannot_enter_auto_delivery() {
    for output in [
        answer("没问题，感谢安排～"),
        answer(r#"{"basis":"answered","facts":[]}"#),
        answer(r#"{"independent":false}"#),
        answer(r#"{"basis":"independent","facts":[],"decision":"如何处理？"}"#),
        answer(r#"{"basis":"answered","basis":"independent","facts":[]}"#),
        answer(r#"{"skip":true}"#),
        answer(r#"{"basis":"noReply","followUpId":"om_gate"}"#),
        answer(r#"{"basis":"noReply","reactionResolved":true}"#),
        answer(r#"{"basis":"noReply","decision":"确认吗？"}"#),
        answer(r#"{"basis":"noReply","basis":"independent","facts":[]}"#),
        answer(r#"{"reaction":"OK"}"#),
        answer(r#"{"basis":"resolved","followUpId":"om_gate","facts":[]}"#),
        tool(
            "messages_reply",
            json!({"chatId":PERSON,"text":"没问题","parentMessageId":"om_gate","sourceDocumentIds":[]}),
        ),
        merged(
            tool("messages_reply", json!({})),
            &json!({"content":"{\"basis\":\"independent\",\"facts\":[]}"}),
        ),
    ] {
        let (_dir, h, mut v) = setup();
        automatic(&mut v);
        h.decide(output);
        h.feed(&mut v, incoming(PERSON, "om_gate", "请确认"));
        let task = pending(&v, &h);
        assert!(!s(&task["question"]).contains("没问题"));
        assert_eq!((h.checks(), h.count()), (1, 0));
    }
}

#[test]
fn a_failed_decision_call_never_runs_the_writer_and_can_be_retried() {
    let (_dir, h, mut v) = setup();
    automatic(&mut v);
    h.decide(json!({"ok":false,"error":{"kind":"protocol","message":"private"}}));
    h.feed(&mut v, incoming(PERSON, "om_gate", "请确认"));
    let t = first(&v);
    assert_eq!(t["status"], "waiting_owner");
    assert!(t["autoRuleId"].is_null());
    assert_eq!((h.checks(), h.count(), h.writes()), (1, 0, 0));
    assert_eq!(t["usage"]["unreportedModelCalls"], 1);
    assert!(items(&v.agent_snapshot().unwrap()["approvals"]).is_empty());
    h.decide(answer(QUESTION));
    call(
        &mut v,
        "tasks.inbox",
        json!({"taskId":t["taskId"],"version":t["informationVersion"],"action":"redraft","note":""}),
    );
    v.agent_tick().unwrap();
    pending(&v, &h);
    assert_eq!((h.checks(), h.count()), (2, 0));
}

#[test]
fn an_owner_task_and_a_due_followup_cannot_make_fresh_decisions() {
    let (_dir, h, mut v) = setup();
    let p = policy(&v);
    call(&mut v, "agent.policy.save", p);
    h.decide(answer(QUESTION));
    call(&mut v, "tasks.create", owner_task());
    v.agent_tick().unwrap();
    let job = pending(&v, &h);
    assert_eq!((h.checks(), h.count()), (1, 0));
    let check = parse(s(
        &h.decision_requests.lock().unwrap()[0]["messages"][1]["content"],
    ))
    .unwrap();
    assert_eq!(check["task"]["trigger"], "owner");
    assert_eq!(check["ownerInstruction"], job["instruction"]);
    h.decide(answer(r#"{"basis":"answered","facts":[]}"#));
    h.push(tool(
        "tasks_wait",
        json!({"reason":"先等对方补充","dueAtMs":h.now()+60_000}),
    ));
    call(&mut v, "tasks.inbox", respond(&job, "先等对方补充"));
    v.agent_tick().unwrap();
    assert_eq!(first(&v)["status"], "waiting_information");
    h.decide(answer(QUESTION));
    h.advance(61_000);
    v.agent_tick().unwrap();
    let due = pending(&v, &h);
    assert_eq!(due["trigger"], "due");
    assert_eq!(due["taskId"], job["taskId"]);
    assert_eq!((h.checks(), h.count()), (3, 1));
    let check = parse(s(
        &h.decision_requests.lock().unwrap()[2]["messages"][1]["content"],
    ))
    .unwrap();
    assert_eq!(check["task"]["trigger"], "due");
    assert!(check.get("ownerNote").is_none());
    assert_eq!(
        request(&mut v, "tasks.inbox", respond(&job, "先等对方补充"))["ok"],
        false
    );
}

#[test]
fn a_model_created_task_description_does_not_count_as_an_owner_answer() {
    let (_dir, h, mut v) = setup();
    let p = policy(&v);
    call(&mut v, "agent.policy.save", p);
    let fields = merged(
        owner_task(),
        &json!({"businessKey":"commitment:planned","source":{"type":"owner_gui","messageIds":[]}}),
    );
    let t = v.new_task(&fields).unwrap();
    h.decide(answer(r#"{"basis":"answered","facts":[]}"#));
    v.run_task(t).unwrap();
    pending(&v, &h);
    assert_eq!((h.checks(), h.count()), (1, 0));
    let check = parse(s(
        &h.decision_requests.lock().unwrap()[0]["messages"][1]["content"],
    ))
    .unwrap();
    assert!(check.get("ownerInstruction").is_none());
    assert_eq!(check["task"]["instruction"], fields["instruction"]);
}

#[test]
fn delegated_incoming_keeps_the_task_and_waits_for_an_explicit_answer() {
    let (_dir, h, mut v) = setup();
    let p = policy(&v);
    call(&mut v, "agent.policy.save", p);
    automatic(&mut v);
    h.push(tool(
        "tasks_wait",
        json!({"reason":"等待对方的材料","dueAtMs":h.now()+60_000}),
    ));
    call(&mut v, "tasks.create", owner_task());
    v.agent_tick().unwrap();
    let job = first(&v);
    assert_eq!((h.checks(), h.count()), (1, 1));
    h.decide(answer(QUESTION));
    h.feed(
        &mut v,
        incoming(PERSON, "om_evidence", "需要改用新方案，按这个继续吗？"),
    );
    let t = first(&v);
    assert_eq!(t["taskId"], job["taskId"]);
    assert_eq!(t["dueAtMs"], job["dueAtMs"]);
    assert_eq!(t["status"], "waiting_owner", "{t}");
    assert_eq!(t["question"], "这次你希望怎么安排？");
    assert_eq!((h.checks(), h.count(), h.writes()), (2, 1, 0));
    let check = parse(s(
        &h.decision_requests.lock().unwrap()[1]["messages"][1]["content"],
    ))
    .unwrap();
    assert_eq!(check["ownerInstruction"], job["instruction"]);
    assert_eq!(check["messages"][0]["current"], true);
    assert_eq!(
        request(&mut v, "tasks.inbox", respond(&t, "  "))["ok"],
        false
    );
    assert_eq!(
        request(
            &mut v,
            "tasks.control",
            json!({"action":"resume","taskId":t["taskId"]})
        )["ok"],
        false
    );
    for action in ["pause", "resume"] {
        call(
            &mut v,
            "tasks.control",
            json!({"action":action,"taskId":t["taskId"]}),
        );
    }
    assert_eq!(first(&v)["question"], t["question"]);
    h.decide(answer(r#"{"basis":"answered","facts":[]}"#));
    h.push(tool("messages_reply",json!({"chatId":PERSON,"text":"先按原方案推进。","parentMessageId":"om_evidence","sourceDocumentIds":[]})));
    call(&mut v, "tasks.inbox", respond(&t, "先按原方案推进"));
    v.agent_tick().unwrap();
    let check = parse(s(
        &h.decision_requests.lock().unwrap()[2]["messages"][1]["content"],
    ))
    .unwrap();
    assert_eq!(check["ownerQuestion"], t["question"]);
    assert_eq!(check["ownerNote"], "先按原方案推进");
    assert_eq!(approval(&v)["taskId"], job["taskId"]);
    assert_eq!((h.checks(), h.count(), h.writes()), (3, 2, 0));
    assert_eq!(
        request(&mut v, "tasks.inbox", respond(&t, "改用新方案"))["ok"],
        false
    );
}

#[test]
fn only_the_current_independent_draft_is_eligible_for_automatic_delivery() {
    let (_dir, h, mut v) = setup();
    automatic(&mut v);
    h.decide(answer(
        "```json\n{\"basis\":\"independent\",\"facts\":[]}\n```",
    ));
    h.push(answer("入口在设置里。"));
    h.feed(&mut v, incoming(PERSON, "om_info", "入口在哪里？"));
    assert_eq!((h.checks(), h.count(), h.writes()), (1, 1, 1));
    assert!(v.agent.automatic_reply.is_none());
    assert_eq!(first(&v)["status"], "completed");

    let (_dir, h, mut v) = setup();
    automatic(&mut v);
    h.decide(answer(QUESTION));
    h.feed(&mut v, incoming(PERSON, "om_old", "确认吗？"));
    let mut legacy = pending(&v, &h);
    // Simulate a queued pre-upgrade automatic plan. A valid current rule,
    // pristine args and a pending call do not establish a current decision.
    remove(&mut legacy, &["question", "suggestions", "reason"]);
    legacy["autoRuleId"] = v.reply_settings(s(&legacy["accountKey"])).unwrap()["id"].clone();
    assert!(legacy["autoRuleId"].is_string());
    legacy["status"] = json!("queued");
    legacy["pendingCalls"] = tool(
        "messages_reply",
        json!({"chatId":PERSON,"text":"好的","parentMessageId":"om_old","sourceDocumentIds":[]}),
    )["toolCalls"]
        .clone();
    v.save_task(&legacy).unwrap();
    v.run_task(legacy).unwrap();
    assert_eq!(h.writes(), 0);
    assert_eq!(approval(&v)["arguments"]["text"], "好的");
}
