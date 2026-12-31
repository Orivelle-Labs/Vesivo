//! The owner acts on the exact revision displayed in the task details.
//! The only entry point that can record permission to speak is confirm.
use super::*;

const INVALID: &str = "当前步骤不支持此操作。";
const STALE: &str = "委托已更新，请查看最新内容。";
const SOURCE_CHANGED: &str = "相关会话或消息已变化，请重新生成计划。";

pub fn valid_delegation_request(p: &V) -> bool {
    let reference = || stable_id(&p["taskId"]) && integer(&p["version"], 0, MAX_INT);
    let change = |optional: &[&str]| {
        reference() && fields(p, &["action", "taskId", "version"], optional).is_ok()
    };
    match s(&p["action"]) {
        "plan" => {
            let sources = ["messageId", "focusItemId", "sourceTaskId", "suggestionId"];
            fields(
                p,
                &["action", "instruction"],
                &[
                    "chatId",
                    "messageId",
                    "focusItemId",
                    "sourceTaskId",
                    "suggestionId",
                    "taskId",
                    "version",
                ],
            )
            .is_ok()
                && text(&p["instruction"], 4000)
                && (p.get("taskId").is_none() && p.get("version").is_none() || reference())
                && p.get("chatId").is_none_or(chat_id)
                && sources.iter().filter(|&&k| p.get(k).is_some()).count() <= 1
                && sources.iter().all(|&k| p.get(k).is_none_or(stable_id))
                && (p.get("messageId").is_none() || chat_id(&p["chatId"]))
        }
        "dismiss" => {
            fields(p, &["action", "suggestionId"], &[]).is_ok() && stable_id(&p["suggestionId"])
        }
        "continue" => change(&["note"]) && text(&p["note"], 4000),
        "readFeedback" | "reviewFeedback" => change(&[]),
        "answer" => {
            change(&["note", "chatId"])
                && text(&p["note"], 4000)
                && p.get("chatId").is_none_or(chat_id)
        }
        "confirm" => {
            change(&["text"])
                && p.get("text").is_none_or(|x| {
                    text(x, 4000) && valid_reply_text(x) && !s(x).contains("（由 Vesivo 代回复）")
                })
        }
        "decline" | "pause" | "resume" | "cancel" | "complete" | "personal" | "recheck"
        | "archive" | "refresh" => change(&[]),
        _ => false,
    }
}

impl Service {
    fn delegation_current(&self, p: &V) -> Result<V> {
        let t = self.agent_task(s(&p["taskId"]))?;
        check(
            managed(&t)
                && t["accountKey"] == self.local_owner()?
                && t["informationVersion"] == p["version"]
                && !yes(&t["bodyDeleted"])
                && !one_of(&t["status"], &["completed", "cancelled"]),
            "conflict",
            STALE,
        )?;
        Ok(t)
    }

    pub(in crate::agent) fn delegation_request(&mut self, p: &V) -> Result<V> {
        valid(valid_delegation_request(p), "委托参数无效。")?;
        let account = self.local_owner()?;
        let receipt = match s(&p["action"]) {
            "reviewFeedback" | "readFeedback" => self.agent_tx(|| self.feedback_change(p))?,
            "plan" | "continue" => {
                self.agent_owner()?;
                allow(
                    !self.paused
                        && !self.sleeping
                        && !self.maintenance
                        && yes(&self.aget("enabled", json!(false))?)
                        && model_ready(&self.model),
                    "请先确认会话授权和模型设置。",
                )?;
                let mut receipt = V::Null;
                self.analysis_only(|v| {
                    receipt = v.delegation_plan(&account, p)?;
                    Ok(())
                })?;
                receipt
            }
            "dismiss" => {
                self.dismiss_delegation_suggestion(&account, s(&p["suggestionId"]))?;
                V::Null
            }
            "recheck" => {
                let t = self.delegation_current(p)?;
                allow(
                    t["status"] == "unknown"
                        && self.uncertain(s(&t["taskId"]))?
                        && self.delegation_platform_id(&t)?.is_some(),
                    INVALID,
                )?;
                self.reconcile_task(t)?;
                selected(p, &["taskId"])
            }
            _ => self.agent_tx(|| self.delegation_change(p))?,
        };
        self.changed()?;
        if p["action"] != "readFeedback" && !self.paused && !self.sleeping {
            self.agent_kick();
        }
        Ok(receipt)
    }

    fn delegation_plan(&self, account: &str, p: &V) -> Result<V> {
        let mut request = if p["action"] == "continue" {
            self.completed_origin(p)?;
            json!({"instruction":s(&p["note"]).trim(), "previousTaskId":p["taskId"]})
        } else {
            p.clone()
        };
        remove(&mut request, &["action", "taskId", "version"]);
        request["instruction"] = json!(s(&request["instruction"]).trim());
        let edit = p["action"] == "plan" && p.get("taskId").is_some();
        if edit {
            let t = self.delegation_current(p)?;
            if request.as_object().is_some_and(|o| o.len() == 1) {
                extend(&mut request, t["delegationState"]["source"].clone());
            }
            allow(
                t["delegationState"]["confirmedAt"].is_null()
                    && one_of(
                        &t["delegation"]["stage"],
                        &["first", "observe", "clarify", "paused", "failed"],
                    )
                    && !self.uncertain(s(&t["taskId"]))?,
                INVALID,
            )?;
        }
        let hash = digest(&request);
        if let Some(t) = self.agent_tasks(account, None)?.iter().rev().find(|t| {
            managed(t)
                && !yes(&t["bodyDeleted"])
                && t["taskId"] != p["taskId"]
                && !one_of(&t["status"], &["completed", "cancelled"])
                && t["delegationState"]["key"] == hash
        }) {
            return Ok(json!({"taskId":t["taskId"],"existing":true}));
        }
        let input = self.delegation_plan_input(&request)?;
        let mut plan = if let Some(question) = input.address_question() {
            question
        } else {
            let answer = self.delegation_infer(
                &input.anchor,
                planning::DELEGATION_PLAN_PROMPT,
                &input.body,
                &input.bindings,
            )?;
            input.decode(&answer)?
        };
        self.agent_tx(|| {
            check(input.valid(self)?, "conflict", SOURCE_CHANGED)?;
            if let Some(draft) = plan["draft"].as_str() {
                let clean = self.polish_generated_salutation(
                    account,
                    s(&plan["chatId"]),
                    plan["messageId"].as_str().filter(|_| plan["messageId"] == input.address_source),
                    draft,
                    s(&request["instruction"]),
                )?;
                plan["draft"] = json!(clean);
                check(
                    text(&plan["draft"], 4000) && valid_reply_text(&plan["draft"])
                        && !planning::untrusted_instruction(s(&plan["draft"])),
                    "protocol",
                    "请重新拟定委托正文。",
                )?;
            }
            let mut t = if edit {
                let mut t = self.delegation_current(p)?;
                self.retire_delegation_send(&mut t)?;
                remove(
                    &mut t,
                    &[
                        "question",
                        "suggestions",
                        "pauseSource",
                        "trigger",
                        "result",
                        "threadId",
                        "sourceMessages",
                    ],
                );
                t
            } else {
                self.new_task(&json!({"businessKey":format!("delegate:{}",self.id()),
                    "chatId":s(&plan["chatId"]),"source":{"type":"owner_gui","messageIds":[]}}))?
            };
            let now = self.now();
            t["instruction"] = request["instruction"].clone();
            t["delegation"] = selected(
                &plan,
                &[
                    "stage",
                    "kind",
                    "plan",
                    "candidates",
                    "draft",
                    "originalDue",
                    "reminderLimit",
                    "reminderIntervalMinutes",
                    "summary",
                ],
            );
            // Suggestions are consumed on adoption. Keep only their original
            // message coordinates so an edit can revalidate that same source.
            let mut source = selected(&request,&["chatId","messageId","focusItemId","sourceTaskId","previousTaskId"]);
            if let Some(id)=request["suggestionId"].as_str() {
                let suggestion=self.delegation_suggestions(account)?.into_iter()
                    .find(|row|row["suggestionId"]==id).ok_or_else(||safe_error("conflict"))?;
                source=selected(&suggestion,&["chatId","messageId"]);
            }
            t["delegationState"] =
                json!({"key":hash,"source":source,"history":[],"contacts":[],"pending":[],"excluded":[]});
            if request["focusItemId"].is_string() || request["sourceTaskId"].is_string() || request["previousTaskId"].is_string() {
                t["delegationState"]["sourceRevision"] = input.revision.clone();
            }
            t["dueAtMs"] = plan["dueAtMs"].clone();
            extend(
                &mut t,
                selected(&plan, &["title", "completionCriteria", "question"]),
            );
            let stage = s(&plan["stage"]);
            set_route(&mut t, &plan);
            if stage == "clarify" {
                owner(&mut t, "clarify", s(&plan["question"]));
            } else {
                t["delegation"]["originChatId"] = plan["chatId"].clone();
                self.bind_delegation_target(&mut t)?;
                if stable_id(&plan["messageId"])
                    && let Some(m) = self.delegation_source(&plan)? {
                    record_peer(&mut t, &m)?;
                }
                for e in items(&plan["evidence"]) {
                    let m = self
                        .delegation_source(e)?
                        .ok_or_else(|| Error::new("conflict", SOURCE_CHANGED))?;
                    record_peer(&mut t, &m)?;
                }
                match stage {
                    "answered" => finish(&mut t, s(&plan["summary"]), now, "existing_messages"),
                    "observe" => owner(&mut t, "observe", "请确认跟进安排，暂不发消息。"),
                    _ => owner(&mut t, "first", "请核对计划、联系对象和首条消息。"),
                }
            }
            if let Some(id) = request["suggestionId"].as_str() {
                self.dismiss_delegation_suggestion(account, id)?;
            }
            bump(&mut t, now);
            self.save_task(&t)?;
            Ok(selected(&t, &["taskId"]))
        })
    }

    pub(in crate::agent) fn retire_delegation_send(&self, t: &mut V) -> Result<()> {
        let id = s(&t["taskId"]);
        self.invalidate(s(&t["accountKey"]), s(&t["chatId"]), Some(id))?;
        self.agent.delegation_deliveries.borrow_mut().remove(id);
        remove(t, &["delegationDelivery", "autoRuleId"]);
        t["pendingCalls"] = json!([]);
        Ok(())
    }

    fn delegation_change(&self, p: &V) -> Result<V> {
        let mut t = self.delegation_current(p)?;
        let now = self.now();
        let stage = t["delegation"]["stage"].clone();
        let started = t["delegationState"]["confirmedAt"].is_i64();
        let mut result = selected(&t, &["taskId"]);
        if p["action"] == "archive" {
            allow(
                t["status"] == "unknown"
                    && self.uncertain(s(&t["taskId"]))?
                    && self.delegation_platform_id(&t)?.is_none(),
                INVALID,
            )?;
            // Archive only the work item. Never manufacture delivery evidence
            // or settle the original operation in either receipt ledger.
            self.retire_delegation_send(&mut t)?;
            finish(
                &mut t,
                "本人已自行核实并归档，平台发送结果仍未知。",
                now,
                "owner_archive",
            );
            t["delegationState"]["archived"] = json!(true);
            bump(&mut t, now);
            self.save_task(&t)?;
            return Ok(result);
        }
        allow(
            t["status"] != "unknown" && !self.uncertain(s(&t["taskId"]))?,
            "发送结果待核对，不能重复发送。",
        )?;
        let action = s(&p["action"]);
        bump(&mut t, now);
        match action {
            "confirm" => {
                allow(
                    one_of(&stage, &["first", "observe", "follow", "expand"])
                        && t["status"] == "waiting_owner"
                        && (stage == "observe") == p.get("text").is_none(),
                    INVALID,
                )?;
                self.agent_owner()?;
                check(
                    self.delegation_target_valid(&t)? && self.delegation_history_valid(&t)?,
                    "conflict",
                    if started {
                        "相关会话有变化，请重新核对后再发送。"
                    } else {
                        SOURCE_CHANGED
                    },
                )?;
                if !started {
                    self.check_delegation_origin_reply(&t)?;
                    t["delegationState"]["confirmedAt"] = json!(now);
                }
                if stage == "observe" {
                    self.save_task(&t)?;
                    self.agent_base(&t, None, true)?;
                    add_contact(&mut t, now, None)?;
                    waiting(&mut t, "已开始观察，首次发信仍需你确认。");
                    schedule(&mut t, now);
                } else {
                    t["delegation"]["draft"] = p["text"].clone();
                    let parent = latest(&t).as_str().map(str::to_owned);
                    let kind = if yes(&t["delegationState"]["ownerDecision"]) && stage == "follow" {
                        "decision"
                    } else {
                        s(&stage)
                    };
                    self.save_task(&t)?;
                    self.prepare_delegation_message(
                        &mut t,
                        s(&p["text"]),
                        parent.as_deref(),
                        kind,
                        true,
                    )?;
                    return Ok(result);
                }
            }
            "refresh" => {
                allow(
                    started
                        && t["status"] == "waiting_owner"
                        && one_of(&stage, &["first", "follow", "expand"]),
                    INVALID,
                )?;
                self.agent_owner()?;
                self.refresh_delegation(&mut t)?;
            }
            "decline" if stage == "expand" => {
                let chat = t["chatId"].clone();
                push(&mut t["delegationState"]["excluded"], chat)?;
                remove(
                    &mut t["delegationState"],
                    &[
                        "basis",
                        "refresh",
                        "proposedAt",
                        "cursor",
                        "requestedContact",
                    ],
                );
                origin(&mut t)?;
                remove(&mut t["delegation"], &["candidates"]);
                waiting(&mut t, "暂不联系新增对象，继续跟进原事项。");
                schedule(&mut t, now);
            }
            "decline" | "pause" => {
                allow(
                    stage != "paused"
                        && (action == "pause" || one_of(&stage, &["first", "observe", "follow"])),
                    INVALID,
                )?;
                self.pause_delegation(&mut t, "本人已暂停跟进。", "owner")?;
            }
            "resume" => {
                allow(one_of(&stage, &["paused", "failed"]), INVALID)?;
                self.agent_owner()?;
                let previous = t["delegationState"]["previous"].clone();
                remove(&mut t, &["pauseSource"]);
                if !started || one_of(&previous, &["decision", "manual"]) {
                    let prev = if one_of(
                        &previous,
                        &["first", "observe", "clarify", "manual", "decision"],
                    ) {
                        s(&previous)
                    } else {
                        "first"
                    };
                    owner(&mut t, prev, "请重新核对计划和当前情况。");
                } else {
                    self.resume_delegation(&mut t)?;
                }
            }
            "cancel" | "complete" => {
                self.retire_delegation_send(&mut t)?;
                if action == "cancel" {
                    finish(&mut t, "本人已取消委托。", now, "cancelled");
                    t["status"] = json!("cancelled");
                } else {
                    allow(started, INVALID)?;
                    finish(&mut t, "本人已确认事项完成。", now, "owner_gui");
                }
            }
            "answer" => {
                allow(
                    stage == "decision" && t["status"] == "waiting_owner" && started,
                    INVALID,
                )?;
                self.agent_owner()?;
                remove(&mut t["delegationState"], &["requestedContact"]);
                if let Some(chat) = p["chatId"].as_str() {
                    allow(can_select_contact(&t), INVALID)?;
                    // The owner may explicitly reconsider a previously declined
                    // contact. It only nominates a candidate for a new draft.
                    if let Some(excluded) = t["delegationState"]["excluded"].as_array_mut() {
                        excluded.retain(|id| id != chat);
                    }
                    t["delegationState"]["requestedContact"] = json!(chat);
                    allow(
                        self.delegation_coordination_directory(s(&t["accountKey"]), &t, &[])?
                            .iter()
                            .any(|(_, row)| row["chatId"] == chat),
                        "请核对会话、话题和文字发送权限。",
                    )?;
                }
                t["delegationState"]["answer"] = p["note"].clone();
                t["delegationState"]["ownerDecision"] = json!(true);
                waiting(&mut t, "已收到你的决定，正在核对下一步。");
                t["delegationState"]["checkAt"] = json!(now);
            }
            "personal" => {
                allow(stage == "manual" && started, INVALID)?;
                self.retire_delegation_send(&mut t)?;
                let mut todo=self.new_task(&json!({"chatId":"","businessKey":format!("personal:{}",self.id()),
                    "title":short(s(&t["title"]),240),"instruction":"","completionCriteria":"本人确认完成",
                    "source":{"type":"owner_gui","messageIds":[]}}))?;
                extend(
                    &mut todo,
                    json!({"localOnly":true,"owner":"我","status":"waiting_information","reason":"待跟进",
                    "note":short(&format!("{}\n{}",s(&t["reason"]),s(&t["instruction"])),4000),
                    "dueDay":null,"dueAtMs":null}),
                );
                self.save_task(&todo)?;
                result = selected(&todo, &["taskId"]);
                finish(&mut t, "已转为个人待办，仍需本人办理。", now, "personal");
                t["result"]["personalTaskId"] = todo["taskId"].clone();
            }
            _ => return fail("validation", INVALID),
        }
        self.save_task(&t)?;
        Ok(result)
    }
}
