use super::*;

fn protocol(ok: bool) -> Result<()> {
    check(ok, "protocol", "无法核对跟进建议，请查看最新消息。")
}

fn looks_delayed(value: &str) -> bool {
    static DELAY: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"(?i)延期|推迟|要晚|赶不|来不及|卡在|阻塞|没完成|无法按|困难|有风险|delay|blocked|slip").unwrap()
    });
    DELAY.is_match(value)
}
fn weak(value: &str) -> bool {
    let text = value
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_ascii_lowercase();
    matches!(
        text.as_str(),
        "" | "收到"
            | "知道了"
            | "好"
            | "好的"
            | "好的收到"
            | "ok"
            | "行"
            | "嗯"
            | "明白"
            | "了解"
            | "got it"
            | "okay"
    )
}
fn delivered(value: &str) -> bool {
    static EVIDENCE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"(?i)https?://\S+|[a-z]{2,}-\d{2,}|(?:版本|构建|工单|单号|编号|回执|build|release|v)\s*[:：#-]?\s*\d[\d.\-]+|验收通过|已通过验收|签收成功|验收合格").unwrap()
    });
    static PENDING: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"(?i)还没|尚未|未完成|计划|拟在|预计|预期|无法|还需|可能|仍需|暂未|未通过|未交付|待验收|未验收|not yet|pending|expect").unwrap()
    });
    EVIDENCE.is_match(value) && !PENDING.is_match(value) && !looks_delayed(value)
}

fn handoff(answer: &mut V, action: &str, question: &str) {
    let mut out = selected(
        answer,
        &["summary", "evidence", "blocker", "estimate", "dueAtMs"],
    );
    extend(&mut out, json!({"action":action,"question":question}));
    *answer = out;
}

pub(super) fn checked(t: &V, input: &Input, mut answer: V) -> Result<V> {
    let required = ["action", "summary", "evidence"];
    let optional = [
        "blocker",
        "estimate",
        "dueAtMs",
        "draft",
        "target",
        "reason",
        "question",
        "suggestions",
        "proof",
    ];
    protocol(
        fields(&answer, &required, &optional).is_ok()
            && one_of(
                &answer["action"],
                &[
                    "wait", "ignore", "follow", "expand", "decision", "manual", "complete",
                ],
            )
            && text(&answer["summary"], 1200)
            && future(&answer["dueAtMs"], n(&input.body["now"]))
            && answer
                .get("suggestions")
                .is_none_or(|v| list(v, |x| text(x, 240), 3)),
    )?;
    let refs = input.citations(&answer)?;
    let owner_note = input.body["ownerAnswer"].is_string();
    let trigger = yes(&input.body["due"]) || owner_note;
    let ignore = answer["action"] == "ignore";
    protocol(if ignore {
        refs.is_empty() && !input.fresh.is_empty()
    } else {
        !refs.is_empty() || (input.fresh.is_empty() && trigger) || answer["action"] == "wait"
    })?;
    let quoted = |field: &str, size| {
        let value = &answer[field];
        text(value, size) && refs.iter().any(|m| vision::content(m).contains(s(value)))
    };
    for name in ["blocker", "estimate"] {
        protocol(answer[name].is_null() || quoted(name, 360))?;
    }
    let message = one_of(&answer["action"], &["follow", "expand"]);
    if message {
        protocol(
            text(&answer["draft"], 4000)
                && valid_reply_text(&answer["draft"])
                && !s(&answer["draft"]).contains("（由 Vesivo 代回复）")
                && answer["question"].is_null()
                && (!refs.is_empty() || trigger),
        )?;
        let route = input.route(&answer["target"])?;
        if answer["action"] == "expand" {
            protocol(
                route["binding"].is_null()
                    && text(&answer["reason"], 720)
                    && !refs.is_empty()
                    && one_of(&t["delegation"]["kind"], &["coordinate", "track"]),
            )?;
        } else {
            protocol(route["binding"].is_object())?;
        }
    } else {
        protocol(answer["draft"].is_null() && answer["target"].is_null())?;
        if one_of(&answer["action"], &["manual", "decision"]) {
            protocol(text(&answer["question"], 900))?;
        }
    }
    if ignore {
        return Ok(answer);
    }
    let fresh = input
        .fresh
        .iter()
        .map(vision::content)
        .collect::<Vec<_>>()
        .join("\n");
    static PERSONAL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"请.{0,6}(本人|亲自).{0,12}(签|审批|申请|操作|到场|核验|办理)|需要.{0,6}本人|本人签字|需要你.{0,5}(签|到场|提交申请)|走.{0,4}请假流程").unwrap()
    });
    static DECIDE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"是否同意|能否接受|是否接受|能否批准|同意延期|你来决定|你拍板|请.{0,5}批准|同意吗|可以延期吗|能否改到|需要你确认|确认调整为").unwrap()
    });
    if PERSONAL.is_match(&fresh) && answer["action"] != "manual" {
        handoff(
            &mut answer,
            "manual",
            "对方要求本人办理，请查看原文并亲自处理。",
        );
    } else if DECIDE.is_match(&fresh) && !one_of(&answer["action"], &["decision", "manual"]) {
        handoff(&mut answer, "decision", "对方需要你作决定，你想怎么回复？");
    } else if answer["action"] == "complete" {
        let origin = &t["delegation"]["originChatId"];
        let proof = s(&answer["proof"]);
        let reliable = quoted("proof", 600)
            && !weak(proof)
            && refs.iter().any(|m| {
                m["chatId"] == *origin
                    && vision::content(m).contains(proof)
                    && !weak(vision::content(m))
                    && (t["delegation"]["kind"] == "ask" || delivered(vision::content(m)))
            })
            && !input
                .fresh
                .iter()
                .any(|m| looks_delayed(vision::content(m)) && !refs.contains(&m));
        let incomplete =
            looks_delayed(&fresh) && (answer["blocker"].is_null() || answer["estimate"].is_null());
        if !reliable || incomplete {
            handoff(
                &mut answer,
                "decision",
                "现有消息还不足以确认办妥。要继续核实，还是由你验收？",
            );
        }
    }
    Ok(answer)
}

// Approval is possible only after an independent pass over the same checked
// goal and the single proposed audience. A malformed answer means review.
pub(super) fn review(v: &Service, t: &V, input: &Input, answer: &V) -> Result<bool> {
    let target = &answer["target"];
    let route = input.route(target)?;
    let state = &t["delegationState"];
    let now = v.now();
    if !stable_id(&route["sentId"])
        || yes(&state["ownerDecision"])
        || yes(&state["reviewOnly"])
        || !working(now)
        || v.reply_settings(s(&t["accountKey"]))?["delivery"] != "auto"
        || answer["action"] != "follow"
        || n(&route["sentAt"]) >= now
        || t["trigger"] == "due"
            && (now - n(&route["sentAt"]) < 4 * HOUR
                || now - n(&t["dueAtMs"]) > HOUR
                || n(&state["reminders"]) >= 2)
        || !input.fresh.is_empty()
            && (input.fresh.iter().any(|m| m["chatId"] != route["chatId"])
                || items(&answer["evidence"]).len() != input.fresh.len())
    {
        return Ok(false);
    }
    let i = n(target) as usize - 1;
    let body = json!({"goal":input.body["goal"],"completionCriteria":input.body["completionCriteria"],
        "task":input.body["task"],"contact":input.body["contacts"][i],
        "history":items(&input.body["history"]).iter().filter(|e|e["contact"]==*target).collect::<Vec<_>>(),
        "new":input.body["new"],"draft":answer["draft"],"due":input.body["due"]});
    let check_result =
        v.delegation_infer(&input.policies[i], REVIEW_PROMPT, &body, &input.policies);
    Ok(check_result.is_ok_and(|a| {
        a == json!({"routine":true,"necessary":true,"newDisclosure":false,"ownerDecision":false})
    }))
}
