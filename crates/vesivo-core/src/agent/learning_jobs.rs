use super::*;

pub const REPLY_REVIEW_PROMPT: &str = concat!(
    include_str!("../learning/principles.txt"),
    include_str!("../learning/knowledge.txt"),
    include_str!("../learning/reply_review.txt")
);

pub(super) enum FocusUpdate {
    Review(&'static str),
    Dismiss,
}

impl Service {
    pub(super) fn run_learning(&mut self, next: &V) -> Result<bool> {
        let manual = yes(&next["learning"]["manual"]);
        let job = self.agent_tx(|| {
            let mut job=self.new_task(&json!({"chatId":next["chatId"],"businessKey":next["key"],"title":if manual{"手动总结"}else{"定期总结"},"instruction":"","completionCriteria":"","source":{"type":"message","messageIds":[]}}))?;
            job["learning"] = next["learning"].clone();
            if let Some(selected) = next["learning"].get("selection") {
                job["title"] = json!("提炼记忆");
                job["source"]["messageIds"] = json!(items(&selected["samples"]).iter().map(|r|&r["id"]).collect::<Vec<_>>());
            }
            self.save_task(&job)?;
            Ok(job)
        })?;
        // Disabled autonomous processing can only be bypassed by this one
        // in-memory invocation. No previous task ledger grants such consent.
        if manual {
            self.agent.manual_run = json!({"taskId":job["taskId"],"binding":next["binding"],"policy":{"policyId":job["taskId"],"version":1,"usage":zero_usage(),"readGrantId":next["learning"]["grantId"],"modelFingerprint":next["learning"]["modelFingerprint"]}});
        }
        let id = job["taskId"].clone();
        let result = self.run_task(job);
        self.agent.manual_run = V::Null;
        result?;
        Ok(self.agent_task(s(&id))?["status"] == "completed")
    }
    fn infer_learning(&mut self, job: &V, p: &V, messages: V, examples: &V) -> Result<V> {
        let (task, buffer) = self.learning_input(job, p, examples)?;
        self.learning_step(Stage::Model);
        let reply = self.infer_parts(
            &task,
            p,
            &messages,
            Some("memory_search"),
            inference::ImageInput::Complete(&buffer.parts),
        )?;
        if !buffer.parts.is_empty() {
            self.learning_image_grant(&task, p)?;
        }
        Ok(reply)
    }
    pub(super) fn summarize(&mut self, job: V, p: &V) -> Result<()> {
        if let Some(selected) = job["learning"].get("selection") {
            let data = self.conversation_payload(selected)?;
            let messages = json!([{"role":"system","content":SUMMARY_PROMPT},{"role":"user","content":data.to_string()}]);
            let reply = self.infer_learning(&job, p, messages, &V::Null)?;
            let current = self.agent_task(s(&job["taskId"]))?;
            self.agent_base(&current, Some(p), false)?;
            allow(
                self.conversation_payload(selected)? == data,
                "原文已变化，请重新选择。",
            )?;
            self.learning_step(Stage::Validate);
            self.conversation_finish(&current, &data, &reply)?;
            self.learning_step(Stage::Commit);
            return self.progress();
        }
        let examples = self.learning_examples(&job, p)?;
        if yes(&job["learning"]["manual"]) || job["learning"].get("imagePlanHash").is_some() {
            allow(
                items(&examples).len() == items(&job["learning"]["samples"]).len(),
                "样本已变化。",
            )?;
        }
        if items(&examples).is_empty() {
            self.learning_finish(
                &job,
                &examples,
                &json!({"role":"assistant","content":"{\"notes\":[]}"}),
                &[],
            )?;
        } else {
            let (messages, hints) = self.learning_request(&job, &examples)?;
            let reply = self.infer_learning(&job, p, messages, &examples)?;
            let current = self.agent_task(s(&job["taskId"]))?;
            self.agent_base(&current, Some(p), false)?;
            allow(
                digest(&examples) == digest(&self.learning_examples(&current, p)?),
                "样本已变化。",
            )?;
            self.learning_step(Stage::Validate);
            self.learning_finish(&current, &examples, &reply, &hints)?;
        }
        self.learning_step(Stage::Commit);
        self.progress()
    }
    pub(super) fn review_verified(&mut self, t: &V, op: &V, p: &V) -> Result<()> {
        self.agent.requested |= self.queue_verified_review(t, op, p)?;
        Ok(())
    }
    pub(super) fn queue_verified_review(&self, t: &V, op: &V, p: &V) -> Result<bool> {
        if op["toolName"] != "messages_reply"
            || op["status"] != "verified"
            || s(&op["arguments"]["text"]).is_empty()
            || yes(&t["bodyDeleted"])
            || p["version"] != op["policyVersion"]
            || p["policyId"] != op["policyId"]
        {
            return Ok(false);
        }
        let account = s(&t["accountKey"]);
        let chat = s(&t["chatId"]);
        let mid = op["result"]["data"]
            .get("platformMessageId")
            .unwrap_or(&op["result"]["evidence"]["platformMessageId"]);
        if yes(&p["draftOnly"])
            && stable_id(mid)
            && op["accountKey"] == *account
            && op["chatId"] == *chat
            && op["taskId"] == t["taskId"]
            && !self.task_extraction(account)?.is_null()
            && self.verified_owner_reply(op, mid)?
        {
            self.queue_extraction(
                p,
                &json!({"messageId":mid,"text":no_marker(&op["arguments"]["text"]),
                "parentId":op["arguments"]["parentMessageId"],"threadId":op["arguments"]["threadId"],"createTimeMs":op["createdAtMs"]}),
                Some(s(&op["operationId"])),
            )?;
        }
        let Some(a) = self.approvals(account)?.into_iter().find(|a| {
            !s(&a["draft"]).is_empty()
                && a["taskId"] == t["taskId"]
                && a["digest"] == op["digest"]
                && a["policyId"] == op["policyId"]
                && a["policyVersion"] == op["policyVersion"]
                && a["turn"] == reply_turn(t)
                && a["status"] == "approved"
        }) else {
            return Ok(false);
        };
        let at = n(&op["createdAtMs"]);
        if self.learning_active(p, at)? {
            self.learning_add(
                p,
                "edit",
                s(&op["operationId"]),
                at,
                Some(s(&a["approvalId"])),
            )?;
            return Ok(false);
        }
        let key = format!("review:{}", s(&a["approvalId"]));
        if self
            .agent_tasks(account, Some(chat))?
            .iter()
            .any(|t| t["businessKey"] == key)
        {
            return Ok(false);
        }
        let draft = no_marker(&a["draft"]);
        let actual = no_marker(&op["arguments"]["text"]);
        if !valid_reply_text(&a["draft"])
            || !valid_reply_text(&op["arguments"]["text"])
            || draft == actual
        {
            return Ok(false);
        }
        self.agent_tx(|| {
            let mut job=self.new_task(&json!({"chatId":chat,"businessKey":key,"title":"回复复盘","instruction":"对照草稿与本人回复，提炼可复用的知识和个人偏好。","completionCriteria":"生成待确认的记忆建议。","source":{"type":"message","messageIds":[]}}))?;
            let ids = items(&t["source"]["messageIds"]);
            job["review"] = json!({"draft":draft,"actual":actual,"atMs":at,"operationId":op["operationId"],"origin":t["taskId"],"modelFingerprint":p["modelFingerprint"],"grantId":p["readGrantId"],"policyId":p["policyId"],"activatedAtMs":p["activatedAtMs"],"sourceIds":&ids[ids.len().saturating_sub(2)..]});
            if let Some(incoming) = a.get("incoming") {
                job["review"]["incoming"] = incoming.clone()
            }
            self.save_task(&job)
        })?;
        Ok(true)
    }
    fn review_source(&self, t: &V, p: &V) -> Result<Vec<(String, V)>> {
        let r = &t["review"];
        let chat = s(&t["chatId"]);
        self.agent_chat(chat)?;
        let grant = self
            .grants()?
            .into_iter()
            .find(|g| g["grantId"] == r["grantId"] && contains(&g["chatIds"], chat))
            .unwrap_or_default();
        let after = n(&grant["earliestReadSec"]).saturating_mul(1000);
        allow(
            yes(&p["enabled"])
                && yes(&p["modelConsent"])
                && !yes(&p["revoked"])
                && !yes(&p["readBlocked"])
                && policy_deadline(p) > self.now()
                && p["policyId"] == r["policyId"]
                && p["activatedAtMs"] == r["activatedAtMs"]
                && p["readGrantId"] == r["grantId"]
                && p["modelFingerprint"] == r["modelFingerprint"]
                && p["modelFingerprint"] == self.model["fingerprint"]
                && grant["decision"] == "allowed"
                && read_deadline(&grant) > self.now()
                && n(&r["atMs"]) >= after,
            "复盘的读取或模型范围已变化。",
        )?;
        let mut known = self.list_messages(chat, None)?;
        known.retain(|m| {
            m["chatId"] == chat
                && !yes(&m["bodyDeleted"])
                && !yes(&m["deleted"])
                && n(&m["createTimeMs"]) >= after
        });
        if !r["messageId"].is_null() {
            let binding = self.binding()?;
            allow(
                known.iter().any(|m| {
                    m["messageId"] == r["messageId"]
                        && !yes(&m["baseline"])
                        && m["source"] == "self_unattributed"
                        && m["text"] == r["actual"]
                        && m["sender"]["id"] == binding["userOpenId"]
                }),
                "原消息已不可用。",
            )?;
        } else {
            let op = self.agent_operation(s(&r["operationId"]))?;
            allow(
                op["status"] == "verified"
                    && op["taskId"] == r["origin"]
                    && op["chatId"] == chat
                    && op["accountKey"] == t["accountKey"]
                    && !s(&op["arguments"]["text"]).is_empty()
                    && r["actual"] == no_marker(&op["arguments"]["text"]),
                "回复尚未核验。",
            )?;
        }
        Ok(known
            .iter()
            .filter(|m| {
                has(&r["sourceIds"], &m["messageId"])
                    && m["source"] == "peer"
                    && text(&m["text"], 4000)
            })
            .map(|m| (head(s(&m["text"]), 500), learning::review_link(m)))
            .collect())
    }
    pub(super) fn run_review(&self, t: V, p: &V) -> Result<()> {
        let r = &t["review"];
        let evidence = self.review_source(&t, p)?;
        let incoming: Vec<_> = evidence.iter().map(|(text, _)| text).collect();
        let links: Vec<_> = evidence.iter().map(|(_, link)| link).collect();
        let data = json!({"incoming":incoming,"draft":r["draft"],"actual":r["actual"]});
        let messages = json!([{"role":"system","content":REPLY_REVIEW_PROMPT},{"role":"user","content":data.to_string()}]);
        let message = self.infer(&t, p, &messages, Some("memory_search"))?;
        let mut current = self.agent_task(s(&t["taskId"]))?;
        self.agent_base(&current, Some(p), false)?;
        allow(
            self.review_source(&current, p)? == evidence,
            "复盘原文已变化，未保存记忆。",
        )?;
        let invalid = || Error::new("protocol", "复盘结果格式无效，未保存记忆。");
        if message["role"] != "assistant"
            || message
                .get("toolCalls")
                .is_some_and(|v| !v.is_array() || !items(v).is_empty())
            || !text(&message["content"], 16_000)
        {
            return Err(invalid());
        }
        let notes = learning::conversation::review_notes(s(&message["content"]), &data)
            .ok_or_else(invalid)?;
        let ids = if r["messageId"].is_null() {
            json!([])
        } else {
            json!([r["messageId"]])
        };
        self.agent_tx(|| {
            let mut proposed = false;
            for note in &notes {
                if note.category == "knowledge" && incoming.is_empty() {
                    continue;
                }
                let proposal = merged(note.body.clone(), &json!({
                    "accountKey":t["accountKey"],"chatId":t["chatId"],"category":note.category,
                    "source":{"type":"reply_review","messageIds":ids,"taskId":t["taskId"],"citations":links}
                }));
                proposed |= self.learning_propose(&proposal)?;
            }
            extend(
                &mut current,
                json!({"status":"completed","updatedAtMs":self.now(),"result":{"summary":if proposed{"复盘完成，请在记忆页逐条确认。"}else{"没有新增建议。"}}}),
            );
            self.save_task(&current)
        })?;
        self.progress()
    }
    fn focus_draft_context(&self, x: &V) -> Result<V> {
        let sources = items(&x["sources"]);
        let target = sources.last().ok_or_else(|| safe_error("permission"))?;
        let originals = self.list_messages(s(&x["chatId"]), Some(&x["sources"]))?;
        // Keep the text window for ordinary items. Pictures and their
        // captions can span the whole set of sources cited by this item.
        let cited = if originals
            .iter()
            .any(|m| vision::visual(m) || crate::cloud::attached(m))
        {
            sources
        } else {
            &sources[sources.len().saturating_sub(8)..]
        };
        let msg = originals
            .iter()
            .find(|m| m["messageId"] == *target)
            .ok_or_else(|| safe_error("permission"))?;
        allow(
            yes(&msg["eligibleForReply"])
                && originals.iter().all(|m| topic::same(msg, m))
                && (!topic::required(&self.agent_chat(s(&x["chatId"]))?)
                    || topic::valid(&msg["threadId"]))
                && msg["source"] == "peer"
                && !yes(&msg["baseline"])
                && !yes(&msg["bodyDeleted"])
                && !yes(&msg["deleted"])
                && vision::reply_input(msg),
            "无法核实原消息。",
        )?;
        let mut fields = json!({"source":{"type":"message","messageIds":cited},
            "focusDraft":{"itemId":x["itemId"],"ruleId":x["ruleId"],"at":x["at"],"target":target,"body":vision::content_hash(msg)},
            "incoming":head(vision::content(msg),600),"trigger":"owner"});
        extend(&mut fields, selected(msg, &["threadId"]));
        Ok(fields)
    }
    pub(super) fn review_focus_for_message(&self, a: &str, chat: &str, m: &V) -> Result<()> {
        self.change_focus_drafts(
            a,
            chat,
            FocusUpdate::Review("讨论中已有新消息，请重新核对"),
            None,
            Some(m),
        )
    }
    pub(super) fn update_focus_drafts(
        &self,
        a: &str,
        chat: &str,
        change: FocusUpdate,
        item: Option<&str>,
    ) -> Result<()> {
        self.change_focus_drafts(a, chat, change, item, None)
    }
    fn change_focus_drafts(
        &self,
        a: &str,
        chat: &str,
        change: FocusUpdate,
        item: Option<&str>,
        message: Option<&V>,
    ) -> Result<()> {
        for mut t in self.agent_tasks(a, Some(chat))? {
            if t["focusDraft"].is_null()
                || message.is_some_and(|m| !topic::same(m, &t))
                || final_state(&t)
                || t["status"] == "unknown"
                || item.is_some_and(|id| t["focusDraft"]["itemId"] != id)
                || self.uncertain(s(&t["taskId"]))?
            {
                continue;
            }
            if human_handling::active(&t) && matches!(change, FocusUpdate::Review(_)) {
                // A new watch summary must not replace the owner's original
                // request or let it be redrafted against a different target.
                if !human_handling::held(&t) || t["rewrite"].is_object() {
                    self.return_to_human(&mut t, false)?;
                }
                continue;
            }
            self.invalidate(a, chat, Some(s(&t["taskId"])))?;
            if let FocusUpdate::Review(reason) = change {
                hold_for_owner(&mut t, "focus", reason, self.now());
                // Refresh the visible target, never the old approval. A new
                // draft still needs a separate, explicit owner action.
                if let Some(id) = item {
                    let x = self.focus_item(a, id)?;
                    if x["chatId"] == chat && x["ruleId"] == t["focusDraft"]["ruleId"] {
                        extend(&mut t, self.focus_draft_context(&x)?);
                        remove(
                            &mut t,
                            &["imageSources", "contextMessageIds", "imageFollowUps"],
                        );
                    }
                }
            } else {
                remove(&mut t, &["rewrite"]);
                extend(
                    &mut t,
                    json!({"status":"cancelled","reason":"已忽略关注事项","pendingCalls":[]}),
                );
                inc(&mut t, "informationVersion", 1);
            }
            self.save_context(s(&t["taskId"]), &json!([]))?;
            self.save_task(&t)?;
        }
        Ok(())
    }
    pub(super) fn focus_request(&mut self, m: &str, p: &V) -> Result<V> {
        let a = self.agent_owner()?;
        let chat = s(&p["chatId"]);
        match m {
            "agent.focusList" => return self.focus_list(p),
            "agent.focusSource" => return self.focus_source(p),
            "agent.focusSave" => {
                allow(model_ready(&self.model), "请先核对模型。")?;
                valid(chat_id(&p["chatId"]), "群标识无效。")?;
                let old = self.focus_rule(&a, chat)?;
                self.agent_tx(|| {
                    self.focus_configure(p)?;
                    self.update_focus_drafts(&a, chat, FocusUpdate::Review("关注已更新"), None)
                })?;
                if yes(&p["notify"]) && !yes(&old["notify"]) {
                    self.focus_alert.set(Some("request"))
                }
            }
            "agent.focusManage" => {
                fields(p, &["chatId", "action"], &[])?;
                valid(
                    chat_id(&p["chatId"]) && one_of(&p["action"], &["remove", "retry"]),
                    "关注操作无效。",
                )?;
                if p["action"] == "retry" {
                    self.focus_retry(chat)?
                } else {
                    self.agent_tx(|| {
                        self.focus_remove(&a, chat, true)?;
                        self.update_focus_drafts(&a, chat, FocusUpdate::Review("已取消关注"), None)
                    })?
                }
            }
            "agent.focusAction" => {
                let x = self.focus_action(p)?;
                let id = s(&x["itemId"]);
                let chat = s(&x["chatId"]);
                if p["action"] == "draft" {
                    let mut pol = self.policy(&a, chat)?;
                    allow(
                        !yes(&pol["takenOver"]) || pol["autoUntil"].is_i64(),
                        "此群由你回复，代理已暂停起草。",
                    )?;
                    allow(
                        contains(&pol["actions"], "reply")
                            && includes_chat(
                                s(&self.reply_settings(&a)?["scope"]),
                                &self.agent_chat(chat)?,
                            ),
                        "请先允许该群起草回复。",
                    )?;
                    let fields = self.focus_draft_context(&x)?;
                    let drafts = self.agent_tasks(&a, Some(chat))?;
                    allow(
                        !drafts.iter().any(|t| {
                            t["status"] == "cancelled"
                                && t["ownerSpokeAtMs"].is_i64()
                                && t["focusDraft"] == fields["focusDraft"]
                        }),
                        "你已在群里发言，这条动态的草稿已取消。",
                    )?;
                    let existing = drafts
                        .into_iter()
                        .find(|t| t["focusDraft"]["itemId"] == id && !final_state(t));
                    self.agent_tx(||{
                        if topic::taken_over(&pol, &fields) {
                            // The owner asked to draft a watched message after
                            // speaking. Keep the quiet window for auto-send.
                            pol["takenOver"]=json!(false);
                            self.save_policy(&pol)?;
                        }
                        if let Some(t)=existing {
                            check(t["status"]=="waiting_owner" && t["ownerReview"]=="focus"
                                && t["focusDraft"]==fields["focusDraft"],"conflict","已有该事项的回复，请到待处理核对。")?;
                            return self.inbox_action(&json!({"taskId":t["taskId"],"version":t["informationVersion"],"action":"redraft","note":""}));
                        }
                        let mut t=self.new_task(&json!({"chatId":chat,"businessKey":format!("focus-reply:{}",self.id()),"title":"主动回复关注事项","instruction":"由本人主动要求起草，仅供逐条确认。","completionCriteria":"本人决定是否发送。","source":fields["source"]}))?;
                        extend(&mut t,fields);
                        t["renewedAtMs"]=json!(self.now());
                        self.save_task(&t)
                    })?;
                    self.agent_kick();
                } else if p["action"] == "ignore" {
                    self.update_focus_drafts(&a, chat, FocusUpdate::Dismiss, Some(id))?
                }
            }
            _ => return fail("unsupported", "不支持的关注操作。"),
        }
        let result = self.changed();
        self.focus_alert.set(None);
        result?;
        Ok(V::Null)
    }
    pub(super) fn analyze_focus(&mut self, batch: &V, mut trace: Trace) -> Result<()> {
        let rule = &batch["rule"];
        let a = s(&rule["accountKey"]);
        let chat = s(&rule["chatId"]);
        let mut job = V::Null;
        self.agent.deadline =
            Some((self.now() + FOCUS_TIMEOUT_MS).min(rule["until"].as_i64().unwrap_or(i64::MAX)));
        let result = (|| -> Result<Option<Code>> {
            job = self.agent_tx(|| {
                let mut j=self.new_task(&json!({"chatId":chat,"businessKey":format!("focus-analysis:{}",self.id()),"title":"群动态分析","instruction":"","completionCriteria":"","source":{"type":"message","messageIds":[]}}))?;
                j["focusAnalysis"] = rule["ruleId"].clone();
                extend(&mut j, selected(&batch["fresh"][0], &["threadId"]));
                let images=vision::sources(items(&batch["fresh"]));
                self.bind_cloud(&mut j,&items(&batch["fresh"]).iter().collect::<Vec<_>>())?;
                if !items(&images).is_empty() || j["cloudGeneration"].is_string(){
                    j["contextMessageIds"]=V::Array(items(&batch["fresh"]).iter().map(|m|m["messageId"].clone()).collect());
                    j["imageSources"]=images;
                }
                j["status"] = json!("running");
                self.save_task(&j)?;
                Ok(j)
            })?;
            let p = self.agent_base(&job, None, false)?;
            self.focus_check(rule)?;
            let mut images = self.image_job(&job, &p);
            trace.step(Stage::Model, self.now());
            let msg = match self.infer_images(
                &job,
                &p,
                &batch["messages"],
                Some("memory_search"),
                &mut images,
            )? {
                ImageStep::Ready(message) => message,
                ImageStep::Wait(at) => {
                    self.focus_check(rule)?;
                    self.focus_defer(batch, at)?;
                    self.defer_images(images, at);
                    // A read-credit wait is a continuation, not a failed
                    // analysis or an additional attempt in the history.
                    return Ok(None);
                }
            };
            self.agent_base(&job, Some(&p), false)?;
            // The batch is consumed only if updating its related drafts also
            // succeeds. A failed save must still be available for owner retry.
            let result = self.agent_tx(|| {
                let result = self.focus_finish(batch, &msg, &mut trace)?;
                for item in items(&result["updates"]) {
                    self.update_focus_drafts(
                        a,
                        chat,
                        FocusUpdate::Review("关注动态已更新"),
                        Some(s(item)),
                    )?
                }
                Ok(result)
            })?;
            if yes(&result["notify"]) {
                self.focus_alert.set(Some("urgent"))
            }
            Ok(Some(if items(&result["updates"]).is_empty() {
                Code::NoChange
            } else {
                Code::Ok
            }))
        })();
        self.agent.deadline = None;
        if !job.is_null() {
            self.db.execute(
                "DELETE FROM agent_contexts WHERE task_id=?",
                [s(&job["taskId"])],
            )?;
            self.db.execute(
                "DELETE FROM agent_tasks WHERE task_id=?",
                [s(&job["taskId"])],
            )?;
        }
        match result {
            Ok(None) => {}
            Ok(Some(code)) => {
                self.finish_focus_trace(a, trace, code);
            }
            Err(error) => {
                let code = self.focus_analysis_error(&mut trace, &job, &error);
                if self.focus_rule(a, chat)?["ruleId"] == rule["ruleId"] {
                    self.atomic(|| {
                        self.focus_transition(batch, "failed")?;
                        self.focus_failed(a, chat, trace, code)
                    })?;
                } else {
                    self.finish_focus_trace(a, trace, code);
                }
            }
        }
        let changed = self.progress();
        self.focus_alert.set(None);
        changed
    }
}
