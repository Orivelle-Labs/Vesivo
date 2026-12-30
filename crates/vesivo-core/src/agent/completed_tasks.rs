//! Explicit owner deletion. No scheduler, external actions or message retention changes.
use super::*;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::collections::HashSet;

const CHANGED: &str = "已完成任务已变化，请重新核对后再删除。";
// Leave room for the envelope in the worker's 64 KiB request.
const SELECTION_LIMIT: usize = 60_000;

pub fn valid_completed_deletion(p: &V) -> bool {
    if !integer(&p["workVersion"], 0, MAX_INT) {
        return false;
    }
    if let Some(ids) = p["taskIds"].as_array() {
        let mut seen = HashSet::new();
        fields(p, &["workVersion", "taskIds"], &[]).is_ok()
            && !ids.is_empty()
            && ids.iter().all(|id| stable_id(id) && seen.insert(s(id)))
            && ids.iter().map(|id| s(id).len() + 3).sum::<usize>() < SELECTION_LIMIT
    } else {
        let mask = s(&p["selection"]);
        let hash = s(&p["selectionDigest"]);
        fields(p, &["workVersion", "selection", "selectionDigest"], &[]).is_ok()
            && mask.len() <= SELECTION_LIMIT
            && STANDARD
                .decode(mask)
                .is_ok_and(|bits| bits.iter().any(|b| *b != 0))
            && hash.len() == 64
            && hash.bytes().all(|b| b.is_ascii_hexdigit())
    }
}

// Only IDs needed for duplicate suppression survive. In particular, late
// extraction can propose a different title for the same source message.
fn tombstone(task: &V) -> V {
    let mut row = selected(
        task,
        &[
            "taskId",
            "accountKey",
            "chatId",
            "businessKey",
            "threadId",
            "localOnly",
            "status",
        ],
    );
    row["taskDeleted"] = json!(true);
    row["bodyDeleted"] = json!(true);
    row["source"] = selected(&task["source"], &["messageIds"]);
    // A fresh, explicit "加入任务" may create a new row from the original
    // chat. It must never restore a deleted title, note or completion.
    if yes(&task["localOnly"]) && s(&task["businessKey"]).starts_with("saved:") {
        row["businessKey"] = json!(format!("deleted:{}", s(&task["taskId"])));
    }
    row
}

impl Service {
    fn selected_completed_ids(&self, account: &str, p: &V) -> Result<V> {
        if p["taskIds"].is_array() {
            return Ok(p["taskIds"].clone());
        }
        // A compact mask follows the complete tasks.work order, including
        // non-completed rows. Check the exact IDs again before accepting it.
        let mask = STANDARD
            .decode(s(&p["selection"]))
            .map_err(|_| Error::new("validation", "请核对要删除的已完成任务。"))?;
        let all = self.agent_tasks(account, None)?;
        let work: Vec<_> = all.iter().rev().filter(|t| is_work(t)).collect();
        let used = work.len() % 8;
        check(
            work.len().div_ceil(8) == mask.len()
                && (used == 0 || mask.last().is_some_and(|b| b >> used == 0)),
            "conflict",
            CHANGED,
        )?;
        let ids = V::Array(
            work.into_iter()
                .enumerate()
                .filter(|(i, _)| mask[i / 8] & (1 << (i % 8)) != 0)
                .map(|(_, task)| task["taskId"].clone())
                .collect(),
        );
        check(digest(&ids) == p["selectionDigest"], "conflict", CHANGED)?;
        Ok(ids)
    }

    pub(super) fn delete_completed(&mut self, p: &V) -> Result<V> {
        valid(valid_completed_deletion(p), "请核对要删除的已完成任务。")?;
        let account = self.local_owner()?;
        check(
            p["workVersion"] == self.agent.work_version.get(),
            "conflict",
            CHANGED,
        )?;
        let ids = self.agent_tx(|| {
            let ids = self.selected_completed_ids(&account, p)?;
            let encoded = ids.to_string();
            valid(encoded.len() <= 4 * 1024 * 1024, "所选任务过多，请分批删除。")?;
            let tasks = self.a_rows(
                "SELECT task_json FROM agent_tasks
                 WHERE account_key=? AND status='completed' AND json_extract(task_json,'$.taskId')=task_id
                   AND task_id IN (SELECT value FROM json_each(?))",
                params![account, encoded],
            )?;
            check(tasks.len() == items(&ids).len() && tasks.iter().all(|t| {
                t["accountKey"] == account && t["status"] == "completed"
                    && is_work(t) && !is_reply_task(t) && t["learning"].is_null()
                    && !yes(&t["bodyDeleted"])
            }), "conflict", CHANGED)?;

            let mut discard = self.db.prepare(
                "DELETE FROM agent_tasks WHERE account_key=? AND task_id=? AND status='completed'"
            )?;
            let mut mark = self.db.prepare(
                "UPDATE agent_tasks SET business_key=?,task_json=?
                 WHERE account_key=? AND task_id=? AND status='completed'"
            )?;
            for t in &tasks {
                let id = s(&t["taskId"]);
                // Manually typed personal tasks have no origin to deduplicate.
                let changed = if yes(&t["localOnly"]) && t["chatId"] == ""
                    && s(&t["businessKey"]).starts_with("personal:") {
                    discard.execute(params![account,id])?
                } else {
                    let row = tombstone(t);
                    mark.execute(params![s(&row["businessKey"]),row.to_string(),account,id])?
                };
                check(changed == 1, "conflict", CHANGED)?;
            }
            // Sent messages, operation receipts (including archived unknown
            // outcomes), usage totals and confirmed memories are independent.
            self.db.execute("DELETE FROM agent_contexts WHERE task_id IN (SELECT value FROM json_each(?))", [&encoded])?;
            self.db.execute("DELETE FROM agent_approvals WHERE account_key=? AND task_id IN (SELECT value FROM json_each(?))", params![account,encoded])?;
            self.db.execute("DELETE FROM agent_samples WHERE account_key=? AND source='outcome' AND status='ready'
                AND ref IN (SELECT value FROM json_each(?))", params![account,encoded])?;
            self.bump()?;
            Ok(ids)
        })?;
        self.bump_work_version();
        self.agent.local_change = None;
        Ok(json!({"deletedTaskIds":ids}))
    }
}
