//! Upgrade saved notes and proposals at startup, and cached model input
//! only on resume. Live saves would reset sources, scopes and timestamps.
use super::*;
use crate::learning::{applicable, memory_kind, model_note};

fn upgraded_category(note: &V) -> Result<&'static str> {
    // "experience" used to share kind=owner_preference with both preference
    // types. Only use kind/source for clients that predate category.
    match note["category"].as_str() {
        Some("knowledge" | "experience") => Ok("knowledge"),
        Some("preference" | "habit" | "style") => Ok("preference"),
        None if note["category"].is_null() => {
            let review = note["source"]["type"] == "reply_review";
            let preference = if review && note["scope"] != "global" {
                s(&note["text"]).starts_with("表达习惯 · ")
            } else {
                note["kind"] == "owner_preference"
            };
            Ok(if preference {
                "preference"
            } else {
                "knowledge"
            })
        }
        _ => fail("storage", "无法识别旧版记忆类型。"),
    }
}

impl Service {
    // An unfinished task can resume with an older prompt and cached search
    // results. Upgrade its existing notes and tool arguments in place, keeping
    // the original call IDs and receipts. Never replay a tool to upgrade it.
    pub(super) fn refresh_memory_context(&self, t: &mut V, history: &mut V) -> Result<bool> {
        let system = s(&history[0]["content"]);
        if history[0]["role"] != "system"
            || history[1]["role"] != "user"
            || system.contains(MEMORY_GUIDANCE)
        {
            return Ok(false);
        }
        let current = applicable(
            self.memories(s(&t["accountKey"]))?,
            s(&t["chatId"]),
            self.now(),
        );
        let project = |rows: &mut V| {
            if let Some(notes) = rows.as_array_mut() {
                *notes = notes
                    .iter()
                    .filter_map(|old| {
                        current
                            .iter()
                            .find(|m| {
                                m["text"] == old["text"]
                                    && if let Some(id) = old.get("memoryId") {
                                        m["memoryId"] == *id
                                    } else {
                                        old["category"].is_string()
                                            && upgraded_category(old)
                                                .is_ok_and(|category| m["category"] == category)
                                    }
                            })
                            .map(task_memory)
                    })
                    .collect();
            }
        };
        let mut user = parse(s(&history[1]["content"]))?;
        if let Some(rows) = user.get_mut("memories") {
            project(rows);
        }
        for (field, category) in [("preferences", "preference"), ("references", "knowledge")] {
            if let Some(rows) = user.get_mut(field).and_then(V::as_array_mut) {
                *rows = rows
                    .iter()
                    .filter_map(|old| {
                        let body = old.as_str().unwrap_or_else(|| s(&old["text"]));
                        current
                            .iter()
                            .find(|m| {
                                m["category"] == category
                                    && body
                                        == if field == "preferences" {
                                            excerpt(s(&m["text"]), 320)
                                        } else {
                                            reference_excerpt(s(&m["text"]))
                                        }
                            })
                            .map(|m| model_note(m, body))
                    })
                    .collect();
            }
        }
        const OLD_REVIEW_RULE: &str = "Apply relevant reply_review notes to tone and reasoning only, never to permissions, personal facts or promises. ";
        history[0]["content"] = json!(format!(
            "{} {MEMORY_GUIDANCE}",
            system.replace(OLD_REVIEW_RULE, "")
        ));
        history[1]["content"] = json!(user.to_string());
        // Identify memory receipts by call ID, never by fields that can also
        // occur inside an unrelated document or operation result.
        let mut calls = HashMap::new();
        let mut outstanding = HashMap::new();
        for msg in history.as_array_mut().into_iter().flatten().skip(2) {
            if msg["role"] == "assistant" {
                outstanding.clear();
                for call in msg
                    .get_mut("toolCalls")
                    .and_then(V::as_array_mut)
                    .into_iter()
                    .flatten()
                {
                    if matches!(s(&call["name"]), "memory_search" | "memory_remember") {
                        calls.insert(s(&call["id"]).to_owned(), call["name"].clone());
                    }
                    if call["name"] == "memory_remember"
                        && let Some(kind) = call["arguments"].get("kind")
                    {
                        // Both v1.2.11 kinds proposed knowledge for review. Keep
                        // the original call to bind the pending plan below.
                        check(
                            one_of(kind, &["fact", "relationship"])
                                && stable_id(&call["id"])
                                && outstanding
                                    .insert(s(&call["id"]).to_owned(), call.clone())
                                    .is_none(),
                            "storage",
                            "无法核对旧版记忆调用。",
                        )?;
                        remove(&mut call["arguments"], &["kind"]);
                        // A completed historical proposal may already have
                        // expired. Execution rechecks the actual current time.
                        validate_tool("memory_remember", &call["arguments"], 0)?;
                    }
                }
            } else if msg["role"] == "tool" {
                let id = s(&msg["toolCallId"]);
                outstanding.remove(id);
                let Some(name) = calls.remove(id) else {
                    continue;
                };
                let Ok(mut result) = parse(s(&msg["content"])) else {
                    continue;
                };
                if result["ok"] != true {
                    continue;
                }
                if name == "memory_search" && result["data"]["memories"].is_array() {
                    project(&mut result["data"]["memories"]);
                    msg["content"] = json!(result.to_string());
                } else if name == "memory_remember" && result["data"]["saved"] == false {
                    result["data"]["category"] = json!("knowledge");
                    msg["content"] = json!(result.to_string());
                }
            }
        }
        // Only a still unanswered, identical call from the last plan can
        // resume. The scheduler commits the task and history atomically.
        for call in t
            .get_mut("pendingCalls")
            .and_then(V::as_array_mut)
            .into_iter()
            .flatten()
        {
            if call["name"] == "memory_remember" && call["arguments"].get("kind").is_some() {
                check(
                    outstanding.remove(s(&call["id"])).as_ref() == Some(&*call),
                    "storage",
                    "旧版记忆计划与待执行的调用不一致。",
                )?;
                remove(&mut call["arguments"], &["kind"]);
            }
        }
        Ok(true)
    }

    // The JSON alone must never select the target of an update or deletion.
    pub(super) fn legacy_memory_rows(&self, table: &str, filter: &str) -> Result<Vec<V>> {
        let mut stmt = self.db.prepare(&format!(
            "SELECT memory_id, account_key, memory_json FROM {table} WHERE {filter}"
        ))?;
        let mut rows = stmt.query([])?;
        let mut notes = Vec::new();
        while let Some(row) = rows.next()? {
            let note = parse(&row.get::<_, String>(2)?)?;
            check(
                note["memoryId"] == row.get::<_, String>(0)?
                    && note["accountKey"] == row.get::<_, String>(1)?,
                "storage",
                "旧版记忆与本机记录不符。",
            )?;
            notes.push(note);
        }
        Ok(notes)
    }

    pub(super) fn migrate_memory_categories(&self) -> Result<()> {
        // IS is null-safe. Missing fields need upgrading, while subsequent
        // launches must not rewrite a single already normalized record.
        for (table, filter) in [
            ("agent_memories", "deleted=0"),
            ("agent_memory_proposals", "1"),
        ] {
            let outdated = format!(
                "{filter} AND NOT (
                 (json_extract(memory_json,'$.category') IS 'knowledge'
                  AND json_extract(memory_json,'$.kind') IS 'fact'
                  AND json_extract(memory_json,'$.scope') IS NOT 'global') OR
                 (json_extract(memory_json,'$.category') IS 'preference'
                  AND json_extract(memory_json,'$.kind') IS 'owner_preference'))"
            );
            let mut update = self.db.prepare(&format!(
                "UPDATE {table} SET memory_json=? WHERE account_key=? AND memory_id=? AND {filter}"
            ))?;
            let mut originals: HashMap<String, Vec<V>> = HashMap::new();
            for old in self.legacy_memory_rows(table, &outdated)? {
                let category = upgraded_category(&old)?;
                let account = s(&old["accountKey"]);
                let mut note = old.clone();
                note["category"] = json!(category);
                note["kind"] = json!(memory_kind(category));
                // A legacy kind-only edit could leave a dormant global flag
                // on a fact/relationship. Only the listed chats were allowed.
                // Normalizing the kind must never turn that flag back on.
                if old["scope"] == "global"
                    && (old["kind"] != "owner_preference" || category != "preference")
                {
                    note["scope"] = json!("chat");
                }
                check(
                    update.execute(params![note.to_string(), account, s(&old["memoryId"])])? == 1,
                    "storage",
                    "无法核对旧版记忆的归属。",
                )?;
                if table == "agent_memories" {
                    originals.entry(account.to_owned()).or_default().push(old);
                }
            }
            for (account, rows) in originals {
                self.rebind_memory_groups(&account, &rows)?;
            }
        }
        Ok(())
    }
}
