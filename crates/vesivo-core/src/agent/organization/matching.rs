//! A local, deliberately conservative candidate search. Similarity only
//! determines what to show for review, never what to write or deactivate.
use super::*;
use crate::learning::normalize;

type Gram = (char, char);

#[derive(Default)]
struct Signature {
    phrase: String,
    grams: HashSet<Gram>,
    chars: HashSet<char>,
    facts: Vec<String>,
    negative: bool,
}

pub(super) fn category(m: &V) -> &str {
    if let Some(category) = m["category"].as_str() {
        category
    } else if m["kind"] != "owner_preference" {
        "knowledge"
    } else if m["source"]["type"] == "reply_review" {
        "experience"
    } else {
        "habit"
    }
}

// Application ranges are sets. A common source chat or one overlapping chat
// must never turn two different authorizations into a single broader one.
fn partition(m: &V) -> String {
    let global = m["scope"] == "global";
    let mut chats = if global {
        vec![]
    } else {
        items(&m["allowedChatIds"])
            .iter()
            .map(s)
            .collect::<Vec<_>>()
    };
    chats.sort_unstable();
    json!([category(m), m["kind"], global, chats, m["expiresAtMs"]]).to_string()
}

// A heading should identify the topic, without picking one side of a
// disagreement before the owner has even seen the alternatives.
pub(super) fn title(source: &str, other: &str, kind: Kind) -> String {
    let shorten = |topic: &str| {
        if topic.chars().count() > 11 {
            format!("{}…", topic.chars().take(10).collect::<String>().trim_end())
        } else {
            topic.to_owned()
        }
    };
    if kind == Kind::Conflict {
        static SPLIT: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"安排在|时间是|提前|每?(?:星期|周|礼拜)[一二三四五六日天]|上午|下午|晚上|早上|不要|不能|无需|需要|禁止|不|[〇零一二三四五六七八九十百千两\d\s.。:：，,；！？]+").unwrap()
        });
        let topic = SPLIT
            .split(source)
            .chain(SPLIT.split(other))
            .map(|s| s.trim_start_matches('开').trim_end_matches("安排"))
            .filter(|s| s.chars().count() >= 2 && source.contains(s) && other.contains(s))
            .max_by_key(|s| s.chars().count());
        let timed = ["周", "礼拜", "星期", "点", "上午", "下午", ":", "："]
            .iter()
            .any(|t| source.contains(t) && other.contains(t));
        return match topic {
            Some(t) if timed && t.chars().count() <= 8 && !t.contains("时间") => {
                format!("{t}时间")
            }
            Some(t) => shorten(t),
            None if timed => "时间安排".to_owned(),
            None => "核对记忆内容".to_owned(),
        };
    }
    let topic = source
        .trim()
        .split(['。', '，', ',', '；', '\n', '！', '？'])
        .find(|s| s.trim().chars().count() >= 4)
        .unwrap_or(source)
        .trim();
    if topic.chars().count() > 11 {
        for verb in ["统一", "存放在", "放在", "存到", "需要", "必须"] {
            if let Some((subject, _)) = topic.split_once(verb)
                && (3..=11).contains(&subject.chars().count())
            {
                return subject.to_owned();
            }
        }
    }
    shorten(topic)
}

fn signatures(text: &str) -> Signature {
    static VALUES: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"周[一二三四五六日]|上午|下午|晚上|早上|邮件|电话|短信|微信|飞书|启动|取消|",
            r"[0-9]+(?:[.:][0-9]+)*%?|[〇零一二三四五六七八九十百千两]+",
            r"(?:天|小时|分钟|点|次|号|月|日|元|个|句|条)"
        ))
        .unwrap()
    });
    // Fold paraphrases for retrieval only. Do not relax the approval or
    // learning dedup rules: numbers, polarity and the originals still matter.
    static LEAD: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(结论|判断|重点|结果|摘要)(?:放在|写在|放到)(回复|邮件|消息)?(?:开头|最前面)")
            .unwrap()
    });
    static ONCE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"仅能([\p{Han}]{1,5}?)一次").unwrap());
    let mut phrase = normalize(text.trim().trim_start_matches('请'));
    for (from, to) in [
        ("星期", "周"),
        ("礼拜", "周"),
        ("周天", "周日"),
        ("：", ":"),
        ("答复", "回复"),
        ("回应", "回复"),
        ("理由", "原因"),
        ("解释", "说明"),
        ("说明放在后面", "再说明"),
        ("说明放后面", "再说明"),
        ("简要", "简洁"),
        ("句话", "句"),
        ("结论先行", "先给结论"),
        ("开头先给", "先给"),
        ("最重要的判断", "结论"),
        ("回复时", "回复"),
        ("核实", "确认"),
        ("核对", "确认"),
        ("了解", "确认"),
        ("波及", "影响"),
        ("排查故障", "遇到问题"),
        ("哪些业务", "范围"),
        ("影响的范围", "影响范围"),
        ("开会前", "会前"),
        ("会议前", "会前"),
        ("议程", "议题"),
        ("开会后", "会后"),
        ("存到", "放在"),
        ("放到", "放在"),
        ("存放在", "放在"),
        ("统一", ""),
        ("不允许", "不"),
        ("禁止", "不"),
        ("不可", "不"),
        ("不得", "不"),
        ("不要", "不"),
        ("不能", "不"),
        ("无需", "不需要"),
        ("只能", "仅能"),
        ("仅可", "仅能"),
        ("必须", "需要"),
        ("的", ""),
        ("把", ""),
    ] {
        if phrase.contains(from) {
            phrase = phrase.replace(from, to);
        }
    }
    phrase = LEAD
        .replace_all(&phrase, "${2}先给${1}")
        .replace("先给判断", "先给结论");
    phrase = ONCE.replace_all(&phrase, "不重复${1}").into_owned();
    let negative =
        phrase.contains(['不', '勿']) || phrase.contains("仅能") || phrase.contains("避免");
    // Preserve order: 9:00–17:00 and 17:00–9:00 are different intervals.
    let mut facts = VALUES
        .find_iter(&phrase)
        .map(|m| m.as_str().to_owned())
        .collect::<Vec<_>>();
    // A long shared description may differ only in its destination or ID.
    // Keep Latin identifiers separate from the surrounding Chinese text.
    static IDENTIFIERS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[a-z]+").unwrap());
    if phrase
        .chars()
        .any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
    {
        facts.extend(
            IDENTIFIERS
                .find_iter(&phrase)
                .map(|m| m.as_str().to_owned()),
        );
    }
    let body = VALUES.replace_all(&phrase, " ");
    let mut chars = HashSet::new();
    let mut grams = HashSet::new();
    let mut last = None;
    for c in body.chars() {
        if !c.is_alphanumeric() || c == '不' {
            if c != '不' {
                last = None
            }
            continue;
        }
        chars.insert(c);
        if let Some(previous) = last {
            grams.insert((previous, c));
        }
        last = Some(c);
    }
    Signature {
        phrase,
        grams,
        chars,
        facts,
        negative,
    }
}

// Sørensen–Dice coefficients, scaled to preserve deterministic integer ties.
fn similarity<T: Eq + std::hash::Hash>(a: &HashSet<T>, b: &HashSet<T>) -> usize {
    200 * a.intersection(b).count() / (a.len() + b.len()).max(1)
}
fn classify(a: &Signature, b: &Signature) -> Option<(usize, Kind)> {
    if a.phrase.is_empty() || b.phrase.is_empty() {
        return None;
    }
    if a.phrase == b.phrase {
        return Some((1000, Kind::Duplicate));
    }
    let shared = a.grams.intersection(&b.grams).count();
    let grams = similarity(&a.grams, &b.grams);
    let chars = similarity(&a.chars, &b.chars);
    let score = grams + chars;
    let (short, long) = if a.phrase.len() <= b.phrase.len() {
        (a, b)
    } else {
        (b, a)
    };
    let extended = long.phrase.contains(&short.phrase)
        && long.phrase.chars().count() >= short.phrase.chars().count() + 3;
    let fact_conflict = !a.facts.is_empty()
        && !b.facts.is_empty()
        && a.facts != b.facts
        && !(extended && short.facts.len() < long.facts.len());
    if fact_conflict || a.negative != b.negative {
        return (grams >= 65 || shared >= 3 && score >= 94)
            .then_some((700 + score, Kind::Conflict));
    }
    if shared < 2 {
        return None;
    }
    // Reordered clauses can still cover the same concepts. Only use the
    // lower overlap threshold when at least six bigrams survive reordering
    // and neither text carries a substantially longer qualification.
    let lengths = [a.phrase.chars().count(), b.phrase.chars().count()];
    let balanced = lengths[0].abs_diff(lengths[1]) * 4 <= lengths[0].max(lengths[1]);
    if !extended
        && a.facts == b.facts
        && balanced
        && (grams >= 74 && chars >= 78
            || chars >= 86 && grams >= 46
            || shared >= 6 && grams >= 45 && chars >= 65)
    {
        return Some((400 + score, Kind::Duplicate));
    }
    // Require two shared anchors, or a substantial shared phrase. This
    // permits shorter, complementary details while avoiding a single term.
    let common = a
        .grams
        .intersection(&b.grams)
        .flat_map(|&(x, y)| [x, y])
        .collect::<HashSet<_>>();
    if common.len() >= 4
        && (score >= 82
            || shared >= 3 && shared * 4 >= a.grams.len().min(b.grams.len()) * 3
            || shared >= 2 && grams >= 15 && chars >= 30 && a.facts != b.facts)
    {
        return Some((score, Kind::Complement));
    }
    None
}

pub(super) fn suggestions(memories: &[V], rows: &Index<'_>, kept: &[Group]) -> Vec<Group> {
    let mut buckets: HashMap<String, Vec<&V>> = HashMap::new();
    for m in memories {
        if rows.contains_key(s(&m["memoryId"])) {
            buckets.entry(partition(m)).or_default().push(m);
        }
    }
    let excluded: HashSet<_> = kept.iter().map(|g| g.memory_ids.clone()).collect();
    let mut groups = Vec::new();
    for notes in buckets.values().filter(|bucket| bucket.len() > 1) {
        // Bound the candidate window for common phrases. Each row can be
        // offered in at most one group per scan, even with many repeats.
        let mut postings: HashMap<Gram, Vec<usize>> = HashMap::new();
        let mut exact: HashMap<String, Vec<usize>> = HashMap::new();
        let mut waiting: HashMap<usize, Signature> = HashMap::new();
        for (i, &note) in notes.iter().enumerate() {
            let current = signatures(s(&note["text"]));
            let mut hits = HashMap::<usize, usize>::new();
            for key in &current.grams {
                if let Some(indices) = postings.get(key) {
                    for &j in indices.iter().rev().take(24) {
                        if waiting.contains_key(&j) {
                            *hits.entry(j).or_default() += 1
                        }
                    }
                }
            }
            if let Some(indices) = exact.get(&current.phrase) {
                for &j in indices.iter().rev().take(24) {
                    if waiting.contains_key(&j) {
                        hits.insert(j, usize::MAX);
                    }
                }
            }
            let mut candidates: Vec<_> = hits.into_iter().collect();
            candidates.sort_unstable_by_key(|&(j, count)| (std::cmp::Reverse(count), j));
            let best = candidates
                .into_iter()
                .take(32)
                .filter_map(|(j, _)| {
                    let (score, kind) = classify(&waiting[&j], &current)?;
                    if !excluded.is_empty()
                        && excluded
                            .contains(&[notes[j], note].map(|m| s(&m["memoryId"]).to_owned()))
                    {
                        return None;
                    }
                    Some((score, kind, j))
                })
                .max_by_key(|&(score, _, j)| (score, std::cmp::Reverse(j)));
            if let Some((_, kind, j)) = best {
                groups.push(Group::new(kind, [notes[j], note]));
                waiting.remove(&j);
            } else {
                for &key in &current.grams {
                    postings.entry(key).or_default().push(i);
                }
                exact.entry(current.phrase.clone()).or_default().push(i);
                waiting.insert(i, current);
            }
        }
    }
    groups.sort_by_key(|g| {
        (
            g.kind as u8,
            std::cmp::Reverse(n(&rows[g.memory_ids[0].as_str()]["updatedAtMs"])),
            g.memory_ids.clone(),
        )
    });
    groups
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn conflict_heading_does_not_present_a_choice_as_the_answer() {
        let a = "设计评审安排在每周三 15:00。";
        let b = "每周四 15:00 开设计评审会。";
        assert_eq!(title(a, b, Kind::Conflict), "设计评审时间");
        assert_eq!(title(b, a, Kind::Conflict), "设计评审时间");
    }

    #[test]
    fn distinguishes_related_phrasings_from_changed_facts_and_unrelated_notes() {
        use Kind::*;
        let mut failures = Vec::new();
        for (left, right, kind) in [
            (
                "回复先给结论，再用一两句话说明原因。",
                "把结论放在回复开头，理由用一两句话带过。",
                Some(Duplicate),
            ),
            (
                "同一张发票只能报销一次，草稿也会占用发票。",
                "发票放进报销草稿后就被占用，不能重复报销。",
                Some(Duplicate),
            ),
            (
                "测试包和更新说明统一放在「版本交付」目录。",
                "更新说明和测试包都存到「版本交付」目录。",
                Some(Duplicate),
            ),
            (
                "开会前一天，把议题发到群里。",
                "会前在议题里标出需要大家一起决定的事项。",
                Some(Complement),
            ),
            (
                "设计评审安排在每周三 15:00。",
                "每周四 15:00 开设计评审会。",
                Some(Conflict),
            ),
            (
                "回复时先讲结论，然后解释原因。",
                "回复先给结论，再说明理由。",
                Some(Duplicate),
            ),
            (
                "客户回访需要提前 2 天登记",
                "客户回访需要提前 3 天登记",
                Some(Conflict),
            ),
            (
                "审批通过后发送邮件",
                "审批通过后不要发送邮件",
                Some(Conflict),
            ),
            (
                "先说结论，再解释原因",
                "把判断放在开头，解释放后面",
                Some(Duplicate),
            ),
            (
                "遇到问题时先确认影响范围",
                "排查故障前需要了解波及哪些业务",
                Some(Duplicate),
            ),
            ("复测时附上两个录屏", "周四上午同步客户需求", None),
            ("在群里发送周报", "在群里确认明天的菜单", None),
            (
                "变更结果通过邮件通知代理商",
                "变更结果通过电话通知代理商",
                Some(Conflict),
            ),
            (
                "内部评审材料交给 A 组处理",
                "内部评审材料交给 B 组处理",
                Some(Conflict),
            ),
            (
                "每周同步进展",
                "每周同步进展，同时列出风险",
                Some(Complement),
            ),
            ("会议安排在上午", "会议安排在下午", Some(Conflict)),
            (
                "支持时间 9:00 到 17:00",
                "支持时间 17:00 到 9:00",
                Some(Conflict),
            ),
            ("库存阈值为 12.5", "库存阈值为 125", Some(Conflict)),
        ] {
            let a = signatures(left);
            let b = signatures(right);
            let observed = classify(&a, &b).map(|x| x.1);
            if observed != kind {
                failures.push(format!("{left} / {right}: {observed:?}, expected {kind:?}, {} {} shared {}, grams {}, chars {}",
                    a.phrase,b.phrase,a.grams.intersection(&b.grams).count(),similarity(&a.grams,&b.grams),similarity(&a.chars,&b.chars)));
            }
        }
        assert!(failures.is_empty(), "{failures:#?}");
    }
}
