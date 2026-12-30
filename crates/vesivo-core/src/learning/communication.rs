//! Local review only. Reopen the referenced owner messages on every list and
//! decision. Never save a quote or send the proposed name to the learning model.
use super::*;
use std::collections::BTreeMap;

const REQUIRED: usize = 3;
const TITLES: &[&str] = &[
    "哥", "姐", "先生", "女士", "小姐", "经理", "老师", "总", "工", "主任", "总监", "教授", "师傅",
    "师兄", "师姐", "同学", "学长", "学姐", "叔叔", "阿姨",
];
const DIRECT: &[&str] = &[
    "领导", "老板", "兄弟", "哥", "姐", "老师", "经理", "先生", "女士", "师傅", "师父", "主任",
    "教授", "师兄", "师姐", "学长", "学姐", "爸", "妈", "爸爸", "妈妈", "叔叔", "阿姨", "哥哥",
    "姐姐",
];

fn addressed_to(title: &str, name: &str) -> bool {
    let name = name.split([' ', '（', '(', '/']).next().unwrap_or_default();
    if title == name || !crate::agent::valid_salutation(title) {
        return false;
    }
    if DIRECT.contains(&title) {
        return true;
    }
    // Name fragments come only from the verified chat, never a guessed family
    // name or a title copied from a mention of somebody else.
    let matches = |part: &str| {
        (1..=4).contains(&part.chars().count())
            && part.chars().all(|c| ('\u{3400}'..='\u{9fff}').contains(&c))
            && (name.starts_with(part) || name.ends_with(part))
    };
    TITLES
        .iter()
        .any(|t| title.strip_suffix(t).is_some_and(matches))
        || title.strip_prefix(['老', '小', '阿']).is_some_and(matches)
}

fn opening<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let text = text.trim();
    if text.contains(['\n', '\r', '@', '<', '>', '「', '“', '"'])
        || text.contains("由 Vesivo 代回复")
    {
        return None;
    }
    let (title, rest) = text.split_once(['，', ',', '！', '!'])?;
    let title = title.trim();
    let rest = rest.trim();
    let next = rest
        .split(['，', ',', '！', '!', '、', '。', '？', '?'])
        .next()?
        .trim();
    if !addressed_to(title, name)
        || rest.chars().filter(|c| c.is_alphanumeric()).take(2).count() < 2
        || rest.starts_with('、')
        || DIRECT.contains(&next)
        || next.chars().count() <= 6 && TITLES.iter().any(|t| next.ends_with(t))
    {
        return None;
    }
    Some(title)
}

// A private sample without a reply edge has no peer in its message. Bind its
// opaque ID at collection, keeping the nine-column legacy SQLite layout.
fn sample_id(
    account: &str,
    peer: &str,
    chat: &V,
    grant: &V,
    source: &str,
    reference: &str,
    at: i64,
) -> String {
    digest(&json!([
        "direct-owner",
        account,
        peer,
        chat,
        grant,
        source,
        reference,
        at
    ]))
}

pub(super) struct Recipient<'a> {
    account: &'a str,
    peer: &'a str,
    name: &'a str,
    pub(super) approvals: &'a [V],
}

impl Recipient<'_> {
    fn matches(&self, sample: &V, peer: Option<&V>) -> bool {
        if peer.is_some_and(|m| m["sender"]["type"] != "user" || m["sender"]["id"] != self.peer) {
            return false;
        }
        let id = s(&sample["id"]);
        let bound = sample_id(
            self.account,
            self.peer,
            &sample["chatId"],
            &sample["grantId"],
            s(&sample["source"]),
            s(&sample["ref"]),
            n(&sample["at"]),
        );
        // Older records had random UUIDs. Only a checked reply edge can
        // independently prove the original recipient of one of these.
        id == bound || peer.is_some() && uuid::Uuid::parse_str(id).is_ok()
    }

    pub(super) fn manual(&self, row: &V, m: &V, peer: Option<&V>, approvals: &[V]) -> Option<V> {
        let text = s(&m["text"]).trim();
        let alias = opening(text, self.name)?;
        if m["createTimeMs"] != row["at"]
            || !items(&m["mentionOpenIds"]).is_empty()
            || yes(&m["mentionsAll"])
            || !s(&m["parentId"]).is_empty() && peer.is_none()
            || !self.matches(row, peer)
            || approvals.iter().any(|a| {
                // After an edit arguments.text is the owner's wording. Only
                // the original draft can supply a model-written salutation.
                let draft = a.get("draft").unwrap_or(&a["arguments"]["text"]);
                current(a, m, peer.unwrap_or(&V::Null)) && body(draft).starts_with(alias)
            })
        {
            return None;
        }
        Some(observation(row, &m["messageId"], text, alias))
    }

    pub(super) fn edited(
        &self,
        row: &V,
        sent: &review::SentReply,
        peer: Option<&V>,
        approval: &V,
    ) -> Option<V> {
        let alias = opening(&sent.text, self.name)?;
        let draft = body(&approval["draft"]);
        // An edit elsewhere in a model draft does not teach us its greeting.
        // The approval becomes expired after its one verified dispatch.
        if draft.is_empty()
            || draft.starts_with(alias)
            || !matches!(s(&approval["status"]), "approved" | "expired")
            || approval["toolName"] != "messages_reply"
            || !approval["approvedAtMs"].is_number()
            || body(&approval["arguments"]["text"]) != sent.text
            || sent.at != n(&row["at"])
            || !self.matches(row, peer)
        {
            return None;
        }
        Some(observation(row, &sent.id, &sent.text, alias))
    }
}

fn observation(row: &V, id: &V, text: &str, alias: &str) -> V {
    let mut excerpt = clip(text, 48);
    if excerpt.len() != text.len() {
        excerpt.push('…');
    }
    json!({"alias":alias,"proof":{"atMs":row["at"],"text":excerpt},
        "evidence":digest(&json!([row["id"], id, text])),
        "receipt":id,"distinct":dedup::normalize(&excerpt)})
}

fn consistent(rows: &[V]) -> Option<(&str, Vec<&V>)> {
    let alias = s(&rows.first()?["alias"]);
    let mut evidence = vec![];
    let mut receipts = HashSet::new();
    let mut seen = HashSet::new();
    for row in rows {
        if row["alias"] != alias {
            return None;
        }
        if receipts.insert(s(&row["receipt"])) && seen.insert(s(&row["distinct"])) {
            evidence.push(row);
            if evidence.len() == REQUIRED {
                return Some((alias, evidence));
            }
        }
    }
    None
}

impl Service {
    pub(super) fn learning_sample_id(
        &self,
        p: &V,
        source: &str,
        reference: &str,
        at: i64,
    ) -> Result<String> {
        let account = s(&p["accountKey"]);
        if matches!(source, "manual" | "edit")
            && let Some(peer) = self.communication_recipient(account, s(&p["chatId"]))?
        {
            return Ok(sample_id(
                account,
                &peer,
                &p["chatId"],
                &p["readGrantId"],
                source,
                reference,
                at,
            ));
        }
        Ok(self.id())
    }

    pub(crate) fn communication_candidates(&self, account: &str) -> Result<Vec<V>> {
        if account.is_empty() || account != self.active_key()? || !model_ready(&self.model) {
            return Ok(vec![]);
        }
        let cfg = self.learning_config(account)?;
        if !self.learning_session(&cfg) {
            return Ok(vec![]);
        }
        let now = self.now();
        // Summarization may already have consumed the sample queue. A processed
        // reference is still eligible while its original is available and in scope.
        let mut groups: BTreeMap<(String, String), Vec<V>> = BTreeMap::new();
        let mut q = self.db.prepare(
            "SELECT * FROM (
                SELECT *,row_number() OVER (PARTITION BY chat_id,grant_id ORDER BY created_ms DESC,sample_id DESC) AS pos
                FROM agent_samples WHERE account_key=? AND status IN ('ready','processed')
                AND source IN ('manual','edit') AND created_ms BETWEEN ? AND ?
              ) WHERE pos<=32 ORDER BY chat_id,grant_id,pos"
        )?;
        for r in q.query_map(params![account, n(&cfg["since"]), now], row)? {
            let sample = r?;
            let key = (
                s(&sample["chatId"]).to_owned(),
                s(&sample["grantId"]).to_owned(),
            );
            groups.entry(key).or_default().push(sample);
        }
        groups.retain(|_, rows| rows.len() >= REQUIRED);
        if groups.is_empty() {
            return Ok(vec![]);
        }
        // These lists cover the whole account. Read them once per local review,
        // even when hundreds of contacts have accumulated enough observations.
        let contacts: HashMap<_, _> = self
            .chats()?
            .into_iter()
            .filter(|c| c["chatType"] == "p2p" && chat_ok(c))
            .map(|c| (s(&c["chatId"]).to_owned(), c))
            .collect();
        let grants = self.grants()?;
        let owner = self.binding()?;
        let mut approvals = HashMap::<String, Vec<V>>::new();
        for a in self.approvals(account)? {
            approvals
                .entry(s(&a["chatId"]).to_owned())
                .or_default()
                .push(a);
        }
        let mut suggestions = vec![];
        for ((chat, grant), rows) in groups {
            let Some(contact) = contacts.get(&chat) else {
                continue;
            };
            let Some(read) = grants
                .iter()
                .find(|g| g["grantId"] == grant && self.learning_grant(g, &chat))
            else {
                continue;
            };
            if !contact["expiresAtMs"].is_null() && n(&contact["expiresAtMs"]) <= self.now()
                || self
                    .manual_learning_policy(account, contact, &grant)?
                    .is_none()
            {
                continue;
            }
            let Some(peer) = self.communication_recipient(account, &chat)? else {
                continue;
            };
            let profile = self.communication_profile(account, &chat)?;
            if yes(&profile["never"]) || owner["userOpenId"] == peer {
                continue;
            }
            let target = Recipient {
                account,
                peer: &peer,
                name: s(&contact["name"]),
                approvals: approvals.get(&chat).map(Vec::as_slice).unwrap_or_default(),
            };
            let observations =
                self.checked_samples(contact, read, &cfg, &rows, now, Some(&target))?;
            let Some((alias, evidence)) = consistent(&observations) else {
                continue;
            };
            if alias == s(&profile["alias"]) {
                continue;
            }
            let key = digest(&json!([
                account,
                chat,
                grant,
                peer,
                alias,
                evidence.iter().map(|e| &e["evidence"]).collect::<Vec<_>>()
            ]));
            let version = self.communication_version(account, &chat)?;
            suggestions.push(json!({
                "id":digest(&json!([key, version, cfg["generation"], contact["permissionRevision"]])), "evidenceKey":key,
                "chatId":chat, "alias":alias, "currentAlias":s(&profile["alias"]),
                "proof":evidence.iter().map(|e| &e["proof"]).collect::<Vec<_>>()
            }));
        }
        suggestions.sort_by_key(|s| std::cmp::Reverse(n(&s["proof"][0]["atMs"])));
        Ok(suggestions)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_unambiguous_direct_addresses_match_the_recipient() {
        for (name, alias) in [
            ("张三", "张三哥"),
            ("张三", "三哥"),
            ("张三", "张哥"),
            ("王晓丽（客户）", "王女士"),
            ("王晓丽", "晓丽姐"),
            ("欧阳林", "欧阳经理"),
            ("赵云", "老赵"),
            ("林峰", "领导"),
            ("韩雪", "老师"),
            ("赵敏", "兄弟"),
        ] {
            for separator in ["，", ",", "！"] {
                let text = format!("{alias}{separator}下午的会还开吗？");
                assert_eq!(opening(&text, name), Some(alias), "{text}");
            }
        }
        for text in [
            "张三，今天见。",
            "三，今天见。",
            "陈经理，看看订单。",
            "他是老板，先问问他。",
            "上周王老师，今天见。",
            "三哥，王女士，你们有空吗？",
            "张哥、李哥，今天有会。",
            "老板，领导，大家都来吗？",
            "好的，今天见。",
            "三哥，",
            "三哥你在吗？",
            "“张哥，明天见。”",
            "三哥，@同事帮忙问一下",
            "三哥，转发如下\n有人吗？",
            "三哥，我明天会来（由 Vesivo 代回复）",
        ] {
            assert_eq!(opening(text, "张三"), None, "{text}");
        }
        assert_eq!(opening("张老师，您好。", "张老师"), None);
    }
}
