//! Upgrade saved notes and proposals in the startup transaction. No live
//! save/review path is used: it would reset sources, scopes and timestamps.
use super::*;
use crate::learning::memory_kind;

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
