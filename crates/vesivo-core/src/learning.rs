//! Keep references only. Every display and inference rechecks the live owner,
//! grant, model, attribution, deletion markers and applicable time window.
use super::*;
use chrono::{DateTime, Datelike, Local, NaiveDateTime, TimeDelta, TimeZone};
use std::collections::{HashMap, HashSet};

mod batches;
mod communication;
pub(crate) mod conversation;
mod dedup;
mod events;
mod experience;
mod handling;
mod images;
mod knowledge;
pub use batches::LEARNING_BATCH_LIMIT;
pub use batches::plan_binding;
pub(crate) use dedup::learning_hint_origins;
pub use dedup::learning_hints;
pub(crate) use handling::project_handling;
pub(crate) use images::attach_image;
pub(crate) use knowledge::{edit_metadata, knowledge_prose, prose_digest, same_knowledge_text};
mod review;
pub(crate) use review::review_link;

pub const LEARNING_PROMPT: &str = concat!(
    include_str!("learning/principles.txt"),
    include_str!("learning/knowledge.txt"),
    include_str!("learning.txt")
);
pub(crate) const MEMORY_CATEGORIES: [&str; 2] = ["preference", "knowledge"];
// Both portions share one inference frame with the prompt and tool schema.
pub(crate) const SAMPLE_BYTES: usize = 16_000;
pub(crate) const HINT_BYTES: usize = 2_400;

pub(crate) fn memory_kind(category: &str) -> &'static str {
    if category == "preference" {
        "owner_preference"
    } else {
        "fact"
    }
}
pub fn valid_category(category: &str) -> bool {
    MEMORY_CATEGORIES.contains(&category)
}
fn valid_verification(value: &str) -> bool {
    matches!(value, "pending" | "executed" | "verified" | "invalidated")
}
fn valid_knowledge_type(value: &str) -> bool {
    matches!(
        value,
        "troubleshooting" | "rule" | "procedure" | "fact" | "decision" | "investigation"
    )
}

// Legacy notes have no verification field. They are still searchable, but
// an unrecognized state must never silently re-enable an invalidated note.
pub(crate) fn usable_knowledge(note: &V) -> bool {
    note.get("verification").is_none_or(|status| {
        note["category"] == "knowledge" && valid_verification(s(status)) && status != "invalidated"
    }) && note
        .get("knowledgeType")
        .is_none_or(|kind| note["category"] == "knowledge" && valid_knowledge_type(s(kind)))
}

pub(crate) fn project_knowledge(note: &V, out: &mut V) {
    if note["category"] == "knowledge" && usable_knowledge(note) {
        for key in ["knowledgeType", "verification"] {
            if let Some(value) = note.get(key) {
                out[key] = value.clone();
            }
        }
    }
}
/// Project an already scoped memory for the model. A shortened excerpt
/// keeps the category of the original row, without copying its provenance.
pub(crate) fn model_note(note: &V, text: &str) -> V {
    let mut out = json!({"category":note["category"],"text":text});
    project_knowledge(note, &mut out);
    project_handling(note, &mut out);
    out
}
// A legacy fact could carry a dormant global scope. Only a current owner
// action writes the additional approval marker, never the learning model.
pub(crate) fn can_use_global(m: &V) -> bool {
    m["category"] == "preference" && m["kind"] == "owner_preference"
        || m["category"] == "knowledge"
            && m["kind"] == "fact"
            && m["globalKnowledgeApproved"] == true
}
fn applicable_rows(mut memories: Vec<V>, chat: &str, at: i64) -> Vec<V> {
    memories.retain(|m| {
        valid_category(s(&m["category"]))
            && usable_knowledge(m)
            && m["trust"] == "owner"
            && !yes(&m["disabled"])
            && !yes(&m["pending"])
            && (m.get("expiresAtMs") == Some(&V::Null) || n(&m["expiresAtMs"]) > at)
            && if m["scope"] == "global" {
                can_use_global(m)
            } else {
                items(&m["allowedChatIds"]).iter().any(|v| v == chat)
            }
    });
    memories.sort_by_key(|m| {
        (
            if m["scope"] == "global" {
                2
            } else {
                usize::from(items(&m["allowedChatIds"]).len() > 1)
            },
            std::cmp::Reverse(n(&m["updatedAtMs"])),
        )
    });
    memories
}
pub(crate) fn applicable(memories: Vec<V>, chat: &str, at: i64) -> Vec<V> {
    let mut memories = applicable_rows(memories, chat, at);
    // Merged provenance may refer to other source chats. It is for the
    // owner's local review and deletion only, never model or tool context.
    for m in &mut memories {
        if let Some(source) = m["source"].as_object_mut() {
            source.remove("origins");
        }
    }
    memories
}
fn body(v: &V) -> &str {
    let t = s(v).trim();
    t.strip_suffix("（由 Vesivo 代回复）").unwrap_or(t).trim()
}
const CONTEXT_MS: i64 = 30 * 60_000;
fn context(m: &V, peer: &V, cfg: &V) -> bool {
    let dt = n(&m["createTimeMs"]) - n(&peer["createTimeMs"]);
    peer["source"] == "peer"
        && peer["sender"]["type"] == "user"
        && stable_id(&peer["sender"]["id"])
        && peer["sender"]["id"] != m["sender"]["id"]
        && topic::same(m, peer)
        && events::text(cfg, peer).is_some()
        && dt >= 0
        && if !s(&m["parentId"]).is_empty() {
            m["parentId"] == peer["messageId"]
        } else {
            dt <= CONTEXT_MS
                && (s(&m["rootId"]).is_empty()
                    || m["rootId"] == peer["rootId"]
                    || m["rootId"] == peer["messageId"])
                && (items(&m["mentionOpenIds"]).is_empty()
                    || items(&m["mentionOpenIds"]).contains(&peer["sender"]["id"]))
        }
}
// Without an explicit reply, separate requests in the same group can
// interleave. Never guess a recipient when multiple senders still fit.
fn manual_peer<'a>(m: &V, messages: &'a [V], since: i64, cfg: &V) -> Option<&'a V> {
    let mut candidates = messages
        .iter()
        .filter(|x| x["chatId"] == m["chatId"] && usable(x, since) && context(m, x, cfg));
    let mut latest = candidates.next()?;
    for x in candidates {
        if x["sender"]["id"] != latest["sender"]["id"] {
            return None;
        }
        if n(&x["createTimeMs"]) >= n(&latest["createTimeMs"]) {
            latest = x;
        }
    }
    Some(latest)
}
fn current(a: &V, m: &V, peer: &V) -> bool {
    let at = n(&m["createTimeMs"]);
    if a["toolName"] != "messages_reply"
        || !topic::same(m, &a["arguments"])
        || n(&a["createdAtMs"]) > at
        || n(&a["expiresAtMs"]) < at
    {
        return false;
    }
    let parent = if m["parentId"].is_null() {
        &peer["messageId"]
    } else {
        &m["parentId"]
    };
    if !s(&a["arguments"]["parentMessageId"]).is_empty() && !s(parent).is_empty() {
        return a["arguments"]["parentMessageId"] == *parent;
    }
    peer.is_null() || n(&a["createdAtMs"]) >= n(&peer["createTimeMs"])
}
fn usable(v: &V, since: i64) -> bool {
    n(&v["createTimeMs"]) >= since
        && !yes(&v["baseline"])
        && !yes(&v["bodyDeleted"])
        && !yes(&v["deleted"])
}
fn distinct(a: &V, b: &V) -> Vec<V> {
    let mut ids = Vec::new();
    for id in items(a).iter().chain(items(b)) {
        if !ids.contains(id) {
            ids.push(id.clone())
        }
    }
    ids.drain(..ids.len().saturating_sub(50));
    ids
}
fn clip(text: &str, max: usize) -> String {
    let mut left = max;
    text.chars()
        .take_while(|c| {
            if c.len_utf16() > left {
                return false;
            }
            left -= c.len_utf16();
            true
        })
        .collect()
}
// JavaScript Date setters select the earlier instant of a repeated wall time.
// For a skipped time, use the offset before the gap, preserving minutes even
// in zones whose daylight transition is not a whole hour.
fn civil(local: NaiveDateTime) -> Result<DateTime<Local>> {
    // Read both neighboring offsets by absolute time. Some zone backends
    // return only one candidate at the very start of a gap or fold.
    let utc = local.and_utc().timestamp_millis();
    let instant = |at| Local.timestamp_millis_opt(at).single();
    [-36, 0, 36]
        .into_iter()
        .filter_map(|h| instant(utc + h * 3_600_000))
        .filter_map(|t| instant(utc - i64::from(t.offset().local_minus_utc()) * 1000))
        .filter(|t| t.naive_local() >= local)
        .min_by_key(|t| (t.naive_local(), t.timestamp_millis()))
        .ok_or_else(|| safe_error("storage"))
}

pub(crate) fn slots(at: i64, hour: u32, dow: u32) -> Result<(i64, i64)> {
    if dow > 6 {
        return Err(safe_error("storage"));
    }
    let day = Local
        .timestamp_millis_opt(at)
        .single()
        .ok_or_else(|| safe_error("storage"))?
        .date_naive();
    let mut slot = civil(
        day.and_hms_opt(hour, 0, 0)
            .ok_or_else(|| safe_error("storage"))?,
    )?;
    // Date.setDate carries the normalized wall time forward. In Los Angeles
    // 02:00 on the spring transition normalizes to 03:00 before rolling back.
    if slot.timestamp_millis() > at {
        slot = civil(slot.naive_local() - TimeDelta::days(1))?;
    }
    let diff = (slot.weekday().num_days_from_sunday() + 7 - dow) % 7;
    let weekly = civil(slot.naive_local() - TimeDelta::days(diff.into()))?;
    Ok((slot.timestamp_millis(), weekly.timestamp_millis()))
}
fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<V> {
    Ok(
        json!({"id":r.get::<_,String>("sample_id")?,"chatId":r.get::<_,String>("chat_id")?,"grantId":r.get::<_,String>("grant_id")?,"source":r.get::<_,String>("source")?,"ref":r.get::<_,String>("ref")?,"related":r.get::<_,Option<String>>("related")?,"at":r.get::<_,i64>("created_ms")?}),
    )
}
impl Service {
    pub(crate) fn learning_init(&self) -> Result<()> {
        self.db.execute_batch("CREATE TABLE IF NOT EXISTS agent_samples(sample_id TEXT PRIMARY KEY,account_key TEXT NOT NULL,chat_id TEXT NOT NULL,source TEXT NOT NULL,ref TEXT NOT NULL,related TEXT,created_ms INTEGER NOT NULL,status TEXT NOT NULL,grant_id TEXT NOT NULL,UNIQUE(account_key,chat_id,source,ref));
          CREATE INDEX IF NOT EXISTS sample_queue ON agent_samples(account_key,status,created_ms);
          UPDATE agent_samples SET status='ready' WHERE source='manual' AND status='candidate';")?;
        Ok(())
    }
    pub(crate) fn learning_config(&self, a: &str) -> Result<V> {
        let mut cfg = merged(
            json!({"enabled":false,"scheduled":true,"hour":22,"weekDay":0,"since":0,"includeImages":false,"imagesSince":null,"modelFingerprint":null}),
            &self.aget(&format!("learning:{a}"), V::Null)?,
        );
        // Old clients scheduled both activities at the same hour. Preserve
        // both the opt-out and the hour until separate settings are saved.
        if cfg.get("weekly").is_none() {
            cfg["weekly"] = cfg["scheduled"].clone();
        }
        if cfg.get("weeklyHour").is_none() {
            cfg["weeklyHour"] = cfg["hour"].clone();
        }
        // An existing local-only weekly schedule never implied permission
        // to submit the library to a provider after a software update.
        if yes(&cfg["enabled"])
            && yes(&cfg["weekly"])
            && (!cfg["organizationModel"].is_string()
                || cfg["organizationModel"] != cfg["modelFingerprint"])
        {
            cfg["weeklyNeedsConfirmation"] = json!(true);
        }
        Ok(cfg)
    }
    pub(crate) fn learning_configure(&self, p: &V) -> Result<()> {
        if p.get("includeImages").is_some_and(|x| !x.is_boolean())
            || yes(&p["includeImages"]) && !yes(&p["enabled"])
        {
            return fail("validation", "请核对学习时读取图片的授权。");
        }
        if p.get("scheduled").is_some_and(|x| !x.is_boolean()) {
            return fail("validation", "请核对定期总结设置。");
        }
        if p.get("weekly").is_some_and(|x| !x.is_boolean())
            || p.get("weeklyHour")
                .is_some_and(|x| !matches!(x.as_u64(), Some(0..=23)))
        {
            return fail("validation", "请核对定期整理设置。");
        }
        if !p["enabled"].is_boolean()
            || !matches!(p["hour"].as_u64(), Some(0..=23))
            || !matches!(p["weekDay"].as_u64(), Some(0..=6))
            || p.get("modelFingerprint").is_none()
        {
            return fail("validation", "请核对学习周期。");
        }
        if yes(&p["enabled"])
            && (!self.verified_connection()
                || !model_ready(&self.model)
                || s(&self.model["fingerprint"]).is_empty()
                || self.model["fingerprint"] != p["modelFingerprint"])
        {
            return fail("permission", "请先核对账号和模型。");
        }
        if p["enabled"] == false && !p["modelFingerprint"].is_null() {
            return fail("validation", "停用无需模型。");
        }
        let a = self.active_key()?;
        let prev = self.learning_config(&a)?;
        let same = yes(&prev["enabled"])
            && yes(&p["enabled"])
            && prev["modelFingerprint"] == p["modelFingerprint"];
        // Text consent is independent. Switching pictures on cannot authorize
        // uploads of historical images or discard queued text observations.
        let images_since = yes(&p["includeImages"]).then(|| {
            if same && yes(&prev["includeImages"]) {
                prev["imagesSince"].as_i64().unwrap_or_else(|| self.now())
            } else {
                self.now()
            }
        });
        self.atomic(|| {
            if !same {
                self.db.execute(
                    "UPDATE agent_samples SET status='discarded' WHERE account_key=? AND status='ready'",
                    [&a],
                )?;
            }
            self.aset(
                &format!("learning:{a}"),
                &merged(
                    p.clone(),
                    &json!({"since":if same{n(&prev["since"])}else{self.now()},"generation":self.id(),
                        "imagesSince":images_since,
                        "organizationModel":(yes(&p["enabled"]) && yes(&p["weekly"])).then_some(&p["modelFingerprint"])}),
                ),
            )
        })
    }
    pub(crate) fn learning_active(&self, p: &V, at: i64) -> Result<bool> {
        let cfg = self.learning_config(s(&p["accountKey"]))?;
        Ok(yes(&cfg["enabled"])
            && at >= n(&cfg["since"])
            && yes(&p["modelConsent"])
            && p["modelFingerprint"] == cfg["modelFingerprint"]
            && yes(&p["enabled"])
            && !yes(&p["readBlocked"])
            && !yes(&p["revoked"])
            && deadline(p) > self.now())
    }
    fn sample(
        &self,
        p: &V,
        source: &str,
        reference: &str,
        at: i64,
        related: Option<&str>,
    ) -> Result<()> {
        let id = self.learning_sample_id(p, source, reference, at)?;
        self.db.execute(
            "INSERT OR IGNORE INTO agent_samples VALUES(?,?,?,?,?,?,?,'ready',?)",
            params![
                id,
                s(&p["accountKey"]),
                s(&p["chatId"]),
                source,
                reference,
                related,
                at,
                s(&p["readGrantId"])
            ],
        )?;
        Ok(())
    }
    pub(crate) fn learning_add(
        &self,
        p: &V,
        source: &str,
        reference: &str,
        at: i64,
        related: Option<&str>,
    ) -> Result<()> {
        if stable_id(&json!(reference)) && self.learning_active(p, at)? {
            self.sample(p, source, reference, at, related)?
        }
        Ok(())
    }
    pub(crate) fn learning_collect(
        &self,
        chat: &str,
        grant: &str,
        messages: &[V],
        fresh: &HashSet<String>,
    ) -> Result<()> {
        let a = self.active_key()?;
        let cfg = self.learning_config(&a)?;
        if !yes(&cfg["enabled"])
            || !self.verified_connection()
            || self.paused
            || self.sleeping
            || cfg["modelFingerprint"] != self.model["fingerprint"]
        {
            return Ok(());
        }
        let Some(g) = self
            .grants()?
            .into_iter()
            .find(|g| g["grantId"] == grant && self.learning_grant(g, chat))
        else {
            return Ok(());
        };
        if !self
            .chats()?
            .iter()
            .any(|c| c["chatId"] == chat && chat_ok(c))
        {
            return Ok(());
        }
        let p = self.policy(&a, chat)?;
        if !p.is_null()
            && (!policy_ok(&p, grant)
                || !yes(&p["inherited"]) && !self.learning_active(&p, self.now())?)
        {
            return Ok(());
        }
        let binding = json!({"accountKey":a,"chatId":chat,"readGrantId":grant});
        let owner = self.binding()?;
        for m in messages {
            let at = n(&m["createTimeMs"]);
            if fresh.contains(s(&m["messageId"]))
                && at >= n(&cfg["since"]).max(n(&g["earliestReadSec"]).saturating_mul(1000))
                && at <= self.now()
                && (!yes(&g["automatic"]) || at > n(&g["approvedAtMs"]))
            {
                self.manual_sample(&binding, m, messages, s(&owner["userOpenId"]))?;
            }
        }
        Ok(())
    }
    pub(crate) fn learning_manual(&self, p: &V, m: &V, messages: &[V], owner: &str) -> Result<()> {
        if self.learning_active(p, n(&m["createTimeMs"]))? {
            self.manual_sample(p, m, messages, owner)?
        }
        Ok(())
    }
    fn manual_sample(&self, p: &V, m: &V, messages: &[V], owner: &str) -> Result<()> {
        let a = s(&p["accountKey"]);
        let cfg = self.learning_config(a)?;
        let since = n(&cfg["since"]);
        if !stable_id(&m["messageId"])
            || m["chatId"] != p["chatId"]
            || !usable(m, since)
            || !manual_message(m, owner)
        {
            return Ok(());
        }
        let peer = manual_peer(m, messages, since, &cfg).unwrap_or(&V::Null);
        let actual = body(&m["text"]);
        if actual.is_empty()
            || self.approvals(a)?.iter().any(|x| {
                x["chatId"] == p["chatId"]
                    && n(&x["createdAtMs"]) >= since
                    && current(x, m, peer)
                    && [&x["draft"], &x["arguments"]["text"]]
                        .iter()
                        .any(|t| body(t) == actual)
            })
        {
            return Ok(());
        }
        self.sample(
            p,
            "manual",
            s(&m["messageId"]),
            n(&m["createTimeMs"]),
            peer["messageId"].as_str().or_else(|| {
                // A directly quoted request may be present only in the
                // scoped quote cache. Recheck it when assembling the sample.
                m["parentId"]
                    .as_str()
                    .filter(|id| id.starts_with("om_") && stable_id(&m["parentId"]))
            }),
        )
    }
    pub(crate) fn learning_propose(&self, arg: &V) -> Result<bool> {
        Ok(self.learning_proposal(arg)?.is_some())
    }
    pub(crate) fn forget_memory_content(&self, account: &str, note: &V) -> Result<()> {
        let original = digest(&json!({"chatId":note["chatId"],"text":note["text"]}));
        for hash in std::iter::once(original).chain(prose_digest(note)) {
            self.db.execute(
                "INSERT OR IGNORE INTO agent_memory_tombstones VALUES (?,?,?)",
                params![account, hash, self.now()],
            )?;
        }
        Ok(())
    }
    fn learning_proposal(&self, arg: &V) -> Result<Option<String>> {
        let a = s(&arg["accountKey"]);
        let c = s(&arg["chatId"]);
        let category = s(&arg["category"]);
        let value = s(&arg["text"]).trim();
        let refs = &arg["source"]["messageIds"];
        if value.is_empty() || !valid_category(category) || !refs.is_array() {
            return Ok(None);
        }
        let content = digest(&json!({"chatId":c,"text":value}));
        if self.db.exists("SELECT 1 FROM agent_memory_tombstones WHERE account_key=? AND content_digest=?",params![a,content])?||
           self.db.exists("SELECT 1 FROM agent_memory_source_tombstones WHERE account_key=? AND chat_id=? AND message_id IN (SELECT value FROM json_each(?))",params![a,c,refs.to_string()])?{return Ok(None)}
        // The owner may have rewritten both inputs when merging. A later
        // learning run must not re-propose either verbatim original. Existing
        // pending proposals still use their usual confirmation path.
        let saved = self.memories(a)?;
        if saved.iter().any(|m| {
            m["source"]["type"] == "merged"
                && items(&m["source"]["origins"])
                    .iter()
                    .any(|o| o["contentDigest"] == content || o["proseDigest"] == content)
        }) || dedup::saved_duplicate(saved, arg, self.now())
        {
            return Ok(None);
        }
        let mut note = self.proposals(a,Some(c))?.into_iter()
            .find(|m| dedup::pending_duplicate(m,arg))
            .unwrap_or_else(||{
                let mut new = json!({"memoryId":self.id(),"accountKey":a,"chatId":c,"category":category,"kind":memory_kind(category),"trust":"third_party","scope":"chat","pending":true,"text":value,"source":arg["source"],"allowedChatIds":[c],"createdAtMs":self.now(),"expiresAtMs":arg["expiresAtMs"]});
                project_knowledge(arg, &mut new);
                if let Some(link) = arg.get("relatedMemory") {
                    new["relatedMemory"] = link.clone();
                }
                new
            });
        // A selection is an exact citation. Never silently union it with
        // another chat excerpt or reinterpret its sources as learning samples.
        if (note["source"]["type"] == "conversation_summary"
            || arg["source"]["type"] == "conversation_summary")
            && (note["source"]["type"] != arg["source"]["type"]
                || note["source"]["messageIds"] != *refs)
        {
            return Ok(None);
        }
        // Do not mix ordinary preference citations with proof of repeated
        // personal handling, even when two suggestions have similar wording.
        if yes(&note["disabled"])
            || yes(&note["source"]["personalHandling"]) != yes(&arg["source"]["personalHandling"])
        {
            return Ok(None);
        }
        let ids = distinct(&note["source"]["messageIds"], refs);
        note["conflict"] = json!(yes(&arg["conflict"]) || yes(&note["conflict"]));
        note["observations"] = json!(ids.len().max(1));
        note["source"]["messageIds"] = json!(ids);
        experience::merge_feedback(&mut note["source"], &arg["source"]);
        events::merge_citations(&mut note["source"], &arg["source"]);
        note["updatedAtMs"] = json!(self.now());
        self.save_proposal(&note)?;
        Ok(Some(s(&note["memoryId"]).to_owned()))
    }
    pub(crate) fn learning_manage(&self, a: &str, p: &V) -> Result<()> {
        let action = s(&p["action"]);
        let id = s(&p["memoryId"]);
        let edit = p.get("text").is_some() || p.get("category").is_some();
        let scoped = p.get("scope").is_some() || p.get("allowedChatIds").is_some();
        if scoped
            && (action != "confirm"
                || p.get("scope").is_none()
                || p.get("allowedChatIds").is_none())
        {
            return fail("validation", "只能在确认记忆时指定完整应用范围。");
        }
        if !stable_id(&p["memoryId"])
            || !matches!(
                action,
                "confirm" | "dismiss" | "disable" | "enable" | "global" | "chat"
            )
        {
            return fail("validation", "记忆不可用。");
        }
        if edit
            && (action != "confirm"
                || !nonempty_text(&p["text"], 2000)
                || !valid_category(s(&p["category"])))
        {
            return fail("validation", "请核对记忆内容和类型。");
        }
        if matches!(action, "confirm" | "dismiss") {
            let mut m = self
                .proposals(a, None)?
                .into_iter()
                .find(|x| x["memoryId"] == id && !yes(&x["disabled"]))
                .ok_or_else(|| Error::new("conflict", "这条建议已处理。"))?;
            if action == "dismiss" || edit && m["text"] != s(&p["text"]).trim() {
                self.forget_memory_content(a, &m)?;
            }
            if action == "confirm" {
                if !m["expiresAtMs"].is_null() && n(&m["expiresAtMs"]) <= self.now() {
                    return fail("permission", "这条建议已过期。");
                }
                let before = m.clone();
                if edit {
                    m["text"] = json!(s(&p["text"]).trim());
                    m["category"] = p["category"].clone();
                    m["kind"] = json!(memory_kind(s(&p["category"])))
                }
                edit_metadata(&mut m, &before);
                if dedup::saved_duplicate(self.memories(a)?, &m, self.now()) {
                    return fail("conflict", "已有相同记忆。");
                }
                // An omitted choice must not change "save only" or restore
                // a source chat the proposal excluded. Proposals cannot grant
                // global access, and every selected chat must still be valid.
                let fallback;
                let choice = if scoped {
                    p
                } else {
                    let ids = m
                        .get("allowedChatIds")
                        .cloned()
                        .unwrap_or_else(|| json!([m["chatId"]]));
                    fallback = json!({"scope":"chat","allowedChatIds":ids});
                    &fallback
                };
                let scope = self.memory_scope(choice, s(&m["category"]), &V::Null)?;
                m.as_object_mut().unwrap().remove("globalKnowledgeApproved");
                if before["verification"] == "invalidated" {
                    m["disabled"] = json!(true);
                }
                let patch = json!({"trust":"owner","pending":false,"conflict":false,"updatedAtMs":self.now()});
                if let Some(source) = m["source"].as_object_mut() {
                    source.remove("feedback");
                    source.remove("citations");
                    if before["category"] != "preference"
                        || edit
                            && (p["category"] != "preference"
                                || s(&p["text"]).trim() != before["text"])
                    {
                        source.remove("personalHandling");
                    }
                }
                let link = m.as_object_mut().unwrap().remove("relatedMemory");
                let evidence_only = link.as_ref().is_some_and(|link| yes(&link["evidenceOnly"]));
                let saved = merged(merged(m, &patch), &scope);
                self.save_memory(&saved)?;
                let mut offered = false;
                if let Some(link) = link
                    && saved["category"] == "knowledge"
                    && saved["text"] == before["text"]
                    && saved["knowledgeType"] == before["knowledgeType"]
                    && saved["verification"] == before["verification"]
                    && let Some(old) = self.memories(a)?.iter().find(|row| {
                        row["memoryId"] == link["memoryId"] && digest(row) == link["hash"]
                    })
                {
                    offered = self.offer_memory_update(
                        old,
                        &saved,
                        s(&link["relation"]),
                        link["draft"].as_str(),
                    )?;
                }
                if evidence_only && !offered {
                    return fail("conflict", "请核对原知识、应用范围和未处理的整理建议。");
                }
            }
            return self.remove_proposal(a, id);
        }
        let mut m = self
            .memories(a)?
            .into_iter()
            .find(|x| x["memoryId"] == id && x["trust"] == "owner" && !yes(&x["pending"]))
            .ok_or_else(|| Error::new("permission", "请先逐条确认记忆。"))?;
        match action {
            "global" => {
                let category = s(&m["category"]);
                if !valid_category(category) || m["kind"] != memory_kind(category) {
                    return fail("validation", "请核对记忆类型。");
                }
                let scope = self.memory_scope(
                    &json!({"scope":"global","allowedChatIds":[]}),
                    category,
                    &m,
                )?;
                m = merged(m, &scope);
            }
            // The owner may have selected several chats or excluded the
            // original one. Returning from global must preserve that choice.
            "chat" => {
                m["scope"] = json!("chat");
                m.as_object_mut().unwrap().remove("globalKnowledgeApproved");
            }
            "enable" if m["verification"] == "invalidated" => {
                m["verification"] = json!("pending");
                m["disabled"] = json!(false);
            }
            _ => m["disabled"] = json!(action == "disable"),
        }
        m["updatedAtMs"] = json!(self.now());
        self.save_memory(&m)
    }
    fn learning_grant(&self, g: &V, c: &str) -> bool {
        g["decision"] == "allowed"
            && inbox::read_deadline(g) > self.now()
            && items(&g["chatIds"]).iter().any(|x| x == c)
    }
    fn learning_session(&self, cfg: &V) -> bool {
        self.verified_connection()
            && !self.paused
            && !self.maintenance
            && !self.sleeping
            && !self.stopping
            && yes(&cfg["enabled"])
            && cfg["modelFingerprint"] == self.model["fingerprint"]
    }
    fn manual_learning_policy(
        &self,
        account: &str,
        chat: &V,
        grant: &str,
    ) -> Result<Option<(V, bool)>> {
        let p = self.policy(account, s(&chat["chatId"]))?;
        let active = !p.is_null() && self.learning_active(&p, self.now())?;
        if !p.is_null()
            && (!policy_ok(&p, grant)
                || p["source"] != "owner_gui"
                || p["chatRevision"] != n(&chat["permissionRevision"])
                || !active && !yes(&p["inherited"]))
        {
            return Ok(None);
        }
        Ok(Some((p, active)))
    }
    pub(crate) fn learning_manual_scope(&self, c: &str, info: &V) -> Result<V> {
        if let Some(selection) = info.get("selection") {
            return self.conversation_scope(c, info, selection);
        }
        let a = self.active_key()?;
        let cfg = self.learning_config(&a)?;
        if !self.learning_session(&cfg)
            || cfg["generation"] != info["generation"]
            || cfg["modelFingerprint"] != info["modelFingerprint"]
        {
            return Ok(V::Null);
        }
        let Some(chat) = self.chats()?.into_iter().find(|x| {
            x["chatId"] == c
                && chat_ok(x)
                && (x["expiresAtMs"].is_null() || n(&x["expiresAtMs"]) > self.now())
        }) else {
            return Ok(V::Null);
        };
        if !self
            .grants()?
            .iter()
            .any(|g| g["grantId"] == info["grantId"] && self.learning_grant(g, c))
        {
            return Ok(V::Null);
        }
        let Some((p, active)) = self.manual_learning_policy(&a, &chat, s(&info["grantId"]))? else {
            return Ok(V::Null);
        };
        let rev = n(&chat["permissionRevision"]);
        let mut payload = json!({"account":a,"session":self.connection["sessionId"],"epoch":self.epoch,"chatId":c,"rev":rev,"active":active,"model":info["modelFingerprint"],"generation":info["generation"],"grant":info["grantId"],"samples":info["samples"]});
        if !p.is_null() {
            payload["policy"] = p["policyId"].clone();
            payload["version"] = p["version"].clone()
        }
        if let Some(evidence) = info.get("evidenceHash") {
            payload["evidenceHash"] = evidence.clone();
        }
        let binding = digest(&payload);
        Ok(if active {
            json!({"binding":binding})
        } else {
            json!({"binding":binding,"confirmation":binding})
        })
    }
    fn learning_groups(&self, a: &str, cfg: &V, slot: i64, manual: bool) -> Result<Vec<V>> {
        if !yes(&cfg["enabled"])
            || !self.verified_connection()
            || cfg["modelFingerprint"] != self.model["fingerprint"]
            || slot < n(&cfg["since"])
        {
            return Ok(vec![]);
        }
        let grants = self.grants()?;
        let mut groups: Vec<(String, String, Vec<V>)> = vec![];
        let mut q=self.db.prepare("SELECT * FROM agent_samples WHERE account_key=? AND created_ms<=? AND status='ready' ORDER BY created_ms,sample_id")?;
        for row in q.query_map(params![a, slot], row)? {
            let v = row?;
            let c = s(&v["chatId"]);
            let id = s(&v["grantId"]);
            let Some(g) = grants
                .iter()
                .find(|g| g["grantId"] == id && self.learning_grant(g, c))
            else {
                continue;
            };
            if n(&v["at"]) < n(&cfg["since"]).max(n(&g["earliestReadSec"]).saturating_mul(1000)) {
                continue;
            }
            if let Some((_, _, rows)) = groups
                .iter_mut()
                .find(|(chat, grant, _)| chat == c && grant == id)
            {
                rows.push(v)
            } else {
                groups.push((c.to_owned(), id.to_owned(), vec![v]))
            }
        }
        let mut eligible = vec![];
        for (c, id, rows) in groups {
            if manual {
                let info = json!({"generation":cfg["generation"],"modelFingerprint":cfg["modelFingerprint"],"grantId":id,"samples":rows.iter().map(|r|&r["id"]).collect::<Vec<_>>()});
                if self.learning_manual_scope(&c, &info)?.is_null() {
                    continue;
                }
            } else {
                let p = self.policy(a, &c)?;
                if p["readGrantId"] != id || !self.learning_active(&p, self.now())? {
                    continue;
                }
            }
            let samples = self.sample_items(&c, cfg, &rows, slot)?;
            // Keep stable first-seen order, but never put two independent
            // discussions in the same scheduled or manual inference.
            let mut scopes = HashMap::new();
            for sample in samples {
                let index = *scopes
                    .entry(s(&sample["threadId"]).to_owned())
                    .or_insert_with(|| {
                        eligible.push(json!({"chatId":c,"grantId":id,"items":[]}));
                        eligible.len() - 1
                    });
                eligible[index]["items"]
                    .as_array_mut()
                    .unwrap()
                    .push(sample);
            }
        }
        Ok(eligible)
    }
    fn plan_groups(
        &self,
        a: &str,
        cfg: &V,
        slot: i64,
        manual: bool,
        groups: &[V],
    ) -> Result<(Vec<V>, usize)> {
        let mut plan = vec![];
        let mut deferred_images = 0;
        let grants = self.grants()?;
        for g in groups {
            let c = s(&g["chatId"]);
            let cap = grants
                .iter()
                .find(|grant| grant["grantId"] == g["grantId"])
                .and_then(|grant| grant["maxRequestsPerWindow"].as_u64())
                .unwrap_or(1) as usize;
            let rows = items(&g["items"]);
            let batches = batches::batches(rows, cap);
            deferred_images += rows.len() - batches.iter().map(|part| part.len()).sum::<usize>();
            for part in batches {
                let samples: Vec<_> = part.iter().map(|i| &i["id"]).collect();
                let mut info = json!({"manual":manual,"generation":cfg["generation"],"modelFingerprint":cfg["modelFingerprint"],"grantId":g["grantId"],"slot":slot,"samples":samples,
                    "evidenceHash":digest(&json!(part))});
                if let Some(hash) = images::plan_hash(part) {
                    info["imagePlanHash"] = json!(hash);
                }
                if manual {
                    let scope = self.learning_manual_scope(c, &info)?;
                    if !scope.is_null() {
                        plan.push(merged(json!({"chatId":c,"learning":info}), &scope));
                    }
                } else {
                    let key = format!(
                        "learning:{}",
                        digest(&json!({"chatId":c,"slot":slot,"first":samples[0]}))
                    );
                    if !self.db.exists("SELECT 1 FROM agent_tasks WHERE account_key=? AND chat_id=? AND business_key=?",params![a,c,key])? {
                        return Ok((vec![json!({"chatId":c,"key":key,"learning":info})], deferred_images));
                    }
                    // A failed scheduled head waits until the next civil slot.
                    break;
                }
            }
        }
        Ok((plan, deferred_images))
    }
    pub(crate) fn learning_next(&mut self, manual: bool) -> Result<V> {
        Ok(self
            .learning_plan(manual)?
            .into_iter()
            .next()
            .unwrap_or_default())
    }
    pub(crate) fn learning_plan(&mut self, manual: bool) -> Result<Vec<V>> {
        let a = self.active_key()?;
        let cfg = self.learning_config(&a)?;
        if !yes(&cfg["enabled"]) || cfg["modelFingerprint"] != self.model["fingerprint"] {
            return Ok(vec![]);
        }
        let now = self.now();
        let weekday = n(&cfg["weekDay"]) as u32;
        if !manual && yes(&cfg["weekly"]) && !yes(&cfg["weeklyNeedsConfirmation"]) {
            let (_, week) = slots(now, n(&cfg["weeklyHour"]) as u32, weekday)?;
            self.start_weekly_organization(&a, &cfg, week)?;
        }
        let slot = if manual {
            now
        } else if yes(&cfg["scheduled"]) {
            slots(now, n(&cfg["hour"]) as u32, weekday)?.0
        } else {
            return Ok(vec![]);
        };
        if slot < n(&cfg["since"]) {
            return Ok(vec![]);
        }
        let (plan, _) = self.plan_groups(
            &a,
            &cfg,
            slot,
            manual,
            &self.learning_groups(&a, &cfg, slot, manual)?,
        )?;
        Ok(plan)
    }
    #[cfg(test)]
    pub(crate) fn learning_view(&self) -> Result<V> {
        self.learning_preview(true).map(|(view, _)| view)
    }
    pub(crate) fn learning_preview(&self, include_plan: bool) -> Result<(V, Option<String>)> {
        let a = self.active_key()?;
        let mut cfg = self.learning_config(&a)?;
        let groups = self.learning_groups(&a, &cfg, self.now(), true)?;
        let mut messages = 0;
        let mut outcomes = 0;
        for item in groups.iter().flat_map(|g| items(&g["items"])) {
            if item["source"] == "outcome" {
                outcomes += 1
            } else {
                messages += 1
            }
        }
        let mut binding = None;
        if !a.is_empty() {
            cfg["last"] = self.aget(&format!("summary:{a}"), V::Null)?;
        }
        if include_plan && !a.is_empty() {
            let (plan, deferred_images) = self.plan_groups(&a, &cfg, self.now(), true, &groups)?;
            if deferred_images > 0 {
                cfg["deferredImageSamples"] = json!(deferred_images);
            }
            binding = plan_binding(&plan);
            let mut chats = vec![];
            let mut total = 0;
            let mut descriptors = vec![];
            for batch in &plan {
                let info = &batch["learning"];
                let count = items(&info["samples"]).len();
                total += count;
                let chat = s(&batch["chatId"]);
                if !chats.contains(&chat) {
                    chats.push(chat);
                }
                descriptors.push(json!({"chatId":batch["chatId"],"grantId":info["grantId"],"count":count,
                    "samplesSha256":digest(&info["samples"]),"binding":batch["binding"],"confirmation":batch.get("confirmation").is_some()}));
                if let Some(hash) = info.get("imagePlanHash") {
                    descriptors.last_mut().unwrap()["imagePlanHash"] = hash.clone();
                }
            }
            cfg["manualPlan"] = json!(descriptors);
            cfg["manualCount"] = json!(total);
            if chats.len() == 1 {
                cfg["manualChatId"] = json!(chats[0]);
            }
            cfg["manualChatIds"] = json!(chats);
            if plan.iter().any(|b| b.get("confirmation").is_some()) {
                cfg["confirmation"] = json!(binding);
            }
        }
        Ok((
            merged(
                cfg,
                &json!({"messages":messages,"outcomes":outcomes,"ready":messages+outcomes}),
            ),
            binding,
        ))
    }
    pub(crate) fn learning_sample_page(&self, offset: usize, limit: usize) -> Result<V> {
        let a = self.active_key()?;
        let mut entries = vec![];
        for g in self.learning_groups(&a, &self.learning_config(&a)?, self.now(), true)? {
            for item in items(&g["items"]) {
                let v = &item["sample"];
                let text = ["actual", "outcome", "task"]
                    .iter()
                    .find_map(|k| v.get(k).filter(|x| !x.is_null()));
                entries.push(json!({"sampleId":item["id"],"chatId":g["chatId"],"at":item["at"],"source":item["source"],"text":text}));
            }
        }
        entries.sort_by(|x, y| {
            n(&x["at"])
                .cmp(&n(&y["at"]))
                .then_with(|| s(&x["sampleId"]).cmp(s(&y["sampleId"])))
        });
        Ok(
            json!({"samples":entries.iter().skip(offset).take(limit).collect::<Vec<_>>(),"total":entries.len()}),
        )
    }
    pub(crate) fn learning_examples(&self, job: &V, p: &V) -> Result<V> {
        let a = s(&job["accountKey"]);
        let c = s(&job["chatId"]);
        let info = &job["learning"];
        let cfg = self.learning_config(a)?;
        let active = if yes(&info["manual"]) {
            !self.learning_manual_scope(c, info)?.is_null()
        } else {
            self.learning_active(p, self.now())?
        };
        if self.active_key()? != a
            || !active
            || cfg["generation"] != info["generation"]
            || p["readGrantId"] != info["grantId"]
            || info["modelFingerprint"] != self.model["fingerprint"]
        {
            return fail("permission", "学习范围已变更。");
        }
        let rows=self.db.prepare("SELECT s.* FROM json_each(?) ids JOIN agent_samples s ON s.sample_id=ids.value WHERE s.account_key=? AND s.chat_id=? AND s.status='ready' AND s.grant_id=? AND s.created_ms>=? ORDER BY ids.key")?
            .query_map(params![info["samples"].to_string(),a,c,s(&p["readGrantId"]),n(&cfg["since"])],row)?.collect::<rusqlite::Result<Vec<_>>>()?;
        let examples = V::Array(self.sample_items(c, &cfg, &rows, n(&info["slot"]))?);
        if items(&examples)
            .windows(2)
            .any(|pair| !topic::same(&pair[0], &pair[1]))
        {
            return fail("conflict", "待学习的样本分属不同话题，请重新核对。");
        }
        if !items(&examples).is_empty()
            && info
                .get("evidenceHash")
                .is_some_and(|hash| *hash != digest(&examples))
        {
            return fail("conflict", "原回复或相关反馈已变化，请重新核对学习范围。");
        }
        Ok(examples)
    }
    // An unconfirmed send can arrive through polling before the platform
    // receipt is bound. Use the same attribution boundary for learning,
    // owner handoff and task extraction. An exact receipt wins over text.
    pub(crate) fn possible_reply_echoes<'a>(
        &self,
        account: &str,
        chat: &str,
        messages: impl Iterator<Item = &'a V>,
    ) -> Result<HashSet<String>> {
        let manual: Vec<_> = messages
            .filter(|m| m["source"] == "self_unattributed")
            .collect();
        if manual.is_empty() {
            return Ok(HashSet::new());
        }
        let refs: Vec<_> = manual.iter().map(|m| &m["messageId"]).collect();
        let sends = self
            .db
            .prepare(
                "SELECT created_ms,json_extract(arguments_json,'$.text'),
             coalesce(json_extract(result_json,'$.data.platformMessageId'),
                      json_extract(result_json,'$.evidence.platformMessageId'),
                      json_extract(result_json,'$.platformMessageId')) AS messageId,
             json_extract(arguments_json,'$.threadId')
             FROM agent_operations WHERE account_key=? AND chat_id=? AND tool_name='messages_reply'
             AND (status IN ('executing','unknown','accepted')
             OR (status='verified' AND messageId IN (SELECT value FROM json_each(?))))",
            )?
            .query_map(params![account, chat, json!(refs).to_string()], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, Option<String>>(3)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut echoes = HashSet::new();
        for m in manual {
            let id = s(&m["messageId"]);
            if sends
                .iter()
                .any(|(at, text, receipt, thread)| match receipt {
                    Some(mid) if !mid.is_empty() => mid == id,
                    _ => {
                        // An unknown send can suppress attribution by matching
                        // text only in the conversation it was dispatched to.
                        thread.as_deref() == topic::id(m)
                            && *at <= m["firstSeenMs"].as_i64().unwrap_or(n(&m["createTimeMs"]))
                            && text
                                .as_ref()
                                .is_none_or(|t| t.is_empty() || body(&json!(t)) == body(&m["text"]))
                    }
                })
            {
                echoes.insert(id.to_owned());
            }
        }
        Ok(echoes)
    }
    fn sample_items(&self, c: &str, cfg: &V, rows: &[V], through: i64) -> Result<Vec<V>> {
        let Some(first) = rows.first() else {
            return Ok(vec![]);
        };
        let Some(grant) = self
            .grants()?
            .into_iter()
            .find(|g| g["grantId"] == first["grantId"] && self.learning_grant(g, c))
        else {
            return Ok(vec![]);
        };
        let Some(chat) = self
            .chats()?
            .into_iter()
            .find(|chat| chat["chatId"] == c && chat_ok(chat))
        else {
            return Ok(vec![]);
        };
        self.checked_samples(&chat, &grant, cfg, rows, through, None)
    }
    // Local salutation review uses the same live grants, owner, send receipts
    // and deletion checks. It exits before building any model examples.
    fn checked_samples(
        &self,
        chat: &V,
        grant: &V,
        cfg: &V,
        rows: &[V],
        through: i64,
        recipient: Option<&communication::Recipient<'_>>,
    ) -> Result<Vec<V>> {
        let a = self.active_key()?;
        let c = s(&chat["chatId"]);
        let Ok(start) = self.local_read_start_ms(chat, grant) else {
            return Ok(vec![]);
        };
        let since = n(&cfg["since"]).max(start);
        let binding = self.binding()?;
        let mut refs: Vec<_> = rows
            .iter()
            .filter(|r| r["source"] == "manual")
            .flat_map(|r| [&r["ref"], &r["related"]])
            .filter(|r| !r.is_null())
            .cloned()
            .collect();
        let mut results = HashMap::new();
        for r in rows.iter().filter(|r| r["source"] == "outcome") {
            let id = s(&r["ref"]);
            let task = self.agent_task(id)?;
            if task["accountKey"] == a
                && task["chatId"] == c
                && task["status"] == "completed"
                && !yes(&task["bodyDeleted"])
                && n(&task["createdAtMs"]) >= n(&cfg["since"])
            {
                refs.extend(events::task_refs(&task).cloned());
                results.insert(id, task);
            }
        }
        let mut edits = HashMap::new();
        for r in rows.iter().filter(|r| r["source"] == "edit") {
            let reference = s(&r["ref"]);
            let op = self.agent_operation(reference)?;
            if let Some(sent) = review::verified_reply(&op, &a, c) {
                refs.push(sent.id.clone());
                edits.insert(reference, (op, sent));
            }
        }
        let mut known = HashMap::new();
        let mut unavailable = HashSet::new();
        if !refs.is_empty() {
            let mut local = self.list_messages(c, Some(&json!(refs)))?;
            let owner_ids = json!(
                rows.iter()
                    .filter(|r| r["source"] == "manual")
                    .map(|r| &r["ref"])
                    .collect::<Vec<_>>()
            );
            self.include_cached_quotes(c, &mut local, &owner_ids)?;
            for m in local {
                if m["chatId"] == c
                    && usable(&m, since)
                    && n(&m["createTimeMs"]) <= through
                    && n(&m["firstSeenMs"]) <= through
                {
                    known.insert(s(&m["messageId"]).to_owned(), m);
                } else if !usable(&m, since) {
                    unavailable.insert(s(&m["messageId"]).to_owned());
                }
            }
        }
        if recipient.is_none() {
            self.learning_parents(c, &mut known, since, through)?;
        }
        let echoes = self.possible_reply_echoes(&a, c, known.values())?;
        let mut approvals = match recipient {
            Some(r) => r.approvals.to_vec(),
            None => self.approvals(&a)?,
        };
        approvals.retain(|x| x["chatId"] == c && n(&x["createdAtMs"]) >= since);
        let mut result = vec![];
        let mut turns = Vec::new();
        let mut group_peers = None;
        for r in rows {
            let start = if r["source"] == "outcome" {
                n(&cfg["since"])
            } else {
                since
            };
            if r["grantId"] != grant["grantId"] || !(start..=through).contains(&n(&r["at"])) {
                continue;
            }
            let reference = s(&r["ref"]);
            let thread;
            let mut request_id = V::Null;
            let sample = match s(&r["source"]) {
                "manual" => {
                    let Some(m) = known
                        .get(reference)
                        .filter(|m| manual_message(m, s(&binding["userOpenId"])))
                    else {
                        continue;
                    };
                    thread = m["threadId"].clone();
                    let actual = body(&m["text"]);
                    if actual.is_empty() || echoes.contains(reference) {
                        continue;
                    }
                    let mut peer = known.get(s(&r["related"])).filter(|x| context(m, x, cfg));
                    if let Some(target) = recipient {
                        result.extend(target.manual(r, m, peer, &approvals));
                        continue;
                    }
                    let mut sample = json!({"actual":experience::sample_text(actual,400)});
                    // Older queues chose the last speaker. Delayed messages
                    // can also change attribution. Recheck the same window
                    // once per group batch and never substitute a new source.
                    if peer.is_some() && chat["chatType"] == "group" && s(&m["parentId"]).is_empty()
                    {
                        let peers = match group_peers {
                            Some(ref peers) => peers,
                            None => {
                                let mut peers = self.list_messages(c, None)?;
                                peers.retain(|p| {
                                    p["source"] == "peer"
                                        && usable(p, since)
                                        && n(&p["createTimeMs"]) <= through
                                        && n(&p["firstSeenMs"]) <= through
                                });
                                peers.sort_by_key(|p| n(&p["createTimeMs"]));
                                group_peers.insert(peers)
                            }
                        };
                        let at = n(&m["createTimeMs"]);
                        let first =
                            peers.partition_point(|p| n(&p["createTimeMs"]) < at - CONTEXT_MS);
                        let end = peers.partition_point(|p| n(&p["createTimeMs"]) <= at);
                        peer = manual_peer(m, &peers[first..end], since, cfg)
                            .filter(|p| p["messageId"] == r["related"]);
                    }
                    if let Some(peer) = peer {
                        sample["incoming"] = json!(experience::sample_text(
                            events::text(cfg, peer).unwrap(),
                            300
                        ));
                        turns.push(experience::Turn::new(
                            result.len(),
                            &m["messageId"],
                            &peer["messageId"],
                            n(&m["createTimeMs"]),
                        ));
                        if let Some(x) = approvals
                            .iter()
                            .rev()
                            .find(|x| current(x, m, peer) && x["incoming"] == peer["text"])
                            && x["arguments"]["text"].is_string()
                        {
                            sample["draft"] =
                                json!(experience::sample_text(body(&x["arguments"]["text"]), 300))
                        }
                    } else {
                        sample["preferenceOnly"] = json!(true)
                    }
                    sample
                }
                "edit" => {
                    let Some((op, sent)) = edits.get(reference) else {
                        continue;
                    };
                    thread = op["arguments"]["threadId"].clone();
                    let Some(x) = approvals.iter().find(|x| x["approvalId"] == r["related"]) else {
                        continue;
                    };
                    if op["taskId"] != x["taskId"]
                        || op["digest"] != x["digest"]
                        || s(&x["draft"]).is_empty()
                        || unavailable.contains(s(&sent.id))
                        || known.get(s(&sent.id)).is_some_and(|m| {
                            m["sender"]["id"] != binding["userOpenId"]
                                || !topic::same(m, &op["arguments"])
                                || m["sender"]["type"] != "user"
                                || body(&m["text"]) != sent.text
                        })
                    {
                        continue;
                    }
                    let peer = if x["incoming"].is_string() {
                        let Some(peer) = self.learning_reply_target(op, x)?.filter(|m| {
                            usable(m, since)
                                && n(&m["createTimeMs"]) <= sent.at
                                && n(&m["firstSeenMs"]) <= through
                        }) else {
                            continue;
                        };
                        Some(peer)
                    } else {
                        None
                    };
                    if let Some(target) = recipient {
                        result.extend(target.edited(r, sent, peer.as_ref(), x));
                        continue;
                    }
                    let mut sample = json!({"actual":experience::sample_text(&sent.text,400),"draft":experience::sample_text(body(&x["draft"]),300)});
                    if let Some(peer) = peer
                        && let Some(text) = events::text(cfg, &peer)
                    {
                        request_id = peer["messageId"].clone();
                        sample["incoming"] = json!(experience::sample_text(text, 300));
                        turns.push(experience::Turn::new(
                            result.len(),
                            &sent.id,
                            &peer["messageId"],
                            sent.at,
                        ));
                        known.insert(s(&peer["messageId"]).to_owned(), peer);
                    }
                    if sample.get("incoming").is_none() {
                        sample["preferenceOnly"] = json!(true);
                    }
                    sample
                }
                "outcome" => {
                    let Some(t) = results.get(reference) else {
                        continue;
                    };
                    thread = t["threadId"].clone();
                    let mut sample = json!({"task":experience::sample_text(s(&t["title"]),240)});
                    // A stored excerpt cannot substitute for a removed or
                    // out-of-scope message. Re-read linked conversations below.
                    if events::task_refs(t).next().is_none()
                        && let Some(progress) = t["lastProgress"].as_str()
                    {
                        sample["progress"] = json!(experience::sample_text(progress, 320))
                    }
                    if let Some(summary) = t["result"]["summary"].as_str()
                        && t["result"]["evidence"]["confirmedBy"] != "owner_gui"
                        && !knowledge::empty_action(summary)
                        && items(&t["result"]["evidence"]["messageIds"])
                            .iter()
                            .all(|id| {
                                events::task_refs(t).any(|source| source == id)
                                    && known.get(s(id)).is_some_and(|m| {
                                        topic::same(m, t)
                                            && events::Context {
                                                cfg,
                                                known: &known,
                                                echoes: &echoes,
                                                owner: s(&binding["userOpenId"]),
                                            }
                                            .usable(m)
                                            && n(&m["createTimeMs"]) <= n(&r["at"])
                                    })
                            })
                    {
                        sample["outcome"] = json!(experience::sample_text(summary, 300))
                    }
                    sample
                }
                _ => continue,
            };
            let mut row = json!({"id":r["id"],"ref":reference,"at":r["at"],"source":r["source"],"sample":sample});
            if !thread.is_null() {
                row["threadId"] = thread;
            }
            if !request_id.is_null() {
                row["requestId"] = request_id;
            }
            let context = events::Context {
                cfg,
                known: &known,
                echoes: &echoes,
                owner: s(&binding["userOpenId"]),
            };
            context.gather(
                &mut row,
                &r["related"],
                results.get(reference).unwrap_or(&V::Null),
            );
            if !knowledge::supports_learning(&row["sample"]) {
                continue;
            }
            if row["paired"].is_string() {
                turns.push(experience::Turn::new(
                    result.len(),
                    &r["ref"],
                    &row["paired"],
                    n(&r["at"]),
                ));
            }
            result.push(row);
        }
        if recipient.is_some() {
            return Ok(result);
        }
        let context = events::Context {
            cfg,
            known: &known,
            echoes: &echoes,
            owner: s(&binding["userOpenId"]),
        };
        self.attach_feedback(c, &mut result, &turns, &context, since, through)?;
        Ok(result)
    }
    #[cfg(test)]
    pub(crate) fn learning_prompt(&self, job: &V, v: &V) -> Result<V> {
        self.learning_request(job, v).map(|(messages, _)| messages)
    }
    pub(crate) fn learning_request(&self, job: &V, v: &V) -> Result<(V, Vec<(V, V)>)> {
        let mut samples: Vec<_> = items(v)
            .iter()
            .enumerate()
            .map(|(index, x)| {
                let mut sample = x["sample"].clone();
                sample["index"] = json!(index);
                sample
            })
            .collect();
        images::link_rows(&mut samples, items(v))?;
        let hints = learning_hint_origins(
            &self.memories(s(&job["accountKey"]))?,
            s(&job["chatId"]),
            self.now(),
        );
        let existing: Vec<_> = hints.iter().map(|(hint, _)| hint).collect();
        let data = if existing.is_empty() {
            serde_json::to_string(&samples)?
        } else {
            json!({"samples":samples,"existing":existing}).to_string()
        };
        Ok((
            json!([{"role":"system","content":LEARNING_PROMPT},{"role":"user","content":data}]),
            hints,
        ))
    }
    pub(crate) fn learning_finish(
        &self,
        job: &V,
        examples: &V,
        message: &V,
        hints: &[(V, V)],
    ) -> Result<()> {
        let count = items(examples).len();
        let invalid = |why: &str| {
            Error::new(
                "protocol",
                format!("{why}本批 {count} 条样本已保留，可重新学习。"),
            )
        };
        if message["role"] != "assistant"
            || message
                .get("toolCalls")
                .is_some_and(|v| !v.is_array() || !items(v).is_empty())
        {
            return Err(invalid("模型未按要求直接返回总结。"));
        }
        let content = s(&message["content"]).trim();
        if content.is_empty() {
            return Err(invalid("模型返回的总结为空。"));
        }
        if !nonempty_text(&message["content"], 16_000) {
            return Err(invalid("总结过长或含有无效字符。"));
        }
        // Accept a single JSON code block, never an object extracted from
        // explanatory text, multiple blocks, or an incomplete response.
        let body = content
            .split_once('\n')
            .filter(|(line, _)| matches!(line.trim_end(), "```" | "```json" | "```JSON"))
            .and_then(|(_, rest)| rest.strip_suffix("\n```"))
            .unwrap_or(content);
        let answer = parse(body).map_err(|_| invalid("模型返回的总结无法解析为 JSON。"))?;
        let notes = answer["notes"]
            .as_array()
            .ok_or_else(|| invalid("模型未返回约定的记忆列表。"))?;
        if notes.len() > 6 {
            return Err(invalid("模型返回的记忆建议超过 6 条。"));
        }
        let a = s(&job["accountKey"]);
        let now = self.now();
        self.atomic(|| {
            for note in notes {
                let category = s(&note["category"]);
                let indices = items(&note["indices"]);
                if !valid_category(category) {
                    return Err(invalid("记忆建议的分类无效。"));
                }
                let handling = category == "preference" && note.get("handlingProof").is_some();
                if handling && !handling::supported(note, items(examples), false) {
                    continue;
                }
                if indices.is_empty() {
                    return Err(invalid("记忆建议缺少来源样本。"));
                }
                if !note["conflict"].is_boolean() {
                    return Err(invalid("记忆建议缺少有效的冲突标记。"));
                }
                let mut refs = vec![];
                let mut feedback = V::Null;
                let mut citations = Vec::new();
                let mut sources = Vec::new();
                let mut used_indices = HashSet::new();
                let mut outcome = false;
                let mut skip = false;
                for index in indices {
                    if !used_indices.insert(index.as_u64()) {
                        return Err(invalid("记忆建议不能重复引用同一编号。"));
                    }
                    let item = index
                        .as_u64()
                        .and_then(|x| items(examples).get(x as usize))
                        .ok_or_else(|| invalid("记忆建议引用的编号与本批样本不符。"))?;
                    // A task outcome can support knowledge but has no owner
                    // reply. A context-free reply can support only preferences.
                    let sample = &item["sample"];
                    sources.push(sample);
                    citations.push(events::citation(item,n(&job["learning"]["slot"])));
                    skip |= if category == "preference" {
                        s(&sample["actual"]).trim().is_empty()
                    } else {
                        yes(&sample["preferenceOnly"])
                    };
                    outcome |= item["source"]=="outcome" && !knowledge::empty_action(s(&sample["outcome"]));
                    if !items(&item["feedbackSources"]).is_empty() && n(&item["at"])>=n(&feedback["at"]) {
                        feedback=json!({"ref":item["ref"], "rows":item["feedbackSources"],"at":item["at"],"through":job["learning"]["slot"]});
                    }
                    if !refs.contains(&item["ref"]) {
                        refs.push(item["ref"].clone())
                    }
                }
                let body = if note.get("knowledgeType").is_some() {
                    knowledge::draft(note,&sources,true)
                } else {
                    // Old response formats never assert verification metadata.
                    let allowed = note.as_object().is_some_and(|fields| fields.keys().all(|k|
                        matches!(k.as_str(),"category"|"case"|"text"|"indices"|"conflict")
                            || handling && k == "handlingProof"));
                    if !allowed {return Err(invalid("记忆建议包含未知字段。"));}
                    experience::note_text(note,outcome || feedback.is_object())
                        .filter(|text| nonempty_text(text,500))
                        .map(|text|json!({"text":text}))
                }.ok_or_else(||invalid("记忆建议的内容为空、过长或格式无效。"))?;
                if !skip && knowledge::useful(note,&body) && sources.iter().any(|sample|knowledge::supports_learning(sample)) {
                    let mut source = json!({"type":"scheduled","messageIds":refs,"citations":citations});
                    if handling {source["personalHandling"]=json!(true);}
                    if category=="knowledge" && feedback.is_object() {source["feedback"]=feedback;}
                    let mut proposal=merged(json!({"accountKey":a,"chatId":job["chatId"],"category":category,"conflict":note["conflict"],"source":source}), &body);
                    if let Some(mut link)=knowledge::related(note,hints,s(&job["chatId"])) {
                        if hints.iter().any(|(_,old)|old["memoryId"]==link["memoryId"] && same_knowledge_text(old,&proposal)) {
                            link["evidenceOnly"]=json!(true);
                        }
                        proposal["relatedMemory"]=link;
                    }
                    self.learning_propose(&proposal)?;
                }
            }
            for x in items(examples) {
                self.db.execute(
                    "UPDATE agent_samples SET status='processed' WHERE account_key=? AND sample_id=?",
                    params![a, s(&x["id"])],
                )?;
            }
            self.save_task(&merged(
                job.clone(),
                &json!({"status":"completed","updatedAtMs":now}),
            ))?;
            self.aset(
                &format!("summary:{a}"),
                &json!({"at":now,"count":n(&job["learning"]["processed"])+items(examples).len() as i64}),
            )
        })
    }
}
fn policy_ok(p: &V, grant: &str) -> bool {
    yes(&p["enabled"])
        && !yes(&p["revoked"])
        && !yes(&p["readBlocked"])
        && yes(&p["modelConsent"])
        && p["readGrantId"] == grant
}
fn chat_ok(c: &V) -> bool {
    yes(&c["selected"])
        && yes(&c["selectable"])
        && !yes(&c["paused"])
        && c["decision"] == "allowed"
        && c["readMode"] != "off"
}
fn manual_message(m: &V, owner: &str) -> bool {
    !owner.is_empty()
        && m["source"] == "self_unattributed"
        && m["sender"]["id"] == owner
        && m["sender"]["type"] == "user"
        && m["msgType"] == "text"
        && nonempty_text(&m["text"], 4000)
}
