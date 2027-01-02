//! Group watches use committed message references. Re-read the original batch
//! after inference. Cross-group association is a local display operation only.
use super::*;
use crate::diagnostics::{Code, Stage, Trace};
use chrono::{Local, TimeZone};
use regex::Regex;
use std::{
    collections::{HashMap, HashSet},
    sync::LazyLock,
};
static URGENT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"紧急|重大故障|生产事故|数据泄露|全站不可用|立即处理|(?i-u:\b(?:p0|sev[- ]?1)\b)")
        .unwrap()
});
static WORDS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[a-z0-9_-]{3,}|[\x{3400}-\x{9fff}]{2}").unwrap());
static CHAT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^oc_[A-Za-z0-9_-]{1,156}$").unwrap());
static DATE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[0-9]{4}-[0-9]{2}-[0-9]{2}$").unwrap());
static PERSONAL_REASON: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"本人|您|[你我]($|[^们方司国])|(?-u:@me\b|@_user_\d+|\bpeer\d+\b)").unwrap()
});
fn excerpt(t: &V, len: usize) -> String {
    s(t).chars().take(len).collect()
}
fn confirmed_broadcast(m: &V) -> bool {
    // A text-only @_all can trigger review without proving a group notification.
    yes(&m["mentionsAll"]) && !yes(&m["unverifiedAll"])
}
// Both windows contain peers only. Keep one set of aliases for the request:
// Feishu's @_user_1 can be a different person in every message.
fn focus_line(m: &V, len: usize, aliases: &mut HashMap<String, String>) -> V {
    let ids = items(&m["mentionOpenIds"]);
    // Reserve a slot for the owner even in a long list of recipients.
    let owner = ids
        .iter()
        .find(|id| aliases.get(s(id)).is_some_and(|a| a == "me"));
    let mut alias = |id: &V| {
        let next = aliases.len(); // The owner occupies the first slot.
        aliases
            .entry(s(id).to_owned())
            .or_insert_with(|| format!("peer{next}"))
            .clone()
    };
    let from = alias(&m["sender"]["id"]);
    let mentions: Vec<_> = owner
        .into_iter()
        .chain(ids.iter().filter(|id| Some(*id) != owner && stable_id(id)))
        .take(16)
        .map(alias)
        .collect();
    let text: String = inbox::reply_mentions(vision::content(m), m, aliases)
        .chars()
        .take(len)
        .collect();
    let mut line = json!({"id":m["messageId"],"from":from,"at":m["createTimeMs"],"text":text});
    if !mentions.is_empty() {
        line["mentions"] = json!(mentions);
    }
    if confirmed_broadcast(m) {
        line["mentionsAll"] = json!(true);
    }
    line
}
fn prior_context(x: &V) -> V {
    json!({"topic":x["topic"],"status":x["status"],"summary":excerpt(&x["summary"],96),"tracking":x["tracking"]})
}
fn feedback_reason(x: &V) -> String {
    excerpt(&x["reason"], 60)
}
// A model can still answer in the first person. In that case retain only
// what the rule or the *current item's* cited messages actually establish.
fn ground_reason(x: &mut V, rule: &V, cited: &[&V], owner: &str) {
    let reason = normalize(&x["reason"]);
    if !PERSONAL_REASON.is_match(&reason) {
        return;
    }
    let role = normalize(&rule["role"]);
    let statement = reason.trim_end_matches(['。', '.']);
    if !role.is_empty() && (statement == role || statement.strip_prefix("本人负责") == Some(&role))
    {
        return;
    }
    x["reason"] = json!(if cited
        .iter()
        .any(|m| items(&m["mentionOpenIds"]).iter().any(|id| id == owner))
    {
        "群成员在原文中直接提到了你。"
    } else if cited.iter().any(|m| confirmed_broadcast(m)) {
        "这条进展通知了群内所有人。"
    } else {
        "群内有新进展，尚未确认是否需要你参与。"
    });
}
fn nfkc(t: &V) -> String {
    icu_normalizer::ComposingNormalizer::new_nfkc()
        .normalize(s(t))
        .to_lowercase()
}
fn normalize(t: &V) -> String {
    nfkc(t).chars().filter(|x| !x.is_whitespace()).collect()
}
fn token_char(c: char) -> bool {
    c.is_ascii_lowercase() || c.is_ascii_digit() || "_.-".contains(c)
}
fn proved(token: &str, cited: &[&V]) -> bool {
    (4..=64).contains(&token.len())
        && token.chars().all(token_char)
        && token.bytes().any(|c| c.is_ascii_lowercase())
        && token.bytes().any(|c| c.is_ascii_digit())
        && cited.iter().any(|m| {
            nfkc(&m["text"])
                .split(|c| !token_char(c))
                .any(|t| t == token)
        })
}
fn by_time(a: &V, b: &V) -> std::cmp::Ordering {
    n(&a["createTimeMs"])
        .cmp(&n(&b["createTimeMs"]))
        .then_with(|| s(&a["messageId"]).cmp(s(&b["messageId"])))
}
fn peer(m: &V, r: &V, now: i64) -> bool {
    let at = n(&m["createTimeMs"]);
    m["chatId"] == r["chatId"]
        && m["source"] == "peer"
        && m["sender"]["type"] == "user"
        && vision::reply_input(m)
        && !yes(&m["baseline"])
        && !yes(&m["deleted"])
        && !yes(&m["bodyDeleted"])
        && stable_id(&m["messageId"])
        && at > n(&r["since"])
        && at <= now
        && m["firstSeenMs"].as_i64().unwrap_or(at) > n(&r["since"])
}
fn unique(v: &V, max: usize, pred: impl Fn(&V) -> bool) -> bool {
    let mut seen = HashSet::new();
    v.is_array() && items(v).len() <= max && items(v).iter().all(|x| pred(x) && seen.insert(s(x)))
}
fn parse_focus(m: &V, allowed: &[V]) -> Result<Vec<V>> {
    if m["role"] != "assistant"
        || !m["content"].is_string()
        || s(&m["content"]).len() > 32768
        || m.get("toolCalls")
            .is_some_and(|x| !x.is_array() || !items(x).is_empty())
    {
        return fail("protocol", "关注分析只能返回摘要。");
    }
    let mut text = s(&m["content"]).trim();
    let fence = "\x60\x60\x60";
    if let Some(t) = text.strip_prefix(fence).and_then(|t| t.strip_suffix(fence)) {
        text = if t.get(..4).is_some_and(|v| v.eq_ignore_ascii_case("json")) {
            &t[4..]
        } else {
            t
        };
    }
    let v = parse(text).map_err(|_| Error::new("protocol", "关注分析未返回有效 JSON。"))?;
    if v.as_object().is_none_or(|o| o.len() != 1)
        || !v["items"].is_array()
        || items(&v["items"]).len() > 6
    {
        return fail("protocol", "关注事项数量无效。");
    }
    let mut seen = HashSet::new();
    for x in items(&v["items"]) {
        if x.as_object().is_none_or(|o| o.len() != 9)
            || !matches!(s(&x["level"]), "urgent" | "important" | "info" | "ordinary")
            || !matches!(s(&x["status"]), "open" | "resolved")
            || !nonempty_text(&x["topic"], 256)
            || ["title", "summary", "reason", "suggestion"]
                .iter()
                .any(|k| !nonempty_text(&x[k], 600))
            || !(x["key"] == "" || nonempty_text(&x["key"], 128))
            || items(&x["sources"]).is_empty()
            || !unique(&x["sources"], 24, |id| {
                stable_id(id) && allowed.contains(id)
            })
            || !seen.insert(normalize(&x["topic"]))
        {
            return fail("protocol", "关注结果缺少可核实的原文，或包含重复事项。");
        }
    }
    Ok(items(&v["items"]).to_vec())
}
fn messages(data: &V) -> V {
    let mut prompt = include_str!("focus.txt").to_owned();
    if items(&data["memories"])
        .iter()
        .any(|m| m["category"] == "knowledge")
    {
        prompt.push_str(agent::VERIFICATION_GUIDANCE);
    }
    if data.get("imageCount").is_some() {
        prompt.push_str(vision::INSTRUCTIONS);
    }
    json!([{"role":"system","content":prompt},{"role":"user","content":data.to_string()}])
}
fn add(data: &mut V, field: &str, x: V) {
    data[field].as_array_mut().unwrap().push(x);
    if messages(data).to_string().len() > 22600 {
        data[field].as_array_mut().unwrap().pop();
    }
}
impl Service {
    pub(crate) fn focus_init(&self) -> Result<()> {
        self.db.execute_batch("CREATE TABLE IF NOT EXISTS focus_rules(account TEXT,chat TEXT,data TEXT NOT NULL,PRIMARY KEY(account,chat));
        CREATE TABLE IF NOT EXISTS focus_pending(account TEXT,chat TEXT,mid TEXT,due INTEGER,created INTEGER,state TEXT NOT NULL,PRIMARY KEY(account,chat,mid));
        CREATE INDEX IF NOT EXISTS focus_due ON focus_pending(account,state,due);
        CREATE TABLE IF NOT EXISTS focus_items(account TEXT,chat TEXT,item TEXT,at INTEGER,data TEXT NOT NULL,PRIMARY KEY(account,item));
        CREATE INDEX IF NOT EXISTS focus_recent ON focus_items(account,chat,at);
        CREATE TABLE IF NOT EXISTS focus_daily(account TEXT,chat TEXT,day TEXT,item TEXT,data TEXT NOT NULL,PRIMARY KEY(account,day,item));")?;
        // Both migration opens must agree, including the failure details. Leave
        // a durable marker until startup can issue a timestamped diagnostic.
        self.db.execute_batch("UPDATE focus_rules AS r SET data=json_set(r.data,'$.failure',
            json_object('code','process','interrupted',batch.state))
        FROM (SELECT account,chat,CASE WHEN max(state='retrying') THEN 'retrying' ELSE 'running' END AS state
            FROM focus_pending
            WHERE state IN ('running','retrying') GROUP BY account,chat) AS batch
        WHERE r.account=batch.account AND r.chat=batch.chat AND json_valid(r.data);
        UPDATE focus_pending SET state='failed' WHERE state IN ('running','retrying');
        DELETE FROM agent_contexts WHERE task_id IN (SELECT task_id FROM agent_tasks WHERE business_key LIKE 'focus-analysis:%');
        DELETE FROM agent_tasks WHERE business_key LIKE 'focus-analysis:%';")?;
        Ok(())
    }
    pub(crate) fn finish_focus_recovery(&self) -> Result<()> {
        // Use the original owner, even if no one has signed in again. Replacing
        // the marker and saving the report share the startup transaction.
        let interrupted = self
            .db
            .prepare(
                "SELECT account,chat,json_extract(data,'$.failure.interrupted')='retrying'
             FROM focus_rules WHERE json_valid(data)
             AND json_extract(data,'$.failure.interrupted') IN ('running','retrying')",
            )?
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, bool>(2)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for (account, chat, retry) in interrupted {
            let trace = Trace::focus(retry, Stage::FocusRecovery, self.now());
            self.focus_failed(&account, &chat, trace, Code::Process)?;
        }
        Ok(())
    }
    pub(crate) fn focus_failed(&self, a: &str, c: &str, trace: Trace, code: Code) -> Result<()> {
        let failure = self.finish_focus_trace(a, trace, code);
        self.db.execute(
            "UPDATE focus_rules SET data=json_set(data,'$.failure',json(?))
             WHERE account=? AND chat=? AND json_valid(data)",
            params![failure.to_string(), a, c],
        )?;
        Ok(())
    }
    fn focus_one(&self, sql: &str, params: impl rusqlite::Params) -> Result<V> {
        self.db
            .query_row(sql, params, |r| r.get::<_, String>(0))
            .optional()?
            .as_deref()
            .map(parse)
            .unwrap_or(Ok(V::Null))
    }
    fn focus_rows(&self, sql: &str, params: impl rusqlite::Params) -> Result<Vec<V>> {
        self.db
            .prepare(sql)?
            .query_map(params, |r| r.get::<_, String>(0))?
            .map(|v| parse(&v?))
            .collect()
    }
    pub(crate) fn focus_rule(&self, a: &str, c: &str) -> Result<V> {
        self.focus_one(
            "SELECT data FROM focus_rules WHERE account=? AND chat=?",
            [a, c],
        )
    }
    pub(crate) fn focus_item(&self, a: &str, id: &str) -> Result<V> {
        self.focus_one(
            "SELECT data FROM focus_items WHERE account=? AND item=?",
            [a, id],
        )
    }
    fn focus_scope(&self, a: &str, r: &V, p: &V, c: &V) -> bool {
        let now = self.now();
        !r.is_null()
            && self.verified_connection()
            && r["accountKey"] == a
            && r["modelFingerprint"] == self.model["fingerprint"]
            && (r.get("until") == Some(&V::Null) || n(&r["until"]) > now)
            && yes(&c["selected"])
            && yes(&c["selectable"])
            && c["chatType"] == "group"
            && c["decision"] == "allowed"
            && yes(&c["actions"]["read_context"])
            && !yes(&c["paused"])
            && (c["expiresAtMs"].is_null() || n(&c["expiresAtMs"]) > now)
            && yes(&p["enabled"])
            && !yes(&p["revoked"])
            && !yes(&p["readBlocked"])
            && yes(&p["modelConsent"])
            && p["modelFingerprint"] == r["modelFingerprint"]
            && p["policyId"] == r["policyId"]
            && p["readGrantId"] == r["grantId"]
            && deadline(p) > now
    }
    fn focus_available(&self, r: &V) -> Result<bool> {
        let a = self.active_key()?;
        let p = self.policy(&a, s(&r["chatId"]))?;
        Ok(self
            .chats()?
            .iter()
            .any(|c| c["chatId"] == r["chatId"] && self.focus_scope(&a, r, &p, c))
            && self.grants()?.iter().any(|g| {
                g["grantId"] == r["grantId"]
                    && g["decision"] == "allowed"
                    && !yes(&g["collectionPaused"])
                    && inbox::read_deadline(g) > self.now()
                    && items(&g["chatIds"]).contains(&r["chatId"])
            }))
    }
    pub(crate) fn focus_check(&self, r: &V) -> Result<()> {
        if r.is_null()
            || self.paused
            || self.sleeping
            || self.maintenance
            || self.stopping
            || !yes(&self.aget("enabled", json!(false))?)
            || !self.focus_available(r)?
        {
            return fail("permission", "关注已暂停、到期或授权已变化，请重新核对。");
        }
        Ok(())
    }
    // A paused analysis rule can still have readable cards. Use the same
    // read grant for the badge and feed, independently of model availability.
    fn focus_readable(&self, rule: &V, chat: &V, grants: &[V]) -> bool {
        yes(&chat["selected"])
            && chat["decision"] == "allowed"
            && yes(&chat["actions"]["read_context"])
            && grants.iter().any(|g| {
                g["decision"] == "allowed"
                    && g["grantId"] == rule["grantId"]
                    && inbox::read_deadline(g) > self.now()
                    && items(&g["chatIds"]).contains(&rule["chatId"])
            })
    }
    pub(crate) fn focus_view(&self, policies: &[V], chats: &[V], grants: &[V]) -> Result<V> {
        let a = self.active_key()?;
        let mut view = json!({"version":*self.focus_version.borrow(),"rules":[],"count":0});
        if a.is_empty() || !self.verified_connection() {
            return Ok(view);
        }
        let mut count = 0;
        let mut rules = vec![];
        for mut r in self.focus_rows("SELECT data FROM focus_rules WHERE account=?", [&a])? {
            let c = s(&r["chatId"]);
            let Some(chat) = chats
                .iter()
                .find(|x| x["chatId"] == c && yes(&x["selected"]))
            else {
                continue;
            };
            let (pending,failed):(i64,i64)=self.db.query_row("SELECT count(*),count(*) FILTER(WHERE state='failed') FROM focus_pending WHERE account=? AND chat=?",params![a,c],|row|Ok((row.get(0)?,row.get(1)?)))?;
            let unseen: i64 = if self.focus_readable(&r, chat, grants) {
                self.db.query_row(
                    "SELECT count(*) FROM focus_items WHERE account=? AND chat=?
                     AND json_extract(data,'$.seen')=0 AND json_extract(data,'$.ignored')=0
                     AND json_extract(data,'$.deleted') IS NOT 1
                     AND json_extract(data,'$.level') IN ('urgent','important','info')",
                    params![a, c],
                    |row| row.get(0),
                )?
            } else {
                0
            };
            let active = policies
                .iter()
                .any(|p| p["chatId"] == c && self.focus_scope(&a, &r, p, chat));
            if let Some(obj) = r.as_object_mut() {
                let failure = obj.remove("failure").unwrap_or_default();
                if failed > 0 && !failure.is_null() {
                    obj.insert("failure".into(), self.focus_failure_view(&a, &failure));
                }
                for key in ["accountKey", "policyId", "grantId", "confirm", "keywords"] {
                    obj.remove(key);
                }
            }
            count += unseen;
            rules.push(merged(
                r,
                &json!({"pending":pending,"failed":failed,"count":unseen,"active":active}),
            ));
        }
        view["count"] = json!(count);
        view["rules"] = json!(rules);
        if let Some(alert) = self.focus_alert.get() {
            view["alert"] = json!(alert)
        }
        Ok(view)
    }
    pub(crate) fn focus_configure(&self, v: &V) -> Result<()> {
        if !CHAT.is_match(s(&v["chatId"]))
            || !(v.get("until") == Some(&V::Null)
                || n(&v["until"]) > self.now() && n(&v["until"]) <= 8_640_000_000_000_000)
            || !(v["instruction"] == "" || nonempty_text(&v["instruction"], 1600))
            || !(v["role"] == "" || nonempty_text(&v["role"], 600))
            || !v["notify"].is_boolean()
            || !v["link"].is_boolean()
            || !stable_id(&v["modelFingerprint"])
        {
            return fail("validation", "请检查关注期限、关注要求和职责。");
        }
        let a = self.active_key()?;
        let c = s(&v["chatId"]);
        let p = self.policy(&a, c)?;
        let r = merged(
            v.clone(),
            &json!({"accountKey":a,"policyId":p["policyId"],"grantId":p["readGrantId"],"ruleId":self.id(),"since":self.now()}),
        );
        if !self.focus_available(&r)? {
            return fail("permission", "请核对该群的收信许可、会话代理策略和模型。");
        }
        self.atomic(|| {
            self.db.execute(
                "DELETE FROM focus_pending WHERE account=? AND chat=?",
                params![a, c],
            )?;
            self.db.execute(
                "INSERT OR REPLACE INTO focus_rules VALUES(?,?,?)",
                params![a, c, r.to_string()],
            )?;
            self.forget_focus_images(Some(c));
            self.agent.focus_due.set(None);
            self.focus_version.replace(self.id());
            Ok(())
        })
    }
    pub(crate) fn focus_remove(&self, a: &str, c: &str, erase: bool) -> Result<()> {
        self.forget_focus_images(Some(c));
        for table in ["focus_rules", "focus_pending", "focus_items", "focus_daily"]
            .iter()
            .take(if erase { 4 } else { 2 })
        {
            self.db.execute(
                &format!("DELETE FROM {table} WHERE account=? AND chat=?"),
                [a, c],
            )?;
        }
        self.agent.focus_due.set(None);
        self.focus_version.replace(self.id());
        Ok(())
    }
    pub(crate) fn focus_clear(&self, erase: bool) -> Result<()> {
        self.forget_focus_images(None);
        self.db
            .execute_batch("DELETE FROM focus_rules;DELETE FROM focus_pending;")?;
        if erase {
            self.db
                .execute_batch("DELETE FROM focus_items;DELETE FROM focus_daily;")?
        }
        self.agent.focus_due.set(None);
        self.focus_version.replace(self.id());
        Ok(())
    }
    pub(crate) fn focus_enqueue(&self, c: &V, p: &V, m: &V, g: &V) -> Result<bool> {
        let a = self.active_key()?;
        let id = s(&c["chatId"]);
        let r = self.focus_rule(&a, id)?;
        let now = self.now();
        if !self.focus_scope(&a, &r, p, c)
            || yes(&g["collectionPaused"])
            || !peer(m, &r, now)
            || !vision::ordinary_input(m) && self.cloud_reading(&a)?.is_null()
        {
            return Ok(false);
        }
        let fast = URGENT.is_match(vision::content(m));
        let end = r["until"]
            .as_i64()
            .unwrap_or(i64::MAX)
            .min(inbox::read_deadline(g))
            .min(deadline(p))
            .min(c["expiresAtMs"].as_i64().unwrap_or(i64::MAX));
        let due = if fast {
            now
        } else {
            now.max((now + 300000).min(end.saturating_sub(agent_limits::FOCUS_TIMEOUT_MS)))
        };
        self.db.execute(
            "INSERT OR IGNORE INTO focus_pending VALUES(?,?,?,?,?,'pending')",
            params![a, id, s(&m["messageId"]), due, n(&m["createTimeMs"])],
        )?;
        self.agent.focus_due.set(None);
        Ok(true)
    }
    pub(crate) fn focus_retry(&self, c: &str) -> Result<()> {
        let a = self.active_key()?;
        let rule = self.focus_rule(&a, c)?;
        if let Err(e) = self.focus_check(&rule) {
            let trace = Trace::focus(true, Stage::Scope, self.now());
            self.finish_focus_trace(&a, trace, Code::error(&e.kind));
            return Err(e);
        }
        self.atomic(|| {
            let count = self.db.execute("UPDATE focus_pending SET state='retry',due=? WHERE account=? AND chat=? AND state='failed'",params![self.now(),a,c])?;
            if count > 0 {
                self.db.execute("UPDATE focus_rules SET data=json_remove(data,'$.failure') WHERE account=? AND chat=?", [&a,c])?;
            }
            Ok(())
        })?;
        self.agent.focus_due.set(None);
        Ok(())
    }
    pub(crate) fn focus_take(&self) -> Result<Option<(V, Trace)>> {
        let now = self.now();
        if self.agent.focus_due.get().is_some_and(|due| due > now) {
            return Ok(None);
        }
        // A broken queue must not drive a busy loop. If SQLite itself fails,
        // wait for another lifecycle, inbox or owner event before rearming.
        self.agent.focus_due.set(Some(i64::MAX));
        if self.paused
            || self.sleeping
            || !self.verified_connection()
            || !yes(&self.aget("enabled", json!(false))?)
        {
            return Ok(None);
        }
        let a = self.active_key()?;
        // While one group waits for read credit, preserve its exact input.
        // New arrivals in that chat wait their turn without blocking others.
        let next = self
            .db
            .prepare(
                "SELECT chat,min(due) FROM focus_pending
            WHERE account=? AND state IN ('pending','retry') GROUP BY chat ORDER BY min(created),chat",
            )?
            .query_map([&a], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?
            .into_iter()
            .map(|(chat, due)| match self.focus_image_batch(&chat) {
                Some((at, ids)) => (chat, at.max(due), Some(ids)),
                None => (chat, due, None),
            })
            .min_by_key(|(_, due, _)| *due);
        let Some((chat, due, pinned)) = next else {
            return Ok(None);
        };
        if due > now {
            self.agent.focus_due.set(Some(due));
            return Ok(None);
        }
        // Never mix a user retry with unrelated incoming messages. A failed
        // preparation must not park future messages or the rest of the queue.
        let candidates = self.db.prepare(
            "SELECT mid,state FROM focus_pending WHERE account=? AND chat=? AND state IN ('pending','retry')
             AND (?3 IS NULL OR mid IN (SELECT value FROM json_each(?3))) ORDER BY due,created,mid LIMIT 24"
        )?.query_map(params![a,chat,pinned],|row| Ok((row.get::<_,String>(0)?,row.get::<_,String>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let retry = candidates
            .first()
            .is_some_and(|(_, state)| state == "retry");
        let state = if retry { "retry" } else { "pending" };
        let ids: Vec<_> = candidates
            .into_iter()
            .filter_map(|(id, kind)| (kind == state).then_some(id))
            .collect();
        let mut trace = Trace::focus(retry, Stage::Scope, now);
        match self.focus_prepare(&a, &chat, &ids, retry, &mut trace) {
            Ok(batch) if !batch.is_null() => {
                self.agent.focus_due.set(None);
                return Ok(Some((batch, trace)));
            }
            Ok(_) => {
                if !ids.is_empty() {
                    self.finish_focus_trace(&a, trace, Code::NoChange);
                }
            }
            Err(error) => {
                let code = Code::error(&error.kind);
                self.atomic(|| {
                    let count = self.db.execute(
                        "UPDATE focus_pending SET state='failed'
                         WHERE account=? AND chat=? AND state=? AND due<=?
                           AND mid IN (SELECT value FROM json_each(?))",
                        params![a, chat, state, now, json!(ids).to_string()],
                    )?;
                    if count > 0 {
                        self.focus_failed(&a, &chat, trace, code)?;
                    }
                    Ok(())
                })?;
            }
        }
        // A stale reference was removed or a local read was parked.
        // Publish this change from the scheduler even without a model call.
        self.agent.focus_due.set(None);
        self.forget_focus_images(Some(&chat));
        self.agent.focus_dirty.set(true);
        Ok(None)
    }
    fn focus_prepare(
        &self,
        a: &str,
        c: &str,
        ids: &[String],
        retry: bool,
        trace: &mut Trace,
    ) -> Result<V> {
        let r = self.focus_rule(a, c)?;
        self.focus_check(&r)?;
        trace.step(Stage::FocusRead, self.now());
        let mut all: Vec<_> = self
            .list_messages(c, None)?
            .into_iter()
            .filter(|m| peer(m, &r, self.now()))
            .collect();
        all.sort_by(by_time);
        let owner = self.binding()?;
        let mut aliases = HashMap::from([(s(&owner["userOpenId"]).to_owned(), "me".to_owned())]);
        let mut bytes = 0;
        let mut fresh = vec![];
        for id in ids {
            let Some(m) = all.iter().find(|m| m["messageId"] == *id) else {
                self.db.execute(
                    "DELETE FROM focus_pending WHERE account=? AND chat=? AND mid=?",
                    params![a, c, id],
                )?;
                continue;
            };
            if fresh
                .first()
                .is_some_and(|(first, _)| !topic::same(first, m))
            {
                // Leave it pending for an independent analysis.
                continue;
            }
            let line = focus_line(m, 1100, &mut aliases);
            // The caller embeds these rows inside a JSON string.
            let size = json!(line.to_string()).to_string().len() + 1;
            if !fresh.is_empty() && bytes + size > 11000 {
                break;
            }
            bytes += size;
            fresh.push((m.clone(), line));
        }
        if fresh.is_empty() {
            return Ok(V::Null);
        }
        fresh.sort_by(|a, b| by_time(&a.0, &b.0));
        let (fresh, incoming): (Vec<_>, Vec<_>) = fresh.into_iter().unzip();
        all.retain(|m| topic::same(m, &fresh[0]));
        let mut data = json!({"instruction":r["instruction"],"role":r["role"],"at":self.now(),"incoming":incoming,"prior":[],"feedback":[],"memories":[],"context":[]});
        let image_count: usize = fresh.iter().map(vision::count).sum();
        if image_count > 0 {
            data["imageCount"] = json!(image_count);
        }
        let prior=self.focus_rows("SELECT data FROM focus_items WHERE account=? AND chat=? AND json_extract(data,'$.ruleId')=? AND json_extract(data,'$.threadId') IS ? ORDER BY json_extract(data,'$.tracking') DESC,at DESC LIMIT 18",params![a,c,s(&r["ruleId"]),topic::id(&fresh[0])])?;
        for x in prior
            .iter()
            .filter(|x| yes(&x["ignored"]) || !x["feedback"].is_null())
            .take(6)
        {
            add(
                &mut data,
                "feedback",
                json!({"topic":x["topic"],"reason":feedback_reason(x),"result":if yes(&x["ignored"]){"ignore"}else{s(&x["feedback"])}}),
            )
        }
        let input = [&r["role"], &r["instruction"]]
            .into_iter()
            .chain(fresh.iter().map(|m| &m["text"]))
            .map(s)
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        let mut dedup = HashSet::new();
        let words = WORDS
            .find_iter(&input)
            .map(|m| m.as_str())
            .filter(|w| dedup.insert(*w))
            .take(80)
            .collect::<Vec<_>>();
        // A general writing preference need not accompany every watch.
        // Include preferences only when relevant to this rule or message.
        let memories = learning::applicable(self.memories(a)?, c, self.now());
        let key_terms = agent::knowledge_terms(&input);
        let mut ranked = memories
            .iter()
            .filter_map(|m| {
                let t = s(&m["text"]).to_lowercase();
                if m["category"] == "knowledge" {
                    if let Some(score) = agent::knowledge_score(&t, &key_terms) {
                        return (score > 0).then_some((score, m));
                    }
                    // Global availability is not a reason to attach a rule
                    // to every watched group. Require a relevant subject.
                    if m["scope"] == "global" {
                        return None;
                    }
                }
                let score = words.iter().filter(|w| t.contains(**w)).count();
                (m["category"] == "knowledge" || score > 0).then_some((score, m))
            })
            .collect::<Vec<_>>();
        ranked.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
        for (_, m) in ranked.into_iter().take(4) {
            add(
                &mut data,
                "memories",
                learning::model_note(m, &excerpt(&m["text"], 140)),
            )
        }
        for x in prior.iter().filter(|x| !yes(&x["ignored"])).take(10) {
            add(&mut data, "prior", prior_context(x))
        }
        let prior = all.partition_point(|x| by_time(x, &fresh[0]).is_lt());
        for m in &all[prior.saturating_sub(5)..prior] {
            add(&mut data, "context", focus_line(m, 200, &mut aliases))
        }
        let batch = json!({"rule":r,"fresh":fresh,"messages":messages(&data)});
        self.focus_transition(&batch, if retry { "retrying" } else { "running" })?;
        Ok(batch)
    }
    pub(crate) fn focus_defer(&self, batch: &V, at: i64) -> Result<()> {
        let ids = items(&batch["fresh"])
            .iter()
            .map(|m| &m["messageId"])
            .collect::<Vec<_>>();
        let r = &batch["rule"];
        self.db.execute("UPDATE focus_pending SET state=CASE state WHEN 'retrying' THEN 'retry' ELSE 'pending' END,
            due=? WHERE account=? AND chat=? AND state IN ('running','retrying') AND mid IN (SELECT value FROM json_each(?))",
            params![at,s(&r["accountKey"]),s(&r["chatId"]),json!(ids).to_string()])?;
        self.agent.focus_due.set(None);
        Ok(())
    }
    pub(crate) fn focus_transition(&self, batch: &V, state: &str) -> Result<()> {
        let ids = json!(
            items(&batch["fresh"])
                .iter()
                .map(|m| &m["messageId"])
                .collect::<Vec<_>>()
        )
        .to_string();
        let r = &batch["rule"];
        let a = s(&r["accountKey"]);
        let c = s(&r["chatId"]);
        if state.is_empty() {
            self.db.execute("DELETE FROM focus_pending WHERE account=? AND chat=? AND mid IN (SELECT value FROM json_each(?))",params![a,c,ids])?;
        } else {
            self.db.execute("UPDATE focus_pending SET state=? WHERE account=? AND chat=? AND mid IN (SELECT value FROM json_each(?))",params![state,a,c,ids])?;
        }
        Ok(())
    }
    fn focus_save_item(&self, a: &str, x: &V) -> Result<()> {
        self.db.execute(
            "INSERT OR REPLACE INTO focus_items VALUES(?,?,?,?,?)",
            params![
                a,
                s(&x["chatId"]),
                s(&x["itemId"]),
                n(&x["at"]),
                x.to_string()
            ],
        )?;
        self.agent.focus_due.set(None);
        self.focus_version.replace(self.id());
        Ok(())
    }
    pub(crate) fn focus_finish(&self, batch: &V, message: &V, trace: &mut Trace) -> Result<V> {
        trace.step(Stage::Validate, self.now());
        let r = &batch["rule"];
        let a = self.active_key()?;
        let c = s(&r["chatId"]);
        let current = self.focus_rule(&a, c)?;
        self.focus_check(&current)?;
        if current["ruleId"] != r["ruleId"] || r["accountKey"] != a {
            return fail("conflict", "关注规则已更新。");
        }
        let ids = items(&batch["fresh"])
            .iter()
            .map(|m| m["messageId"].clone())
            .collect::<Vec<_>>();
        let mut valid = self.list_messages(c, Some(&json!(ids)))?;
        valid.retain(|m| ids.contains(&m["messageId"]) && peer(m, r, self.now()));
        valid.sort_by(by_time);
        if valid.is_empty()
            || valid
                .windows(2)
                .any(|pair| !topic::same(&pair[0], &pair[1]))
            || digest(&json!(valid)) != digest(&batch["fresh"])
        {
            return fail("conflict", "原文已变更。");
        }
        let parsed = parse_focus(message, &ids)?;
        let owner = self.binding()?;
        trace.step(Stage::Commit, self.now());
        self.atomic(|| {
            let mut notify = false;
            let mut updates = vec![];
            for mut x in parsed {
                if x["level"] == "ordinary" {
                    continue;
                }
                let at = self.now();
                let topic = normalize(&x["topic"]);
                let token = normalize(&x["key"]);
                let cited = valid
                    .iter()
                    .filter(|m| items(&x["sources"]).contains(&m["messageId"]))
                    .collect::<Vec<_>>();
                ground_reason(&mut x, r, &cited, s(&owner["userOpenId"]));
                let proof = proved(&token, &cited);
                let same = if proof {
                    self.focus_one("SELECT data FROM focus_items WHERE account=? AND chat=? AND json_extract(data,'$.key')=? AND json_extract(data,'$.ruleId')=? AND json_extract(data,'$.threadId') IS ? ORDER BY at DESC LIMIT 1",params![a,c,token,s(&r["ruleId"]),topic::id(&valid[0])])?
                } else {
                    V::Null
                };
                let id = same["itemId"]
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| if let Some(thread) = topic::id(&valid[0]) {
                        digest(&json!([a, c, thread, topic]))
                    } else {
                        digest(&json!([a, c, topic]))
                    });
                if let Some(thread) = topic::id(&valid[0]) {
                    x["threadId"] = json!(thread);
                }
                let prev = self.focus_item(&a, &id)?;
                let old = if prev["ruleId"] == r["ruleId"] {
                    &prev
                } else {
                    &V::Null
                };
                if yes(&old["ignored"]) {
                    continue;
                }
                x["key"] = json!(if proof { &token } else { s(&old["key"]) });
                if x["status"] == "resolved" {
                    x["level"] = json!("info")
                } else if yes(&old["tracking"]) && x["level"] == "info" {
                    x["level"] = json!("important")
                }
                // A deleted card still carries the watch preferences and version.
                // New evidence starts a fresh card, including its urgent alert.
                let live = if yes(&old["deleted"]) { &V::Null } else { old };
                let mut sources = items(&live["sources"]).to_vec();
                for m in cited {
                    if !sources.contains(&m["messageId"]) {
                        sources.push(m["messageId"].clone())
                    }
                }
                sources.drain(..sources.len().saturating_sub(24));
                if !live.is_null()
                    && [
                        "level",
                        "summary",
                        "status",
                        "reason",
                        "suggestion",
                        "title",
                    ]
                    .iter()
                    .all(|k| live[k] == x[k])
                {
                    continue;
                }
                let tracking = yes(&old["tracking"]) && x["status"] != "resolved";
                let update = merged(
                    x,
                    &json!({"sources":sources,"itemId":id,"chatId":c,"at":at,"ruleId":r["ruleId"],"version":n(&prev["version"])+1,"seen":false,"tracking":tracking,"ignored":false,"feedback":old["feedback"]}),
                );
                self.focus_save_item(&a, &update)?;
                let day = Local
                    .timestamp_millis_opt(at)
                    .single()
                    .ok_or_else(|| safe_error("storage"))?
                    .format("%Y-%m-%d")
                    .to_string();
                self.db.execute(
                    "INSERT OR REPLACE INTO focus_daily VALUES(?,?,?,?,?)",
                    params![a, c, day, id, update.to_string()],
                )?;
                updates.push(id);
                notify |= yes(&r["notify"]) && update["level"] == "urgent" && live["level"] != "urgent";
            }
            self.focus_transition(batch, "")?;
            Ok(json!({"updates":updates,"notify":notify}))
        })
    }
    fn focus_visible(&self, a: &str) -> Result<Vec<V>> {
        if !self.verified_connection() {
            return Ok(vec![]);
        }
        let grants = self.grants()?;
        let chats = self.chats()?;
        let mut rules = self.focus_rows("SELECT data FROM focus_rules WHERE account=?", [a])?;
        rules.retain(|r| {
            chats
                .iter()
                .any(|c| c["chatId"] == r["chatId"] && self.focus_readable(r, c, &grants))
        });
        Ok(rules)
    }
    pub(crate) fn focus_list(&self, p: &V) -> Result<V> {
        if p.get("chatId").is_some_and(|c| !CHAT.is_match(s(c))) {
            return fail("validation", "群标识无效。");
        }
        if !(p["day"] == "" || DATE.is_match(s(&p["day"])))
            || !matches!(p["offset"].as_u64(), Some(0..=10_000_000))
        {
            return fail("validation", "简报日期或分页范围无效。");
        }
        let a = self.active_key()?;
        let rules = self.focus_visible(&a)?;
        let chats = json!(
            rules
                .iter()
                .filter(|r| p.get("chatId").is_none() || p["chatId"] == r["chatId"])
                .map(|r| &r["chatId"])
                .collect::<Vec<_>>()
        )
        .to_string();
        let filter = "WHERE account=?1 AND chat IN (SELECT value FROM json_each(?2))";
        let days = self
            .db
            .prepare(&format!(
                "SELECT DISTINCT day FROM focus_daily {filter} ORDER BY day DESC LIMIT 90"
            ))?
            .query_map(params![a, chats], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let live = "AND json_extract(data,'$.deleted') IS NOT 1";
        let (table, selection) = if p["day"] == "" {
            ("focus_items", live)
        } else {
            ("focus_daily", "AND day=?4")
        };
        let sql = format!(
            "SELECT data FROM {table} {filter} {selection} ORDER BY json_extract(data,'$.ignored'),json_extract(data,'$.seen'),CASE json_extract(data,'$.level') WHEN 'urgent' THEN 0 WHEN 'important' THEN 1 ELSE 2 END,json_extract(data,'$.at') DESC,item LIMIT 41 OFFSET ?3"
        );
        let offset = n(&p["offset"]);
        let mut rows = if p["day"] == "" {
            self.focus_rows(&sql, params![a, chats, offset])?
        } else {
            self.focus_rows(&sql, params![a, chats, offset, s(&p["day"])])?
        };
        let more = rows.len() > 40;
        rows.truncate(40);
        let linked = rules
            .iter()
            .filter(|x| yes(&x["link"]))
            .map(|x| x["chatId"].clone())
            .collect::<Vec<_>>();
        for x in &mut rows {
            x["related"] = json!([]);
            if !s(&x["key"]).is_empty() && linked.contains(&x["chatId"]) {
                let sql = format!(
                    "SELECT json_object('chatId',chat,'itemId',item,'title',json_extract(data,'$.title'),'status',json_extract(data,'$.status')) FROM focus_items {filter} {live} AND chat<>?3 AND json_extract(data,'$.key')=?4 AND json_extract(data,'$.ignored')=0 ORDER BY at DESC LIMIT 5"
                );
                x["related"] = V::Array(self.focus_rows(
                    &sql,
                    params![a, json!(linked).to_string(), s(&x["chatId"]), s(&x["key"])],
                )?);
            }
        }
        Ok(json!({"items":rows,"more":more,"days":days}))
    }
    pub(crate) fn focus_source(&self, p: &V) -> Result<V> {
        if !stable_id(&p["itemId"]) || !(p["day"] == "" || DATE.is_match(s(&p["day"]))) {
            return fail("validation", "原文参数无效。");
        }
        let a = self.active_key()?;
        let id = s(&p["itemId"]);
        let x = if p["day"] == "" {
            self.focus_item(&a, id)?
        } else {
            self.focus_one(
                "SELECT data FROM focus_daily WHERE account=? AND day=? AND item=?",
                params![a, s(&p["day"]), id],
            )?
        };
        if x.is_null()
            || yes(&x["deleted"])
            || !self
                .focus_visible(&a)?
                .iter()
                .any(|r| r["chatId"] == x["chatId"])
        {
            return fail("permission", "无法读取该群动态。");
        }
        let names = self.contact_names()?;
        let mut messages = self.list_messages(s(&x["chatId"]), Some(&x["sources"]))?;
        messages.retain(|m| {
            items(&x["sources"]).contains(&m["messageId"])
                && m["chatId"] == x["chatId"]
                && m["source"] == "peer"
                && !yes(&m["deleted"])
                && !yes(&m["baseline"])
                && !yes(&m["bodyDeleted"])
                && vision::reply_input(m)
        });
        messages.sort_by(by_time);
        let owner = self.binding()?;
        for m in &mut messages {
            let text =
                inbox::display_mentions(vision::content(m), m, s(&owner["userOpenId"]), &names);
            *m = json!({"messageId":m["messageId"],"createTimeMs":m["createTimeMs"],"sender":names.get(s(&m["sender"]["id"])).map(String::as_str).unwrap_or("群成员"),"text":text.chars().take(2400).collect::<String>(),"truncated":text.chars().count()>2400});
        }
        Ok(json!({"item":x,"messages":messages}))
    }
    fn delete_focus_update(&self, a: &str, x: &V) -> Result<V> {
        if yes(&x["ignored"]) {
            return fail("conflict", "请先恢复此事项。");
        }
        // Preserve the exact model context, explicit preferences and references
        // needed by existing drafts. Do not retain a renderable card or reuse
        // its version when the same topic gets another update.
        let mut state = merged(
            prior_context(x),
            &json!({
                "itemId":x["itemId"],"chatId":x["chatId"],"ruleId":x["ruleId"],
                "threadId":x["threadId"],"key":x["key"],"at":x["at"],"sources":x["sources"],
                "version":n(&x["version"])+1,"deleted":true,"seen":true,"ignored":false,
                "feedback":x["feedback"]
            }),
        );
        if !x["feedback"].is_null() {
            state["reason"] = json!(feedback_reason(x));
        }
        self.atomic(|| {
            // Actions such as "seen" advance the live version only. The
            // original timestamp identifies the matching daily snapshot.
            self.db.execute(
                "DELETE FROM focus_daily WHERE account=? AND chat=? AND item=? AND json_extract(data,'$.at')=?",
                params![a, s(&x["chatId"]), s(&x["itemId"]), n(&x["at"])],
            )?;
            self.focus_save_item(a, &state)?;
            Ok(state)
        })
    }
    pub(crate) fn focus_action(&self, p: &V) -> Result<V> {
        let action = s(&p["action"]);
        if !stable_id(&p["itemId"])
            || !matches!(p["version"].as_u64(), Some(1..=9_007_199_254_740_991))
            || !matches!(
                action,
                "seen"
                    | "track"
                    | "ignore"
                    | "useful"
                    | "irrelevant"
                    | "restore"
                    | "draft"
                    | "delete"
            )
        {
            return fail("validation", "请选择有效的关注操作。");
        }
        let a = self.active_key()?;
        let mut x = self.focus_item(&a, s(&p["itemId"]))?;
        if x.is_null()
            || yes(&x["deleted"])
            || x["version"] != p["version"]
            || !self
                .focus_visible(&a)?
                .iter()
                .any(|r| r["chatId"] == x["chatId"])
        {
            return fail("conflict", "关注事项已变化，请重新核对。");
        }
        match action {
            "draft" => {
                let rule = self.focus_rule(&a, s(&x["chatId"]))?;
                self.focus_check(&rule)?;
                if rule["ruleId"] != x["ruleId"] {
                    return fail("permission", "请从本次关注的新动态起草。");
                }
                if yes(&x["ignored"]) {
                    return fail("permission", "请先恢复此事项。");
                }
                return Ok(x);
            }
            "delete" => return self.delete_focus_update(&a, &x),
            "seen" => x["seen"] = json!(true),
            "track" => {
                x["tracking"] = json!(!yes(&x["tracking"]));
                x["seen"] = json!(true)
            }
            "ignore" | "restore" => {
                x["ignored"] = json!(action == "ignore");
                x["seen"] = x["ignored"].clone();
                x["tracking"] = json!(false)
            }
            "useful" | "irrelevant" => {
                x["feedback"] = json!(action);
                if action == "irrelevant" {
                    x["seen"] = json!(true)
                }
            }
            _ => return fail("validation", "请选择有效的关注操作。"),
        }
        x["version"] = json!(n(&x["version"]) + 1);
        self.focus_save_item(&a, &x)?;
        Ok(x)
    }
}
