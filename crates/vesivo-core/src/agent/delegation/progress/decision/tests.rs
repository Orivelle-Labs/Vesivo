//! Synthetic transcripts only. A model proposal is deliberately allowed
//! to be wrong in each test; the core is responsible for the decision.
use super::*;

const PROJECT: &str = "oc_project";
const OPS: &str = "oc_ops";
const GOAL: &str = "持续跟进支付改造直到交付";

fn example(kind: &str, goal: &str) -> (V, Input) {
    let task = json!({"instruction":goal,"delegation":{"kind":kind,"originChatId":PROJECT}});
    let input = Input {
        body: json!({"goal":goal,"completionCriteria":goal,"now":1_800_000,"due":false,
            "contacts":[{"index":1,"name":"项目群"},{"index":2,"name":"专属运维群"}],
            "task":{},"history":[],"new":[]}),
        routes: vec![
            json!({"chatId":PROJECT,"binding":{"policyId":"p1"}}),
            json!({"chatId":OPS,"binding":{"policyId":"p2"}}),
        ],
        policies: vec![],
        fresh: vec![],
    };
    (task, input)
}

fn message(chat: &str, index: i64, text: &str) -> V {
    json!({"chatId":chat,"messageId":format!("om_{index}"),"source":"peer","sender":{"id":"ou_test","type":"user"},
        "text":text,"msgType":"text","eligibleForReply":true,"createTimeMs":1_000_000 + index})
}

fn completion(proof: &str) -> V {
    json!({"action":"complete","summary":"已经交付","proof":proof,"evidence":[1]})
}

fn judge(kind: &str, goal: &str, text: &str, proof: &str) -> V {
    let (task, mut input) = example(kind, goal);
    input.add_update(message(PROJECT, 1, text), true).unwrap();
    checked(&task, &input, completion(proof)).unwrap()
}

#[test]
fn acknowledging_receipt_is_not_an_answer_or_delivery() {
    for value in [
        "收到。",
        "已收到，谢谢。",
        "好的，收到，我看看。",
        "收到啦，我来看下。",
        "稍后回复",
        "知道了",
        "👍",
        "OK, thanks",
        "工单 PAY-42",
        "收到，工单号 PAY-42。",
    ] {
        for kind in ["ask", "track", "coordinate"] {
            let decision = judge(kind, GOAL, value, value);
            assert_eq!(decision["action"], "decision", "{kind} {value}");
            assert!(!s(&decision["summary"]).contains("已经交付"));
        }
    }
    let status = "目前联调已完成 70%，还差两个用例。";
    assert_eq!(
        judge("ask", "问目前联调的进展", status, status)["action"],
        "complete"
    );
    assert_eq!(judge("track", GOAL, status, status)["action"], "decision");
}

#[test]
fn a_forecast_answers_a_schedule_question_but_does_not_establish_delivery() {
    let eta = "预计下周三交付";
    for (kind, goal, outcome) in [
        ("ask", "问下什么时候能交付", "complete"),
        ("ask", "问下改造进展", "decision"),
        ("track", GOAL, "decision"),
    ] {
        assert_eq!(judge(kind, goal, eta, eta)["action"], outcome, "{goal}");
    }
    let actual = "联调已完成 70%，预计下周三交付";
    assert_eq!(
        judge("ask", "问下改造进展", actual, actual)["action"],
        "complete"
    );
}

#[test]
fn tracked_completion_needs_both_an_outcome_and_a_receipt() {
    for value in [
        "支付改造工单 PAY-42，正在开发中。",
        "https://example.test/receipt",
        "支付改造已交付。",
        "工单 PAY-42 已交付，但验收未通过。",
        "工单 PAY-42 已交付？",
        "计划明天发布，届时工单 PAY-42 就算已交付。",
        "构建 273 已提测，仍在修复缺陷。",
        "构建 273 已通过验收的说法有误，实际未通过。",
        "构建 273 已通过验收的说法有误。",
        "PAY-42 已交付的记录已经作废。",
    ] {
        assert_eq!(
            judge("track", GOAL, value, value)["action"],
            "decision",
            "{value}"
        );
    }
    for (value, proof) in [
        (
            "支付改造已提测，构建 273 已通过验收。",
            "构建 273 已通过验收",
        ),
        (
            "支付改造已交付，详见 https://example.test/releases/42",
            "支付改造已交付",
        ),
        ("支付改造已交付，工单 PAY-42。", "已交付"),
    ] {
        assert_eq!(
            judge("coordinate", GOAL, value, proof)["action"],
            "complete",
            "{value}"
        );
    }
    assert_eq!(
        judge("track", GOAL, "已交付，工单 PAY-42。", "PAY-42")["action"],
        "decision"
    );
}

#[test]
fn fresh_messages_keep_their_qualifications_or_fail_as_a_whole() {
    let (task, mut input) = example("track", GOAL);
    let text = format!(
        "支付改造已交付，工单 PAY-42。{}更正，验收未通过。",
        "进展说明。".repeat(120)
    );
    input.add_update(message(PROJECT, 1, &text), true).unwrap();
    input.fit_budget().unwrap();
    assert_eq!(input.body["new"][0]["text"], text);
    let out = checked(&task, &input, completion("支付改造已交付")).unwrap();
    assert_eq!(out["action"], "decision");
    let oversized = "长进展。".repeat(2200);
    input
        .add_update(message(PROJECT, 2, &oversized), true)
        .unwrap();
    assert!(input.fit_budget().is_err());
    assert_eq!(input.body["new"][1]["text"], oversized);
}

#[test]
fn a_later_correction_another_topic_or_an_assisting_team_cannot_close_the_goal() {
    let (task, mut input) = example("coordinate", GOAL);
    let done = "已交付，工单 PAY-42。";
    let mut wrong_topic = message(PROJECT, 0, done);
    wrong_topic["threadId"] = json!("omt_unrelated");
    assert!(input.add_update(wrong_topic, true).is_err());
    input.add_update(message(OPS, 1, done), true).unwrap();
    assert_eq!(
        checked(&task, &input, completion(done)).unwrap()["action"],
        "decision"
    );
    input.add_update(message(PROJECT, 2, done), true).unwrap();
    input
        .add_update(message(PROJECT, 3, "上一条请撤回，实际还在开发中。"), true)
        .unwrap();
    let answer = merged(completion(done), &json!({"evidence":[2]}));
    assert_eq!(
        checked(&task, &input, answer).unwrap()["action"],
        "decision"
    );
}

#[test]
fn deleted_or_unseen_quotes_never_supply_completion_evidence() {
    let (task, mut input) = example("track", GOAL);
    let done = "已交付，工单 PAY-42。";
    for field in ["bodyDeleted", "deleted", "baseline"] {
        let mut removed = message(PROJECT, 1, done);
        removed[field] = json!(true);
        assert!(input.add_update(removed, true).is_err());
    }
    input.add_update(message(PROJECT, 1, done), true).unwrap();
    input.body["new"][0]["text"] = json!("工单 PAY-42。");
    assert_eq!(
        checked(&task, &input, completion(done)).unwrap()["action"],
        "decision"
    );
    input.body["new"][0]["text"] = json!(done);
    input.fresh[0]["deleted"] = json!(true);
    assert_eq!(
        checked(&task, &input, completion(done)).unwrap()["action"],
        "decision"
    );
}

#[test]
fn supervisor_consent_does_not_file_a_formal_leave_request() {
    let simple = "向主管请假，征得同意后告诉我。";
    let formal = "请假并跟到正式审批流程完成。";
    let approved = "同意，明天下午休假。";
    assert_eq!(judge("ask", simple, approved, "同意")["action"], "complete");
    assert_eq!(
        judge("ask", simple, "不同意。", "同意")["action"],
        "decision"
    );
    assert_eq!(judge("track", formal, approved, "同意")["action"], "manual");
    let waiting = "请假单 LEAVE-41 已提交，等待审批。";
    assert_eq!(
        judge("track", formal, waiting, waiting)["action"],
        "decision"
    );
    let done = "请假申请审批通过，审批单号 LEAVE-41。";
    assert_eq!(judge("track", formal, done, done)["action"], "complete");
    assert_eq!(
        judge("track", formal, done, "LEAVE-41")["action"],
        "decision"
    );
    let (task, mut input) = example("track", formal);
    input.add_update(message(OPS, 1, approved), true).unwrap();
    assert_eq!(
        checked(&task, &input, completion("同意")).unwrap()["action"],
        "decision"
    );
}

#[test]
fn personal_action_or_owner_decision_overrides_a_sendable_draft() {
    for (text, expected) in [
        ("麻烦你到 OA 提交请假申请。", "manual"),
        ("这份材料需要你本人签字。", "manual"),
        ("提测改到下周二，可以吗？", "decision"),
        ("需要你确认资源分配。", "decision"),
    ] {
        let (task, mut input) = example("track", GOAL);
        input.add_update(message(PROJECT, 1, text), true).unwrap();
        let draft = json!({"action":"follow","summary":"答复请求","draft":"明天能交付吗？","target":1,"evidence":[1]});
        let out = checked(&task, &input, draft).unwrap();
        assert_eq!(out["action"], expected, "{text}");
        assert!(out["target"].is_null() && out["draft"].is_null());
        assert!(out["question"].is_string());
    }
}

#[test]
fn another_conversations_new_details_require_owner_review() {
    let (_, mut input) = example("coordinate", GOAL);
    input.body["history"] = json!([
        {"contact":1,"text":"支付改造环境还没就绪。"},
        {"contact":2,"text":"内部节点重装导致阻塞，17:30 恢复。"}
    ]);
    let target = json!(1);
    for text in [
        "专属运维群确认了吗？",
        "17:30 恢复以后呢？",
        "内部节点重装导致阻塞吗？",
    ] {
        assert!(outside_audience(&input, &target, text));
    }
    assert!(!outside_audience(
        &input,
        &target,
        "支付改造什么时候能提测？"
    ));
}
