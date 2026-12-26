//! Manual and scheduled scans publish references to confirmed memories only.
//! A decision binds two complete, current rows. A list position or a memory ID
//! alone is never sufficient authorization to merge, disable or restore a row.
use super::*;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

mod matching;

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
}

type Index<'a> = HashMap<&'a str, &'a V>;

fn eligible(m: &V, account: &str, now: i64) -> bool {
    m["accountKey"] == account
        && m["trust"] == "owner"
        && m.get("pending").is_none_or(|v| v == false)
        && m.get("disabled").is_none_or(|v| v == false)
        && stable_id(&m["memoryId"])
        && chat_id(&m["chatId"])
        && matches!(s(&m["kind"]), "fact" | "relationship" | "owner_preference")
        && crate::learning::valid_category(matching::category(m))
        && text(&m["text"], 2000)
        && (m.get("expiresAtMs") == Some(&V::Null) || n(&m["expiresAtMs"]) > now)
        && m.get("scope")
            .is_none_or(|v| v == "chat" || v == "global" && m["kind"] == "owner_preference")
        && list(&m["allowedChatIds"], chat_id, 50)
}

fn index<'a>(rows: &'a [V], account: &str, now: i64) -> Index<'a> {
    rows.iter()
        .filter(|m| eligible(m, account, now))
        .map(|m| (s(&m["memoryId"]), m))
        .collect()
}

impl Group {
    fn new(kind: Kind, [first, second]: [&V; 2]) -> Self {
        Self {
            group_id: digest(&json!([kind, first, second])),
            kind,
            memory_ids: [first, second].map(|row| s(&row["memoryId"]).to_owned()),
        }
    }

    fn current<'a>(&self, rows: &Index<'a>) -> Option<[&'a V; 2]> {
        let [a, b] = &self.memory_ids;
        let pair = [*rows.get(a.as_str())?, *rows.get(b.as_str())?];
        (a != b && *self == Self::new(self.kind, pair)).then_some(pair)
    }
}

// No copy of a memory body, title or source is kept in the suggestion queue.
// Remember "keep both" only for the versions the owner actually reviewed.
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
    // Some older notes infer their category from the original source type.
    note["category"] = json!(matching::category(a));
    note["source"] = json!({"type":"merged","messageIds":ids,"origins":all});
    note["text"] = json!(body);
    note["updatedAtMs"] = json!(now);
    note["observations"] = json!(
        n(&a["observations"])
            .max(1)
            .saturating_add(n(&b["observations"]).max(1))
    );
    // The current scope stays global. Only the intersection can be restored
    // if the owner later switches the merged preference back to chat scope.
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
    pub(super) fn forget_memory_origins(&self, account: &str, m: &V) -> Result<()> {
        for src in origins(m) {
            for id in items(&src["messageIds"]) {
                self.db.execute(
                    "INSERT OR IGNORE INTO agent_memory_source_tombstones VALUES (?,?,?)",
                    params![account, s(&src["chatId"]), s(id)],
                )?;
            }
            if m["source"]["type"] == "merged"
                && let Some(hash) = src["contentDigest"].as_str()
            {
                self.db.execute(
                    "INSERT OR IGNORE INTO agent_memory_tombstones VALUES (?,?,?)",
                    params![account, hash, self.now()],
                )?;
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
                let [a, b] = g.current(&rows)?;
                let mut view = json!(g);
                view["title"] = json!(matching::title(s(&a["text"]), s(&b["text"]), g.kind));
                Some(view)
            })
            .collect())
    }

    pub(crate) fn organize_memories(
        &self,
        account: &str,
        weekly_slot: Option<i64>,
    ) -> Result<usize> {
        let memories = self.memories(account)?;
        let now = self.now();
        let rows = index(&memories, account, now);
        let old = Queue::load(self, account)?;
        let kept: Vec<_> = old
            .kept
            .iter()
            .filter(|g| g.current(&rows).is_some())
            .cloned()
            .collect();
        let groups = matching::suggestions(&memories, &rows, &kept);
        let new = Queue { groups, kept };
        let changed = new != old;
        // A manual pass never consumes the weekly slot. A failed scheduled
        // pass must not mark the slot complete without publishing its groups.
        self.atomic(|| {
            if changed {
                new.save(self, account)?;
            }
            if let Some(week) = weekly_slot {
                self.aset(&format!("maintenance:{account}"), &json!({"weekly":week}))?;
            }
            Ok(())
        })?;
        if changed {
            self.changed()?;
        }
        Ok(new.groups.len())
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
                "keep" => queue.kept.push(group.clone()),
                "merge" if group.kind != Kind::Conflict => {
                    let merged = combined(pair, s(&p["text"]).trim(), now);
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
            queue.kept.retain(|g| g != &change.group);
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
