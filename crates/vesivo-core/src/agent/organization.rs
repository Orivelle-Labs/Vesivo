//! Model drafts stay separate from the confirmed records they reference.
//! A decision binds two complete, current rows. A list position or a memory ID
//! alone is never sufficient authorization to merge, disable or restore a row.
use super::*;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

mod jobs;
mod model;
pub use model::{
    MEMORY_ORGANIZATION_PROMPT, memory_organization_input, memory_organization_weekly_slot,
};

#[derive(Default)]
pub(super) struct State {
    pub(super) status: V,
    pub(super) request: V,
    run: Option<jobs::Run>,
}
impl State {
    pub(super) fn running(&self) -> bool {
        self.run.is_some()
    }
}

const STALE: &str = "这组记忆已变化，请重新核对。";
const EXPIRED: &str = "记忆已变化，无法撤销。";

pub fn valid_memory_resolution(p: &V) -> bool {
    if p["action"] == "undo" {
        return fields(p, &["action", "changeId"], &[]).is_ok() && stable_id(&p["changeId"]);
    }
    let group = s(&p["groupId"]);
    if group.len() != 64 || !group.bytes().all(|c| c.is_ascii_hexdigit()) {
        return false;
    }
    match s(&p["action"]) {
        "merge" => fields(p, &["action", "groupId", "text"], &[]).is_ok() && text(&p["text"], 2000),
        "choose" => {
            fields(p, &["action", "groupId", "memoryId"], &[]).is_ok() && stable_id(&p["memoryId"])
        }
        "keep" => fields(p, &["action", "groupId"], &[]).is_ok(),
        _ => false,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Duplicate,
    Complement,
    Conflict,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Group {
    group_id: String,
    kind: Kind,
    memory_ids: [String; 2],
    // Empty for legacy local results and "keep both" receipts.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    suggested_text: Option<String>,
    // Preserve a pending update across unrelated weekly scans. The owner
    // still decides exactly as for any other merge or conflict.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    learning_update: bool,
}

type Index<'a> = HashMap<&'a str, &'a V>;

fn eligible(m: &V, account: &str, now: i64) -> bool {
    m["accountKey"] == account
        && m["trust"] == "owner"
        && m.get("pending").is_none_or(|v| v == false)
        && m.get("disabled").is_none_or(|v| v == false)
        && stable_id(&m["memoryId"])
        && chat_id(&m["chatId"])
        && crate::learning::valid_category(s(&m["category"]))
        && crate::learning::usable_knowledge(m)
        && m["kind"] == crate::learning::memory_kind(s(&m["category"]))
        && text(&m["text"], 2000)
        && (m.get("expiresAtMs") == Some(&V::Null) || n(&m["expiresAtMs"]) > now)
        && m.get("scope")
            .is_none_or(|v| v == "chat" || v == "global" && crate::learning::can_use_global(m))
        && list(&m["allowedChatIds"], chat_id, 50)
}

fn index<'a>(rows: &'a [V], account: &str, now: i64) -> Index<'a> {
    rows.iter()
        .filter(|m| eligible(m, account, now))
        .map(|m| (s(&m["memoryId"]), m))
        .collect()
}

impl Group {
    fn proposed(
        kind: Kind,
        [first, second]: [&V; 2],
        title: String,
        suggested_text: Option<String>,
        learning_update: bool,
    ) -> Self {
        let group_id = if learning_update {
            digest(&json!([
                "learning",
                kind,
                first,
                second,
                title,
                suggested_text
            ]))
        } else if title.is_empty() {
            digest(&json!([kind, first, second]))
        } else {
            // A refreshed draft for the same pair invalidates a stale click.
            digest(&json!([kind, first, second, title, suggested_text]))
        };
        Self {
            group_id,
            kind,
            title,
            suggested_text,
            learning_update,
            memory_ids: [first, second].map(|row| s(&row["memoryId"]).to_owned()),
        }
    }

    fn includes(&self, a: &V, b: &V) -> bool {
        self.memory_ids.iter().any(|id| a["memoryId"] == *id)
            && self.memory_ids.iter().any(|id| b["memoryId"] == *id)
    }

    fn current<'a>(&self, rows: &Index<'a>) -> Option<[&'a V; 2]> {
        let [a, b] = &self.memory_ids;
        let pair = [*rows.get(a.as_str())?, *rows.get(b.as_str())?];
        (a != b
            && *self
                == Self::proposed(
                    self.kind,
                    pair,
                    self.title.clone(),
                    self.suggested_text.clone(),
                    self.learning_update,
                ))
        .then_some(pair)
    }
}

// The queue stores the model's proposed wording, never a separate copy of
// its inputs. "Keep both" retains a binding only, without a draft or title.
#[derive(Default, Serialize, Deserialize, PartialEq)]
struct Queue {
    groups: Vec<Group>,
    kept: Vec<Group>,
}

impl Queue {
    fn load(service: &Service, account: &str) -> Result<Self> {
        let raw = service.aget(&format!("organization:{account}"), V::Null)?;
        if raw.is_null() {
            return Ok(Self::default());
        }
        Ok(serde_json::from_value(raw)?)
    }
    fn save(&self, service: &Service, account: &str) -> Result<()> {
        service.aset(&format!("organization:{account}"), &json!(self))
    }
}

// Only the latest decision can be undone, in the same live session. Old
// bodies never enter the settings, renderer receipt or diagnostics.
#[derive(Clone)]
pub(super) struct Change {
    id: String,
    account: String,
    session: V,
    group: Group,
    position: usize,
    originals: Option<[V; 2]>,
    after: String,
}

fn origins(m: &V) -> Vec<V> {
    if m["source"]["type"] == "merged" {
        return items(&m["source"]["origins"]).to_vec();
    }
    let mut source = selected(&m["source"], &["type", "messageIds", "taskId"]);
    source["chatId"] = m["chatId"].clone();
    source["updatedAtMs"] = m["updatedAtMs"].clone();
    source["contentDigest"] = json!(digest(&selected(m, &["chatId", "text"])));
    if let Some(hash) = learning::prose_digest(m) {
        source["proseDigest"] = json!(hash);
    }
    vec![source]
}

fn combined([a, b]: [&V; 2], body: &str, now: i64) -> V {
    let mut all = origins(a);
    all.extend(origins(b));
    // The top-level chat is the primary origin. Never attach message IDs
    // from another conversation to it. Each origin keeps its own citations.
    let mut seen = HashSet::new();
    let ids: Vec<_> = all
        .iter()
        .filter(|v| v["chatId"] == a["chatId"])
        .flat_map(|v| items(&v["messageIds"]))
        .filter(|id| seen.insert(s(id)))
        .collect();
    let mut note = a.clone();
    note["source"] = json!({"type":"merged","messageIds":ids,"origins":all});
    note["text"] = json!(body);
    note["updatedAtMs"] = json!(now);
    if note["category"] == "knowledge" {
        // Agreement to combine wording is not evidence of a successful
        // validation. Use only a state both sources support. An old note
        // with no state cannot upgrade a more recent recommendation.
        if a.get("verification").is_some() || b.get("verification").is_some() {
            let status = match (s(&a["verification"]), s(&b["verification"])) {
                ("verified", "verified") => "verified",
                ("verified" | "executed", "verified" | "executed") => "executed",
                _ => "pending",
            };
            note["verification"] = json!(status);
        }
        if a["knowledgeType"] != b["knowledgeType"] {
            remove(&mut note, &["knowledgeType"]);
        }
    }
    note["observations"] = json!(
        n(&a["observations"])
            .max(1)
            .saturating_add(n(&b["observations"]).max(1))
    );
    // The current scope stays global. Only the intersection can be restored
    // if the owner later switches the merged memory back to chat scope.
    if a["scope"] == "global" {
        note["allowedChatIds"] = json!(
            items(&a["allowedChatIds"])
                .iter()
                .filter(|id| has(&b["allowedChatIds"], id))
                .collect::<Vec<_>>()
        );
    }
    note
}

impl Service {
    // The new row has just been confirmed. An index in a learning response
    // can suggest a relationship, never update or retire the older row.
    pub(crate) fn offer_memory_update(
        &self,
        old: &V,
        saved: &V,
        relation: &str,
        draft: Option<&str>,
    ) -> Result<bool> {
        let account = self.active_key()?;
        let now = self.now();
        if account.is_empty()
            || old["category"] != "knowledge"
            || old["memoryId"] == saved["memoryId"]
            || !eligible(old, &account, now)
            || !eligible(saved, &account, now)
            || old["scope"] == "global"
            || !has(&old["allowedChatIds"], &saved["chatId"])
            || model::partition(old) != model::partition(saved)
        {
            return Ok(false);
        }
        let (kind, title, body) = match (relation, draft.map(str::trim)) {
            ("complement", Some(body)) if text(&json!(body), 2000) => {
                if learning::same_knowledge_text(old, saved)
                    && old["verification"] != saved["verification"]
                {
                    // The original and the new evidence stay independently
                    // reviewable until the owner chooses which record to keep.
                    (Kind::Conflict, "核对新增依据", None)
                } else {
                    (Kind::Complement, "补充已有知识", Some(body.to_owned()))
                }
            }
            ("conflict", None) => (Kind::Conflict, "核对知识变更", None),
            _ => return Ok(false),
        };
        let memories = self.memories(&account)?;
        let rows = index(&memories, &account, now);
        let group = Group::proposed(kind, [old, saved], title.to_owned(), body, true);
        let mut queue = Queue::load(self, &account)?;
        if group.current(&rows).is_none()
            || queue.groups.iter().any(|g| {
                g.current(&rows).is_some()
                    && g.memory_ids.iter().any(|id| group.memory_ids.contains(id))
            })
            || queue
                .kept
                .iter()
                .any(|g| g.includes(old, saved) && g.current(&rows).is_some())
        {
            return Ok(false);
        }
        queue.groups.push(group);
        queue.save(self, &account)?;
        Ok(true)
    }

    // Group IDs bind both complete rows. Recompute a binding only when it
    // matched the pre-upgrade rows, never refresh a stale or edited draft.
    pub(super) fn rebind_memory_groups(&self, account: &str, originals: &[V]) -> Result<()> {
        let mut queue = Queue::load(self, account)?;
        if queue.groups.is_empty() && queue.kept.is_empty() {
            return Ok(());
        }
        let saved = self.memories(account)?;
        let after = index(&saved, account, self.now());
        let mut before = after.clone();
        for row in originals {
            before.insert(s(&row["memoryId"]), row);
        }
        let mut changed = false;
        for g in queue.groups.iter_mut().chain(&mut queue.kept) {
            let [a, b] = &g.memory_ids;
            if g.current(&before).is_some()
                && let (Some(&first), Some(&second)) =
                    (after.get(a.as_str()), after.get(b.as_str()))
                && model::partition(first) == model::partition(second)
            {
                let rebound = Group::proposed(
                    g.kind,
                    [first, second],
                    g.title.clone(),
                    g.suggested_text.clone(),
                    g.learning_update,
                );
                changed |= *g != rebound;
                *g = rebound;
            }
        }
        if changed {
            queue.save(self, account)?;
        }
        Ok(())
    }

    pub(super) fn forget_memory_origins(&self, account: &str, m: &V) -> Result<()> {
        for src in origins(m) {
            for id in items(&src["messageIds"]) {
                self.db.execute(
                    "INSERT OR IGNORE INTO agent_memory_source_tombstones VALUES (?,?,?)",
                    params![account, s(&src["chatId"]), s(id)],
                )?;
            }
            if m["source"]["type"] == "merged" {
                for hash in ["contentDigest", "proseDigest"]
                    .iter()
                    .filter_map(|key| src[*key].as_str())
                {
                    self.db.execute(
                        "INSERT OR IGNORE INTO agent_memory_tombstones VALUES (?,?,?)",
                        params![account, hash, self.now()],
                    )?;
                }
            }
        }
        Ok(())
    }

    pub(super) fn memory_suggestions(&self, account: &str, memories: &[V]) -> Result<Vec<V>> {
        let queue = Queue::load(self, account)?;
        if queue.groups.is_empty() {
            return Ok(vec![]);
        }
        let rows = index(memories, account, self.now());
        Ok(queue
            .groups
            .iter()
            .filter_map(|g| {
                let [original, update] = g.current(&rows)?;
                let mut view = json!(g);
                remove(&mut view, &["learningUpdate"]);
                if g.learning_update
                    && g.kind == Kind::Conflict
                    && learning::same_knowledge_text(original, update)
                    && original["verification"] != update["verification"]
                {
                    // Project legacy groups without invalidating their stored binding.
                    view["title"] = json!("核对新增依据");
                    view["evidenceOnly"] = json!(true);
                } else if g.title.is_empty() {
                    view["title"] = json!("旧版整理建议");
                }
                Some(view)
            })
            .collect())
    }

    // Remove derived drafts with their source rows, even when an edit or a
    // deletion happens outside the review dialog.
    pub(super) fn forget_organization_note(&self, account: &str, id: &str) -> Result<()> {
        let mut queue = Queue::load(self, account)?;
        let before = queue.groups.len() + queue.kept.len();
        for entries in [&mut queue.groups, &mut queue.kept] {
            entries.retain(|g| !g.memory_ids.iter().any(|m| m == id));
        }
        if before != queue.groups.len() + queue.kept.len() {
            queue.save(self, account)?;
        }
        Ok(())
    }

    // Bind undo to the actual post-decision records, including the blank
    // deleted row of a merge. Never restore over a later edit or deletion.
    fn review_state(&self, account: &str, group: &Group, queue: &Queue) -> Result<String> {
        let [a, b] = &group.memory_ids;
        let rows = self.a_rows(
            "SELECT json_array(memory_id, deleted, memory_json) FROM agent_memories
             WHERE account_key=? AND memory_id IN (?,?) ORDER BY memory_id",
            params![account, a, b],
        )?;
        check(rows.len() == 2, "conflict", EXPIRED)?;
        Ok(digest(&json!([queue, rows])))
    }

    pub(super) fn resolve_memory_group(&self, account: &str, p: &V) -> Result<V> {
        let mut queue = Queue::load(self, account)?;
        if p["action"] == "undo" {
            return self.undo_memory_group(account, &p["changeId"], queue);
        }
        let position = queue
            .groups
            .iter()
            .position(|g| p["groupId"] == g.group_id)
            .ok_or_else(|| Error::new("conflict", STALE))?;
        let group = queue.groups.remove(position);
        let now = self.now();
        let memories = self.memories(account)?;
        let rows = index(&memories, account, now);
        let pair = group
            .current(&rows)
            .ok_or_else(|| Error::new("conflict", STALE))?;
        let [a, b] = pair;
        let keep = p["action"] == "keep";
        let id = self.id();
        let after = self.agent_tx(|| {
            match s(&p["action"]) {
                "keep" => queue.kept.push(Group::proposed(
                    group.kind,
                    pair,
                    String::new(),
                    None,
                    false,
                )),
                "merge" if group.kind != Kind::Conflict && group.suggested_text.is_some() => {
                    let body = s(&p["text"]).trim();
                    let mut merged = combined(pair, body, now);
                    if merged["category"] == "knowledge"
                        && merged.get("verification").is_some()
                        && group.suggested_text.as_deref() != Some(body)
                    {
                        merged["verification"] = json!("pending");
                    }
                    self.save_memory(&merged)?;
                    let changed = self.db.execute(
                        "UPDATE agent_memories SET memory_json='{}',deleted=1
                         WHERE account_key=? AND memory_id=? AND deleted=0",
                        params![account, s(&b["memoryId"])],
                    )?;
                    check(changed == 1, "conflict", STALE)?;
                }
                "choose" if group.kind == Kind::Conflict => {
                    let mut other = if p["memoryId"] == a["memoryId"] {
                        b.clone()
                    } else if p["memoryId"] == b["memoryId"] {
                        a.clone()
                    } else {
                        return fail("conflict", STALE);
                    };
                    other["disabled"] = json!(true);
                    other["updatedAtMs"] = json!(now);
                    self.save_memory(&other)?;
                }
                _ => return fail("validation", "不适用于这组记忆的操作。"),
            }
            if !keep {
                self.clear_memory_refs(account)?;
            }
            queue.save(self, account)?;
            self.review_state(account, &group, &queue)
        })?;
        self.agent.memory_change.replace(Some(Change {
            id: id.clone(),
            account: account.to_owned(),
            session: self.connection["sessionId"].clone(),
            group,
            position,
            originals: (!keep).then(|| [a.clone(), b.clone()]),
            after,
        }));
        self.changed()?;
        Ok(json!({"changeId":id}))
    }

    fn undo_memory_group(&self, account: &str, id: &V, mut queue: Queue) -> Result<V> {
        let change = self
            .agent
            .memory_change
            .borrow()
            .as_ref()
            .filter(|c| {
                c.account == account && *id == c.id && c.session == self.connection["sessionId"]
            })
            .cloned()
            .ok_or_else(|| Error::new("conflict", EXPIRED))?;
        check(
            change.after == self.review_state(account, &change.group, &queue)?,
            "conflict",
            EXPIRED,
        )?;
        if let Some(rows) = &change.originals {
            check(
                rows.iter().all(|m| eligible(m, account, self.now())),
                "conflict",
                EXPIRED,
            )?;
        } else {
            let memories = self.memories(account)?;
            let rows = index(&memories, account, self.now());
            check(change.group.current(&rows).is_some(), "conflict", EXPIRED)?;
            queue
                .kept
                .retain(|g| g.memory_ids != change.group.memory_ids);
        }
        queue.groups.insert(change.position, change.group);
        self.agent_tx(|| {
            if let Some(rows) = &change.originals {
                for row in rows {
                    self.save_memory(row)?;
                }
                self.clear_memory_refs(account)?;
            }
            queue.save(self, account)
        })?;
        self.agent.memory_change.take();
        self.changed()?;
        Ok(json!({}))
    }
}
