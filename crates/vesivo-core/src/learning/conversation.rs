//! A single click authorizes one fixed set of selected messages. Evidence
//! stores references and digests only. It never creates ongoing learning samples.
use super::*;

pub const SUMMARY_PROMPT: &str = concat!(
    include_str!("principles.txt"),
    include_str!("knowledge.txt"),
    include_str!("conversation.txt")
);

// After replacing global auto-drafting with read-only collection, an inactive
// inherited row remains for audit. It grants no authority for the new request.
// A per-chat opt-out is never inherited and must continue to block model use.
pub fn retired_summary_policy(p: &V, new_grant: &V) -> bool {
    p["source"] == "owner_gui"
        && p["inherited"] == true
        && p["draftOnly"] == true
        && p["revoked"] == true
        && p["enabled"] == false
        && p["readBlocked"] == true
        && p["modelConsent"] == true
        && stable_id(&p["readGrantId"])
        && stable_id(new_grant)
        && p["readGrantId"] != *new_grant
}

fn exact(v: &V, fields: &[&str]) -> bool {
    v.as_object()
        .is_some_and(|o| o.len() == fields.len() && fields.iter().all(|k| o.contains_key(*k)))
}
fn hash(v: &V) -> bool {
    s(v).len() == 64 && s(v).bytes().all(|b| b.is_ascii_hexdigit())
}
fn message_id(v: &V) -> bool {
    stable_id(v) && s(v).starts_with("om_") && s(v).len() > 3
}
fn valid_period(filter: &V) -> bool {
    filter["fromMs"].as_i64().is_some_and(|start| {
        start > 0 && start <= n(&filter["toMs"]) && n(&filter["toMs"]) <= 9_007_199_254_740_991
    })
}
pub fn valid_summary_filter(filter: &V) -> bool {
    let with_optional_period = |field| {
        exact(filter, &["mode", field])
            || exact(filter, &["mode", field, "fromMs", "toMs"]) && valid_period(filter)
    };
    match s(&filter["mode"]) {
        "topic" => {
            exact(filter, &["mode"])
                || (with_optional_period("anchorId") && message_id(&filter["anchorId"]))
        }
        "context" => exact(filter, &["mode", "anchorId"]) && message_id(&filter["anchorId"]),
        "search" => {
            with_optional_period("query")
                && nonempty_text(&filter["query"], 160)
                && !s(&filter["query"]).contains(['\n', '\r'])
        }
        "range" => exact(filter, &["mode", "fromMs", "toMs"]) && valid_period(filter),
        _ => false,
    }
}
pub fn valid_summary_selection(v: &V) -> bool {
    let mut ids = HashSet::new();
    exact(v, &["id", "chatId", "grantId", "scope", "samples"])
        && stable_id(&v["id"])
        && stable_id(&v["chatId"])
        && s(&v["chatId"]).starts_with("oc_")
        && stable_id(&v["grantId"])
        && hash(&v["scope"])
        && (1..=LEARNING_BATCH_LIMIT).contains(&items(&v["samples"]).len())
        && items(&v["samples"]).iter().all(|r| {
            (exact(r, &["id", "hash"])
                || exact(r, &["id", "hash", "imageCount", "imageHash"])
                    && r["imageCount"]
                        .as_u64()
                        .is_some_and(|v| (1..=100).contains(&v))
                    && hash(&r["imageHash"]))
                && message_id(&r["id"])
                && hash(&r["hash"])
                && ids.insert(s(&r["id"]))
        })
}
// The native supervisor checks the exact outgoing model payload independently
// of the core's SQLite read. No background hints, extra messages or tool data.
pub fn matches_summary_prompt(selection: &V, data: &V) -> bool {
    let refs = items(&selection["samples"]);
    valid_summary_selection(selection)
        && exact(data, &["messages"])
        && refs.len() == items(&data["messages"]).len()
        && refs
            .iter()
            .zip(items(&data["messages"]))
            .enumerate()
            .all(|(index, (r, row))| {
                let mut projected =
                    json!({"speaker":row["speaker"],"time":row["time"],"text":row["text"]});
                if let Some(count) = r.get("imageCount") {
                    projected["imageCount"] = count.clone();
                }
                if r["hash"] != digest(&projected) {
                    return false;
                }
                projected["index"] = json!(index);
                *row == projected
            })
}

struct Scope {
    account: String,
    stamp: String,
    since: i64,
    now: i64,
    chat: V,
    grant: V,
    owner: String,
}
pub(crate) fn eligible(m: &V, chat: &str, since: i64, now: i64) -> bool {
    usable(m, since)
        && time(m) <= now
        && (experience::message_text(m).is_some() || images::available(m))
        && message_id(&m["messageId"])
        && m["chatId"] == chat
        && n(&m["createTimeMs"]) > 0
        && matches!(s(&m["source"]), "self_unattributed" | "agent_echo" | "peer")
}

// Recheck the same attribution for selection, inference and later citations.
// A locally observed message can arrive before its send receipt.
pub(super) fn unverified_sender(m: &V, owner: &str, echoes: &HashSet<String>) -> bool {
    match s(&m["source"]) {
        "self_unattributed" => {
            owner.is_empty()
                || m["sender"]["id"] != owner
                || m["sender"]["type"] != "user"
                || echoes.contains(s(&m["messageId"]))
        }
        "peer" => m["sender"]["id"] == owner,
        _ => false,
    }
}

impl Scope {
    fn projection(&self, m: &V, echoes: &HashSet<String>) -> Option<V> {
        if !eligible(m, s(&self.chat["chatId"]), self.since, self.now) {
            return None;
        }
        project_row(m, echoes, &self.chat, &self.owner, &self.stamp)
    }
}

// Recreate the original pseudonyms for live evidence checks without requiring
// a model connection or granting access to any additional messages.
pub(super) fn project_row(
    m: &V,
    echoes: &HashSet<String>,
    chat: &V,
    owner: &str,
    stamp: &str,
) -> Option<V> {
    let alias = |id: &V| {
        if *id == owner {
            "本人".to_owned()
        } else if chat["chatType"] == "group" {
            format!("成员{}", &digest(&json!([stamp, id]))[..6])
        } else {
            "对方".to_owned()
        }
    };
    let speaker = match s(&m["source"]) {
        _ if unverified_sender(m, owner, echoes) => "来源待核对".to_owned(),
        "self_unattributed" => "本人".to_owned(),
        "agent_echo" => "代理代发".to_owned(),
        "peer" => alias(&m["sender"]["id"]),
        _ => return None,
    };
    let aliases = items(&m["mentionOpenIds"])
        .iter()
        .map(|id| (s(id).to_owned(), alias(id)))
        .collect();
    let text = inbox::model_mentions(s(&m["text"]), m, &aliases);
    let mut row = json!({"speaker":speaker,"time":m["createTimeMs"],"text":text});
    if images::available(m) {
        row["imageCount"] = json!(vision::count(m));
    }
    Some(row)
}
fn time(m: &V) -> i64 {
    n(&m["createTimeMs"])
}
// A useful case often spans several explicit reply hops. Traverse only
// links between eligible local rows, then let the owner select the evidence.
fn topic(rows: &[V], anchor: usize) -> HashSet<usize> {
    const FIELDS: [&str; 4] = ["messageId", "parentId", "rootId", "threadId"];
    let mut index: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, m) in rows.iter().enumerate() {
        for key in FIELDS {
            if stable_id(&m[key]) {
                index.entry(s(&m[key])).or_default().push(i)
            }
        }
    }
    let mut pending = vec![anchor];
    let mut found = HashSet::new();
    while let Some(i) = pending.pop() {
        if found.insert(i) {
            for key in FIELDS {
                if let Some(matches) = index.remove(s(&rows[i][key])) {
                    pending.extend(matches)
                }
            }
        }
    }
    found
}
fn nearby(rows: &mut Vec<V>, anchor: usize) {
    rows.truncate(anchor + 6);
    rows.drain(..anchor.saturating_sub(5));
}
fn select_rows(mut rows: Vec<V>, filter: &V) -> Result<(Vec<V>, usize)> {
    // Limit the search and the thread opened from a result to the same
    // interval. Apply this before looking up the anchor or paging matches.
    if let Some(start) = filter["fromMs"].as_i64() {
        rows.retain(|m| (start..=n(&filter["toMs"])).contains(&time(m)));
    }
    rows.sort_by_key(|m| (time(m), n(&m["firstSeenMs"])));
    let mut anchor = if let Some(id) = filter.get("anchorId") {
        rows.iter()
            .position(|m| m["messageId"] == *id)
            .ok_or_else(|| {
                Error::new(
                    "permission",
                    "这条消息已不在可用于提炼记忆的本机消息范围内。",
                )
            })?
    } else {
        rows.len().saturating_sub(1)
    };
    // A relation or a nearby timestamp can never bridge two Feishu
    // threads. Search/range previews may list them, selection cannot mix them.
    if matches!(s(&filter["mode"]), "topic" | "context") && !rows.is_empty() {
        let thread = rows[anchor]["threadId"].clone();
        let id = rows[anchor]["messageId"].clone();
        rows.retain(|m| m["threadId"] == thread);
        anchor = rows
            .iter()
            .position(|m| m["messageId"] == id)
            .ok_or_else(|| safe_error("conflict"))?;
    }
    match s(&filter["mode"]) {
        "search" => {
            let query = s(&filter["query"]).to_lowercase();
            rows.retain(|m| {
                let text = s(&m["text"]).to_lowercase();
                query.split_whitespace().all(|term| text.contains(term))
            });
        }
        "context" => nearby(&mut rows, anchor),
        "topic" if !rows.is_empty() => {
            // Use explicit links first. With no link, a chosen message
            // gets five neighbours each way, otherwise use the latest turn.
            let related = topic(&rows, anchor);
            if related.len() > 1
                || ["rootId", "threadId", "parentId"]
                    .iter()
                    .any(|k| stable_id(&rows[anchor][*k]))
            {
                rows = rows
                    .into_iter()
                    .enumerate()
                    .filter(|(i, _)| related.contains(i))
                    .map(|(_, m)| m)
                    .collect();
            } else if filter.get("anchorId").is_some() {
                nearby(&mut rows, anchor);
            } else {
                let mut first = anchor;
                while first > 0
                    && time(&rows[first]) - time(&rows[first - 1]) <= 900_000
                    && anchor - first < 14
                {
                    first -= 1
                }
                rows.drain(..first);
            }
        }
        _ => {}
    }
    let total = rows.len();
    let start = if let Some(id) = filter.get("anchorId") {
        rows.iter()
            .position(|m| m["messageId"] == *id)
            .unwrap_or(0)
            .saturating_sub(LEARNING_BATCH_LIMIT / 2)
            .min(total.saturating_sub(LEARNING_BATCH_LIMIT))
    } else {
        total.saturating_sub(LEARNING_BATCH_LIMIT)
    };
    Ok((
        rows.into_iter()
            .skip(start)
            .take(LEARNING_BATCH_LIMIT)
            .collect(),
        total,
    ))
}

impl Service {
    fn summary_access(&self, chat: &str) -> Result<Scope> {
        let account = self.active_key()?;
        if !self.verified_connection()
            || self.paused
            || self.maintenance
            || self.sleeping
            || self.stopping
            || !model_ready(&self.model)
            || account.is_empty()
        {
            return fail("permission", "请先核对本人连接、模型和运行状态。");
        }
        let c = self
            .chats()?
            .into_iter()
            .find(|c| {
                c["chatId"] == chat
                    && chat_ok(c)
                    && (c["expiresAtMs"].is_null() || n(&c["expiresAtMs"]) > self.now())
            })
            .ok_or_else(|| Error::new("permission", "请先恢复此会话的读取权限。"))?;
        let p = self.policy(&account, chat)?;
        let g = self
            .grants()?
            .into_iter()
            .filter(|g| {
                self.learning_grant(g, chat)
                    && (p.is_null()
                        || p["readGrantId"] == g["grantId"]
                        || retired_summary_policy(&p, &g["grantId"]))
            })
            .max_by_key(|g| n(&g["approvedAtMs"]))
            .ok_or_else(|| Error::new("permission", "未找到此会话的有效读取授权。"))?;
        if !p.is_null()
            && !retired_summary_policy(&p, &g["grantId"])
            && (!policy_ok(&p, s(&g["grantId"]))
                || p["source"] != "owner_gui"
                || p["chatRevision"] != c["permissionRevision"]
                || !yes(&p["inherited"])
                    && (agent::policy_deadline(&p) <= self.now()
                        || p["modelFingerprint"] != self.model["fingerprint"]))
        {
            return fail("permission", "请先核对此会话的模型使用授权。");
        }
        let since = self.local_read_start_ms(&c, &g)?;
        let stamp = digest(&json!([
            account,
            self.connection["sessionId"],
            self.epoch,
            chat,
            c["permissionRevision"],
            g["grantId"],
            g["revision"],
            since,
            p["policyId"],
            p["version"],
            self.model["fingerprint"],
            self.learning_config(&account)?["generation"]
        ]));
        Ok(Scope {
            account,
            stamp,
            since,
            now: self.now(),
            chat: c,
            grant: g,
            owner: s(&self.binding()?["userOpenId"]).to_owned(),
        })
    }
    // A cached quote may be selected on its own. On each read prove that
    // a live, authorized reply still links to it, then discard every row
    // outside the selection. No quote or child is implicitly sent.
    pub(super) fn summary_rows(
        &self,
        chat: &str,
        since: i64,
        now: i64,
        ids: Option<&V>,
    ) -> Result<Vec<V>> {
        let mut rows = self.list_messages(chat, ids)?;
        if ids.is_none_or(|ids| items(ids).len() > rows.len()) {
            if let Some(ids) = ids {
                let missing: Vec<_> = items(ids)
                    .iter()
                    .filter(|id| !rows.iter().any(|m| m["messageId"] == **id))
                    .collect();
                rows.extend(
                    self.local_replies(chat, &json!(missing), now)?
                        .into_iter()
                        .filter(|m| !items(ids).contains(&m["messageId"])),
                );
            }
            let anchors: Vec<_> = rows
                .iter()
                .filter(|m| {
                    message_id(&m["parentId"])
                        && eligible(m, chat, since, now)
                        && ids.is_none_or(|ids| items(ids).contains(&m["parentId"]))
                })
                .map(|m| &m["messageId"])
                .collect();
            if !anchors.is_empty() {
                let anchors = json!(anchors);
                self.include_cached_quotes(chat, &mut rows, &anchors)?;
            }
        }
        rows.retain(|m| {
            ids.is_none_or(|ids| items(ids).contains(&m["messageId"]))
                && (eligible(m, chat, since, now)
                    || ids.is_some() && (yes(&m["deleted"]) || yes(&m["bodyDeleted"])))
        });
        for row in &mut rows {
            if images::available(row) {
                row["text"] = json!(vision::content(row));
            } else if row["msgType"] == "post" {
                row["text"] = row["richText"].clone();
            }
        }
        Ok(rows)
    }
    pub(crate) fn conversation_preview(&self, chat: &str, filter: &V) -> Result<V> {
        if !valid_summary_filter(filter) {
            return fail("validation", "提炼记忆的消息范围无效。");
        }
        let scope = self.summary_access(chat)?;
        let rows = self.summary_rows(chat, scope.since, scope.now, None)?;
        let (rows, total) = select_rows(rows, filter)?;
        let echoes = self.possible_reply_echoes(&scope.account, chat, rows.iter())?;
        let names = if scope.chat["chatType"] == "group" {
            self.contact_names()?
        } else {
            HashMap::new()
        };
        let titles = topic::titles(&rows, |m| {
            inbox::display_mentions(s(&m["text"]), m, &scope.owner, &names)
        });
        let mut messages = vec![];
        for m in rows {
            let Some(mut projected) = scope.projection(&m, &echoes) else {
                continue;
            };
            let name = if m["source"] == "peer" && !unverified_sender(&m, &scope.owner, &echoes) {
                names
                    .get(s(&m["sender"]["id"]))
                    .map(String::as_str)
                    .unwrap_or_else(|| {
                        if scope.chat["chatType"] == "group" {
                            s(&projected["speaker"])
                        } else {
                            s(&scope.chat["name"])
                        }
                    })
            } else {
                s(&projected["speaker"])
            }
            .to_owned();
            let hash = digest(&projected);
            // The position is assigned only after selection. Allow for the
            // largest possible index when displaying the preview byte limit.
            projected["index"] = json!(LEARNING_BATCH_LIMIT - 1);
            let mut row = json!({"messageId":m["messageId"],"senderName":name,"createTimeMs":time(&m),"text":projected["text"],"hash":hash,"bytes":json!(projected.to_string()).to_string().len()-1});
            if let Some(count) = projected.get("imageCount") {
                row["imageCount"] = count.clone();
                row["imageHash"] = json!(images::image_hash(&m));
            }
            if let Some(thread) = topic::id(&m) {
                row["threadId"] = json!(thread);
                if let Some(title) = titles.get(thread) {
                    row["threadTitle"] = json!(title);
                }
            }
            messages.push(row);
        }
        Ok(
            json!({"chatId":chat,"grantId":scope.grant["grantId"],"scope":scope.stamp,"modelFingerprint":self.model["fingerprint"],"messages":messages,"total":total,"maxBytes":SAMPLE_BYTES,"maxImages":scope.grant["maxRequestsPerWindow"]}),
        )
    }
    pub(crate) fn conversation_batch(&self, selection: &V) -> Result<V> {
        if !valid_summary_selection(selection) {
            return fail("validation", "请重新选择用于提炼记忆的消息。");
        }
        let account = self.active_key()?;
        let chat = s(&selection["chatId"]);
        let info = json!({"manual":true,"generation":self.learning_config(&account)?["generation"],"grantId":selection["grantId"],"modelFingerprint":self.model["fingerprint"],"samples":selection["samples"],"selection":selection});
        self.conversation_scope(chat, &info, selection)?;
        self.conversation_payload(selection)?;
        Ok(json!({"chatId":chat,"binding":digest(selection),"learning":info}))
    }
    pub(super) fn conversation_scope(&self, chat: &str, info: &V, selection: &V) -> Result<V> {
        let scope = self.summary_access(chat)?;
        if !valid_summary_selection(selection)
            || !yes(&info["manual"])
            || selection["chatId"] != chat
            || selection["scope"] != scope.stamp
            || selection["grantId"] != scope.grant["grantId"]
            || info["grantId"] != selection["grantId"]
            || info["samples"] != selection["samples"]
            || info["modelFingerprint"] != self.model["fingerprint"]
            || info["generation"] != self.learning_config(&self.active_key()?)?["generation"]
        {
            return fail("conflict", "会话授权或模型已变化，请重新选择消息。");
        }
        Ok(json!({"binding":digest(selection)}))
    }
    pub(crate) fn conversation_payload(&self, selection: &V) -> Result<V> {
        if !valid_summary_selection(selection) {
            return fail("validation", "请重新选择用于提炼记忆的消息。");
        }
        let chat = s(&selection["chatId"]);
        let scope = self.summary_access(chat)?;
        let ids: Vec<_> = items(&selection["samples"])
            .iter()
            .map(|r| &r["id"])
            .collect();
        let rows = self.summary_rows(chat, scope.since, scope.now, Some(&json!(ids)))?;
        if rows.windows(2).any(|pair| !topic::same(&pair[0], &pair[1])) {
            return fail("validation", "一次只能从同一话题的消息中提炼记忆。");
        }
        let echoes = self.possible_reply_echoes(&scope.account, chat, rows.iter())?;
        let mut messages = vec![];
        let missing = || Error::new("conflict", "原消息已撤回、清除或不可用，请重新选择。");
        for (index, r) in items(&selection["samples"]).iter().enumerate() {
            let message = rows
                .iter()
                .find(|m| m["messageId"] == r["id"])
                .ok_or_else(missing)?;
            let mut row = scope.projection(message, &echoes).ok_or_else(missing)?;
            if digest(&row) != r["hash"]
                || row.get("imageCount") != r.get("imageCount")
                || row.get("imageCount").is_some() && r["imageHash"] != images::image_hash(message)
            {
                return fail("conflict", "原文已变化，请重新核对。");
            }
            row["index"] = json!(index);
            messages.push(row)
        }
        if json!(json!(messages).to_string()).to_string().len() > SAMPLE_BYTES + 3 {
            return fail("validation", "所选文字超出单次提炼上限，请减少消息。");
        }
        if messages.iter().map(|m| n(&m["imageCount"])).sum::<i64>()
            > n(&scope.grant["maxRequestsPerWindow"])
        {
            return fail(
                "validation",
                "所选图片超过当前读取许可的单轮额度，请分次勾选。",
            );
        }
        Ok(json!({"messages":messages}))
    }
    pub(crate) fn conversation_finish(&self, job: &V, data: &V, reply: &V) -> Result<()> {
        let invalid = || Error::new("protocol", "模型未返回可核对的记忆建议，请调整选择后重试。");
        let selection = &job["learning"]["selection"];
        let ids = items(&job["source"]["messageIds"]);
        if !matches_summary_prompt(selection, data)
            || !matches_summary_sources(job)
            || reply["role"] != "assistant"
            || !nonempty_text(&reply["content"], 16_000)
            || reply
                .get("toolCalls")
                .is_some_and(|v| !v.is_array() || !items(v).is_empty())
        {
            return Err(invalid());
        }
        // Validate the entire answer before touching any proposal. The
        // model supplies positions only, never IDs, recipients or permissions.
        let notes =
            summary_notes(s(&reply["content"]), items(&data["messages"])).ok_or_else(invalid)?;
        self.atomic(|| {
            let mut proposals = Vec::new();
            let mut returned = HashSet::new();
            let mut unsupported = false;
            for note in &notes {
                if note.category == "preference" && note.indices.iter()
                    .any(|&i| {
                        let m=&data["messages"][i];
                        m["speaker"] != "本人" || s(&m["text"]).replace("[图片]","").trim().is_empty()
                    })
                {
                    unsupported = true;
                    continue;
                }
                let evidence: Vec<_> = note.indices.iter().map(|&i| &ids[i]).collect();
                let mut proposal = merged(note.body.clone(), &json!({
                    "accountKey":job["accountKey"], "chatId":job["chatId"],
                    "category":note.category,
                    "source":{"type":"conversation_summary","taskId":job["taskId"],"messageIds":evidence}
                }));
                if note.personal_handling {
                    proposal["source"]["personalHandling"] = json!(true);
                }
                // Different wording may resolve to the same pending note.
                // learning_proposal already requires the exact same citations.
                if let Some(id) = self.learning_proposal(&proposal)?
                    && returned.insert(id.clone())
                {
                    proposals.push(json!({"memoryId":id, "category":note.category, "indices":note.indices}));
                }
            }
            let reason = if !proposals.is_empty() {
                V::Null
            } else if notes.is_empty() {
                json!("所选消息中没有可复用的记忆。")
            } else if unsupported {
                json!("没有可核对的本人偏好或新的知识库建议。")
            } else {
                json!("已有相似记忆，或这段来源已被忽略或删除。")
            };
            self.save_task(&merged(job.clone(), &json!({
                "status":"completed","reason":reason,"updatedAtMs":self.now(),
                "result":{"proposals":proposals}
            })))
        })
    }
}

pub(crate) struct SummaryNote {
    pub category: &'static str,
    pub body: V,
    pub indices: Vec<usize>,
    personal_handling: bool,
}

fn evidence_indices(values: &V, count: usize) -> Option<Vec<usize>> {
    let values = values.as_array()?;
    if values.is_empty() || values.len() > count {
        return None;
    }
    let mut indices: Vec<_> = values
        .iter()
        .map(|v| usize::try_from(v.as_u64()?).ok().filter(|&i| i < count))
        .collect::<Option<_>>()?;
    indices.sort_unstable();
    indices.dedup();
    (indices.len() == values.len()).then_some(indices)
}

// A single edited reply has only one possible evidence index. Older, already
// running reviews return the original pair of strings instead of notes.
pub(crate) fn review_notes(content: &str, data: &V) -> Option<Vec<SummaryNote>> {
    let answer = parse(content).ok()?;
    if !exact(&answer, &MEMORY_CATEGORIES) {
        return summary_notes(content, std::slice::from_ref(data));
    }
    let mut result = vec![];
    for category in MEMORY_CATEGORIES {
        let value = &answer[category];
        if value == "" {
            continue;
        }
        if !nonempty_text(value, 600) {
            return None;
        }
        if category != "knowledge" || !knowledge::empty_action(s(value)) {
            result.push(SummaryNote {
                category,
                body: json!({"text":s(value).trim()}),
                indices: vec![0],
                personal_handling: false,
            });
        }
    }
    Some(result)
}

pub(crate) fn summary_notes(content: &str, messages: &[V]) -> Option<Vec<SummaryNote>> {
    let answer = parse(content).ok()?;
    let notes = answer["notes"].as_array()?;
    if !exact(&answer, &["notes"]) || notes.len() > 6 {
        return None;
    }
    let mut result = Vec::new();
    let mut seen = HashSet::new();
    let mut preference = false;
    for note in notes {
        let personal_handling =
            note["category"] == "preference" && note.get("handlingProof").is_some();
        if personal_handling && !handling::supported(note, messages, true) {
            continue;
        }
        let indices = evidence_indices(&note["indices"], messages.len())?;
        let sources: Vec<_> = indices.iter().map(|&i| &messages[i]).collect();
        let (category, body) = match s(&note["category"]) {
            // Keep the old schema readable for in-flight requests.
            "knowledge" if exact(note, &["category", "case", "indices"]) => (
                "knowledge",
                json!({"text":experience::knowledge_text(&note["case"], 2000, None)?}),
            ),
            "knowledge" => ("knowledge", knowledge::draft(note, &sources, false)?),
            "preference"
                if !preference
                    && (exact(note, &["category", "text", "indices"])
                        || personal_handling
                            && exact(note, &["category", "text", "indices", "handlingProof"]))
                    && nonempty_text(&note["text"], 600)
                    && !s(&note["text"]).contains(['\r', '\n']) =>
            {
                preference = true;
                ("preference", json!({"text":s(&note["text"]).trim()}))
            }
            _ => return None,
        };
        if !seen.insert((category, dedup::normalize(s(&body["text"])))) {
            return None;
        }
        if knowledge::useful(note, &body) {
            result.push(SummaryNote {
                category,
                body,
                indices,
                personal_handling,
            });
        }
    }
    result.sort_by_key(|n| n.category == "preference");
    Some(result)
}

// Completed summaries from before automatic classification used a single
// knowledge draft backed by the entire selection. Keep them reviewable.
pub(crate) fn summary_proposals(task: &V) -> V {
    let result = &task["result"];
    if result["proposals"].is_array() {
        return result["proposals"].clone();
    }
    let count = items(&task["source"]["messageIds"]).len();
    if stable_id(&result["memoryId"]) && (1..=LEARNING_BATCH_LIMIT).contains(&count) {
        return json!([{"memoryId":result["memoryId"],"category":"knowledge","indices":(0..count).collect::<Vec<_>>()}]);
    }
    json!([])
}

fn matches_summary_sources(task: &V) -> bool {
    let selection = &task["learning"]["selection"];
    selection["chatId"] == task["chatId"]
        && selection["grantId"] == task["learning"]["grantId"]
        && items(&task["source"]["messageIds"])
            .iter()
            .eq(items(&selection["samples"]).iter().map(|r| &r["id"]))
}

pub(super) fn summary_cites(task: &V, note: &V) -> bool {
    if !matches_summary_sources(task) {
        return false;
    }
    let ids = items(&task["source"]["messageIds"]);
    items(&summary_proposals(task)).iter().any(|entry| {
        entry["memoryId"] == note["memoryId"]
            && entry["category"] == note["category"]
            && evidence_indices(&entry["indices"], ids.len()).is_some_and(|indices| {
                indices
                    .iter()
                    .map(|&i| &ids[i])
                    .eq(items(&note["source"]["messageIds"]))
            })
    })
}
