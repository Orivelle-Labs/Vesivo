//! Local retrieval is a shortlist, never an assertion that work was done.
//! Age may order candidates. It cannot prove or disprove that a reply belongs.
use super::*;
use std::cmp::Reverse;

pub(in crate::agent) struct Candidate {
    pub(super) task: V,
    route: V,
    words: HashSet<String>,
    versions: HashSet<String>,
}

pub(super) fn words(text: &str) -> HashSet<String> {
    terms(&text.to_lowercase())
        .into_iter()
        .filter(|word| {
            !matches!(
                *word,
                "帮我"
                    | "一下"
                    | "通知"
                    | "对方"
                    | "跟进"
                    | "联系"
                    | "告诉"
                    | "尽快"
                    | "回复"
                    | "给我"
                    | "发给"
                    | "可以"
                    | "确认"
                    | "是否"
                    | "处理"
                    | "怎么"
                    | "目前"
                    | "情况"
                    | "完成"
                    | "已经"
                    | "进度"
                    | "今天"
                    | "明天"
                    | "收到"
                    | "好的"
                    | "现在"
                    | "消息"
                    | "时间"
                    | "安排"
                    | "需要"
                    | "问题"
                    | "这个"
                    | "那个"
                    | "什么"
                    | "看看"
                    | "please"
                    | "the"
                    | "for"
                    | "and"
                    | "with"
            )
        })
        .map(str::to_owned)
        .collect()
}

pub(super) fn versions(text: &str) -> HashSet<String> {
    static VERSION: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"[0-9]+(?:\.[0-9]+){1,3}").unwrap());
    VERSION
        .find_iter(text)
        .map(|m| m.as_str().to_owned())
        .collect()
}

impl Candidate {
    pub(super) fn new(v: &Service, task: V) -> Result<Self> {
        let route = origin_route(&task);
        let sent = sent_text(v, &task, &route)?;
        let subject = format!("{} {} {}", s(&task["title"]), s(&task["instruction"]), sent);
        Ok(Self {
            task,
            route,
            words: words(&subject),
            versions: versions(&subject),
        })
    }
}

pub(super) fn direct<'a>(t: &V, m: &V, mut history: impl Iterator<Item = &'a V>) -> bool {
    let state = &t["delegationState"];
    stable_id(&m["parentId"])
        && items(&state["history"])
            .iter()
            .chain(items(&state["feedback"]["items"]))
            .any(|e| {
                e["chatId"] == m["chatId"]
                    && topic::same(e, m)
                    && e["kind"] != "clue"
                    && e["messageId"] == m["parentId"]
                    && (e["kind"] == "sent"
                        || history.any(|prior| {
                            prior["messageId"] == e["messageId"]
                                && !yes(&prior["deleted"])
                                && !yes(&prior["bodyDeleted"])
                                && evidence::same(e, prior)
                        }))
            })
}

pub(super) fn sent_reference<'a>(t: &'a V, route: &V) -> Option<&'a V> {
    items(&t["delegationState"]["history"])
        .iter()
        .rev()
        .find(|e| e["kind"] == "sent" && e["chatId"] == route["chatId"] && topic::same(e, route))
}

pub(super) fn sent_text(v: &Service, t: &V, route: &V) -> Result<String> {
    if let Some(e) = sent_reference(t, route)
        && let Some(op) = v.sent_operation(t, e)?
    {
        return Ok(no_marker(&op["arguments"]["text"]).to_owned());
    }
    Ok(String::new())
}

// In a private exchange, the other person can resume a software release
// with a bare installation status. A named installation target (e.g. a
// certificate for an unrelated incident) must not qualify on this alone.
pub(super) fn installation(subject: &HashSet<String>, text: &str) -> bool {
    static STATUS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"(?i)(?:^|[，。！,!\n])\s*(?:我这边|这边|我|现在|刚刚|刚才|刚|已经|已|还没|重新|又|终于|还是|结果|都)*",
            r"(?:(?:安装|升级|装)(?:好|上|完|成功|失败|报错|出错|不了|不上|不成|卡住|的时候|时)|",
            r"(?:(?:i|just|already|have)\s+)*(?:installed|upgraded)(?:\s+it)?(?:\s+successfully)?[.!\s]*$|",
            r"(?:installation|upgrade) (?:failed|succeeded|finished))"
        )).unwrap()
    });
    ["新版", "版本", "升级", "release", "upgrade", "version"]
        .iter()
        .any(|term| subject.contains(*term))
        && STATUS.is_match(text)
}

// Replies such as "上次那个我已经装好了" can have no literal subject in
// common with the plan. Include them for semantic review, alongside the
// intervening conversation, without assigning unrelated chatter to a task.
fn implicit(text: &str) -> bool {
    static CUE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
        r"(?i)上次|那个|之前说|前几天|刚才说|还是不行|已(?:经)?(?:装|改|弄|搞|办|交|签|发|提交|通过|同意|看|修|恢复|完成|解决)|",
        r"装好|搞定|办好|安好了|报错|出错|失败|回滚|不行了|卡住|没法|没能|还没|延期|晚点|稍后|",
        r"^(?:好的?|收到|明白|行|弄好了|好了|解决了|没问题|ok|done|noted)[。！!. ]*$|",
        r"\b(?:earlier|installed|upgraded|finished|failed|blocked|delayed|approved)\b"
    )).unwrap()
    });
    CUE.is_match(text)
}

pub(super) fn retrieve(
    index: &[Candidate],
    m: &V,
    history: &[&V],
    group: bool,
) -> Vec<(usize, &'static str)> {
    let text = s(&m["text"]);
    let query = words(text);
    let versions = versions(text);
    let indirect = implicit(text);
    let mut hits = Vec::new();
    for (i, c) in index.iter().enumerate() {
        if !topic::same(&c.route, m)
            || !peer(m, &c.route)
            || n(&m["createTimeMs"]) <= since(&c.task)
        {
            continue;
        }
        let direct = direct(&c.task, m, history.iter().copied());
        let version = !versions.is_disjoint(&c.versions);
        if !direct && !version && !versions.is_empty() && !c.versions.is_empty() {
            continue;
        }
        let overlap: HashSet<_> = c.words.intersection(&query).collect();
        let adjacent = history.iter().rev().skip(1).find(|row| {
            topic::same(row, m)
                && n(&row["createTimeMs"]) > since(&c.task)
                && row["messageId"] != c.route["sentId"]
                && !yes(&row["deleted"])
        });
        let related = adjacent.is_some_and(|row| {
            items(&c.task["delegationState"]["feedback"]["items"])
                .iter()
                .any(|e| e["kind"] != "clue" && evidence::same(e, row))
        });
        let installation = !direct
            && !stable_id(&m["parentId"])
            && overlap.is_empty()
            && (!group || related || topic::valid(&m["threadId"]))
            && installation(&c.words, text);
        if !direct
            && !version
            && !installation
            && overlap.is_empty()
            && !(indirect
                && (!group || related || topic::valid(&m["threadId"]))
                && !stable_id(&m["parentId"]))
        {
            continue;
        }
        // A later release in the conversation can compete with the old
        // one even when no second notification was delegated to the agent.
        let other_release = !direct
            && !version
            && !c.versions.is_empty()
            && history
                .iter()
                .rev()
                .skip(1)
                .take_while(|row| n(&row["createTimeMs"]) > since(&c.task))
                .filter(|row| {
                    topic::same(row, m)
                        && !yes(&row["deleted"])
                        && !yes(&row["bodyDeleted"])
                        && !yes(&row["baseline"])
                        && !yes(&row["mentionAwaitingHistory"])
                        && row["msgType"] == "text"
                        && !planning::untrusted_instruction(s(&row["text"]))
                })
                .any(|row| {
                    let value = s(&row["text"]);
                    let numbers = self::versions(value);
                    !numbers.is_empty()
                        && numbers.is_disjoint(&c.versions)
                        && !words(value).is_disjoint(&c.words)
                });
        let strength = if other_release {
            "ambiguous"
        } else if direct {
            "quote"
        } else if version || installation || !overlap.is_empty() {
            "subject"
        } else if adjacent.is_none() || related {
            "adjacent"
        } else {
            "indirect"
        };
        hits.push((i, strength, version, overlap));
    }
    // Score across all eligible items. Only the top live matches are
    // enqueued, while explicit backfill can address an older candidate.
    let quoted = hits.iter().any(|h| h.1 == "quote");
    let version_count = hits.iter().filter(|h| h.2).count();
    let longest = hits.iter().map(|h| h.3.len()).max().unwrap_or_default();
    let mut counts = HashMap::new();
    for token in hits.iter().flat_map(|h| h.3.iter()) {
        *counts.entry(*token).or_insert(0usize) += 1;
    }
    let mut ranked = Vec::new();
    for (i, strength, version, overlap) in &hits {
        let distinct = overlap.iter().any(|token| counts[token] == 1);
        let same_version = *version && version_count == 1;
        let direct = *strength == "quote";
        let ambiguous = !direct && hits.len() > 1 && !distinct && !same_version;
        if ambiguous && (quoted || longest > overlap.len() || version_count > 0 && !version) {
            continue;
        }
        ranked.push((
            Reverse((direct, !ambiguous, overlap.len(), since(&index[*i].task))),
            *i,
            if ambiguous { "ambiguous" } else { strength },
        ));
    }
    ranked.sort_unstable();
    ranked.into_iter().map(|(_, i, k)| (i, k)).collect()
}
