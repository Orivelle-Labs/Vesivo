use super::*;
use crate::learning::{memory_kind, valid_category};

impl Service {
    pub(super) fn current_task(&self, id: &str) -> Result<V> {
        let mut t = self.agent_task(id)?;
        allow(
            !t.is_null() && !yes(&t["taskDeleted"]) && t["accountKey"] == self.active_key()?,
            "任务不属于当前本人账号。",
        )?;
        self.count_missing(&mut t, "task")?;
        Ok(t)
    }
    pub(super) fn new_task(&self, p: &V) -> Result<V> {
        let now = self.now();
        let t = json!({"taskId":self.id(),"accountKey":self.active_key()?,"chatId":p["chatId"],"businessKey":p["businessKey"],"title":p["title"],"instruction":p["instruction"],"completionCriteria":p["completionCriteria"],"source":p["source"],"status":"queued","reason":null,"dueAtMs":p["dueAtMs"],"createdAtMs":now,"updatedAtMs":now,"steps":[],"result":null,"usage":zero_usage(),"informationVersion":0,"messageGeneration":0,"followUpGeneration":0,"pendingCalls":[],"contextMessageIds":[],"documentEvidence":{}});
        self.save_task(&t)?;
        Ok(t)
    }
    pub(crate) fn agent_handle(&mut self, m: &str, p: &V) -> Result<V> {
        if m.starts_with("communication.") {
            return self.communication_request(m, p);
        }
        if m.starts_with("agent.focus") {
            return self.focus_request(m, p);
        }
        let account = self.active_key()?;
        match m {
            "agent.learnNow" => {
                check(
                    !self.agent.organization.running(),
                    "conflict",
                    "正在整理记忆。",
                )?;
                if let Some(selection) = p.get("selection") {
                    fields(p, &["modelFingerprint", "selection"], &[])?;
                    valid(valid_summary_selection(selection), "总结选择无效。")?;
                } else {
                    fields(p, &["modelFingerprint"], &["confirmation"])?;
                }
                self.agent_owner()?;
                allow(
                    !self.paused
                        && !self.sleeping
                        && model_ready(&self.model)
                        && p["modelFingerprint"] == self.model["fingerprint"],
                    "请核对模型与运行状态。",
                )?;
                check(
                    self.agent.manual_batches.is_empty()
                        && !self
                            .agent_tasks(&account, None)?
                            .iter()
                            .any(|t| !t["learning"].is_null() && t["status"] == "running"),
                    "conflict",
                    "正在总结。",
                )?;
                let mut plan = if let Some(selection) = p.get("selection") {
                    vec![self.conversation_batch(selection)?]
                } else {
                    let plan = self.learning_plan(true)?;
                    let binding = crate::learning::plan_binding(&plan)
                        .ok_or_else(|| Error::new("permission", "暂无获准总结的记录。"))?;
                    let confirmation = plan
                        .iter()
                        .any(|b| b.get("confirmation").is_some())
                        .then(|| json!(binding));
                    check(
                        p.get("confirmation") == confirmation.as_ref()
                            && self
                                .agent
                                .manual_preview
                                .borrow()
                                .as_ref()
                                .is_none_or(|preview| binding == preview.binding),
                        "conflict",
                        "请重新核对本次学习范围。",
                    )?;
                    plan
                };
                let mut processed = 0;
                for batch in &mut plan {
                    batch["learning"]["processed"] = json!(processed);
                    processed += items(&batch["learning"]["samples"]).len();
                    extend(
                        batch,
                        json!({"key":format!("learning:manual:{}",self.id()),"accountKey":account}),
                    );
                }
                self.learning_begin(if p.get("selection").is_some() {
                    Operation::Conversation
                } else {
                    Operation::Learn
                });
                self.agent.manual_batches = plan.into();
            }
            "agent.learning" => {
                if yes(&p["enabled"]) {
                    self.agent_owner()?;
                } else {
                    self.local_owner()?;
                }
                self.agent_tx(|| {
                    self.learning_configure(p)?;
                    for mut t in self.agent_tasks(&account, None)? {
                        if !t["learning"].is_null() && !final_state(&t) {
                            t["status"] = json!("cancelled");
                            self.save_task(&t)?;
                        }
                    }
                    Ok(())
                })?;
                self.learning_end(Code::Cancelled);
                self.agent.manual_batches.clear();
            }
            "memory.organize" => {
                self.agent_owner()?;
                return self.start_manual_organization(&account, p);
            }
            "memory.resolve" => {
                self.local_owner()?;
                return self.resolve_memory_group(&account, p);
            }
            "memory.manage" => {
                self.local_owner()?;
                self.agent_tx(|| {
                    self.learning_manage(&account, p)?;
                    if !one_of(&p["action"], &["dismiss", "confirm"]) {
                        self.clear_memory_refs(&account)?;
                    }
                    Ok(())
                })?;
            }
            "agent.configure" => {
                fields(p, &["enabled"], &[])?;
                valid(p["enabled"].is_boolean(), "代理开关无效。")?;
                if yes(&p["enabled"]) {
                    self.agent_owner()?;
                    allow(!self.collection_paused()?, "请先恢复自动收集。")?;
                    allow(
                        model_ready(&self.model),
                        "请先配置并核对模型，再审阅并启用代理。",
                    )?;
                    self.aset("enabled", &json!(true))?;
                } else {
                    self.agent_tx(|| self.disable_agent())?;
                    self.agent_stop();
                }
            }
            "agent.replies" => {
                fields(p, &["scope", "delivery"], &["cloudDocuments"])?;
                self.agent_owner()?;
                valid(
                    one_of(&p["scope"], &["both", "direct", "mentioned"])
                        && one_of(&p["delivery"], &["review", "auto"]),
                    "回复设置无效。",
                )?;
                let old = self.reply_settings(&account)?;
                let changed = p["scope"] != old["scope"] || p["delivery"] != old["delivery"];
                if let Some(value) = p.get("cloudDocuments") {
                    valid(value.is_boolean(), "云文档设置无效。")?;
                    allow(
                        !yes(value)
                            || model_ready(&self.model)
                                && !s(&self.model["fingerprint"]).is_empty(),
                        "请先核对接收文档的模型。",
                    )?;
                }
                if changed || p.get("cloudDocuments").is_some() {
                    if changed && p["delivery"] == "auto" {
                        self.require_text_send_scope()?;
                    }
                    self.agent_tx(|| {
                        if let Some(value) = p.get("cloudDocuments") {
                            self.set_cloud_reading(&account, yes(value))?;
                        }
                        if !changed {
                            return Ok(());
                        }
                        let broadcast_auto = p["delivery"] == "auto"
                            && p["scope"] != "direct"
                            && !broadcast_needs_decision(&old);
                        self.aset(
                            &format!("replySettings:{account}"),
                            &json!({"scope":p["scope"],"delivery":p["delivery"],"id":self.id(),
                                "afterMs":self.now(),"broadcastAuto":broadcast_auto}),
                        )?;
                        if p["scope"] != old["scope"] {
                            self.retire_stale(false)?
                        }
                        Ok(())
                    })?;
                }
            }
            "agent.drafts" => {
                fields(p, &["grantId", "modelFingerprint", "confirm"], &[])?;
                self.agent_owner()?;
                let g = self
                    .grants()?
                    .into_iter()
                    .find(|g| g["grantId"] == p["grantId"])
                    .unwrap_or_default();
                allow(
                    yes(&p["confirm"])
                        && stable_id(&p["grantId"])
                        && yes(&g["automatic"])
                        && g["scope"] == "global"
                        && g["decision"] == "allowed"
                        && read_deadline(&g) > self.now(),
                    "收信授权已变化，请重新核对。",
                )?;
                allow(
                    model_ready(&self.model)
                        && !s(&self.model["fingerprint"]).is_empty()
                        && self.model["fingerprint"] == p["modelFingerprint"],
                    "模型已变更，请重新核对。",
                )?;
                self.agent_tx(|| self.agent_enable_inbox_drafts(&g))?;
            }
            "agent.policy.save" => self.agent_tx(|| self.set_policy(p, false))?,
            "agent.policy.inherit" => {
                fields(p, &["chatId"], &[])?;
                self.agent_owner()?;
                allow(
                    chat_id(&p["chatId"])
                        && self.chats()?.iter().any(|c| {
                            c["chatId"] == p["chatId"]
                                && yes(&c["selected"])
                                && yes(&c["selectable"])
                        }),
                    "不能修改已排除的会话。",
                )?;
                self.agent_tx(|| self.agent_sync_read_policies(Some(s(&p["chatId"])), true))?;
            }
            "agent.policy.revoke" => {
                fields(p, &["policyId"], &[])?;
                valid(stable_id(&p["policyId"]), "策略标识无效。")?;
                self.agent_owner()?;
                self.agent_tx(|| {
                    if self.default_policy(&account)?["policyId"] == p["policyId"] {
                        self.save_default_policy(&account, &V::Null)?;
                        self.agent_sync_read_policies(None, false)
                    } else {
                        let mut old = self
                            .policies(&account)?
                            .into_iter()
                            .find(|o| o["policyId"] == p["policyId"])
                            .ok_or_else(|| Error::new("permission", "策略不属于当前账号。"))?;
                        extend(
                            &mut old,
                            json!({"revoked":true,"enabled":false,"inherited":false}),
                        );
                        inc(&mut old, "version", 1);
                        self.replace_policy(&old)
                    }
                })?;
            }
            "agent.takeover" => {
                fields(p, &["chatId", "takenOver"], &["draft"])?;
                valid(
                    chat_id(&p["chatId"]) && p["takenOver"].is_boolean(),
                    "接管范围无效。",
                )?;
                self.agent_owner()?;
                let mut pol = self.policy(&account, s(&p["chatId"]))?;
                allow(!pol.is_null(), "此会话没有代理策略。")?;
                // Only the pending card chooses a turn. A settings-only resume
                // never picks a message on the owner's behalf.
                self.agent_tx(|| {
                    let Some(draft) = p.get("draft") else {
                        return self.takeover(&mut pol, yes(&p["takenOver"]), None);
                    };
                    fields(draft, &["taskId", "version"], &[])?;
                    valid(
                        p["takenOver"] == false
                            && stable_id(&draft["taskId"])
                            && integer(&draft["version"], 0, MAX_INT),
                        "起草目标无效。",
                    )?;
                    let t = self.current_task(s(&draft["taskId"]))?;
                    check(
                        yes(&pol["takenOver"])
                            && t["chatId"] == p["chatId"]
                            && t["status"] == "waiting_owner"
                            && t["ownerReview"] == "owner_speaking"
                            && t["informationVersion"] == draft["version"],
                        "conflict",
                        "来信已更新，请重新查看。",
                    )?;
                    if pol["autoUntil"].is_null() {
                        self.takeover(&mut pol, false, None)?;
                    } else {
                        // Drafting this turn must not re-enable automatic sending.
                        pol["takenOver"] = json!(false);
                        self.save_policy(&pol)?;
                    }
                    self.inbox_action(&json!({
                        "action":"redraft","taskId":draft["taskId"],
                        "version":draft["version"],"note":""
                    }))
                })?;
            }
            "tasks.delegate" => return self.delegation_request(p),
            "tasks.deleteCompleted" => return self.delete_completed(p),
            "tasks.local" => {
                let receipt = self.change_local_tasks(p)?;
                self.changed()?;
                return Ok(receipt);
            }
            "tasks.create" => {
                fields(
                    p,
                    &[
                        "chatId",
                        "title",
                        "instruction",
                        "dueAtMs",
                        "completionCriteria",
                    ],
                    &[],
                )?;
                self.agent_owner()?;
                let chat = s(&p["chatId"]);
                self.agent_chat(chat)?;
                valid(
                    chat_id(&p["chatId"])
                        && text(&p["title"], 240)
                        && text(&p["instruction"], 4000)
                        && text(&p["completionCriteria"], 4000)
                        && future(&p["dueAtMs"], self.now()),
                    "任务需要明确会话、事项、时间和完成条件。",
                )?;
                let key = format!("owner:{}", digest(p));
                if let Some(t) = self
                    .agent_tasks(&account, Some(chat))?
                    .iter()
                    .find(|t| t["businessKey"] == key)
                {
                    check(
                        !yes(&t["bodyDeleted"]),
                        "conflict",
                        "已有同内容的委托记录，正文已清除。请先核对处理结果。",
                    )?;
                    check(
                        t["status"] != "cancelled",
                        "conflict",
                        "相同的委托已取消。请调整标题或要求后再创建。",
                    )?;
                    return Ok(json!({"taskId":t["taskId"],"existing":true}));
                }
                let task = self.new_task(&merged(
                    p.clone(),
                    &json!({"businessKey":key,"source":{"type":"owner_gui","messageIds":[]}}),
                ))?;
                self.changed()?;
                self.agent_kick();
                return Ok(json!({"taskId":task["taskId"]}));
            }
            "tasks.update" => {
                fields(
                    p,
                    &["taskId", "title", "dueAtMs", "completionCriteria"],
                    &[],
                )?;
                let id = s(&p["taskId"]);
                let mut t = self.current_task(id)?;
                allow(
                    is_work(&t) && t["learning"].is_null() && !delegation::managed(&t),
                    "请从任务列表选择待办。",
                )?;
                valid(
                    text(&p["title"], 240)
                        && text(&p["completionCriteria"], 4000)
                        && future(&p["dueAtMs"], self.now()),
                    "任务标题、时间或完成条件无效。",
                )?;
                allow(!yes(&t["bodyDeleted"]), "已删除正文的任务不能恢复旧内容。")?;
                self.agent_tx(|| {
                    self.invalidate(&account, s(&t["chatId"]), Some(id))?;
                    extend(&mut t, p.clone());
                    extend(&mut t, json!({"updatedAtMs":self.now(),"pendingCalls":[]}));
                    inc(&mut t, "informationVersion", 1);
                    if t["status"] == "running" {
                        t["status"] = json!("queued")
                    }
                    if yes(&t["localOnly"]) {
                        local_tasks::mark_edited(&mut t);
                        if !p["dueAtMs"].is_null() {
                            remove(&mut t, &["dueDay"]);
                        }
                    }
                    self.save_context(id, &json!([]))?;
                    self.save_task(&t)
                })?;
            }
            "tasks.control" => self.control_task(p)?,
            "tasks.get" => {
                fields(p, &["taskId"], &[])?;
                valid(stable_id(&p["taskId"]), "任务标识无效。")?;
                let mut task = self.current_task(s(&p["taskId"]))?;
                rewrite::present_rewrite(&mut task);
                allow(
                    task["delegationAnalysis"].is_null(),
                    "请从任务列表选择待办。",
                )?;
                if delegation::managed(&task) {
                    self.present_delegations(std::slice::from_mut(&mut task), true)?;
                } else if is_work(&task) && !yes(&task["bodyDeleted"]) {
                    self.present_task_sources(&mut task)?;
                }
                return Ok(task);
            }
            "tasks.capture" => {
                fields(p, &["chatId", "messageId"], &["title"])?;
                self.agent_owner()?;
                valid(
                    p.get("title").is_none_or(|v| text(v, 240)),
                    "任务名称无效。",
                )?;
                valid(
                    chat_id(&p["chatId"])
                        && stable_id(&p["messageId"])
                        && s(&p["messageId"]).starts_with("om_"),
                    "消息无效。",
                )?;
                let chat = s(&p["chatId"]);
                self.agent_chat(chat)?;
                let msg = self
                    .list_messages(chat, None)?
                    .into_iter()
                    .find(|x| x["messageId"] == p["messageId"] && x["chatId"] == chat)
                    .unwrap_or_default();
                let title = s(&p["title"]).trim();
                // A focus item can cite an image with no text. Its explicit
                // title is sufficient for a local task. Do not read pixels.
                let captioned_image = !title.is_empty()
                    && vision::visual(&msg)
                    && msg["sender"]["type"] == "user"
                    && msg["source"] == "peer"
                    && yes(&msg["eligibleForReply"])
                    && !yes(&msg["baseline"])
                    && !items(&msg["imageKeys"]).is_empty()
                    && items(&msg["imageKeys"]).iter().all(|k| vision::key(s(k)));
                allow(
                    !yes(&msg["bodyDeleted"])
                        && !yes(&msg["deleted"])
                        && (text(&msg["text"], 4000) || captioned_image),
                    "无法读取消息。",
                )?;
                let body = if text(&msg["text"], 4000) {
                    s(&msg["text"])
                } else {
                    "[图片]"
                };
                self.agent_tx(||self.save_commitment(&json!({"accountKey":account,"chatId":chat,"taskId":msg["messageId"],"incoming":body,"source":{"messageIds":[msg["messageId"]]}}),title,false))?;
            }
            "tasks.handled" => {
                self.local_owner()?;
                self.agent_tx(|| self.update_handled(&account, p))?;
                self.changed()?;
                // This changes the local list only. Do not start the scheduler.
                return Ok(V::Null);
            }
            "tasks.inbox" => {
                self.agent_tx(|| self.inbox_action(p))?;
                if !one_of(&p["action"], &["answer", "redraft"]) {
                    // This owner action is entirely local, even when the agent is paused.
                    self.changed()?;
                    return Ok(V::Null);
                }
            }
            "memory.list" if p["section"] == "proposal" => {
                fields(p, &["section", "memoryId"], &[])?;
                valid(stable_id(&p["memoryId"]), "记忆建议标识无效。")?;
                self.local_owner()?;
                let raw:Option<String>=self.db.query_row("SELECT memory_json FROM agent_memory_proposals WHERE account_key=? AND memory_id=?",params![account,s(&p["memoryId"])],|r| r.get(0)).optional()?;
                let mut note = raw.as_deref().map(parse).transpose()?.unwrap_or_default();
                present_proposal(&mut note);
                return Ok(
                    if yes(&note["pending"])
                        && !yes(&note["disabled"])
                        && note["accountKey"] == account
                    {
                        merged(note, &json!({"version":*self.proposal_version.borrow()}))
                    } else {
                        json!({})
                    },
                );
            }
            "memory.list" if p["section"] == "source" => {
                fields(p, &["section", "memoryId"], &[])?;
                valid(stable_id(&p["memoryId"]), "记忆来源参数无效。")?;
                self.local_owner()?;
                return self.proposal_source(&account, s(&p["memoryId"]));
            }
            "tasks.work" | "tasks.list" | "memory.list" => return self.agent_page(m, p, &account),
            "approvals.decide" => self.agent_tx(|| self.decide_approval(p))?,
            "memory.save" => self.agent_tx(|| self.save_owner_memory(p))?,
            "memory.delete" => {
                fields(p, &["memoryId"], &[])?;
                valid(stable_id(&p["memoryId"]), "记忆标识无效。")?;
                self.local_owner()?;
                let m = self
                    .memories(&account)?
                    .into_iter()
                    .find(|x| x["memoryId"] == p["memoryId"])
                    .ok_or_else(|| Error::new("permission", "记忆不属于当前账号。"))?;
                self.agent_tx(|| {
                    self.db.execute(
                        "INSERT OR IGNORE INTO agent_memory_tombstones VALUES (?,?,?)",
                        params![
                            account,
                            digest(&selected(&m, &["chatId", "text"])),
                            self.now()
                        ],
                    )?;
                    self.forget_memory_origins(&account, &m)?;
                    self.forget_organization_note(&account, s(&m["memoryId"]))?;
                    self.db.execute(
                        "UPDATE agent_memories SET memory_json='{}',deleted=1 WHERE memory_id=?",
                        [s(&m["memoryId"])],
                    )?;
                    self.agent.memory_change.take();
                    self.memory_version.replace(self.id());
                    self.clear_memory_refs(&account)
                })?;
            }
            _ => return fail("unsupported", "未支持的代理操作。"),
        }
        self.changed()?;
        self.agent_kick();
        Ok(V::Null)
    }
    fn update_handled(&self, account: &str, p: &V) -> Result<()> {
        let key = format!("handled:{account}");
        let change = self.id();
        let count = match s(&p["action"]) {
            "undo" => {
                fields(p, &["action", "changeId"], &[])?;
                check(
                    stable_id(&p["changeId"]) && self.aget(&key, V::Null)? == p["changeId"],
                    "conflict",
                    "已处理列表已更改。",
                )?;
                self.db.execute(
                    "UPDATE agent_tasks SET task_json=json_remove(task_json,'$.handledClosed')
                     WHERE account_key=? AND json_extract(task_json,'$.handledClosed')=?",
                    params![account, s(&p["changeId"])],
                )?
            }
            "close" | "clear" => {
                let chat = if p["action"] == "close" {
                    fields(p, &["action", "chatId"], &[])?;
                    valid(chat_id(&p["chatId"]), "请选择要关闭的会话。")?;
                    Some(s(&p["chatId"]))
                } else {
                    fields(p, &["action"], &[])?;
                    None
                };
                // Match handledTurn. Stamp only visible, finished conversation
                // turns. Earlier close batches must stay closed after undo.
                self.db.execute(
                    "UPDATE agent_tasks SET task_json=json_set(task_json,'$.handledClosed',?1)
                     WHERE account_key=?2 AND (?3 IS NULL OR chat_id=?3)
                       AND (business_key GLOB 'inbox:*' OR business_key GLOB 'focus-reply:*')
                       AND (status IN ('completed','cancelled') OR
                         (status='paused' AND json_extract(task_json,'$.pauseSource')='takeover'))
                       AND coalesce(json_extract(task_json,'$.bodyDeleted'),0)=0
                       AND json_extract(task_json,'$.handledClosed') IS NULL",
                    params![change, account, chat],
                )?
            }
            _ => return fail("validation", "不支持的已处理会话操作。"),
        };
        check(count > 0, "conflict", "已处理列表已更改。")?;
        self.aset(&key, &json!(change))
    }

    fn agent_page(&self, m: &str, p: &V, account: &str) -> Result<V> {
        let memory = m == "memory.list";
        fields(
            p,
            &[],
            if memory {
                &["offset", "limit", "section"]
            } else {
                &["offset", "limit"]
            },
        )?;
        valid(
            p.get("offset").is_none_or(|x| integer(x, 0, 10000000))
                && p.get("limit").is_none_or(|x| integer(x, 1, 100))
                && p.get("section")
                    .is_none_or(|x| one_of(x, &["proposals", "samples"])),
            "本机记录的分页范围无效。",
        )?;
        let offset = n(&p["offset"]) as usize;
        let limit = p["limit"].as_u64().unwrap_or(50) as usize;
        // History can span multiple pages. Decode only the requested page,
        // preserving the same reverse insertion order as the snapshot.
        if m == "tasks.list" {
            let total = self.task_history_count(account)?;
            let mut tasks = self.a_rows(
                &format!(
                    "SELECT task_json FROM {TASK_HISTORY} ORDER BY rowid DESC LIMIT ? OFFSET ?"
                ),
                params![account, limit, offset],
            )?;
            self.present_delegations(&mut tasks, false)?;
            for t in &mut tasks {
                rewrite::present_rewrite(t);
                self.count_missing(t, "task")?;
            }
            self.present_incoming(tasks.iter_mut())?;
            return Ok(json!({"tasks":tasks,"total":total}));
        }
        if memory {
            // The grouped view walks every page. Decode each row only once.
            let (filter, order) = match s(&p["section"]) {
                "samples" => return self.learning_sample_page(offset, limit),
                "proposals" => (
                    "agent_memory_proposals WHERE account_key=? AND coalesce(json_extract(memory_json,'$.disabled'),0)=0",
                    "ASC",
                ),
                _ => ("agent_memories WHERE account_key=? AND deleted=0", "DESC"),
            };
            let total: i64 =
                self.db
                    .query_row(&format!("SELECT count(*) FROM {filter}"), [account], |r| {
                        r.get(0)
                    })?;
            let mut memories = self.a_rows(
                &format!(
                    "SELECT memory_json FROM {filter} ORDER BY rowid {order} LIMIT ? OFFSET ?"
                ),
                params![account, limit, offset],
            )?;
            let version = if p["section"] == "proposals" {
                for row in &mut memories {
                    present_proposal(row);
                }
                &self.proposal_version
            } else {
                &self.memory_version
            };
            return Ok(json!({"memories":memories,"total":total,"version":*version.borrow()}));
        }
        let mut rows: Vec<_> = self
            .agent_tasks(account, None)?
            .into_iter()
            .rev()
            .filter(is_work)
            .collect();
        let total = rows.len();
        let end = total.min(offset + limit);
        let page = &mut rows[offset.min(end)..end];
        self.present_delegations(page, false)?;
        for t in page.iter_mut() {
            if yes(&t["localOnly"]) && !yes(&t["bodyDeleted"]) {
                t["localVersion"] = json!(digest(t));
                if legacy_candidate(t) {
                    t["legacyCandidate"] = json!(true);
                }
            }
            self.count_missing(t, "task")?
        }
        Ok(json!({"tasks":page,"total":total,"workVersion":self.agent.work_version.get()}))
    }
    fn control_task(&mut self, p: &V) -> Result<()> {
        fields(p, &["taskId", "action"], &[])?;
        valid(
            one_of(&p["action"], &["pause", "resume", "cancel", "complete"]),
            "任务操作无效。",
        )?;
        let id = s(&p["taskId"]);
        let mut t = self.current_task(id)?;
        allow(
            !delegation::managed(&t) && t["delegationAnalysis"].is_null(),
            "请在委托详情中处理。",
        )?;
        allow(
            t["focusAnalysis"].is_null()
                && (t["focusDraft"].is_null()
                    || p["action"] == "cancel"
                    || t["status"] == "unknown"),
            "请在会话中管理关注。",
        )?;
        allow(t["extraction"].is_null(), "待办识别由自主代理自动处理。")?;
        allow(
            p["action"] != "complete" || t["participation"] != "confirm",
            "请先确认是否加入待办。",
        )?;
        allow(t["learning"].is_null(), "请在记忆中管理学习。")?;
        allow(
            t["review"].is_null() || t["status"] != "cancelled",
            "已取消的复盘不能继续。",
        )?;
        if p["action"] == "resume" && self.uncertain(id)? {
            return self.reconcile_task(t);
        }
        allow(
            !human_handling::active(&t),
            "请在待处理会话中确认本人事项。",
        )?;
        allow(
            p["action"] != "resume" || !t["question"].is_string() || t["status"] == "paused",
            "请先回答本轮问题。",
        )?;
        self.agent_tx(|| {
            if p["action"] == "resume" {
                allow(
                    !yes(&t["bodyDeleted"]) && !one_of(&t["status"], &["cancelled", "completed"]),
                    "此任务不能继续执行。",
                )?;
                if t["question"].is_string() {
                    t["status"] = json!("waiting_owner");
                    t["reason"] = t["question"].clone();
                } else if yes(&t["localOnly"]) {
                    extend(
                        &mut t,
                        json!({"status":"waiting_information","reason":"待跟进"}),
                    )
                } else {
                    extend(&mut t, json!({"status":"queued","reason":null}))
                }
                remove(&mut t, &["pauseSource"]);
            } else {
                let (state, reason) = match s(&p["action"]) {
                    "complete" => ("completed", "本人已确认业务完成。"),
                    "cancel" => ("cancelled", "本人已取消任务。"),
                    _ => ("paused", "本人已暂停任务。"),
                };
                extend(
                    &mut t,
                    json!({"status":state,"reason":reason,"pauseSource":"owner"}),
                );
                if state == "completed" {
                    t["result"] = json!({"summary":reason,"evidence":{"confirmedBy":"owner_gui","confirmedAtMs":self.now()}})
                }
                if state != "paused" && t["rewrite"].is_object() {
                    remove(&mut t, &["rewrite"]);
                    self.save_context(id, &json!([]))?;
                }
                if state != "paused" {
                    remove(&mut t, &["question", "questionKind", "openQuestion", "suggestions"]);
                }
                self.invalidate(s(&t["accountKey"]), s(&t["chatId"]), Some(id))?;
            }
            if yes(&t["localOnly"]) {
                inc(&mut t, "informationVersion", 1);
            }
            t["updatedAtMs"] = json!(self.now());
            self.save_task(&t)?;
            if p["action"] == "complete" && is_work(&t) {
                self.record_task_outcome(&t)?;
            }
            Ok(())
        })
    }
    pub(super) fn inbox_action(&self, p: &V) -> Result<()> {
        fields(p, &["taskId", "version", "action", "note"], &[])?;
        let action = s(&p["action"]);
        let id = s(&p["taskId"]);
        valid(
            stable_id(&p["taskId"])
                && integer(&p["version"], 0, MAX_INT)
                && match action {
                    "answer" => text(&p["note"], 1000),
                    "track" => text(&p["note"], 240),
                    "redraft" | "save" | "dismiss" | "takeover" | "replied" | "handled" => {
                        p["note"] == ""
                    }
                    _ => false,
                },
            "操作无效。",
        )?;
        self.local_owner()?;
        let mut t = self.current_task(id)?;
        allow(
            !delegation::managed(&t) && t["delegationAnalysis"].is_null(),
            "请在委托详情中处理。",
        )?;
        let answering = action == "answer" && text(&t["question"], 1000);
        let fact_answer = answering && t["questionKind"] == "fact";
        let reconsider = answering && owner_decision::may_reconsider(&t);
        let human = human_handling::active(&t);
        let delegated =
            owner_decision::delegated(&t) && answering && t["status"] == "waiting_owner";
        check(
            (is_inbox(&t) || !t["focusDraft"].is_null() || delegated)
                && !yes(&t["bodyDeleted"])
                && p["version"] == t["informationVersion"]
                && t["status"] != "unknown"
                && t["pauseSource"] != "takeover"
                && !self.uncertain(id)?,
            "conflict",
            "来信已更新，请重新查看。",
        )?;
        if action == "save" {
            return self.save_commitment(&t, "", false);
        }
        check(
            one_of(
                &t["status"],
                &["waiting_owner", "waiting_information", "failed", "paused"],
            ),
            "conflict",
            "这条消息已处理。",
        )?;
        if human && action == "takeover" {
            t["humanAccepted"] = json!(true);
            return self.return_to_human(&mut t, false);
        }
        let resume_edit = human_handling::held(&t)
            && t["rewrite"].is_object()
            && matches!(action, "answer" | "redraft");
        if action == "answer" || action == "redraft" {
            allow(!yes(&t["humanReplied"]), "这条回复已发送并核验。")?;
            allow(
                action != "redraft" || !t["question"].is_string(),
                "请先选择或填写你的决定。",
            )?;
            let pol = self.agent_base(&t, None, true)?;
            allow(
                delegated || contains(&pol["actions"], "reply"),
                "当前会话未开启回复。",
            )?;
            check(
                (t["source"]["type"] == "message" || delegated)
                    && items(&t["pendingCalls"])
                        .iter()
                        .all(|call| reply_action(s(&call["name"])))
                    && (one_of(
                        &t["status"],
                        &["waiting_owner", "waiting_information", "failed"],
                    ) || t["pauseSource"] == "reply_declined"),
                "conflict",
                "没有可更新的草稿。",
            )?;
            if !delegated {
                self.renew_unsent_reply(&mut t)?;
                t["renewedAtMs"] = json!(self.now());
            }
            if human {
                t["humanAssistance"] = json!(true);
                if resume_edit {
                    let counter = if action == "answer" {
                        "answerCount"
                    } else {
                        "reviewSteps"
                    };
                    inc(&mut t["rewrite"], counter, 1);
                }
            }
            if answering {
                owner_decision::record_question(&mut t);
                if t["rewrite"].is_object() {
                    inc(&mut t["rewrite"], "answerCount", 1);
                }
            }
            if action == "answer" {
                t["ownerNote"] = json!(s(&p["note"]).trim())
            }
            extend(&mut t, json!({"status":"queued","reason":null}));
            remove(&mut t, &["pauseSource", "ownerReview"]);
        } else {
            let reason = match action {
                "track" => {
                    // Create the follow-up and retire only this turn in the same transaction.
                    let mut copy =
                        selected(&t, &["taskId", "chatId", "incoming", "source", "title"]);
                    self.present_incoming(std::iter::once(&mut copy))?;
                    self.save_commitment(&copy, s(&p["note"]).trim(), true)?;
                    if yes(&t["humanReplied"]) {
                        "已回复，事项已转为任务"
                    } else if human {
                        "已转为任务"
                    } else {
                        "已转为任务，未发送回复"
                    }
                }
                "handled" => {
                    check(
                        human_handling::held(&t)
                            && t["status"] == "waiting_owner"
                            && one_of(&t["ownerReview"], &["human", "handling"]),
                        "conflict",
                        "来信已更新，请重新查看。",
                    )?;
                    t["result"]["summary"] = json!("本人确认已处理。");
                    t["result"]["evidence"]["confirmedBy"] = json!("owner_gui");
                    t["result"]["evidence"]["confirmedAtMs"] = json!(self.now());
                    "本人已处理"
                }
                "replied" => {
                    check(
                        t["ownerReview"] == "owner_speaking" && t["status"] == "waiting_owner",
                        "conflict",
                        "来信已更新，请重新查看。",
                    )?;
                    "本人已回复"
                }
                "takeover" => "已接管",
                "dismiss" if human => "无需处理",
                _ => "本人确认无需处理",
            };
            let status = if action == "handled" {
                "completed"
            } else {
                "cancelled"
            };
            extend(&mut t, json!({"status":status,"reason":reason}));
            if human {
                remove(
                    &mut t,
                    &[
                        "humanAssistance",
                        "humanAccepted",
                        "ownerReview",
                        "ownerNote",
                        "ownerQuestion",
                        "priorOwnerAnswers",
                    ],
                );
            }
        }
        extend(&mut t, json!({"updatedAtMs":self.now(),"pendingCalls":[]}));
        inc(&mut t, "informationVersion", 1);
        remove(
            &mut t,
            &[
                "question",
                "questionKind",
                "suggestions",
                "decisionAnswerVersion",
                "factAnswerVersion",
                "autoRuleId",
            ],
        );
        if reconsider {
            t["decisionAnswerVersion"] = t["informationVersion"].clone();
        } else if fact_answer {
            t["factAnswerVersion"] = t["informationVersion"].clone();
        }
        if !answering && !resume_edit {
            remove(&mut t, &["rewrite"]);
        }
        // Dismissing a turn may confirm that the owner's *actual* reaction
        // was sufficient. A suggested symbol exists only in the retired call.
        if action != "dismiss" {
            remove(&mut t, &["ownerReactions"]);
        }
        self.invalidate(s(&t["accountKey"]), s(&t["chatId"]), Some(id))?;
        self.save_context(id, &json!([]))?;
        self.save_task(&t)
    }
    // Confirmation and direct creation share one validation path. New
    // references require current permissions, including when editing a note.
    pub(crate) fn memory_scope(&self, p: &V, category: &str, old: &V) -> Result<V> {
        let ids = &p["allowedChatIds"];
        valid(list(ids, chat_id, 50), "请核对记忆的适用会话。")?;
        let scope = match p.get("scope") {
            None if old["scope"] == "global"
                && old["category"] == category
                && learning::can_use_global(old) =>
            {
                "global"
            }
            None => "chat",
            Some(v) if v == "chat" => "chat",
            Some(v) if v == "global" && items(ids).is_empty() && valid_category(category) => {
                self.agent_owner()?;
                "global"
            }
            _ => return fail("validation", "请核对记忆类型和应用范围。"),
        };
        for id in items(ids) {
            if !has(&old["allowedChatIds"], id) {
                self.agent_owner()?;
                self.agent_chat(s(id))?;
            }
        }
        // A global edit carries no new IDs. Keep the previous selection
        // so that narrowing the scope later restores exactly those chats.
        let saved_ids = if scope == "global" && old["allowedChatIds"].is_array() {
            &old["allowedChatIds"]
        } else {
            ids
        };
        let mut result = json!({"scope":scope, "allowedChatIds":saved_ids});
        if scope == "global" && category == "knowledge" {
            result["globalKnowledgeApproved"] = json!(true);
        }
        Ok(result)
    }
    fn save_owner_memory(&self, p: &V) -> Result<()> {
        fields(
            p,
            &[
                "chatId",
                "text",
                "category",
                "expiresAtMs",
                "allowedChatIds",
            ],
            &["memoryId", "scope"],
        )?;
        let account = self.local_owner()?;
        let category = s(&p["category"]);
        valid(valid_category(category), "记忆类型无效。")?;
        let kind = memory_kind(category);
        valid(
            p.get("memoryId").is_none_or(stable_id)
                && chat_id(&p["chatId"])
                && text(&p["text"], 2000)
                && future(&p["expiresAtMs"], self.now()),
            "记忆正文、适用会话或时间无效。",
        )?;
        let old = self
            .memories(&account)?
            .into_iter()
            .find(|x| x["memoryId"] == p["memoryId"])
            .unwrap_or_default();
        allow(
            p.get("memoryId").is_none() || !old.is_null(),
            "记忆不属于当前账号或已被删除。",
        )?;
        if old.is_null() || p["chatId"] != old["chatId"] {
            self.agent_owner()?;
            self.agent_chat(s(&p["chatId"]))?;
        }
        let mut mem = merged(p.clone(), &self.memory_scope(p, category, &old)?);
        learning::edit_metadata(&mut mem, &old);
        extend(
            &mut mem,
            json!({"kind":kind,"category":category,"memoryId":old["memoryId"].as_str().map(str::to_owned).unwrap_or_else(||self.id()),"accountKey":account,"trust":"owner","source":{"type":"owner_gui","messageIds":[]},"createdAtMs":old["createdAtMs"].as_i64().unwrap_or_else(||self.now()),"updatedAtMs":self.now()}),
        );
        // Keep merged origins and the citations of unchanged knowledge when
        // the owner only edits its scope or expiry.
        if old["source"]["type"] == "merged"
            || category == "knowledge"
                && old["category"] == category
                && old["chatId"] == p["chatId"]
                && old["text"] == p["text"]
                && old["source"].is_object()
        {
            mem["source"] = old["source"].clone();
        }
        // Changing category removes knowledge metadata. Do not let that
        // silently restore a legacy invalidated note.
        if yes(&old["disabled"]) || old["verification"] == "invalidated" {
            mem["disabled"] = json!(true);
        }
        self.save_memory(&mem)?;
        self.clear_memory_refs(&account)
    }
    pub(super) fn clear_memory_refs(&self, account: &str) -> Result<()> {
        for mut t in self.agent_tasks(account, None)? {
            self.save_context(s(&t["taskId"]), &json!([]))?;
            // Personal rows have no model plan to invalidate. Bumping their
            // informationVersion would accept legacy titles and break undo.
            if !yes(&t["localOnly"]) && !final_state(&t) && t["status"] != "unknown" {
                self.invalidate(account, s(&t["chatId"]), Some(s(&t["taskId"])))?;
                t["pendingCalls"] = json!([]);
                inc(&mut t, "informationVersion", 1);
                if t["status"] == "running" {
                    t["status"] = json!("queued")
                }
                self.save_task(&t)?;
            }
        }
        Ok(())
    }
}

// Omit local hashes, raw sample links and the unreviewed merge draft. The UI
// fetches live evidence only for the proposal currently being reviewed.
fn present_proposal(note: &mut V) {
    if let Some(source) = note.get_mut("source").and_then(V::as_object_mut) {
        source.remove("citations");
    }
    if let Some(link) = note.get_mut("relatedMemory") {
        *link = selected(link, &["memoryId", "relation", "evidenceOnly"]);
    }
}
