//! Derive a small, editable knowledge record from a model suggestion. Evidence
//! excerpts belong to the live review, never to the stored model context.
use super::*;

const METADATA: [&str; 2] = ["knowledgeType", "verification"];

pub(crate) fn edit_metadata(note: &mut V, old: &V, choice: &V) -> Result<()> {
    let knowledge = note["category"] == "knowledge";
    if choice
        .get("knowledgeType")
        .is_some_and(|x| !knowledge || !valid_knowledge_type(s(x)))
        || choice
            .get("verification")
            .is_some_and(|x| !knowledge || !valid_verification(s(x)))
    {
        return fail("validation", "请核对知识类型和验证状态。");
    }
    for key in METADATA {
        if !knowledge {
            if let Some(fields) = note.as_object_mut() {
                fields.remove(key);
            }
        } else if let Some(value) = choice.get(key) {
            note[key] = value.clone();
        } else if old["category"] == "knowledge" {
            if key == "verification"
                && old[key] != "invalidated"
                && s(&old["text"]).trim() != s(&note["text"]).trim()
            {
                note[key] = json!("pending");
            } else if let Some(value) = old.get(key) {
                note[key] = value.clone();
            }
        }
    }
    Ok(())
}

// Filter mechanical close receipts and generic filler as whole statements.
// Never strip words from a real method, failure report or negative finding.
pub(super) fn empty_action(text: &str) -> bool {
    let v = dedup::normalize(text);
    matches!(
        v.as_str(),
        "" | "未说明"
            | "未确认"
            | "无"
            | "无反馈"
            | "待确认"
            | "待验证"
            | "尚无后续验证"
            | "收到"
            | "谢谢"
            | "好的"
            | "好了"
            | "可以了"
            | "已处理"
            | "处理完毕"
            | "已完成"
            | "已确认"
            | "已修复"
            | "确认完成"
            | "已解决"
            | "已恢复"
            | "完成"
            | "修复"
            | "我修一下"
            | "修复后更新"
            | "修复后再更新"
            | "后续跟进"
            | "继续跟进"
            | "后续继续跟进"
            | "有问题需要解决"
            | "本人确认完成"
            | "本人已确认业务完成"
            | "本人确认业务已完成"
            | "本人确认业务完成"
            | "任务已完成"
            | "业务已完成"
            | "需要修复"
            | "修复问题"
            | "需要解决"
    )
}

pub(super) fn useful(note: &V, draft: &V) -> bool {
    if note["category"] != "knowledge" {
        return true;
    }
    if let Some(case) = note.get("case") {
        return !empty_action(s(&case["action"]));
    }
    let body = s(&note["text"]);
    // A downgraded badge does not correct prose that still claims success.
    // Discard such a suggestion rather than rewriting the model's claim.
    if note.get("knowledgeType").is_some()
        && draft["verification"] != "verified"
        && [s(&note["title"]), body]
            .into_iter()
            .flat_map(|part| part.split(['。', '，', '\n', '；', ',']))
            .any(|clause| {
                let claim = clause.trim();
                ![
                    "未", "无", "没", "不能", "不足", "并不", "待核", "待验", "尚", "是否", "如果",
                    "若", "需要", "建议", "如已", "？", "?",
                ]
                .iter()
                .any(|word| claim.contains(word))
                    && ([
                        "已解决",
                        "已修复",
                        "已恢复正常",
                        "验证通过",
                        "复测通过",
                        "验收通过",
                        "实测可用",
                        "已彻底清除",
                        "确认已上线",
                    ]
                    .iter()
                    .any(|word| claim.contains(word))
                        || draft["verification"] == "pending"
                            && note["verification"] != "pending"
                            && (claim.contains("已执行")
                                || claim.contains("已经")
                                || claim.contains("已完成")))
            })
    {
        return false;
    }
    !empty_action(body)
        && !body.split(['。', '，', '\n', '；', ',']).all(empty_action)
        && note.get("title").is_none_or(|title| {
            let heading = dedup::normalize(s(title));
            !heading.is_empty() && heading != dedup::normalize(body)
        })
}

pub(super) fn supports_learning(sample: &V) -> bool {
    // Task labels, scheduled reminders and a click on Done are not evidence.
    !sample["task"].is_string()
        || ["progress", "outcome"].iter().any(|key| {
            let text = s(&sample[*key]);
            !empty_action(text) && text != s(&sample["task"]) && text != "核对中"
        })
        || items(&sample["context"])
            .iter()
            .any(|m| !empty_action(s(&m["text"])))
}

// Match the exact quote, but classify it in its original clause. A model
// cannot extract “验证通过” from “尚未验证通过”, nor transfer an adjacent
// failure/success to the action it cited.
fn evidence_level(text: &str, proof: &str) -> u8 {
    let mut best = 0;
    for (start, _) in text.match_indices(proof) {
        let end = start + proof.len();
        let mut cursor = 0;
        for clause in text.split_inclusive(['。', '！', '？', '?', '!', '\n', '；', ';', '，', ','])
        {
            let lo = cursor;
            cursor += clause.len();
            if lo >= end {
                break;
            }
            if cursor <= start {
                continue;
            }
            let quoted = &text[start.max(lo)..end.min(cursor)];
            if quoted.trim().chars().count() < 3
                || empty_action(quoted)
                || [
                    "打算",
                    "建议",
                    "待验证",
                    "试试看",
                    "应该",
                    "可能",
                    "计划",
                    "如果",
                    "是否",
                    "尚未",
                    "还没",
                    "未确认",
                    "准备",
                    "我会",
                    "？",
                    "?",
                    "没有",
                    "未能",
                    "未通过",
                    "不通过",
                    "未完成",
                    "没完成",
                    "未执行",
                    "未恢复",
                    "尚无",
                    "未验证",
                    "不能确认",
                    "并未",
                    "并非",
                    "不确定",
                    "未曾",
                    "未做",
                    "不代表",
                    "没通过",
                    "无法确认",
                    "了吗",
                ]
                .iter()
                .any(|word| clause.contains(word))
            {
                continue;
            }
            if [
                "验证通过",
                "复测通过",
                "测试通过",
                "验收通过",
                "核查通过",
                "复测正常",
                "验证成功",
                "验证无误",
                "恢复正常",
                "已恢复",
                "核实无误",
                "实测可用",
                "测试成功",
                "确认正常",
                "测试正常",
                "核对一致",
                "验证有效",
            ]
            .iter()
            .any(|word| quoted.contains(word))
                && ![
                    "无法",
                    "仍然",
                    "失败",
                    "异常",
                    "不成功",
                    "不正常",
                    "未",
                    "没有",
                    "并不",
                ]
                .iter()
                .any(|word| clause.contains(word))
            {
                best = 2;
            } else if [
                "已",
                "做过",
                "完成",
                "执行了",
                "试过",
                "试了",
                "操作了",
                "处理过",
                "改了",
                "过了",
                "重试了",
            ]
            .iter()
            .any(|word| quoted.contains(word))
            {
                best = best.max(1);
            }
        }
    }
    best
}

fn sample_level(sample: &V, proof: &str) -> u8 {
    if sample["speaker"].is_string() {
        return if matches!(s(&sample["speaker"]), "代理代发" | "来源待核对") {
            0
        } else {
            evidence_level(s(&sample["text"]), proof)
        };
    }
    // Drafts, task titles and prior memories are never proof of execution.
    ["actual", "outcome"]
        .iter()
        .map(|key| s(&sample[*key]))
        .chain(
            ["feedback", "context"]
                .iter()
                .flat_map(|key| items(&sample[*key]))
                .map(|m| s(&m["text"])),
        )
        .map(|line| evidence_level(line, proof))
        .max()
        .unwrap_or_default()
}

fn supported_status(note: &V, samples: &[&V]) -> &'static str {
    let status = s(&note["verification"]);
    let proof = s(&note["proof"]).trim();
    // Short, specific reports such as “已重装” distinguish the action.
    // A same-length generic receipt such as “已完成” still has no object.
    if status == "pending" || proof.chars().count() < 3 || empty_action(proof) {
        return "pending";
    }
    match samples
        .iter()
        .map(|sample| sample_level(sample, proof))
        .max()
    {
        Some(2) if status == "verified" => "verified",
        Some(1 | 2) => "executed",
        _ => "pending",
    }
}

pub(super) fn draft(note: &V, samples: &[&V], batch: bool) -> Option<V> {
    let kind = s(&note["knowledgeType"]);
    let title = s(&note["title"]).trim();
    let body = s(&note["text"]).trim();
    if note["category"] != "knowledge"
        || !valid_knowledge_type(kind)
        || !matches!(
            s(&note["verification"]),
            "pending" | "executed" | "verified"
        )
        || !nonempty_text(&note["title"], 240)
        || title.contains(['\r', '\n', '\t'])
        || !nonempty_text(&note["text"], 1_700)
        || body.chars().count() > 400
        || note.get("proof").is_some_and(|q| !nonempty_text(q, 600))
        || !note.as_object()?.keys().all(|k| {
            matches!(
                k.as_str(),
                "category"
                    | "knowledgeType"
                    | "title"
                    | "text"
                    | "verification"
                    | "proof"
                    | "indices"
            ) || batch
                && matches!(
                    k.as_str(),
                    "conflict" | "relatedIndex" | "relation" | "mergeDraft"
                )
        })
    {
        return None;
    }
    let heading = match kind {
        "troubleshooting" => "问题",
        "investigation" => "排查",
        "procedure" => "流程",
        "decision" => "决策",
        "rule" => "规则",
        "fact" => "事实",
        _ => return None,
    };
    let verification = supported_status(note, samples);
    Some(
        json!({"text":format!("{heading}　{title}\n{body}"),"verification":verification,"knowledgeType":kind}),
    )
}

/// Keep the model's zero-based position out of storage. Resolve only against
/// the exact authorized hint list, with no fallback to a nearby text match.
pub(super) fn related(note: &V, hints: &[(V, V)], chat: &str) -> Option<V> {
    let index = usize::try_from(note["relatedIndex"].as_u64()?).ok()?;
    let (_, old) = hints.get(index)?;
    let relation = s(&note["relation"]);
    if old["category"] != "knowledge"
        || note["category"] != "knowledge"
        || old["chatId"] != chat
        || old["allowedChatIds"] != json!([chat])
        || !old["expiresAtMs"].is_null()
        || !usable_knowledge(old)
        || !matches!(
            (relation, yes(&note["conflict"])),
            ("complement", false) | ("conflict", true)
        )
    {
        return None;
    }
    let mut link = json!({"memoryId":old["memoryId"],"relation":relation,"hash":digest(old)});
    if relation == "complement" {
        if !nonempty_text(&note["mergeDraft"], 2_000) || empty_action(s(&note["mergeDraft"])) {
            return None;
        }
        link["draft"] = note["mergeDraft"].clone();
    }
    Some(link)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quote_does_not_lose_its_original_negation_speaker_or_question() {
        for text in [
            "尚未验证通过。",
            "验证通过了吗？",
            "如果验证通过就回复。",
            "只是建议验证通过后再提交",
        ] {
            assert_eq!(evidence_level(text, "验证通过"), 0, "{text}");
        }
        let note = json!({"verification":"verified","proof":"验证通过"});
        for source in [
            json!({"incoming":"验证通过"}),
            json!({"draft":"验证通过"}),
            json!({"task":"验证通过"}),
            json!({"speaker":"代理代发","text":"验证通过"}),
            json!({"speaker":"来源待核对","text":"验证通过"}),
        ] {
            assert_eq!(supported_status(&note, &[&source]), "pending");
        }
        assert_eq!(
            supported_status(&note, &[&json!({"feedback":[{"text":"按原环境验证通过"}]})]),
            "verified"
        );
        let action = json!({"verification":"verified","proof":"已经推送完成。是否上线尚未确认。"});
        assert_eq!(
            supported_status(&action, &[&json!({"actual":action["proof"]})]),
            "executed"
        );
    }

    #[test]
    fn short_feedback_must_identify_an_action() {
        for (proof, status) in [
            ("已重装", "executed"),
            ("已推送", "executed"),
            ("已完成", "pending"),
            ("已解决", "pending"),
            ("我修一下", "pending"),
        ] {
            let note = json!({"verification":"verified","proof":proof});
            let source = json!({"feedback":[{"text":proof}]});
            assert_eq!(supported_status(&note, &[&source]), status, "{proof}");
        }
    }

    #[test]
    fn an_unsupported_success_is_not_saved_under_a_weaker_label() {
        let mut input = json!({"category":"knowledge","knowledgeType":"investigation","title":"模型返回不兼容",
            "text":"切换模型复测通过。","verification":"verified","proof":"复测通过","indices":[0]});
        let source = json!({"actual":"应该是兼容问题，可以换模型试试。"});
        let body = draft(&input, &[&source], false).unwrap();
        assert_eq!(body["verification"], "pending");
        assert!(!useful(&input, &body));
        input["text"] = json!("建议换模型重试，尚未确认是否复测通过。");
        assert!(useful(&input, &draft(&input, &[&source], false).unwrap()));
    }
}
