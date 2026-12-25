//! A single click authorizes one fixed set of local texts. Selection evidence
//! stores references and digests only. It never creates ongoing learning samples.
use super::*;

pub const SUMMARY_PROMPT: &str = include_str!("conversation.txt");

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
    exact(
        v,
        &["id", "chatId", "grantId", "scope", "category", "samples"],
    ) && stable_id(&v["id"])
        && stable_id(&v["chatId"])
        && s(&v["chatId"]).starts_with("oc_")
        && stable_id(&v["grantId"])
        && hash(&v["scope"])
        && matches!(s(&v["category"]), "auto" | "knowledge" | "experience")
        && (1..=LEARNING_BATCH_LIMIT).contains(&items(&v["samples"]).len())
        && items(&v["samples"]).iter().all(|r| {
            exact(r, &["id", "hash"])
                && message_id(&r["id"])
                && hash(&r["hash"])
                && ids.insert(s(&r["id"]))
        })
}
// The native supervisor checks the exact outgoing model payload independently
// of the core's SQLite read. No background hints, extra messages or tool data.
pub fn matches_summary_prompt(selection: &V, data: &V) -> bool {
    let refs = items(&selection["samples"]);
    exact(data, &["category", "messages"])
        && data["category"] == selection["category"]
        && refs.len() == items(&data["messages"]).len()
        && !refs.is_empty()
        && refs
            .iter()
            .zip(items(&data["messages"]))
            .all(|(r, row)| exact(row, &["speaker", "time", "text"]) && r["hash"] == digest(row))
}

struct Scope {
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
        && experience::message_text(m).is_some()
        && message_id(&m["messageId"])
        && m["chatId"] == chat
        && n(&m["createTimeMs"]) > 0
        && matches!(s(&m["source"]), "self_unattributed" | "agent_echo" | "peer")
}
impl Scope {
    fn projection(&self, m: &V) -> Option<V> {
        if !eligible(m, s(&self.chat["chatId"]), self.since, self.now) {
            return None;
        }
        let alias = |id: &V| {
            if *id == self.owner {
                "本人".to_owned()
            } else if self.chat["chatType"] == "group" {
                format!("成员{}", &digest(&json!([self.stamp, id]))[..6])
            } else {
                "对方".to_owned()
            }
        };
        let speaker = match s(&m["source"]) {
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
        Some(json!({"speaker":speaker,"time":m["createTimeMs"],"text":text}))
    }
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
    let anchor = if let Some(id) = filter.get("anchorId") {
        rows.iter()
            .position(|m| m["messageId"] == *id)
            .ok_or_else(|| Error::new("permission", "这条消息已不在可总结的本机文字范围内。"))?
    } else {
        rows.len().saturating_sub(1)
    };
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
            if row["msgType"] == "post" {
                row["text"] = row["richText"].clone();
            }
        }
        Ok(rows)
    }
    pub(crate) fn conversation_preview(&self, chat: &str, filter: &V) -> Result<V> {
        if !valid_summary_filter(filter) {
            return fail("validation", "总结范围无效。");
        }
        let scope = self.summary_access(chat)?;
        let rows = self.summary_rows(chat, scope.since, scope.now, None)?;
        let (rows, total) = select_rows(rows, filter)?;
        let names = if scope.chat["chatType"] == "group" {
            self.contact_names()?
        } else {
            HashMap::new()
        };
        let mut messages = vec![];
        for m in rows {
            let Some(projected) = scope.projection(&m) else {
                continue;
            };
            let name = if m["source"] == "peer" {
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
            };
            messages.push(json!({"messageId":m["messageId"],"senderName":name,"createTimeMs":time(&m),"text":projected["text"],"hash":digest(&projected),"bytes":json!(projected.to_string()).to_string().len()-1}));
        }
        Ok(
            json!({"chatId":chat,"grantId":scope.grant["grantId"],"scope":scope.stamp,"modelFingerprint":self.model["fingerprint"],"messages":messages,"total":total,"maxBytes":batches::SAMPLE_BYTES}),
        )
    }
    pub(crate) fn conversation_batch(&self, selection: &V) -> Result<V> {
        if !valid_summary_selection(selection) {
            return fail("validation", "请重新选择用于总结的文字消息。");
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
        let chat = s(&selection["chatId"]);
        let scope = self.summary_access(chat)?;
        let ids: Vec<_> = items(&selection["samples"])
            .iter()
            .map(|r| &r["id"])
            .collect();
        let rows = self.summary_rows(chat, scope.since, scope.now, Some(&json!(ids)))?;
        let mut messages = vec![];
        for r in items(&selection["samples"]) {
            let row = rows
                .iter()
                .find(|m| m["messageId"] == r["id"])
                .and_then(|m| scope.projection(m))
                .ok_or_else(|| {
                    Error::new("conflict", "原消息已撤回、清除或不可用，请重新选择。")
                })?;
            if digest(&row) != r["hash"] {
                return fail("conflict", "原文已变化，请重新核对。");
            }
            messages.push(row)
        }
        if json!(json!(messages).to_string()).to_string().len() > batches::SAMPLE_BYTES + 3 {
            return fail("validation", "所选文字超出单次总结上限，请减少消息。");
        }
        Ok(json!({"category":selection["category"],"messages":messages}))
    }
    pub(crate) fn conversation_finish(&self, job: &V, reply: &V) -> Result<()> {
        let invalid = || Error::new("protocol", "模型未返回可核对的会话总结，请调整选择后重试。");
        if reply["role"] != "assistant"
            || !nonempty_text(&reply["content"], 5000)
            || reply
                .get("toolCalls")
                .is_some_and(|v| !v.is_array() || !items(v).is_empty())
        {
            return Err(invalid());
        }
        let result = parse(s(&reply["content"])).map_err(|_| invalid())?;
        // Auto is a one-shot request, never a stored memory category. The
        // shape of the one returned note determines its type. Explicit
        // older requests still have to match their approved type exactly.
        let requested = s(&job["learning"]["selection"]["category"]);
        let (category, fields) = if result.get("rule").is_some() {
            (
                "knowledge",
                [
                    ("rule", "规则"),
                    ("conditions", "适用条件"),
                    ("exceptions", "例外"),
                    ("evidence", "依据"),
                ],
            )
        } else {
            (
                "experience",
                [
                    ("problem", "问题"),
                    ("cause", "原因"),
                    ("action", "做法"),
                    ("result", "结果"),
                ],
            )
        };
        let mut lines = vec![];
        if result != json!({}) {
            if (requested != "auto" && requested != category)
                || result.as_object().is_none_or(|o| o.len() != fields.len())
            {
                return Err(invalid());
            }
            for (key, label) in fields {
                if !nonempty_text(&result[key], 2000) {
                    return Err(invalid());
                }
                lines.push(format!("{label}　{}", s(&result[key]).trim()));
            }
        }
        let text = lines.join("\n");
        if text.len() > 2000 {
            return Err(invalid());
        }
        self.atomic(||{
            let id=if text.is_empty(){None}else{
                self.learning_proposal(&json!({"accountKey":job["accountKey"],"chatId":job["chatId"],"category":category,"text":text,"source":{"type":"conversation_summary","taskId":job["taskId"],"messageIds":job["source"]["messageIds"]}}))?
            };
            let reason=if id.is_some(){V::Null}else if text.is_empty(){json!("所选消息中没有可复用的经验或知识。")}else{json!("已有相似记忆，或这段来源已被忽略或删除。")};
            self.save_task(&merged(job.clone(),&json!({"status":"completed","reason":reason,"updatedAtMs":self.now(),"result":{"memoryId":id}})))
        })
    }
}
