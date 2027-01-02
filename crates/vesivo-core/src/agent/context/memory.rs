//! Rank applicable preferences and knowledge, preserving the original visibility and order.
use super::*;

// Use whole identifiers and adjacent Han characters so a case can match
// a question even when the wording and punctuation are different.
pub(crate) fn terms(text: &str) -> HashSet<&str> {
    extract_terms(text, 3)
}

// A short identifier such as IR can disambiguate two otherwise identical
// rules. Count it as one clue, not a match on its own. Recipient selection
// keeps its stricter minimum length.
pub(crate) fn knowledge_terms(text: &str) -> HashSet<&str> {
    extract_terms(text, 2)
}

fn extract_terms(text: &str, min_ascii: usize) -> HashSet<&str> {
    let mut terms = HashSet::new();
    for part in pattern!(r"\p{Han}+|[a-z0-9]+(?:[._-][a-z0-9]+)*").find_iter(text) {
        let word = part.as_str();
        if word.is_ascii() {
            if word.len() >= min_ascii
                && (word.contains(|c: char| c.is_ascii_alphabetic())
                    || word.parse::<std::net::Ipv4Addr>().is_ok())
            {
                terms.insert(word);
            }
        } else {
            for ((start, _), (end, c)) in word.char_indices().zip(word.char_indices().skip(1)) {
                terms.insert(&word[start..end + c.len_utf8()]);
            }
        }
    }
    terms
}

pub(super) fn reference(m: &V) -> bool {
    m["category"] == "knowledge"
}

// Task context and search share the same projection. Only the source type
// is relevant to the model, never the original chat, IDs or allowlist.
pub(in crate::agent) fn task_memory(m: &V) -> V {
    let mut note = selected(
        m,
        &["category", "text", "trust", "updatedAtMs", "expiresAtMs"],
    );
    note["source"] = selected(&m["source"], &["type"]);
    learning::project_knowledge(m, &mut note);
    learning::project_handling(m, &mut note);
    note
}

const SUBJECT_LABELS: &[&str] = &["问题", "规则", "流程", "事实", "决策", "排查"];

fn subject(line: &str) -> Option<&str> {
    let (label, value) = line.split_once('　')?;
    SUBJECT_LABELS.contains(&label).then_some(value)
}

// Old and new notes can describe the same subject with different headings.
fn matches_subject(text: &str, query: &HashSet<&str>) -> bool {
    text.lines().filter_map(subject).any(|subject| {
        let subject = subject.to_ascii_lowercase();
        let words = knowledge_terms(&subject);
        !words.is_empty() && words.is_subset(query)
    })
}

// A match on generic instructions ("check permissions", "try again") is
// insufficient when the note also names the business process it applies to.
fn case_match<'a>(text: &str, query: &HashSet<&'a str>) -> (usize, HashSet<&'a str>) {
    let weight = |terms: &HashSet<&str>| -> usize {
        terms
            .iter()
            .map(|word| {
                if word.is_ascii() && word.len() >= 3 {
                    2
                } else {
                    1
                }
            })
            .sum()
    };
    let mut context = String::new();
    for line in text.lines() {
        if let Some((label, value)) = line.split_once('　')
            && (SUBJECT_LABELS.contains(&label)
                || matches!(label, "适用条件" | "适用范围" | "条件" | "现象"))
        {
            context.push(' ');
            context.push_str(value);
        }
    }
    // The body can mention several independent procedures. Only the title
    // and explicit conditions identify when a structured note is useful.
    let mut matched = knowledge_terms(if context.is_empty() { text } else { &context });
    matched.retain(|word| query.contains(*word));
    matched.retain(|word| {
        !matches!(
            *word,
            "问题"
                | "条件"
                | "适用"
                | "原因"
                | "结果"
                | "做法"
                | "规则"
                | "处理"
                | "确认"
                | "核对"
                | "验证"
                | "检查"
                | "需要"
                | "是否"
                | "可以"
                | "怎么"
                | "一下"
        )
    });
    let shared: HashSet<_> = matched
        .iter()
        .filter_map(|word| query.get(*word).copied())
        .collect();
    let focus = weight(&shared);
    if context.is_empty() {
        return (focus, shared);
    }
    (if focus < 2 { 0 } else { focus * 4 }, shared)
}

// Structured legacy cases only match on their subject and conditions. A
// plain sentence can also be found with the older exact-keyword lookup.
pub(crate) fn knowledge_score(text: &str, query: &HashSet<&str>) -> Option<usize> {
    let score = case_match(text, query).0;
    (score >= 2 || text.lines().any(|line| subject(line).is_some())).then_some(score)
}

pub(in crate::agent) fn reference_excerpt(text: &str) -> String {
    let lines: Vec<_> = text.lines().collect();
    if width(text) > 320 && lines.len() == 4 && lines.iter().all(|l| l.contains('　')) {
        // Preserve the applicability and action even in a long case review.
        lines
            .into_iter()
            .map(|line| excerpt(line, 79))
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        excerpt(text, 320)
    }
}

// Search only approved, applicable memories. Unrelated background chatter
// and the previous (possibly wrong) draft must not drive case selection.
pub(super) fn reply_memories<'a>(
    available: &'a [V],
    rows: &[V],
    t: &V,
    limit: usize,
) -> Vec<&'a V> {
    if available.is_empty() {
        return vec![];
    }
    let mut query = format!("{} {}", s(&t["ownerNote"]), s(&t["rewrite"]["instruction"]));
    let mut quotes = HashSet::new();
    for row in rows.iter().rev() {
        if yes(&row["current"]) || quotes.contains(s(&row["messageId"])) {
            query.push(' ');
            query.push_str(&excerpt(s(&row["text"]), 4800));
            if stable_id(&row["replyTo"]) {
                quotes.insert(s(&row["replyTo"]));
            }
        }
    }
    query.make_ascii_lowercase();
    let query = knowledge_terms(&query);
    let mut cases: Vec<_> = available
        .iter()
        .filter(|m| {
            reference(m)
                && learning::usable_knowledge(m)
                && (m["scope"] != "global" || learning::can_use_global(m))
        })
        .filter_map(|m| {
            let body = s(&m["text"]).to_ascii_lowercase();
            let (score, shared) = case_match(&body, &query);
            (score >= 2).then_some((score, shared, m))
        })
        .collect();
    // Ties preserve the existing scope and recency ordering. Reserve a
    // place for a communication preference even on a strong case match.
    cases.sort_by_key(|(score, _, _)| std::cmp::Reverse(*score));
    // Two systems may have the same error. Avoid a weaker match on symptoms
    // alone, but allow complementary knowledge whose full subject matches.
    cases
        .iter()
        .filter(|(_, words, m)| {
            cases.first().is_none_or(|(_, best, _)| {
                words.is_empty()
                    || words.len() >= best.len()
                    || !words.is_subset(best)
                    || matches_subject(s(&m["text"]), &query)
            })
        })
        .take(2)
        .map(|(_, _, m)| *m)
        .chain(available.iter().filter(|m| m["category"] == "preference"))
        .take(limit)
        .collect()
}

impl Service {
    pub(in crate::agent) fn task_memories(&self, t: &V, query: &str) -> Result<Vec<V>> {
        let lower = query.to_lowercase();
        let key_terms = knowledge_terms(&lower);
        let words: Vec<_> = pattern!(r"[\s，。！？,.;:]+")
            .split(&lower)
            .filter(|w| !w.is_empty())
            .take(12)
            .collect();
        // An explicit search can ask for the identifier alone. Match it as
        // a whole word in the subject, never as the "ir" in "Fire".
        let short_id = match words.as_slice() {
            [id] if id.len() == 2 && id.is_ascii() && key_terms.contains(*id) => Some(*id),
            _ => None,
        };
        let entries = applicable(
            self.memories(s(&t["accountKey"]))?,
            s(&t["chatId"]),
            self.now(),
        );
        let mut scored: Vec<_> = entries
            .into_iter()
            .filter_map(|m| {
                let content = s(&m["text"]).to_lowercase();
                if reference(&m)
                    && let Some(id) = short_id
                {
                    return case_match(&content, &key_terms)
                        .1
                        .contains(id)
                        .then_some((1, m));
                }
                let score = reference(&m)
                    .then(|| knowledge_score(&content, &key_terms))
                    .flatten()
                    .unwrap_or_else(|| words.iter().filter(|w| content.contains(**w)).count());
                (score > 0).then_some((score, m))
            })
            .collect();
        scored.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
        Ok(scored.into_iter().take(5).map(|(_, m)| m).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn different_workflows_with_the_same_error_prefer_the_business_match() {
        let saved = vec![
            json!({"category":"knowledge","text":"问题　CRM 提交失败\n适用条件　销售线索\n做法　核对客户\n结果　已恢复"}),
            json!({"category":"knowledge","text":"问题　ERP 提交失败\n适用条件　采购订单\n做法　核对库存\n结果　已恢复"}),
            json!({"category":"knowledge","text":"问题　排班错误\n适用条件　夜班\n做法　ERP 采购订单提交失败\n结果　其他业务"}),
            json!({"category":"knowledge","text":"规则　ERP 采购订单\n适用条件　国内\n例外　海外\n依据　合同"}),
        ];
        let current = json!({"current":true,"text":"erp 采购订单提交失败，怎么处理？"});
        assert_eq!(
            reply_memories(&saved, &[current], &V::Null, 3),
            [&saved[1], &saved[3]]
        );
        let long = format!(
            "问题　{}\n适用条件　需要已经完成审批\n做法　核实库存\n结果　{}",
            "采购".repeat(120),
            "通过".repeat(120)
        );
        let short = reference_excerpt(&long);
        assert!(
            width(&short) <= 320
                && short.contains("需要已经完成审批")
                && short.contains("核实库存")
        );
    }
    #[test]
    fn short_product_names_disambiguate_rules_without_matching_an_unrelated_word() {
        let saved = vec![
            json!({"category":"knowledge","text":"HR 漏洞由内部负责修复。"}),
            json!({"category":"knowledge","text":"IR 漏洞由供应商负责修复。"}),
            json!({"category":"knowledge","text":"Fire 系统漏洞由服务商修复。"}),
        ];
        for text in ["IR 漏洞谁处理？", "ir漏洞由谁负责修复？"] {
            let current = json!({"current":true,"text":text});
            assert_eq!(reply_memories(&saved, &[current], &V::Null, 3), [&saved[1]]);
        }
        for text in ["IR", "谁处理一下？"] {
            let current = json!({"current":true,"text":text});
            assert!(reply_memories(&saved, &[current], &V::Null, 3).is_empty());
        }
    }

    #[test]
    fn every_knowledge_heading_matches_its_subject_without_promoting_an_unrelated_action() {
        for label in ["问题", "规则", "流程", "事实", "决策", "排查"] {
            let saved = vec![
                json!({"category":"knowledge","text":format!("{label}　Vesivo 模型或工具返回不兼容的结果\n曾建议切换 GPT 进行对照。"),"verification":"pending"}),
                json!({"category":"knowledge","text":format!("{label}　设备重装后的检查\n另见 Vesivo 模型或工具返回不兼容的结果。")}),
                json!({"category":"knowledge","text":format!("{label}　Vesivo 模型不兼容\n已淘汰"),"verification":"invalidated"}),
            ];
            let current = json!({"current":true,"text":"Vesivo 提示模型或工具返回了不兼容的结果"});
            assert_eq!(
                reply_memories(&saved, &[current], &V::Null, 3),
                [&saved[0]],
                "{label}"
            );
            let query = json!({"current":true, "text":"GPT 怎么使用？"});
            assert!(reply_memories(&saved, &[query], &V::Null, 3).is_empty());
        }
    }

    #[test]
    fn case_search_uses_the_quote_chain_but_not_an_old_draft_or_unrelated_context() {
        let saved = vec![
            json!({"category":"knowledge","text":"客户端更新后先查代理设置"}),
            json!({"category":"knowledge","text":"报销退回的规则"}),
            json!({"category":"knowledge","text":"服务器访问说明"}),
        ];
        let task = json!({"rewrite":{"text":"报销退回", "instruction":"再短一点"}});
        let mut lines = vec![
            json!({"messageId":"om_error","text":"客户端更新后出错"}),
            json!({"messageId":"om_request","text":"可以发截图吗","replyTo":"om_error"}),
            json!({"messageId":"om_noise","text":"服务器访问"}),
            json!({"messageId":"om_photo","text":"[图片]","current":true,"replyTo":"om_request"}),
        ];
        assert_eq!(reply_memories(&saved, &lines, &task, 3), vec![&saved[0]]);
        lines[3] = json!({"messageId":"om_new","text":"收到，多谢","current":true});
        assert!(reply_memories(&saved, &lines, &task, 3).is_empty());
    }
}
