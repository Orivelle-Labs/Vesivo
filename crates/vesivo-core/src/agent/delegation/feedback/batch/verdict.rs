use super::*;

fn protocol(ok: bool) -> Result<()> {
    check(ok, "protocol", "未能核实反馈原文，请重新补查。")
}

// A literal substring can still misrepresent the sender, e.g. quoting
// "更新成功" out of "没有更新成功". Check the whole relevant clause.
fn scope(text: &str, start: usize, end: usize) -> &str {
    let boundary = ['，', ',', '。', '；', ';', '！', '!', '\n'];
    let from = text[..start]
        .rfind(boundary)
        .map_or(0, |i| text.ceil_char_boundary(i + 1));
    let to = if text[..end].ends_with(boundary) {
        end
    } else {
        text[end..].find(boundary).map_or(text.len(), |i| end + i)
    };
    &text[from..to]
}

fn state<'a>(suggested: &'a str, strength: &str, proof: &str, clause: &str) -> Option<&'a str> {
    static AMBIGUOUS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?i)^(?:好了|搞定了?|恢复了?|已恢复|没问题|解决了?|可以了|完成了?|done|ok)[。!！ ]*$",
        )
        .unwrap()
    });
    static QUALIFIER: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
        r"(?i)没有|没能|没(?:装|更|做|弄|搞|好|完|成)|不[是能对行会]|未(?:能|更新|安装|完成|成功|通过|解决)|",
        r"还[没在]|尚未|无法|失败|取消|回滚|预计|计划|预期|打算|准备|明天|下周|稍后|晚点|如果|是否|能否|[?？]|",
        r"\b(?:not|never|failed|unable|planned|pending|tomorrow|will|might)\b"
    )).unwrap()
    });
    if strength == "ambiguous" || strength != "quote" && AMBIGUOUS.is_match(proof) {
        return Some("clue");
    }
    static RECEIPT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"(?i)(?:收到|已阅|知悉|看到了|了解了|知道了|明白了|noted|got it|received)[了啦哈啊。！! .]*$").unwrap()
    });
    if matches!(strength, "adjacent" | "indirect")
        && !["上次", "之前", "刚才", "那个", "前几天"]
            .iter()
            .any(|s| clause.contains(s))
    {
        // Mere proximity cannot attach a different subject, e.g. "支付故障已恢复".
        if strength == "indirect"
            || suggested != "acknowledged"
            || progress::decision::usable_answer(proof)
        {
            return None;
        }
    }
    if QUALIFIER.is_match(clause) && !QUALIFIER.is_match(proof) {
        return None;
    }
    if suggested == "reported" {
        if RECEIPT.is_match(clause) && !QUALIFIER.is_match(clause) {
            return RECEIPT.is_match(proof).then_some("acknowledged");
        }
        if !progress::decision::usable_answer(proof) || !progress::decision::usable_answer(clause) {
            return Some("clue");
        }
        if QUALIFIER.is_match(clause) {
            return Some("update");
        }
    }
    Some(suggested)
}

// The same sentence may name multiple products. Recheck the cited clause
// against the competing subjects, even for a valid task/message pair.
fn belongs(tasks: &[V], visible: &V, task: usize, clause: &str) -> bool {
    let subject = |t: &V| format!("{} {} {}", s(&t["title"]), s(&t["goal"]), s(&t["sent"]));
    let title = subject(&tasks[task]);
    let cited_versions = matching::versions(clause);
    let intended_versions = matching::versions(&title);
    if !cited_versions.is_empty()
        && !intended_versions.is_empty()
        && cited_versions.is_disjoint(&intended_versions)
    {
        return false;
    }
    let query = matching::words(clause);
    let own = matching::words(&title);
    // A message can also discuss something with no delegated task. A
    // product mentioned elsewhere in it cannot lend its name to a claim
    // about another subject, even with only one candidate.
    if own.is_disjoint(&query)
        && intended_versions.is_disjoint(&cited_versions)
        && !matching::installation(&own, clause)
        && !own.is_disjoint(&matching::words(s(&visible["text"])))
    {
        return false;
    }
    for other in tasks
        .iter()
        .filter(|t| t["index"] != task + 1 && has(&visible["candidates"], &t["index"]))
    {
        let alternative = matching::words(&subject(other));
        if !own.difference(&alternative).any(|w| query.contains(w))
            && alternative.difference(&own).any(|w| query.contains(w))
        {
            return false;
        }
    }
    true
}

pub(super) fn validate(jobs: &[V], input: &Input, answer: &V) -> Result<Vec<(usize, V)>> {
    protocol(
        fields(answer, &["matches"], &[]).is_ok()
            && answer["matches"].is_array()
            && items(&answer["matches"]).len() <= BATCH * TASKS,
    )?;
    let mut rows = Vec::new();
    let mut seen = HashSet::new();
    for item in items(&answer["matches"]) {
        protocol(
            fields(item, &["task", "message", "state", "proof"], &[]).is_ok()
                && integer(&item["task"], 1, jobs.len() as i64)
                && integer(&item["message"], 1, input.sources.len() as i64)
                && one_of(
                    &item["state"],
                    &[
                        "acknowledged",
                        "planned",
                        "reported",
                        "blocked",
                        "question",
                        "update",
                        "clue",
                    ],
                )
                && text(&item["proof"], 600),
        )?;
        let i = n(&item["task"]) as usize - 1;
        let j = n(&item["message"]) as usize - 1;
        let source = &input.sources[j];
        let visible = &input.body["messages"][j];
        let proof = s(&item["proof"]).trim();
        protocol(
            seen.insert((i, j))
                && has(&visible["candidates"], &item["task"])
                && !proof.is_empty()
                && s(&visible["text"]).contains(proof)
                && !planning::untrusted_instruction(proof),
        )?;
        let text = s(&source["text"]);
        let Some(start) = text.find(proof) else {
            return fail("protocol", "反馈原文已变化。");
        };
        let end = start + proof.len();
        let entry = queued(&jobs[i])
            .iter()
            .find(|e| evidence::same(e, source))
            .ok_or_else(|| safe_error("conflict"))?;
        let strength = if has(&visible["quoted"], &item["task"]) {
            "quote"
        } else {
            s(&entry["strength"])
        };
        let clause = scope(text, start, end);
        if !belongs(items(&input.body["tasks"]), visible, i, clause) {
            continue;
        }
        let Some(kind) = state(s(&item["state"]), strength, proof, clause) else {
            continue;
        };
        let mut e = evidence::reference(source);
        extend(
            &mut e,
            json!({"state":kind,"start":start,"end":end,
            "kind":if kind=="clue" {"clue"} else {"feedback"},"unread":kind!="clue"}),
        );
        rows.push((i, e));
    }
    rows.sort_by(|a, b| order(&a.1).cmp(&order(&b.1)));
    Ok(rows)
}
