use super::*;
#[cfg(test)]
mod tests;

fn protocol(ok: bool) -> Result<()> {
    check(ok, "protocol", "无法核对跟进建议，请查看最新消息。")
}

static PERSONAL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)请.{0,6}(本人|亲自).{0,12}(签|审批|申请|操作|到场|核验|办理)|需要.{0,6}本人|本人签字|",
        r"需要你.{0,8}(签|到场|提交申请|核验)|(?:请|麻烦|记得|还要|还得|需要).{0,15}",
        r"(?:发起|补提|补办|提交|填写|走).{0,8}(?:申请|手续|流程|请假单|审批单)|",
        r"请假.{0,5}(?:流程|申请).{0,8}(?:本人|你自己)|走.{0,4}请假流程"
    )).unwrap()
});
static DECIDE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"是否同意|能否接受|是否接受|能否批准|同意延期|你来决定|你拍板|请.{0,5}批准|同意吗|",
        r"(?:可以|能否|能不能|可否).{0,6}(?:延期|调整|改到|改为|改成|推迟|延后|加人|增派)|",
        r"(?:延期|调整|改到|改为|改成|推迟|延后|加人|增派).{0,14}(?:行吗|可以吗|能接受吗|同意吗)|",
        r"(?:需要|请|等)你.{0,6}(?:确认|决定|审批|拍板|分配)|确认调整为"
    ))
    .unwrap()
});

fn looks_delayed(value: &str) -> bool {
    static DELAY: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"(?i)延期|延后|推迟|要晚|赶不|来不及|卡在|阻塞|没完成|无法按|困难|有风险|delay|blocked|slip").unwrap()
    });
    DELAY.is_match(value)
}
fn weak(value: &str) -> bool {
    static ACK: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
        r"(?i)^(?:好的?|好嘞|行|可以|没问题|嗯+|已?(?:经)?(?:收到|看到|知悉|了解|明白|知道)[了啦哈]?|",
        r"谢谢|多谢|辛苦了?|我?(?:来|先|会|稍后|晚点)?(?:看[一下看]+|确认一下|处理|跟进|回复|同步)|",
        r"ok(?:ay)?|gotit|noted|thanks?|received|acknowledged)+$"
    )).unwrap()
    });
    let compact: String = value.chars().filter(|c| c.is_alphanumeric()).collect();
    compact.is_empty() || ACK.is_match(&compact)
}

pub(super) fn substantive(m: &V) -> bool {
    !weak(vision::content(m)) && !revoked(vision::content(m))
}

fn resolved(value: &str) -> bool {
    static RESOLVED: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)已(?:经)?(?:恢复|解决|修复|排除|解除|打通|就绪|解锁)|不再阻塞|\b(?:unblocked|resolved|restored|fixed)\b").unwrap()
    });
    RESOLVED.is_match(value) && !pending(value) && !provisional(value)
}

// Neither a bare receipt nor a prediction establishes what happened.
// Require both a verifiable reference and an affirmative outcome for a
// tracked delivery. Owner acceptance has a separate, explicit action.
static RECEIPT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)https?://[a-z0-9][a-z0-9./_?&=%#:\-]+|[a-z]{2,}-\d{2,}|",
        r"(?:版本|构建|工单|单号|编号|回执|build|release|v)\s*[:：#-]?\s*\d[\d.\-]+"
    ))
    .unwrap()
});

fn revoked(value: &str) -> bool {
    static REVOKED: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"(?i)撤回|撤销|作废|忽略上一|更正|说错了|发错了|有误|不实|取消交付|回滚|失效|retracted|withdrawn|reverted|revoked").unwrap()
    });
    REVOKED.is_match(value)
}

fn pending(value: &str) -> bool {
    static PENDING: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
        r"(?i)还没|尚未|未能|并未|无法|还需|仍需|暂未|失败|不合格|驳回|被拒|不算|不能|不代表|不等于|",
        r"未(?:通过|提交|交付|完成|审批|验收|处理|批准|提测|上线)|没(?:有)?(?:通过|交付|验收|完成)|",
        r"不(?:予|同意|通过|批准)|待(?:验收|确认|审批|审核|交付|处理|发布|提测|提交)|",
        r"(?:开发|准备|测试|办理|处理|审批|审核|进行|排期)中|仍在|还在|",
        r"\b(?:not|incomplete|pending|failed|rejected|under review|in progress)\b"
    )).unwrap()
    });
    PENDING.is_match(value) || looks_delayed(value) || revoked(value)
}

fn provisional(value: &str) -> bool {
    static FUTURE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"(?i)计划|拟在|预计|预期|可能|大概|预定|争取|有望|准备|打算|如果|假如|能否|是否|",
            r"将(?:要|于|会|在|提|交|完)|明天|后天|下周|下月|后续|稍后|晚点|[?？]|",
            r"\b(?:will|may|plan|planned|expect|expected|eta|tomorrow|scheduled|if)\b"
        ))
        .unwrap()
    });
    FUTURE.is_match(value)
}

fn delivery_act(value: &str) -> bool {
    static DONE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
        r"(?i)验收(?:已)?(?:通过|合格)|通过验收|签收成功|",
        r"已(?:经)?(?:正式)?(?:完成)?(?:交付|提测|发布|发版|上线|部署|修复|验收合格|签收|解决)|",
        r"(?:交付|提测|发布|上线|部署|修复|签收)(?:已)?(?:完成|成功)|",
        r"\b(?:delivered|released|deployed|shipped|accepted|signed off)\b"
    )).unwrap()
    });
    DONE.is_match(value)
}

fn leave_goal(goal: &str) -> bool {
    ["请假", "休假", "调休", "病假", "事假", "年假", "准假"]
        .iter()
        .any(|word| goal.contains(word))
}

fn formal_leave(goal: &str) -> bool {
    leave_goal(goal)
        && [
            "正式",
            "手续",
            "审批单",
            "申请单",
            "流程",
            "系统",
            "提交申请",
            "办结",
            "OA",
        ]
        .iter()
        .any(|word| goal.contains(word))
}

fn approval(value: &str) -> bool {
    static APPROVED: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"同意|准假|批准|获批|审批通过|审批已通过|可以(?:请假|休假|调休)|准予").unwrap()
    });
    APPROVED.is_match(value)
        && !pending(value)
        && ![
            "如果", "预计", "可能", "需要", "希望", "等待", "吗", "？", "?",
        ]
        .iter()
        .any(|w| value.contains(w))
}

fn formal_result(value: &str) -> bool {
    static FORMAL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"(?:请假单|审批|流程|休假单|申请|手续).{0,12}(?:已(?:经)?(?:完成|通过|批准|获批|办结|办妥)|审批通过|办理完成|办理成功|审批完成|审批成功|流程结束)|审批通过").unwrap()
    });
    FORMAL.is_match(value) && !pending(value) && !provisional(value)
}

fn concrete_answer(goal: &str, proof: &str) -> bool {
    // A forecast answers a request for a date. It doesn't establish current
    // progress unless the sender also gave a status update.
    static TIME_GOAL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)何时|什么时候|几[点号日]|哪[天日]|时间|日期|排期|预计|截止|when|\beta\b")
            .unwrap()
    });
    static STATUS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)已(?:经)?(?:完成|提交|开始|处理|进入)|正在|目前|当前|进度|[0-9]%|completed|started").unwrap()
    });
    if provisional(proof) && !TIME_GOAL.is_match(goal) && !STATUS.is_match(proof) && !pending(proof)
    {
        return false;
    }
    static LABEL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)工单号?|单号|编号|链接|回执|版本|构建|ticket|build").unwrap()
    });
    let rest = RECEIPT.replace_all(proof, "");
    !weak(&LABEL.replace_all(&rest, ""))
}

pub(in crate::agent::delegation) fn usable_answer(value: &str) -> bool {
    !weak(value)
        && !revoked(value)
        && !matches!(
            value.trim_matches(|c: char| !c.is_alphanumeric()),
            "图片" | "云文档"
        )
}

fn requires_recheck(value: &str) -> bool {
    pending(value)
        || provisional(value)
        || PERSONAL.is_match(value)
        || DECIDE.is_match(value)
        || ["改期", "改为", "改成", "改到", "取消", "变更"]
            .iter()
            .any(|w| value.contains(w))
}

// The same completion rules apply to replies discovered before first contact
// and to fresh replies. A prediction may answer a schedule question, but it
// cannot be evidence of delivery. A formal leave goal needs an actual receipt.
fn meets_goal(goal: &str, ask: bool, value: &str, proof: &str) -> bool {
    if !usable_answer(value)
        || !usable_answer(proof)
        || value.trim_end().ends_with(['?', '？'])
        || PERSONAL.is_match(value)
        || DECIDE.is_match(value)
    {
        return false;
    }
    if formal_leave(goal) {
        return formal_result(proof) && formal_result(value) && RECEIPT.is_match(value);
    }
    if leave_goal(goal) {
        return approval(value) && approval(proof);
    }
    if ask {
        return concrete_answer(goal, proof);
    }
    RECEIPT.is_match(value) && delivery_act(proof) && !pending(value) && !provisional(value)
}

pub(in crate::agent::delegation) fn answered_in_history(
    goal: &str,
    messages: &V,
    refs: &V,
) -> bool {
    let rows = items(messages);
    rows.iter().any(|m| {
        let value = s(&m["text"]);
        yes(&m["canCite"])
            && has(refs, &m["index"])
            && meets_goal(goal, true, value, value)
            && !rows.iter().any(|later| {
                later["index"] != m["index"]
                    && n(&later["atMs"]) >= n(&m["atMs"])
                    && requires_recheck(s(&later["text"]))
            })
    })
}

// Match the raw original and the exact input seen by the model. A masked
// mention or a dropped suffix must not be reconstructed as evidence.
fn cited(input: &Input, m: &V, phrase: &str) -> bool {
    m["source"] == "peer"
        && !yes(&m["bodyDeleted"])
        && !yes(&m["deleted"])
        && vision::content(m).contains(phrase)
        && input
            .fresh
            .iter()
            .position(|x| x["messageId"] == m["messageId"] && x["chatId"] == m["chatId"])
            .is_some_and(|index| s(&input.body["new"][index]["text"]).contains(phrase))
}

fn evidence_sufficient(t: &V, input: &Input, refs: &[&V], proof: &str) -> bool {
    let Some(origin) = input.routes.first() else {
        return false;
    };
    if origin["chatId"] != t["delegation"]["originChatId"] {
        return false;
    }
    let goal = format!(
        "{} {}",
        s(&input.body["goal"]),
        s(&input.body["completionCriteria"])
    );
    let ask = t["delegation"]["kind"] == "ask";
    refs.iter().any(|m| {
        if m["chatId"] != origin["chatId"] || !topic::same(m, origin) || !cited(input, m, proof) {
            return false;
        }
        meets_goal(&goal, ask, vision::content(m), proof)
            && !input.fresh.iter().any(|later| {
                later["messageId"] != m["messageId"]
                    && n(&later["createTimeMs"]) >= n(&m["createTimeMs"])
                    && requires_recheck(vision::content(later))
            })
    })
}

fn handoff(answer: &mut V, action: &str, question: &str) {
    let mut out = selected(
        answer,
        &["summary", "evidence", "blocker", "estimate", "dueAtMs"],
    );
    if answer["action"] == "complete" {
        out["summary"] = json!("现有依据不足以确认办妥，请你核对。");
    }
    extend(&mut out, json!({"action":action,"question":question}));
    *answer = out;
}

pub(super) fn checked(t: &V, input: &Input, mut answer: V) -> Result<V> {
    let required = ["action", "summary", "evidence"];
    let optional = [
        "blocker",
        "resolvedBy",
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
    let reassessment = owner_note || yes(&input.body["refresh"]);
    let trigger = yes(&input.body["due"]) || reassessment;
    let ignore = answer["action"] == "ignore";
    protocol(if ignore {
        refs.is_empty() && !input.fresh.is_empty()
    } else {
        !refs.is_empty() || (input.fresh.is_empty() && trigger) || answer["action"] == "wait"
    })?;
    let quoted = |field: &str, size| {
        let value = &answer[field];
        text(value, size) && refs.iter().any(|m| cited(input, m, s(value)))
    };
    for name in ["blocker", "estimate"] {
        protocol(answer[name].is_null() || quoted(name, 360))?;
    }
    if !answer["resolvedBy"].is_null() {
        protocol(quoted("resolvedBy", 360) && answer["blocker"].is_null())?;
        if !resolved(s(&answer["resolvedBy"]))
            || !refs
                .iter()
                .any(|m| cited(input, m, s(&answer["resolvedBy"])) && resolved(vision::content(m)))
        {
            remove(&mut answer, &["resolvedBy"]);
        }
    }
    let message = one_of(&answer["action"], &["follow", "expand"]);
    if message {
        protocol(
            text(&answer["draft"], 4000)
                && valid_reply_text(&answer["draft"])
                && !planning::untrusted_instruction(s(&answer["draft"]))
                && !s(&answer["draft"]).contains("（由 Vesivo 代回复）")
                && answer["question"].is_null()
                && (!refs.is_empty() || trigger),
        )?;
        let route = input.route(&answer["target"])?;
        protocol(
            input.body["requestedContact"].is_null()
                || answer["action"] == "expand"
                    && answer["target"] == input.body["requestedContact"],
        )?;
        if answer["action"] == "expand" {
            protocol(
                route["binding"].is_null()
                    && text(&answer["reason"], 720)
                    && (!refs.is_empty()
                        || reassessment && !items(&input.body["basis"]).is_empty())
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
    if PERSONAL.is_match(&fresh) && answer["action"] != "manual" {
        handoff(
            &mut answer,
            "manual",
            "对方要求本人办理，请查看原文并亲自处理。",
        );
    } else if DECIDE.is_match(&fresh) && !one_of(&answer["action"], &["decision", "manual"]) {
        handoff(&mut answer, "decision", "对方需要你作决定，你想怎么回复？");
    } else if message
        && (yes(&input.body["ambiguousContact"])
            || input.body["addressedContact"].is_i64()
                && input.body["addressedContact"] != answer["target"])
    {
        handoff(
            &mut answer,
            "decision",
            "这个称呼或关系还不能确定联系人，你想联系哪一位？",
        );
    } else if message && misplaced_preference(input, &answer["target"], s(&answer["draft"])) {
        handoff(
            &mut answer,
            "decision",
            "草稿中的称呼或说明可能属于其他联系人，请核对后再继续。",
        );
    } else if answer["action"] == "complete" {
        let proof = s(&answer["proof"]);
        let reliable = text(&answer["proof"], 600) && evidence_sufficient(t, input, &refs, proof);
        let incomplete =
            looks_delayed(&fresh) && (answer["blocker"].is_null() || answer["estimate"].is_null());
        if !reliable
            && formal_leave(&format!(
                "{} {}",
                s(&input.body["goal"]),
                s(&input.body["completionCriteria"])
            ))
            && refs.iter().any(|m| {
                input
                    .routes
                    .first()
                    .is_some_and(|origin| origin["chatId"] == m["chatId"] && topic::same(m, origin))
                    && cited(input, m, proof)
                    && approval(proof)
                    && approval(vision::content(m))
                    && !formal_result(vision::content(m))
            })
        {
            handoff(
                &mut answer,
                "manual",
                "请本人核对是否已获批准，并完成正式请假手续。",
            );
        } else if !reliable || incomplete {
            handoff(
                &mut answer,
                "decision",
                "现有消息还不足以确认办妥。要继续核实，还是由你验收？",
            );
        }
    }
    Ok(answer)
}

// Profile labels are not facts to forward. Do not present a proposed
// message containing another recipient's address or a private style note.
fn misplaced_preference(input: &Input, target: &V, draft: &str) -> bool {
    let contacts = items(&input.body["contacts"]);
    let alias = contacts
        .iter()
        .find(|c| c["index"] == *target)
        .map_or("", |c| s(&c["communication"]["alias"]));
    contacts.iter().any(|c| {
        let prefs = &c["communication"];
        let other = s(&prefs["alias"]);
        let extra = s(&prefs["extra"]);
        (!extra.is_empty() && extra.chars().count() >= 4 && draft.contains(extra))
            || (c["index"] != *target
                && !other.is_empty()
                && other != alias
                && !alias.contains(other)
                && (if other.chars().count() > 1 {
                    draft.contains(other)
                } else {
                    draft
                        .trim_start()
                        .strip_prefix(other)
                        .is_some_and(|tail| tail.starts_with(['，', ',', '：', ':']))
                }))
    })
}

fn review_address(input: &Input, target: &V, draft: &str) -> bool {
    static HONORIFIC: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^.{0,8}(哥|姐|总|老师|经理|主管|女士|先生|小姐|兄弟|领导|老板|总监|师傅|同学)[，,：:！!\s]")
            .unwrap()
    });
    let Some(c) = items(&input.body["contacts"])
        .iter()
        .find(|c| c["index"] == *target)
    else {
        return false;
    };
    let body = draft.trim_start();
    let alias = s(&c["communication"]["alias"]);
    let addressed = !alias.is_empty()
        && body.strip_prefix(alias).is_some_and(|text| {
            text.starts_with(['，', ',', '：', ':', '！', '!'])
                || text.starts_with(char::is_whitespace)
        });
    if HONORIFIC.is_match(body) && !addressed {
        return false;
    }
    !addressed
        || (!yes(&c["communication"]["never"])
            && input.fresh.is_empty()
            && body.matches(alias).count() == 1)
}

// The review model can assess meaning. Before invoking it, also reject
// literal names and new facts copied from other contacts. The reviewer
// must never be the only guard on cross-conversation disclosure.
fn outside_audience(input: &Input, target: &V, draft: &str) -> bool {
    let rows = items(&input.body["history"])
        .iter()
        .chain(items(&input.body["new"]));
    let mut known = String::new();
    let mut other = String::new();
    for row in rows {
        let place = if row["contact"] == *target {
            &mut known
        } else {
            &mut other
        };
        place.push_str(s(&row["text"]));
        place.push('\n');
    }
    if items(&input.body["contacts"]).iter().any(|c| {
        let name = s(&c["name"]);
        c["index"] != *target
            && name.chars().count() >= 2
            && draft.contains(name)
            && !known.contains(name)
    }) {
        return true;
    }
    if input
        .routes
        .iter()
        .filter(|c| c["binding"].is_object())
        .count()
        > 1
    {
        for key in ["summary", "estimate", "blocker"] {
            other.push_str(s(&input.body["task"][key]));
            other.push('\n');
        }
    }
    if other.is_empty() {
        return false;
    }
    static DETAILS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"(?i)[\d]{1,4}(?:[:./-]\d+)*\s*(?:点|时|日|月|号|%|人)?|[a-z][a-z0-9_.-]{2,}|(?:下周|周|星期)[一二三四五六日天]").unwrap()
    });
    let novel = |part: &str| other.contains(part) && !known.contains(part);
    DETAILS.find_iter(draft).any(|m| novel(m.as_str().trim()))
        || draft
            .chars()
            .collect::<Vec<_>>()
            .windows(5)
            .any(|slice| novel(&slice.iter().collect::<String>()))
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
            && (now - n(&route["sentAt"]) < reminder_interval(t)
                || now - n(&t["dueAtMs"]) > HOUR
                || n(&state["reminders"]) >= reminder_limit(t))
        || !input.fresh.is_empty()
            && (input.fresh.iter().any(|m| {
                let at = n(&m["createTimeMs"]);
                // A page recovered after a wake or reconnect can still be
                // followed by more recent corrections. It may inform a
                // reviewed draft, but never triggers a catch-up send.
                m["chatId"] != route["chatId"]
                    || at <= v.agent.delegation_resumed_at
                    || at <= n(&route["sentAt"])
                    || now - at > HOUR
            }) || items(&answer["evidence"]).len() != input.fresh.len()
                || input.fresh.iter().all(|m| weak(vision::content(m)))
                || input.fresh.iter().any(|m| revoked(vision::content(m))))
        || !review_address(input, target, s(&answer["draft"]))
        || outside_audience(input, target, s(&answer["draft"]))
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
