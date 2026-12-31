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

fn quote(t: &V, m: &V) -> bool {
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
            })
}

pub(super) fn sent_text(v: &Service, t: &V, route: &V) -> Result<String> {
    if let Some(e) = items(&t["delegationState"]["history"])
        .iter()
        .rev()
        .find(|e| e["kind"] == "sent" && e["chatId"] == route["chatId"] && topic::same(e, route))
        && let Some(op) = v.sent_operation(t, e)?
    {
        return Ok(no_marker(&op["arguments"]["text"]).to_owned());
    }
    Ok(String::new())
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
        let direct = quote(&c.task, m);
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
        if !direct
            && !version
            && overlap.is_empty()
            && !(indirect
                && (!group || related || topic::valid(&m["threadId"]))
                && !stable_id(&m["parentId"]))
        {
            continue;
        }
        let strength = if direct {
            "quote"
        } else if version || !overlap.is_empty() {
            "subject"
        } else if adjacent.is_none() || related {
            "adjacent"
        } else {
            "indirect"
        };
        hits.push((i, strength, version, overlap));
    }
    let mut ranked = Vec::new();
    for (i, strength, version, overlap) in &hits {
        let unique = |token: &&String| {
            !hits
                .iter()
                .any(|(other, _, _, words)| i != other && words.contains(*token))
        };
        let distinct = overlap.iter().any(unique);
        let same_version = *version && hits.iter().filter(|h| h.2).count() == 1;
        let direct = *strength == "quote";
        let ambiguous = !direct && hits.len() > 1 && !distinct && !same_version;
        if ambiguous
            && hits
                .iter()
                .any(|h| h.1 == "quote" || h.3.len() > overlap.len() || h.2 && !version)
        {
            continue;
        }
        ranked.push((
            Reverse((direct, !ambiguous, overlap.len(), since(&index[*i].task))),
            *i,
            if ambiguous { "ambiguous" } else { strength },
        ));
    }
    ranked.sort_unstable();
    ranked
        .into_iter()
        .take(TASKS)
        .map(|(_, i, k)| (i, k))
        .collect()
}

pub(super) fn direct(t: &V, m: &V) -> bool {
    quote(t, m)
}
