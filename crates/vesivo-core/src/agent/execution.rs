use super::*;

fn step_result(
    t: &mut V,
    id: &str,
    state: &str,
    at: Option<i64>,
    summary: &str,
    result: &V,
) -> Result<()> {
    let deleted = yes(&t["bodyDeleted"]);
    let step = t["steps"]
        .as_array_mut()
        .and_then(|steps| steps.iter_mut().find(|x| x["stepId"] == id))
        .ok_or_else(|| safe_error("storage"))?;
    step["status"] = json!(state);
    if let Some(ms) = at {
        step["completedAtMs"] = json!(ms)
    }
    if !deleted {
        step["result"] = json!({"summary":summary});
        extend(
            &mut step["result"],
            selected(result, &["status", "evidence"]),
        );
    }
    Ok(())
}
fn matches_op(call: &V, op: &V) -> bool {
    call["name"] == op["toolName"]
        && call_digest(s(&call["name"]), &call["arguments"]) == op["digest"]
}
fn operation_key(t: &V, name: &str) -> String {
    let turn = if name == "calendar_create" {
        "calendar".to_string()
    } else {
        reply_turn(t)
    };
    digest(&json!({"taskId":t["taskId"],"toolName":name,"turn":turn}))
}

impl Service {
    // Only an explicit redraft after a definitely unsent attempt gets
    // a new operation key. Never reuse or replace uncertain write evidence.
    pub(super) fn renew_unsent_reply(&self, t: &mut V) -> Result<()> {
        let key = operation_key(t, "messages_reply");
        let op = self.agent_operation(&format!("agent-{}", &key[..48]))?;
        if op["status"] == "prepared"
            && yes(&op["result"]["notDispatched"])
            && op["taskId"] == t["taskId"]
            && op["accountKey"] == t["accountKey"]
            && op["toolName"] == "messages_reply"
        {
            let previous = t["messageGeneration"]
                .as_i64()
                .unwrap_or(items(&t["source"]["messageIds"]).len() as i64);
            t["messageGeneration"] = json!(previous.saturating_add(1));
        }
        Ok(())
    }
    fn prepare_operation(&self, t: &mut V, p: &V, call: &V) -> Result<V> {
        let name = s(&call["name"]);
        let args = &call["arguments"];
        if !WRITE.contains(&name) {
            return Ok(V::Null);
        }
        let business = operation_key(t, name);
        let id = format!("agent-{}", &business[..48]);
        let old = self.agent_operation(&id)?;
        if !old.is_null() {
            allow(
                matches_op(call, &old)
                    && old["accountKey"] == t["accountKey"]
                    && old["taskId"] == t["taskId"]
                    && old["chatId"] == t["chatId"],
                "已有外部操作参数不能改变。",
            )?;
            return Ok(old);
        }
        self.agent_tx(|| {
            let mut policy = self.agent_base(t, Some(p), false)?;
            let units = if name == "calendar_create" && !items(&args["attendeeIds"]).is_empty() {
                2
            } else {
                1
            };
            inc(&mut policy["usage"], "writes", units);
            inc(&mut t["usage"], "writes", units);
            self.save_policy(&policy)?;
            self.save_task(t)?;
            let now = self.now();
            self.db.execute(
                "INSERT INTO agent_operations VALUES (?,?,?,?,?,?,?,?,'prepared',NULL,?,?,?,?)",
                params![
                    id,
                    s(&t["taskId"]),
                    s(&t["accountKey"]),
                    s(&t["chatId"]),
                    business,
                    name,
                    call_digest(name, args),
                    args.to_string(),
                    s(&p["policyId"]),
                    n(&p["version"]),
                    now,
                    now
                ],
            )?;
            self.agent_operation(&id)
        })
    }
    fn begin_tool(&self, t: &mut V, p: &V, name: &str, id: &str, reconcile: bool) -> Result<()> {
        self.agent_tx(|| {
            let mut policy = if reconcile && reply_receipt(name) {
                self.receipt_base(t, Some(p))?
            } else {
                self.agent_base(t, Some(p), reconcile)?
            };
            inc(&mut policy["usage"], "toolCalls", 1);
            inc(&mut t["usage"], "toolCalls", 1);
            self.save_policy(&policy)?;
            if let Some(step) = t["steps"]
                .as_array_mut()
                .and_then(|steps| steps.iter_mut().find(|x| x["stepId"] == id))
            {
                check(step["name"] == name, "protocol", "工具步骤标识冲突。")?;
                step["status"] = json!("running");
            } else {
                push(
                    &mut t["steps"],
                    json!({"stepId":id,"name":name,"status":"running","startedAtMs":self.now()}),
                )?
            }
            self.save_task(t)
        })?;
        self.changed()
    }
    // An approved reaction has no model follow-up. Commit the receipt,
    // history and terminal state together, including after a lost response.
    fn complete_reaction(&self, t: &mut V, op: &V, result: &V) -> Result<()> {
        let id = s(&op["operationId"]);
        let args = &op["arguments"];
        let call_id = t["pendingCalls"][0]["id"].clone();
        self.agent_tx(|| {
            self.finish_operation(id, "verified", result)?;
            if !final_state(t) && !yes(&t["bodyDeleted"]) {
                if matches_op(&t["pendingCalls"][0], op) {
                    step_result(t, s(&call_id), "completed", Some(self.now()),
                        summary("messages_react","verified"), result)?;
                }
                let mid = s(&args["parentMessageId"]);
                t["ownerReactions"] = json!({mid:[args["emojiType"]]});
                extend(t, json!({"status":"completed","reason":null,"pendingCalls":[],
                    "updatedAtMs":self.now(),"result":{"summary":summary("messages_react","verified"),
                    "evidence":{"operationIds":[id]}}}));
            }
            self.invalidate(s(&t["accountKey"]), s(&t["chatId"]), Some(s(&t["taskId"])))?;
            self.save_context(s(&t["taskId"]), &json!([]))?;
            self.save_task(t)
        })?;
        self.changed()
    }
    // Commit the write and the still-open human work together. A crash
    // before this savepoint commits leaves an uncertain write for readback,
    // never a completed task or a second chance to dispatch it.
    fn record_assisted_reply(&mut self, t: &mut V, p: &V, op: &V, result: &V) -> Result<()> {
        let id = s(&op["operationId"]);
        let queued = self.agent_tx(|| {
            self.finish_operation(id, "verified", result)?;
            let queued = self.queue_verified_review(t, &self.agent_operation(id)?, p)?;
            if let Some(call) = items(&t["pendingCalls"]).iter().find(|c| matches_op(c, op)) {
                let call_id = s(&call["id"]).to_owned();
                step_result(
                    t,
                    &call_id,
                    "completed",
                    Some(self.now()),
                    summary("messages_reply", "verified"),
                    result,
                )?;
            }
            extend(
                t,
                json!({"humanReplied":true,
                "result":{"summary":"辅助回复已发送并核验。","evidence":{"operationIds":[id]}}}),
            );
            self.return_to_human(t, false)?;
            Ok(queued)
        })?;
        self.agent.requested |= queued;
        self.changed()
    }
    fn finish_tool(&self, t: &mut V, call: &V, result: &V) -> Result<()> {
        let mut messages = self.a_context(s(&t["taskId"]))?;
        push(
            &mut messages,
            json!({"role":"tool","toolCallId":call["id"],"content":result.to_string()}),
        )?;
        if yes(&result["ok"]) && result["status"] == "verified" {
            if !items(&t["steps"]).iter().any(|x| x["stepId"] == call["id"]) {
                push(
                    &mut t["steps"],
                    json!({"stepId":call["id"],"name":call["name"],"startedAtMs":self.now()}),
                )?
            }
            step_result(
                t,
                s(&call["id"]),
                "completed",
                Some(self.now()),
                summary(s(&call["name"]), "verified"),
                result,
            )?;
        }
        t["pendingCalls"]
            .as_array_mut()
            .ok_or_else(|| safe_error("storage"))?
            .retain(|c| c["id"] != call["id"]);
        t["updatedAtMs"] = json!(self.now());
        self.agent_tx(|| {
            self.save_task(t)?;
            self.save_context(s(&t["taskId"]), &messages)
        })
    }
    fn delegation(&self, t: &V, p: &V, call: &V, op: &V, grant: &V) -> Result<V> {
        if op.is_null() {
            return Ok(V::Null);
        }
        let a = &grant["approval"];
        let automatic = &grant["automatic"];
        let args = &call["arguments"];
        let expiry = policy_deadline(p).min(
            a["expiresAtMs"]
                .as_i64()
                .or_else(|| automatic["expiresAtMs"].as_i64())
                .unwrap_or(i64::MAX),
        );
        let mut auth = json!({"approvalId":a["approvalId"].as_str().map(str::to_owned).unwrap_or_else(||format!("delegated-{}",s(&op["operationId"]))),
            "approvedBy":"policy","source":"policy_delegation","identity":"user","accountKey":t["accountKey"],"chatId":t["chatId"],"parentMessageId":args["parentMessageId"],"maxUses":1,
            "approvedAt":iso(a["approvedAtMs"].as_i64().unwrap_or_else(||self.now()))?,"expiresAt":iso(expiry)?,
            "policyId":p["policyId"],"policyVersion":p["version"],"parametersSha256":call_digest(s(&call["name"]),args),
            "delegationType":if !automatic.is_null(){"automatic_reply"}else if !a.is_null(){"owner_exception"}else{"standing_policy"}});
        if !automatic.is_null() {
            auth["replyRuleId"] = automatic["id"].clone();
            if automatic["kind"] == "follow_up" {
                auth["delegationType"] = json!("automatic_follow_up");
                auth["followUpBinding"] = automatic["binding"].clone();
                auth["ownerOperationId"] = automatic["ownerOperationId"].clone();
            }
        }
        if let Some(body) = args.get("text") {
            auth["text"] = body.clone()
        }
        if let Some(thread) = args.get("threadId") {
            auth["threadId"] = thread.clone();
        }
        Ok(auth)
    }
    // Return true when the scheduler must stop this task. Once dispatch has
    // begun every loss of evidence is unknown, never an automatic retry.
    pub(super) fn execute_tool(&mut self, t: &mut V, p: &V, call: &V) -> Result<bool> {
        let name = s(&call["name"]);
        let args = &call["arguments"];
        let id = s(&call["id"]);
        validate_tool(name, args, self.now())?;
        let grant = self.authorize_tool(t, name, args, p)?;
        if name == "messages_reply" && s(&args["text"]).ends_with(MARKER) {
            // An old, queued approval cannot authorize a different payload.
            // Leave verified/uncertain operations to their original ledgers.
            let key = operation_key(t, name);
            let op = self.agent_operation(&format!("agent-{}", &key[..48]))?;
            if op.is_null() {
                allow(!delegation::managed(t), "请重新核对回复。")?;
                self.agent_tx(|| {
                    self.invalidate(s(&t["accountKey"]), s(&t["chatId"]), Some(s(&t["taskId"])))?;
                    self.request_approval(t, p, name, args, "请重新确认回复正文。")
                })?;
                self.changed()?;
                return Ok(true);
            }
            allow(op["status"] != "prepared", "旧稿已失效，请重新起草。")?;
        }
        if grant["automatic"]["kind"] == "follow_up" {
            self.delegation_check_reactions(t, p, args)?;
        } else if name == "messages_reply" && !grant["automatic"].is_null() {
            match self.verify_reply_reactions(t, p, false)? {
                reactions::Check::Confirmed => {}
                reactions::Check::Requeued => {
                    self.changed()?;
                    return Ok(true);
                }
                reactions::Check::Unknown => {
                    self.agent_tx(|| {
                        self.request_approval(t, p, name, args, "请核对并确认这条回复。")
                    })?;
                    self.changed()?;
                    return Ok(true);
                }
            }
        }
        if let Some(reason) = grant["needsApproval"].as_str() {
            self.agent_tx(|| self.request_approval(t, p, name, args, reason))?;
            self.changed()?;
            return Ok(true);
        }
        let op = self.prepare_operation(t, p, call)?;
        if !op.is_null() {
            match s(&op["status"]) {
                "verified" if name == "messages_react" => {
                    self.complete_reaction(t, &op, &op["result"])?;
                    return Ok(true);
                }
                "verified" if name == "messages_reply" && delegation::managed(t) => {
                    self.record_delegation_reply(t, p, &op, &op["result"])?;
                    return Ok(true);
                }
                "verified" if name == "messages_reply" && human_handling::active(t) => {
                    self.record_assisted_reply(t, p, &op, &op["result"])?;
                    return Ok(true);
                }
                "verified" => {
                    self.finish_tool(t, call, &op["result"])?;
                    return Ok(false);
                }
                "executing" | "unknown" | "accepted" => {
                    extend(
                        t,
                        json!({"status":"unknown","reason":safe_reason("unknown")}),
                    );
                    self.save_task(t)?;
                    return Ok(true);
                }
                "prepared" => {}
                _ => return fail("permission", "此前外部动作已结束，不能自动重放。"),
            }
        }
        let op_id = s(&op["operationId"]);
        self.begin_tool(t, p, name, id, false)?;
        let external = EXTERNAL.contains(&name);
        let mut dispatched = false;
        let outcome = (|| -> Result<V> {
            if !external {
                return self.local_tool(t, name, args, &grant["approval"]);
            }
            self.assert_current_binding()?;
            let auth = self.delegation(t, p, call, &op, &grant)?;
            let ctx = json!({"task":t,"policy":p,"toolName":name,"arguments":args,"operationId":if op.is_null(){id}else{op_id},"authorization":auth,"approval":grant["approval"],"automatic":grant["automatic"]});
            self.agent_recheck(&ctx)?;
            if !op.is_null() {
                self.finish_operation(op_id, "executing", &V::Null)?
            }
            dispatched = true;
            self.external_tool(name, args, &ctx)
        })();
        let result = match outcome {
            Ok(r) => r,
            Err(e) => {
                let uncertain = !op.is_null() && dispatched;
                let status = if uncertain {
                    "unknown"
                } else if self.cancelled() {
                    "cancelled"
                } else {
                    "failed"
                };
                if uncertain {
                    self.finish_operation(
                        op_id,
                        "unknown",
                        &json!({"ok":false,"kind":safe_kind(&e.kind),"status":"unknown"}),
                    )?
                }
                let mut current = self.agent_task(s(&t["taskId"]))?;
                if !current.is_null() {
                    step_result(
                        &mut current,
                        id,
                        status,
                        Some(self.now()),
                        safe_reason(&e.kind),
                        &V::Null,
                    )?;
                    self.save_task(&current)?
                }
                return Err(e);
            }
        };
        if !result["ok"].is_boolean() || result.to_string().len() > 20000 {
            if !op.is_null() {
                self.finish_operation(
                    op_id,
                    "unknown",
                    &json!({"ok":false,"kind":"protocol","status":"unknown"}),
                )?
            }
            return fail("protocol", "工具返回内容过大或不符合契约。");
        }
        let ok = yes(&result["ok"]);
        if !op.is_null() {
            let status = if yes(&result["notDispatched"]) {
                "prepared"
            } else if result["status"] == "verified" && ok {
                "verified"
            } else if result["status"] == "rejected" {
                "rejected"
            } else if result["status"] == "accepted" {
                "accepted"
            } else {
                "unknown"
            };
            if name == "messages_react" && status == "verified" {
                self.complete_reaction(t, &op, &result)?;
                return Ok(true);
            }
            if name == "messages_reply" && status == "verified" && delegation::managed(t) {
                self.record_delegation_reply(t, p, &op, &result)?;
                return Ok(true);
            }
            if name == "messages_reply" && status == "verified" && human_handling::active(t) {
                self.record_assisted_reply(t, p, &op, &result)?;
                return Ok(true);
            }
            // Stopped reactions and delegated messages cannot be resumed.
            // Retire the operation together with its one-shot confirmation.
            let receipt = if status == "prepared"
                && (name == "messages_react" || name == "messages_reply" && delegation::managed(t))
            {
                "rejected"
            } else {
                status
            };
            self.finish_operation(op_id, receipt, &result)?;
            if status != "verified" {
                let msg = if status == "prepared" {
                    "动作未派发，需按当前范围重新核验。"
                } else {
                    summary(name, status)
                };
                step_result(
                    t,
                    id,
                    status,
                    None,
                    msg,
                    &merged(result.clone(), &json!({"status":status})),
                )?;
                if status == "prepared"
                    && reply_action(name)
                    && yes(&result["sourceChanged"])
                    && is_reply_task(t)
                {
                    self.agent_tx(|| self.hold_changed_reply(t))?;
                    self.changed()?;
                    return Ok(true);
                }
                if name == "messages_react" && matches!(status, "prepared" | "rejected") {
                    let reason = if yes(&result["alreadyReacted"]) {
                        "你已在飞书回应，未重复添加。还需要回复吗？"
                    } else if status == "rejected" {
                        "飞书未接受这条表情回应，可改用文字回复。"
                    } else {
                        "暂时无法核对原消息或授权，未添加表情。"
                    };
                    self.hold_reaction(t, reason)?;
                    return Ok(true);
                }
                t["status"] = json!(if matches!(status, "rejected" | "prepared") {
                    "waiting_owner"
                } else {
                    "unknown"
                });
                t["reason"] = json!(match status {
                    "rejected" => "平台拒绝了动作，未自动重试。",
                    "prepared" => safe_reason(s(&result["kind"])),
                    _ => safe_reason("unknown"),
                });
                self.save_task(t)?;
                self.progress()?;
                return Ok(true);
            }
        }
        let msg = if ok {
            summary(name, s(&result["status"]))
        } else {
            safe_reason(s(&result["kind"]))
        };
        step_result(
            t,
            id,
            if ok { "completed" } else { "failed" },
            Some(self.now()),
            msg,
            &result,
        )?;
        if ok && name == "documents_read" {
            let data = &result["data"];
            let doc = s(&args["documentId"]);
            check(
                data.get("documentId").is_none_or(|id| id == doc)
                    && data["sourceUrl"] == p["documentSources"][doc]
                    && !s(&data["text"]).trim().is_empty(),
                "protocol",
                "资料正文或准确来源无法核对。",
            )?;
            t["documentEvidence"][doc] =
                json!({"sourceUrl":data["sourceUrl"],"contentSha256":text_hash(&data["text"])});
        }
        if ok && name == "documents_search" {
            for item in items(&result["data"]["items"]) {
                let doc = s(&item["documentId"]);
                check(
                    contains(&args["documentIds"], doc)
                        && item["sourceUrl"] == p["documentSources"][doc],
                    "protocol",
                    "文档查找返回了未获准或无法核对的来源。",
                )?;
                t["documentEvidence"][doc] = json!({"sourceUrl":item["sourceUrl"],"contentSha256":text_hash(&item["excerpt"])});
            }
        }
        if !ok && one_of(&result["kind"], &["permission", "auth"]) {
            extend(
                t,
                json!({"status":"waiting_owner","reason":safe_reason(s(&result["kind"]))}),
            );
            self.finish_tool(t, call, &json!({"ok":false,"kind":result["kind"]}))?;
            self.changed()?;
            return Ok(true);
        }
        self.save_task(t)?;
        self.agent_base(
            t,
            Some(p),
            !external && one_of(&t["status"], &["waiting_information", "completed"]),
        )?;
        self.finish_tool(t, call, &result)?;
        self.changed()?;
        let verified =
            !op.is_null() && name == "messages_reply" && ok && result["status"] == "verified";
        if verified && !grant["approval"].is_null() {
            self.review_verified(t, &self.agent_operation(op_id)?, p)?
        }
        if !grant["approval"].is_null() {
            let mut a = grant["approval"].clone();
            a["status"] = json!("expired");
            self.save_approval(&a, s(&t["accountKey"]))?;
        }
        if verified && (yes(&p["draftOnly"]) || reply_draft(t, p)) {
            extend(
                t,
                json!({"status":"completed","reason":null,"result":{"summary":if grant["automatic"].is_null(){"已确认发送并核验。"}else{"已自动发送并核验。"},"evidence":{"operationIds":[op_id]}}}),
            );
            self.save_task(t)?;
            self.changed()?;
        }
        Ok(t["status"] != "running")
    }
    pub(super) fn local_tool(&self, t: &mut V, name: &str, args: &V, approval: &V) -> Result<V> {
        let chat = s(&t["chatId"]);
        let account = s(&t["accountKey"]);
        match name {
            "tasks_create" => {
                let key = format!(
                    "commitment:{}",
                    digest(&json!({"parentTask":t["taskId"],"businessKey":args["businessKey"]}))
                );
                let created = if let Some(old) = self
                    .agent_tasks(account, Some(chat))?
                    .into_iter()
                    .find(|x| x["businessKey"] == key)
                {
                    allow(!yes(&old["bodyDeleted"]), "这项任务已删除，无法再次创建。")?;
                    allow(topic::same(t, &old), "事项所属的话题已变化。")?;
                    old
                } else {
                    let mut source =
                        json!({"type":"owner_gui","messageIds":t["source"]["messageIds"]});
                    if !approval.is_null() {
                        source["ownerApprovalId"] = approval["approvalId"].clone()
                    }
                    let mut created = self.new_task(&merged(
                        args.clone(),
                        &json!({"chatId":chat,"businessKey":key,"source":source}),
                    ))?;
                    if let Some(thread) = t.get("threadId") {
                        created["threadId"] = thread.clone();
                        self.save_task(&created)?;
                    }
                    created
                };
                Ok(json!({"ok":true,"data":selected(&created,&["taskId","title","dueAtMs"])}))
            }
            "tasks_update" => {
                let mut target = self.current_task(s(&args["taskId"]))?;
                allow(
                    !delegation::managed(&target)
                        && target["question"].is_null()
                        && target["openQuestion"].is_null()
                        && !human_handling::active(&target),
                    "这项任务仍在等待本人决定。",
                )?;
                allow(
                    !yes(&target["localOnly"])
                        && target["review"].is_null()
                        && target["chatId"] == chat
                        && topic::same(&target, t)
                        && !yes(&target["bodyDeleted"])
                        && target["status"] != "cancelled",
                    "只能更新当前会话未结束的任务。",
                )?;
                if target["status"] == "completed"
                    && args["status"] == "completed"
                    && target["title"] == args["title"]
                    && target["completionCriteria"] == args["completionCriteria"]
                {
                    return Ok(
                        json!({"ok":true,"data":{"taskId":target["taskId"],"status":"completed"},"evidence":target["result"]["evidence"]}),
                    );
                }
                allow(
                    target["status"] != "completed",
                    "已完成的任务不能由模型重新打开。",
                )?;
                let complete = args["status"] == "completed";
                if complete {
                    let known = self.list_messages(chat, None)?;
                    let ids = items(&args["completionMessageIds"]);
                    allow(
                        !ids.is_empty()
                            && ids.iter().all(|id| {
                                has(&t["source"]["messageIds"], id)
                                    && known.iter().any(|m| {
                                        m["messageId"] == *id
                                            && topic::same(m, t)
                                            && !yes(&m["bodyDeleted"])
                                            && !yes(&m["baseline"])
                                            && m["source"] == "peer"
                                    })
                            }),
                        "完成任务必须关联实际后续信息，不能仅依据到期时间。",
                    )?;
                }
                extend(
                    &mut target,
                    selected(args, &["title", "dueAtMs", "completionCriteria", "status"]),
                );
                target["reason"] = json!(if complete {
                    "已根据关联后续消息确认交付。"
                } else {
                    "等待后续信息。"
                });
                target["updatedAtMs"] = json!(self.now());
                if complete {
                    target["result"] = json!({"summary":"交付完成依据已关联。","evidence":{"messageIds":args["completionMessageIds"]}})
                }
                self.save_task(&target)?;
                if target["taskId"] == t["taskId"] {
                    *t = target.clone()
                }
                Ok(
                    json!({"ok":true,"data":{"taskId":target["taskId"],"status":target["status"]},"evidence":{"messageIds":args["completionMessageIds"]}}),
                )
            }
            "tasks_wait" => {
                extend(
                    t,
                    json!({"status":"waiting_information","reason":args["reason"],"dueAtMs":args["dueAtMs"],"result":{"summary":args["reason"]},"updatedAtMs":self.now()}),
                );
                self.save_task(t)?;
                Ok(json!({"ok":true,"data":{"status":t["status"],"dueAtMs":t["dueAtMs"]}}))
            }
            "memory_search" => {
                let notes = self.task_memories(t, s(&args["query"]))?;
                let memories: Vec<_> = notes.iter().map(task_memory).collect();
                Ok(json!({"ok":true,"data":{"memories":memories}}))
            }
            "memory_remember" => {
                let known = self.list_messages(chat, None)?;
                let sources = items(&args["sourceMessageIds"]);
                allow(
                    sources.iter().all(|mid| {
                        has(&t["source"]["messageIds"], mid)
                            && known.iter().any(|m| {
                                m["messageId"] == *mid
                                    && topic::same(m, t)
                                    && !yes(&m["bodyDeleted"])
                            })
                    }),
                    "记忆只能引用当前任务实际可读的来源。",
                )?;
                let hash = digest(&json!({"chatId":chat,"text":args["text"]}));
                let mut removed=self.db.exists("SELECT 1 FROM agent_memory_tombstones WHERE account_key=? AND content_digest=?",[account,&hash])?;
                for mid in sources {
                    removed|=self.db.exists("SELECT 1 FROM agent_memory_source_tombstones WHERE account_key=? AND chat_id=? AND message_id=?",[account,chat,s(mid)])?
                }
                if removed {
                    return Ok(
                        json!({"ok":true,"data":{"category":"knowledge","saved":false,"reason":"deleted_by_owner"}}),
                    );
                }
                let text = learning::knowledge_prose(s(&args["text"]));
                let pending = self.learning_propose(&json!({
                    "accountKey":account,"chatId":chat,"text":text,"category":"knowledge",
                    "verification":"pending","source":{"type":"message","messageIds":sources,"taskId":t["taskId"]},
                    "expiresAtMs":args["expiresAtMs"]
                }))?;
                Ok(
                    json!({"ok":true,"data":{"category":"knowledge","saved":false,"pending":pending}}),
                )
            }
            _ => fail("unsupported", "未支持的本机工具。"),
        }
    }
    // Keep the verified write and its business state in one savepoint. A
    // crash before commit leaves the original operation available only for
    // readback, including for inherited (draft-only) conversation policies.
    fn record_delegation_reply(&self, t: &mut V, p: &V, op: &V, result: &V) -> Result<()> {
        let id = s(&op["operationId"]);
        self.agent_tx(|| {
            let mut receipt = result.clone();
            if let Some(scope) = self.confirmed_delegation_scope(t, p, op, result)? {
                receipt["delegationScope"] = json!(scope);
            }
            self.finish_operation(id, "verified", &receipt)?;
            if let Some(call) = items(&t["pendingCalls"]).iter().find(|c| matches_op(c, op)) {
                let call_id = s(&call["id"]).to_owned();
                step_result(
                    t,
                    &call_id,
                    "completed",
                    Some(self.now()),
                    summary("messages_reply", "verified"),
                    result,
                )?;
            }
            self.invalidate(s(&t["accountKey"]), s(&t["chatId"]), Some(s(&t["taskId"])))?;
            self.save_context(s(&t["taskId"]), &json!([]))?;
            self.delegation_delivered(t, &self.agent_operation(id)?, result)?;
            remove(t, &["delegationDelivery", "autoRuleId"]);
            t["pendingCalls"] = json!([]);
            t["updatedAtMs"] = json!(self.now());
            self.save_task(t)
        })?;
        self.delegation_changed(t, false)
    }
    pub(super) fn reconcile_task(&mut self, mut task: V) -> Result<()> {
        let entry = selected(&task, &["status", "reason"]);
        let terminal = final_state(&task);
        let p = self.receipt_base(&task, None)?;
        let mut verified_reply = None;
        for op_id in self.uncertain_ids(s(&task["taskId"]))? {
            let op = self.agent_operation(&op_id)?;
            let name = match s(&op["toolName"]) {
                "messages_reply" => "messages_reconcile",
                "messages_react" => "messages_react_reconcile",
                "calendar_create" => "calendar_reconcile",
                _ => {
                    return fail(
                        "permission",
                        "缺少可核对的操作收据，请本人关联原平台结果；不会重复发送或建会。",
                    );
                }
            };
            allow(
                op["accountKey"] == task["accountKey"] && op["chatId"] == task["chatId"],
                "本人账号或操作账本已变化。",
            )?;
            let id = self.id();
            self.begin_tool(&mut task, &p, name, &id, true)?;
            let mut args = op["arguments"].clone();
            args["operationId"] = json!(op_id);
            let ctx = json!({"operationId":op_id,"task":task,"policy":p,"toolName":name,"arguments":args});
            let readback = (|| -> Result<V> {
                self.assert_current_binding()?;
                self.agent_recheck(&ctx)?;
                let result = self.external_tool(name, &args, &ctx)?;
                self.agent_recheck(&ctx)?;
                Ok(result)
            })();
            let result = match readback {
                Ok(v) => v,
                Err(err) => {
                    step_result(
                        &mut task,
                        &id,
                        if self.cancelled() {
                            "cancelled"
                        } else {
                            "failed"
                        },
                        Some(self.now()),
                        safe_reason(&err.kind),
                        &V::Null,
                    )?;
                    self.save_task(&task)?;
                    return Err(err);
                }
            };
            let verified = yes(&result["ok"]) && result["status"] == "verified";
            step_result(
                &mut task,
                &id,
                if verified { "completed" } else { "unknown" },
                Some(self.now()),
                if verified {
                    "已有外部操作已精确核对。"
                } else {
                    "已有外部操作尚未完整核对。"
                },
                &selected(&result, &["evidence"]),
            )?;
            self.save_task(&task)?;
            let call = items(&task["pendingCalls"])
                .iter()
                .find(|c| matches_op(c, &op))
                .cloned();
            if verified {
                if op["toolName"] == "messages_react" {
                    return self.complete_reaction(&mut task, &op, &result);
                }
                if op["toolName"] == "messages_reply"
                    && delegation::managed(&task)
                    && !terminal
                    && !yes(&task["bodyDeleted"])
                {
                    return self.record_delegation_reply(&mut task, &p, &op, &result);
                }
                if op["toolName"] == "messages_reply"
                    && human_handling::active(&task)
                    && !terminal
                    && !yes(&task["bodyDeleted"])
                {
                    return self.record_assisted_reply(&mut task, &p, &op, &result);
                }
                self.finish_operation(&op_id, "verified", &result)?;
                self.review_verified(&task, &self.agent_operation(&op_id)?, &p)?;
                if op["toolName"] == "messages_reply"
                    && is_reply_task(&task)
                    && (yes(&p["draftOnly"])
                        || reply_draft(&task, &p)
                        || topic::taken_over(&p, &task))
                {
                    verified_reply = Some(op_id.clone());
                }
                if let Some(call) = call {
                    self.finish_tool(&mut task, &call, &result)?
                }
            } else if op["toolName"] == "calendar_create"
                && yes(&result["resumeSafe"])
                && yes(&result["notDispatchedInvite"])
                && !terminal
                && !yes(&task["bodyDeleted"])
            {
                self.agent_tx(|| {
                    if call.is_some() {
                        self.finish_operation(&op_id, "prepared", &result)?;
                        extend(
                            &mut task,
                            json!({"status":"queued","reason":"已核对原日程，将按当前授权继续尚未派发的邀请。"}),
                        );
                        self.save_task(&task)
                    } else {
                        let mut approval = self.request_approval(
                            &mut task,
                            &p,
                            "calendar_create",
                            &op["arguments"],
                            "原日程已创建，邀请尚未派发；任务已有新信息，请审阅是否继续原邀请。",
                        )?;
                        approval["resumeOperationId"] = json!(op_id);
                        self.save_approval(&approval, s(&task["accountKey"]))
                    }
                })?;
                return Ok(());
            } else {
                if !terminal {
                    extend(
                        &mut task,
                        json!({"status":"unknown","reason":safe_reason("unknown")}),
                    )
                }
                return self.save_task(&task);
            }
        }
        if terminal {
            extend(&mut task, entry)
        } else if yes(&task["bodyDeleted"]) {
            extend(
                &mut task,
                json!({"status":"cancelled","reason":"已有外部结果已核对，本机正文已删除，不重新执行任务。"}),
            )
        } else if let Some(id) = verified_reply {
            // A verified one-shot reply has no next model step. In particular
            // a later handoff must never resume the old draft.
            return self.agent_tx(|| {
                self.invalidate(
                    s(&task["accountKey"]),
                    s(&task["chatId"]),
                    Some(s(&task["taskId"])),
                )?;
                self.save_context(s(&task["taskId"]), &json!([]))?;
                extend(
                    &mut task,
                    json!({"status":"completed","reason":null,"pendingCalls":[],
                    "result":{"summary":"已核验发送结果。","evidence":{"operationIds":[id]}}}),
                );
                self.save_task(&task)
            });
        } else {
            extend(
                &mut task,
                json!({"status":"queued","reason":"已有外部结果已核对，继续剩余步骤。"}),
            )
        }
        self.save_task(&task)
    }
}
