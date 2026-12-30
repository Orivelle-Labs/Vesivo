use super::*;
use rusqlite::Params;

fn same_ids(a: &V, b: &V) -> bool {
    !items(a).is_empty()
        && list(a, stable_id, 50)
        && list(b, stable_id, 50)
        && items(a).len() == items(b).len()
        && items(a).iter().all(|id| has(b, id))
}

// Legacy clients could save a completed local self-update before the final
// step. Require the exact call, receipt, task fields and original evidence.
fn recover_self_update(t: &mut V, messages: &V, now: i64) -> bool {
    let evidence = &t["result"]["evidence"]["messageIds"];
    if t["status"] != "completed"
        || yes(&t["bodyDeleted"])
        || !text(&t["title"], 240)
        || !text(&t["completionCriteria"], 4000)
        || !t
            .get("dueAtMs")
            .is_some_and(|v| v.is_null() || integer(v, 0, MAX_INT))
        || !same_ids(evidence, evidence)
        || !items(evidence)
            .iter()
            .all(|mid| has(&t["source"]["messageIds"], mid))
    {
        return false;
    }
    let mut fixes = vec![];
    for (idx, step) in items(&t["steps"]).iter().enumerate() {
        let id = &step["stepId"];
        if step["name"] != "tasks_update"
            || step["status"] != "running"
            || !stable_id(id)
            || items(&t["steps"])
                .iter()
                .filter(|s| s["stepId"] == *id)
                .count()
                != 1
        {
            continue;
        }
        let mut calls = vec![];
        let mut receipts = vec![];
        for (i, m) in items(messages).iter().enumerate() {
            if m["role"] == "assistant" {
                for c in items(&m["toolCalls"]) {
                    if c["id"] == *id {
                        calls.push((i, c))
                    }
                }
            }
            if m["role"] == "tool" && m["toolCallId"] == *id {
                receipts.push((i, m))
            }
        }
        let ([(ci, c)], [(ri, r)]) = (calls.as_slice(), receipts.as_slice()) else {
            continue;
        };
        let a = &c["arguments"];
        if ci >= ri
            || c["name"] != "tasks_update"
            || fields(
                a,
                &[
                    "completionCriteria",
                    "completionMessageIds",
                    "dueAtMs",
                    "status",
                    "taskId",
                    "title",
                ],
                &[],
            )
            .is_err()
            || !["taskId", "title", "status", "completionCriteria", "dueAtMs"]
                .iter()
                .all(|&k| a[k] == t[k])
            || !same_ids(&a["completionMessageIds"], evidence)
        {
            continue;
        }
        let Ok(receipt) = parse(s(&r["content"])) else {
            continue;
        };
        if yes(&receipt["ok"])
            && receipt["data"]["taskId"] == t["taskId"]
            && receipt["data"]["status"] == "completed"
            && same_ids(&receipt["evidence"]["messageIds"], evidence)
        {
            fixes.push(idx)
        }
    }
    let result = json!({"summary":"已根据持久的任务更新成功回执补记步骤完成；原执行完成时刻未知。","recoveredAtMs":now,"evidence":{"messageIds":evidence}});
    for &idx in &fixes {
        t["steps"][idx]["status"] = json!("completed");
        t["steps"][idx]["result"] = result.clone();
    }
    !fixes.is_empty()
}

impl Service {
    // Savepoints deliberately compose with the client startup transaction.
    pub(super) fn agent_tx<T>(&self, f: impl FnOnce() -> Result<T>) -> Result<T> {
        self.db.execute_batch("SAVEPOINT agent_write")?;
        match f() {
            Ok(value) => {
                self.db.execute_batch("RELEASE agent_write")?;
                Ok(value)
            }
            Err(e) => {
                self.db
                    .execute_batch("ROLLBACK TO agent_write; RELEASE agent_write")?;
                Err(e)
            }
        }
    }
    pub(super) fn a_rows(&self, sql: &str, args: impl Params) -> Result<Vec<V>> {
        let mut stmt = self.db.prepare(sql)?;
        let rows = stmt.query_map(args, |r| r.get::<_, String>(0))?;
        rows.map(|row| parse(&row?)).collect()
    }
    fn a_one(&self, sql: &str, args: impl Params) -> Result<V> {
        let data = self
            .db
            .query_row(sql, args, |r| r.get::<_, String>(0))
            .optional()?;
        Ok(data.map(|v| parse(&v)).transpose()?.unwrap_or_default())
    }
    pub(crate) fn agent_init(&mut self) -> Result<()> {
        self.agent.stopped = true;
        // Every startup mutation shares the same savepoint. A corrupt row
        // must not leave the call, operation and task ledgers out of sync.
        self.agent_tx(|| {
            self.db.execute_batch(include_str!("schema.sql"))?;
            let now = self.now();
            // Older versions allowed an enabled agent with a paused inbox.
            if yes(&self.aget("enabled", json!(false))?) && self.collection_paused()? {
                self.disable_agent()?;
            }
            self.migrate_legacy_notes()?;
            self.migrate_memory_categories()?;
            self.db.execute("UPDATE agent_calls SET status='interrupted' WHERE status='running'",[])?;
            self.db.execute("UPDATE agent_operations SET status='unknown',updated_ms=? WHERE status='executing'",[now])?;
            self.retire_legacy_reviews(now)?;
            self.recover_agent_jobs(now)
        })
    }

    // Previously promoted review notes are unavailable to inference until
    // the owner confirms each individual topic.
    fn migrate_legacy_notes(&self) -> Result<()> {
        let jobs = self.legacy_memory_rows(
            "agent_memories",
            "deleted=0 AND (json_extract(memory_json,'$.trust')='third_party'
             OR json_extract(memory_json,'$.pending')=1)",
        )?;
        for mut m in jobs {
            let review = m["source"]["type"] == "reply_review";
            let mut notes = vec![];
            if review
                && let Some((style, experience)) = s(&m["text"])
                    .strip_prefix("表达习惯 · ")
                    .and_then(|x| x.split_once("\n处理经验 · "))
                && !style.is_empty()
                && !experience.is_empty()
            {
                let mut other = m.clone();
                extend(
                    &mut other,
                    json!({"memoryId":self.id(),"category":"knowledge","kind":"fact","text":experience}),
                );
                notes.push(other);
                let adjusted =
                    json!({"category":"preference","kind":"owner_preference","text":style});
                extend(&mut m, adjusted);
            }
            notes.insert(0, m.clone());
            for mut note in notes {
                note["pending"] = json!(true);
                note["trust"] = json!("third_party");
                self.db.execute(
                    "INSERT INTO agent_memory_proposals VALUES (?,?,?,?)",
                    params![
                        s(&note["memoryId"]),
                        s(&note["accountKey"]),
                        s(&note["chatId"]),
                        note.to_string()
                    ],
                )?;
            }
            self.db.execute(
                "DELETE FROM agent_memories WHERE memory_id=?",
                [s(&m["memoryId"])],
            )?;
            self.db.execute("DELETE FROM agent_contexts WHERE task_id IN (SELECT task_id FROM agent_tasks WHERE account_key=?)",[s(&m["accountKey"])])?;
        }
        Ok(())
    }

    fn retire_legacy_reviews(&self, now: i64) -> Result<()> {
        // A candidate written by legacy direct-reply review is not consent.
        let reviews = self.a_rows(
            "SELECT task_json FROM agent_tasks WHERE CASE WHEN json_valid(task_json)
             THEN json_extract(task_json,'$.review.candidate') IS NOT NULL ELSE 1 END",
            [],
        )?;
        for mut t in reviews {
            let candidate = &t["review"]["candidate"];
            if !candidate.is_null()
                && *candidate != false
                && *candidate != ""
                && *candidate != 0
                && !final_state(&t)
            {
                extend(
                    &mut t,
                    json!({"status":"cancelled","reason":"单条回复核对已停用。","updatedAtMs":now}),
                );
                let mut origin=self.a_one(
                        "SELECT task_json FROM agent_tasks WHERE task_id=? AND account_key=? AND chat_id=? AND status='paused'",
                        [s(&t["review"]["origin"]),s(&t["accountKey"]),s(&t["chatId"])],
                    )?;
                if origin["accountKey"] == t["accountKey"]
                    && origin["chatId"] == t["chatId"]
                    && origin["status"] == "paused"
                    && origin["pauseSource"] == "takeover"
                    && origin["pendingCalls"][0]["name"] == "messages_reply"
                {
                    if origin["source"]["type"] == "message" {
                        origin["status"] = json!("cancelled")
                    }
                    extend(
                        &mut origin,
                        json!({"pauseSource":"owner","reason":"本人已回复，旧草稿已作废。","pendingCalls":[],"updatedAtMs":now}),
                    );
                    self.db.execute(
                        "DELETE FROM agent_contexts WHERE task_id=?",
                        [s(&origin["taskId"])],
                    )?;
                    self.save_task(&origin)?;
                }
            }
            remove(&mut t["review"], &["candidate"]);
            self.save_task(&t)?;
        }
        Ok(())
    }

    fn recover_agent_jobs(&self, now: i64) -> Result<()> {
        // No model transfer can be resumed from a transient analysis snapshot.
        self.db.execute("DELETE FROM agent_tasks WHERE business_key GLOB 'extract:*' AND json_type(task_json,'$.extraction')='object'", [])?;
        self.db.execute("DELETE FROM agent_tasks WHERE business_key GLOB 'delegate-analysis:*' AND json_type(task_json,'$.delegationAnalysis')='object'", [])?;
        let mut stmt = self
            .db
            .prepare("SELECT task_id,account_key,chat_id,task_json FROM agent_tasks")?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        for (id, account, chat, raw) in rows {
            let mut t = parse(&raw)?;
            check(
                t["taskId"] == id
                    && t["accountKey"] == account
                    && t["chatId"] == chat
                    && t["status"].is_string()
                    && (t["steps"].is_null() || t["steps"].is_array())
                    && (t["usage"].is_null() || t["usage"].is_object()),
                "storage",
                "历史任务数据与本机记录不符。",
            )?;
            let mut dirty = false;
            if t["status"] == "completed"
                && let Ok(ctx) = self.a_context(&id)
            {
                dirty = recover_self_update(&mut t, &ctx, now);
            }
            let unknown = self.uncertain(&id)?;
            if delegation::managed(&t)
                && !yes(&t["delegationState"]["archived"])
                && (unknown || one_of(&t["status"], &["queued", "running"]))
            {
                if unknown {
                    extend(
                        &mut t,
                        json!({"status":"unknown","reason":"上次发送结果待核对，不会重复发送。"}),
                    );
                    t["delegation"]["stage"] = json!("unknown");
                } else {
                    self.pause_delegation(&mut t, "上次发送已中断，请重新核对。", "restart")?;
                    inc(&mut t, "informationVersion", 1);
                }
                dirty = true;
            }
            if delegation::managed(&t) && !final_state(&t) && !yes(&t["bodyDeleted"]) {
                dirty |= self.restore_delegation_recipients(&mut t, unknown)?;
            }
            // Replace outdated question controls without rerunning inference,
            // changing a draft or accepting a choice.
            if !unknown
                && is_inbox(&t)
                && t["status"] == "waiting_owner"
                && !yes(&t["bodyDeleted"])
                && !human_handling::active(&t)
                && t["ownerReview"].is_null()
                && t["rewrite"].is_null()
                && items(&t["pendingCalls"]).is_empty()
                && owner_decision::repair_question(&mut t)
            {
                inc(&mut t, "informationVersion", 1);
                dirty = true;
            }
            // Earlier versions paused delegated work along with replies.
            // Wait for its next due date or new evidence. Never replay the
            // old tool plan or undo a pause the owner chose for the task.
            if t["status"] == "paused"
                && !delegation::managed(&t)
                && t["pauseSource"] == "takeover"
                && !unknown
                && !yes(&t["bodyDeleted"])
                && !yes(&t["localOnly"])
                && is_work(&t)
                && t["source"]["type"] == "owner_gui"
            {
                extend(
                    &mut t,
                    json!({"status":"waiting_information","reason":"等待后续信息。","pendingCalls":[],"updatedAtMs":now}),
                );
                remove(&mut t, &["pauseSource", "autoRuleId"]);
                inc(&mut t, "informationVersion", 1);
                self.save_context(&id, &json!([]))?;
                dirty = true;
            }
            if t["status"] == "running" {
                let interrupted = items(&t["steps"])
                    .iter()
                    .any(|x| x["name"] == "model" && x["status"] == "running");
                let (state, reason) = if unknown {
                    ("unknown", "上次外部动作结果待核对，不会重复执行。")
                } else if t["rewrite"].is_object() && !yes(&t["bodyDeleted"]) {
                    // A crash may have happened after the provider received
                    // the request. Recheck under the restored login before
                    // offering the saved edit. Never replay inference.
                    t["rewrite"]["restoreOnly"] = json!(true);
                    self.save_context(&id, &json!([]))?;
                    ("queued", "上次改写中断，将核对原稿。")
                } else if interrupted {
                    ("waiting_owner", "上次推理中断，请确认后继续。")
                } else {
                    ("queued", "上次计算已中断，将按当前授权恢复。")
                };
                extend(
                    &mut t,
                    json!({"status":state,"reason":reason,"updatedAtMs":now}),
                );
                dirty = true;
            }
            let deleted = yes(&t["bodyDeleted"]);
            if let Some(steps) = t.get_mut("steps").and_then(V::as_array_mut) {
                for step in steps {
                    if step["status"] == "running" {
                        step["status"] = json!(if unknown && step["name"] != "model" {
                            "unknown"
                        } else {
                            "interrupted"
                        });
                        step["completedAtMs"] = json!(now);
                        dirty = true;
                        if !deleted {
                            step["result"] = json!({"summary":"上次步骤已中断；当前未在运行。"})
                        }
                    }
                }
            }
            if dirty {
                self.save_task(&t)?
            }
        }
        Ok(())
    }
    pub(crate) fn agent_get(&self, key: &str, default: V) -> Result<V> {
        self.aget(key, default)
    }
    pub(crate) fn save_default_policy(&self, account: &str, policy: &V) -> Result<()> {
        self.aset(&format!("defaultPolicy:{account}"), policy)?;
        self.reset_task_extraction(account, policy)
    }
    pub(crate) fn default_policy(&self, account: &str) -> Result<V> {
        if account.is_empty() {
            return Ok(V::Null);
        }
        let mut p = self.aget(&format!("defaultPolicy:{account}"), V::Null)?;
        remove(&mut p, &["budget"]);
        Ok(p)
    }
    pub(crate) fn policies(&self, account: &str) -> Result<Vec<V>> {
        let mut rows = self.a_rows(
            "SELECT policy_json FROM agent_policies WHERE account_key=? ORDER BY chat_id",
            [account],
        )?;
        for p in &mut rows {
            remove(p, &["budget"])
        }
        Ok(rows)
    }
    pub(crate) fn policy(&self, account: &str, chat: &str) -> Result<V> {
        let mut p = self.a_one(
            "SELECT policy_json FROM agent_policies WHERE account_key=? AND chat_id=?",
            [account, chat],
        )?;
        remove(&mut p, &["budget"]);
        if yes(&p["inherited"]) && !yes(&p["revoked"]) {
            let template = self.default_policy(account)?;
            if template["accountKey"] != account
                || template["policyId"] != p["templateId"]
                || template["version"] != p["templateVersion"]
            {
                p["enabled"] = json!(false);
                p["revoked"] = json!(true)
            } else {
                extend(
                    &mut p,
                    selected(
                        &template,
                        &[
                            "documentIds",
                            "documentSources",
                            "disclosureDocumentIds",
                            "attendeeIds",
                        ],
                    ),
                );
            }
        }
        Ok(p)
    }
    pub(super) fn save_policy(&self, p: &V) -> Result<()> {
        let mut row = p.clone();
        if yes(&p["inherited"]) {
            extend(
                &mut row,
                json!({"documentIds":[],"documentSources":{},"disclosureDocumentIds":[],"attendeeIds":[]}),
            )
        }
        self.db.execute("INSERT INTO agent_policies VALUES (?,?,?,?) ON CONFLICT(account_key,chat_id) DO UPDATE SET policy_id=excluded.policy_id,policy_json=excluded.policy_json",params![s(&p["accountKey"]),s(&p["chatId"]),s(&p["policyId"]),row.to_string()])?;
        Ok(())
    }
    pub(super) fn task_history_count(&self, account: &str) -> Result<i64> {
        Ok(self.db.query_row(
            &format!("SELECT count(*) FROM {TASK_HISTORY}"),
            [account],
            |r| r.get(0),
        )?)
    }
    pub(crate) fn agent_tasks(&self, account: &str, chat: Option<&str>) -> Result<Vec<V>> {
        self.a_rows("SELECT task_json FROM agent_tasks WHERE account_key=?1 AND (?2 IS NULL OR chat_id=?2) ORDER BY rowid",params![account,chat])
    }
    pub(crate) fn agent_task(&self, id: &str) -> Result<V> {
        self.a_one("SELECT task_json FROM agent_tasks WHERE task_id=?", [id])
    }
    pub(crate) fn save_task(&self, t: &V) -> Result<()> {
        // A subsequent result on a previously paused turn is new work.
        let mut updated;
        let t = if t.get("handledClosed").is_some() {
            updated = t.clone();
            updated.as_object_mut().unwrap().remove("handledClosed");
            &updated
        } else {
            t
        };
        self.db.execute("INSERT INTO agent_tasks VALUES (?,?,?,?,?,?) ON CONFLICT(task_id) DO UPDATE SET chat_id=excluded.chat_id,status=excluded.status,task_json=excluded.task_json",params![s(&t["taskId"]),s(&t["accountKey"]),s(&t["chatId"]),s(&t["businessKey"]),s(&t["status"]),t.to_string()])?;
        if is_work(t) {
            self.bump_work_version();
        }
        self.discard_stale_images(t);
        Ok(())
    }
    pub(super) fn a_context(&self, id: &str) -> Result<V> {
        let v = self.a_one(
            "SELECT messages_json FROM agent_contexts WHERE task_id=?",
            [id],
        )?;
        Ok(if v.is_null() { json!([]) } else { v })
    }
    pub(super) fn save_context(&self, id: &str, v: &V) -> Result<()> {
        self.db.execute("INSERT INTO agent_contexts VALUES (?,?) ON CONFLICT(task_id) DO UPDATE SET messages_json=excluded.messages_json",params![id,v.to_string()])?;
        Ok(())
    }
    pub(crate) fn approvals(&self, account: &str) -> Result<Vec<V>> {
        self.a_rows(
            "SELECT approval_json FROM agent_approvals WHERE account_key=? ORDER BY rowid",
            [account],
        )
    }
    pub(super) fn save_approval(&self, a: &V, account: &str) -> Result<()> {
        self.db.execute("INSERT INTO agent_approvals VALUES (?,?,?,?) ON CONFLICT(approval_id) DO UPDATE SET approval_json=excluded.approval_json",params![s(&a["approvalId"]),s(&a["taskId"]),account,a.to_string()])?;
        Ok(())
    }
    pub(crate) fn memories(&self, account: &str) -> Result<Vec<V>> {
        self.a_rows("SELECT memory_json FROM agent_memories WHERE account_key=? AND deleted=0 ORDER BY rowid DESC",[account])
    }
    pub(crate) fn proposals(&self, account: &str, chat: Option<&str>) -> Result<Vec<V>> {
        self.a_rows("SELECT memory_json FROM agent_memory_proposals WHERE account_key=?1 AND (?2 IS NULL OR chat_id=?2) ORDER BY rowid",params![account,chat])
    }
    pub(crate) fn save_proposal(&self, m: &V) -> Result<()> {
        self.db.execute("INSERT INTO agent_memory_proposals VALUES (?,?,?,?) ON CONFLICT(memory_id) DO UPDATE SET memory_json=excluded.memory_json",params![s(&m["memoryId"]),s(&m["accountKey"]),s(&m["chatId"]),m.to_string()])?;
        self.proposal_version.replace(self.id());
        Ok(())
    }
    pub(crate) fn remove_proposal(&self, account: &str, id: &str) -> Result<()> {
        self.db.execute(
            "DELETE FROM agent_memory_proposals WHERE account_key=? AND memory_id=?",
            [account, id],
        )?;
        self.proposal_version.replace(self.id());
        Ok(())
    }
    pub(crate) fn save_memory(&self, m: &V) -> Result<()> {
        allow(
            !yes(&m["pending"]) && m["trust"] == "owner",
            "仅可写入本人确认的记忆。",
        )?;
        self.db.execute("INSERT INTO agent_memories VALUES (?,?,?,?,0) ON CONFLICT(memory_id) DO UPDATE SET memory_json=excluded.memory_json,deleted=0",params![s(&m["memoryId"]),s(&m["accountKey"]),s(&m["chatId"]),m.to_string()])?;
        self.forget_organization_note(s(&m["accountKey"]), s(&m["memoryId"]))?;
        self.agent.memory_change.take();
        self.memory_version.replace(self.id());
        Ok(())
    }
    pub(crate) fn agent_operation(&self, id: &str) -> Result<V> {
        self.a_one("SELECT json_object('operationId',operation_id,'taskId',task_id,'accountKey',account_key,'chatId',chat_id,'businessKey',business_key,'toolName',tool_name,'digest',argument_digest,'arguments',json(arguments_json),'status',status,'result',json(result_json),'policyId',policy_id,'policyVersion',policy_version,'createdAtMs',created_ms,'updatedAtMs',updated_ms) FROM agent_operations WHERE operation_id=?",[id])
    }
    pub(super) fn uncertain(&self, id: &str) -> Result<bool> {
        Ok(self.db.query_row("SELECT EXISTS(SELECT 1 FROM agent_operations WHERE task_id=? AND status IN ('executing','unknown','accepted'))",[id],|r|r.get(0))?)
    }
    pub(super) fn uncertain_ids(&self, id: &str) -> Result<Vec<String>> {
        Ok(self.db.prepare("SELECT operation_id FROM agent_operations WHERE task_id=? AND status IN ('executing','unknown','accepted') ORDER BY created_ms,operation_id")?.query_map([id],|r|r.get(0))?.collect::<std::result::Result<Vec<_>,_>>()?)
    }
    pub(super) fn finish_operation(&self, id: &str, status: &str, result: &V) -> Result<()> {
        self.db.execute(
            "UPDATE agent_operations SET status=?,result_json=?,updated_ms=? WHERE operation_id=?",
            params![
                status,
                (!result.is_null()).then(|| result.to_string()),
                self.now(),
                id
            ],
        )?;
        Ok(())
    }
}
