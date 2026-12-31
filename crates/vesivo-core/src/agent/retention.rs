//! Resolve references in the worker, never from the paged UI snapshot.
//! Every set belongs to one account. A reference from any pending consumer
//! keeps a message until the last consumer releases it.
use super::*;
use std::collections::HashSet;

#[derive(Default)]
pub(crate) struct Retained {
    pub(crate) messages: HashSet<String>,
    pub(crate) operations: HashSet<String>,
    pub(crate) summary_sources: HashMap<String, HashSet<String>>,
    tasks: HashSet<String>,
    samples: HashSet<String>,
}

fn add(set: &mut HashSet<String>, value: &V) {
    if let Some(id) = value.as_str().filter(|v| !v.is_empty()) {
        set.insert(id.to_owned());
    }
}

impl Retained {
    fn message_list(&mut self, ids: &V) {
        for id in items(ids) {
            add(&mut self.messages, id);
        }
    }

    fn task(&mut self, task: &V) {
        add(&mut self.tasks, &task["taskId"]);
        // A completed summary no longer needs the whole input. Pending
        // proposals already keep their own citations and the task receipt.
        if task["status"] == "completed" && task["learning"]["selection"].is_object() {
            return;
        }
        for ids in [
            &task["source"]["messageIds"],
            &task["contextMessageIds"],
            &task["imageSources"],
            &task["cloudSources"],
            &task["imageFollowUps"],
            &task["humanFollowUps"],
            &task["result"]["evidence"]["messageIds"],
            &task["review"]["sourceIds"],
        ] {
            self.message_list(ids);
        }
        add(&mut self.messages, &task["review"]["messageId"]);
        add(&mut self.operations, &task["review"]["operationId"]);
        add(&mut self.tasks, &task["review"]["origin"]);
        let state = &task["delegationState"];
        for e in items(&state["history"])
            .iter()
            .chain(items(&state["pending"]))
            .chain(items(&state["feedback"]["queue"]))
            .chain(items(&state["feedback"]["items"]))
            .chain(items(&state["contacts"]))
        {
            add(&mut self.messages, &e["messageId"]);
            add(&mut self.operations, &e["operationId"]);
        }
        for call in items(&task["pendingCalls"]) {
            add(&mut self.messages, &call["arguments"]["parentMessageId"]);
        }
    }
}

impl Service {
    pub(crate) fn retention_busy(&self) -> bool {
        // A brief undo window or a multi-step manual summary can still need
        // sources that have not (or no longer) got a persistent task.
        self.agent.local_change.is_some() || !self.agent.manual_batches.is_empty()
    }

    pub(crate) fn retained_sources(&self, account: &str) -> Result<Retained> {
        let mut keep = Retained::default();
        for note in self.proposals(account, None)? {
            let src = &note["source"];
            add(&mut keep.tasks, &src["taskId"]);
            if src["type"] == "scheduled" {
                for id in items(&src["messageIds"]) {
                    add(&mut keep.samples, id);
                }
                for row in items(&src["feedback"]["rows"]) {
                    add(&mut keep.messages, &row["id"]);
                }
                for link in items(&src["citations"]) {
                    add(&mut keep.messages, &link["requestId"]);
                    add(&mut keep.messages, &link["paired"]);
                    for field in ["feedbackSources", "contextSources", "imageRefs"] {
                        for row in items(&link[field]) {
                            add(&mut keep.messages, &row["id"]);
                        }
                    }
                }
            } else if src["type"] == "conversation_summary"
                && yes(&note["pending"])
                && !yes(&note["disabled"])
            {
                let selected = keep
                    .summary_sources
                    .entry(s(&note["chatId"]).to_owned())
                    .or_default();
                for id in items(&src["messageIds"]) {
                    add(selected, id);
                }
            }
            keep.message_list(&src["messageIds"]);
        }
        // A learned example can still be quoted in a pending memory review.
        // Manual examples point to two messages, edits to an operation and
        // approval, outcomes to a completed task.
        let mut samples = self.db.prepare(
            "SELECT source,ref,related FROM agent_samples WHERE account_key=? AND
             (status NOT IN ('processed','discarded') OR ref IN (SELECT value FROM json_each(?)))",
        )?;
        let mut rows = samples.query(params![account, json!(keep.samples).to_string()])?;
        while let Some(row) = rows.next()? {
            let reference: String = row.get(1)?;
            match row.get::<_, String>(0)?.as_str() {
                "edit" => {
                    keep.operations.insert(reference);
                }
                "outcome" => {
                    keep.tasks.insert(reference);
                }
                _ => {
                    keep.messages.insert(reference);
                    if let Some(peer) = row.get::<_, Option<String>>(2)? {
                        keep.messages.insert(peer);
                    }
                }
            }
        }
        for batch in self.a_rows(
            "SELECT value FROM agent_settings WHERE key GLOB ?",
            [format!("taskBatch:{account}:*")],
        )? {
            for source in items(&batch["sources"]) {
                add(&mut keep.messages, &source["id"]);
                add(&mut keep.operations, &source["operation"]);
            }
        }
        for item in self.a_rows(
            "SELECT data FROM focus_items WHERE account=? AND json_extract(data,'$.ignored')=0
             AND json_extract(data,'$.status')='open' AND (json_extract(data,'$.tracking')=1 OR
             (json_extract(data,'$.seen')=0 AND json_extract(data,'$.level') IN ('urgent','important')))",
            [account],
        )? {
            keep.message_list(&item["sources"]);
        }
        let mut focus = self
            .db
            .prepare("SELECT mid FROM focus_pending WHERE account=?")?;
        for id in focus.query_map([account], |r| r.get::<_, String>(0))? {
            keep.messages.insert(id?);
        }
        for approval in self.a_rows(
            "SELECT approval_json FROM agent_approvals WHERE account_key=?
             AND json_extract(approval_json,'$.status') IN ('pending','approved')",
            [account],
        )? {
            add(&mut keep.tasks, &approval["taskId"]);
            add(
                &mut keep.messages,
                &approval["arguments"]["parentMessageId"],
            );
        }
        // Follow an edit or an unsettled receipt back to the originating
        // task, even when the turn itself already looks closed.
        let mut origins = self.db.prepare(
            "SELECT task_id FROM agent_operations WHERE account_key=? AND
             (status IN ('prepared','executing','unknown','accepted') OR
              operation_id IN (SELECT value FROM json_each(?)))",
        )?;
        for id in origins.query_map(params![account, json!(keep.operations).to_string()], |r| {
            r.get::<_, String>(0)
        })? {
            keep.tasks.insert(id?);
        }
        // Failed turns are actionable. A handoff shown in 已处理 is closed.
        for t in self.a_rows(
            "SELECT task_json FROM agent_tasks WHERE account_key=? AND
             (status NOT IN ('completed','cancelled') OR task_id IN (SELECT value FROM json_each(?))
              OR (business_key GLOB 'delegate:*' AND status='completed' AND
                  (json_type(task_json,'$.delegationState.feedback.due')='integer'
                   OR task_id IN (SELECT json_extract(task_json,'$.delegationState.source.previousTaskId')
                      FROM agent_tasks WHERE account_key=?1 AND business_key GLOB 'delegate:*'
                      AND status NOT IN ('completed','cancelled')
                      AND json_array_length(task_json,'$.delegationState.contacts')=0))))",
            params![account, json!(keep.tasks).to_string()],
        )? {
            if keep.tasks.contains(s(&t["taskId"])) || !(is_reply_task(&t) && t["status"] == "paused" && t["pauseSource"] == "takeover") {
                keep.task(&t);
            }
        }
        let mut ops = self.db.prepare(
            "SELECT task_id,operation_id,json_extract(arguments_json,'$.parentMessageId'),
                coalesce(json_extract(result_json,'$.data.platformMessageId'),
                         json_extract(result_json,'$.evidence.platformMessageId'),
                         json_extract(result_json,'$.platformMessageId'))
             FROM agent_operations WHERE account_key=? AND
             (operation_id IN (SELECT value FROM json_each(?))
              OR task_id IN (SELECT value FROM json_each(?)))",
        )?;
        let mut rows = ops.query(params![
            account,
            json!(keep.operations).to_string(),
            json!(keep.tasks).to_string()
        ])?;
        while let Some(row) = rows.next()? {
            keep.tasks.insert(row.get(0)?);
            keep.operations.insert(row.get(1)?);
            for col in [2, 3] {
                if let Some(id) = row.get::<_, Option<String>>(col)? {
                    keep.messages.insert(id);
                }
            }
        }
        let mut events = self.db.prepare(
            "SELECT message_id FROM agent_events WHERE account_key=? AND task_id IN (SELECT value FROM json_each(?))",
        )?;
        for id in events.query_map(params![account, json!(keep.tasks).to_string()], |r| {
            r.get::<_, String>(0)
        })? {
            keep.messages.insert(id?);
        }
        Ok(keep)
    }

    pub(crate) fn expire_agent_sources(
        &self,
        account: &str,
        before: i64,
        keep: &Retained,
        messages: &str,
        store: &Connection,
    ) -> Result<bool> {
        self.db.execute(
            "DELETE FROM agent_events WHERE account_key=? AND created_ms<?
             AND message_id NOT IN (SELECT value FROM json_each(?))",
            params![account, before, messages],
        )?;
        self.db.execute(
            "DELETE FROM agent_samples WHERE account_key=? AND created_ms<?
             AND status IN ('processed','discarded') AND ref NOT IN (SELECT value FROM json_each(?))",
            params![account,before,json!(keep.samples).to_string()],
        )?;
        let mut expired = Vec::new();
        let mut quotes = Vec::new();
        let mut remaining=store.prepare(
            "SELECT 1 FROM messages WHERE account_key=? AND message_id IN (SELECT value FROM json_each(?)) LIMIT 1",
        )?;
        for t in self.a_rows(
            "SELECT task_json FROM agent_tasks WHERE account_key=?1 AND
               (status IN ('completed','cancelled') OR
                (status='paused' AND json_extract(task_json,'$.pauseSource')='takeover')) AND
               (CASE WHEN json_extract(task_json,'$.localOnly')=1
                 THEN json_array_length(task_json,'$.source.messageIds')>0 AND
                      (length(json_extract(task_json,'$.instruction'))>0 OR json_type(task_json,'$.lastProgress')='text')
                 ELSE coalesce(json_extract(task_json,'$.lastMessageMs'),json_extract(task_json,'$.createdAtMs'))<?2
                 END)
               AND task_id NOT IN (SELECT value FROM json_each(?3))",
            params![account,before,json!(keep.tasks).to_string()],
        )? {
            let ids = items(&t["source"]["messageIds"]);
            if ids.iter().any(|id| keep.messages.contains(s(id)))
                || !ids.is_empty() && remaining.exists(params![account,t["source"]["messageIds"].to_string()])? {
                continue;
            }
            if is_reply_task(&t) || !t["review"].is_null() || !t["learning"].is_null() {
                expired.push(t["taskId"].clone());
            } else if yes(&t["localOnly"]) || t["incoming"].is_string() {
                quotes.push(t["taskId"].clone());
            }
        }
        if quotes.is_empty() && expired.is_empty() {
            return Ok(false);
        }
        if !quotes.is_empty() {
            // Only a captured local task stores the quote as its instruction.
            // A delegated task's instruction belongs to the owner.
            self.db.execute(
                "UPDATE agent_tasks SET task_json=CASE WHEN json_extract(task_json,'$.localOnly')=1
                    THEN json_set(json_remove(task_json,'$.lastProgress','$.incoming'),'$.instruction','')
                    ELSE json_remove(task_json,'$.incoming','$.question','$.questionKind','$.suggestions','$.ownerQuestion',
                        '$.ownerNote','$.priorOwnerAnswers') END
                 WHERE account_key=? AND task_id IN (SELECT value FROM json_each(?))",
                params![account,json!(quotes).to_string()],
            )?;
            self.bump_work_version();
        }
        if !expired.is_empty() {
            self.db.execute(
                "DELETE FROM agent_tasks WHERE account_key=? AND task_id IN (SELECT value FROM json_each(?))",
                params![account,json!(expired).to_string()],
            )?;
        }
        let mut closed = expired;
        closed.extend(quotes);
        let ids = V::Array(closed).to_string();
        self.db.execute(
            "DELETE FROM agent_contexts WHERE task_id IN (SELECT value FROM json_each(?))",
            [&ids],
        )?;
        self.db.execute(
            "DELETE FROM agent_approvals WHERE account_key=? AND task_id IN (SELECT value FROM json_each(?))
             AND (json_extract(approval_json,'$.toolName') IN ('messages_reply','messages_react')
                  OR NOT EXISTS (SELECT 1 FROM agent_tasks WHERE task_id=agent_approvals.task_id))",
            params![account,ids],
        )?;
        self.db.execute(
            "UPDATE agent_operations SET arguments_json=json_remove(arguments_json,'$.text','$.emojiType')
             WHERE account_key=? AND task_id IN (SELECT value FROM json_each(?))
             AND tool_name IN ('messages_reply','messages_react') AND status IN ('verified','rejected')",
            params![account, ids],
        )?;
        Ok(true)
    }
}
