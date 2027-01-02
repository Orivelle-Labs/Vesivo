//! Run pending tools before each inference. Only this loop advances a live plan.
use super::*;

impl Service {
    pub(super) fn run_turns(&mut self, id: &str, mut t: V, p: V, mut messages: V) -> Result<()> {
        // Partial images and observations live only in this task's memory.
        let mut images = self.image_job(&t, &p);
        let mut tool_count = 0;
        for _ in 0..MAX_ROUNDS {
            if tool_count >= MAX_TOOLS_PER_RUN {
                break;
            }
            self.agent_base(&t, Some(&p), false)?;
            let pending = t["pendingCalls"].clone();
            for call in items(&pending) {
                allow(
                    tool_count < MAX_TOOLS_PER_RUN,
                    "本次任务的工具次数已达上限。",
                )?;
                if self.execute_tool(&mut t, &p, call)? {
                    return Ok(());
                }
                tool_count += 1;
                t = self.agent_task(id)?;
                messages = self.a_context(id)?;
            }
            if t["status"] != "running" {
                return Ok(());
            }
            // A long tool call can outlive a knowledge note. Recheck the
            // cached search receipts before the next inference in this run.
            if !items(&pending).is_empty() && self.refresh_memory_context(&mut t, &mut messages)? {
                self.save_context(id, &messages)?;
            }
            let draft = reply_draft(&t, &p);
            let mut message = match self.infer_images(
                &t,
                &p,
                &messages,
                draft.then_some("messages_reply"),
                &mut images,
            )? {
                ImageStep::Ready(message) => message,
                ImageStep::Wait(at) => {
                    self.agent_base(&t, Some(&p), false)?;
                    let mut current = self.agent_task(id)?;
                    let reason = if t["cloudGeneration"].is_string()
                        && items(&t["imageSources"]).is_empty()
                    {
                        "正在读取云文档，稍后自动继续。".to_owned()
                    } else {
                        format!(
                            "已读取 {}/{} 张图片，稍后自动继续。",
                            images.loaded(),
                            items(&t["imageSources"]).len()
                        )
                    };
                    extend(
                        &mut current,
                        json!({"status":"queued","reason":reason,"updatedAtMs":self.now()}),
                    );
                    self.save_task(&current)?;
                    self.defer_images(images, at);
                    self.agent.next = Some(self.agent.next.unwrap_or(i64::MAX).min(at));
                    return self.progress();
                }
            };
            t = self.agent_task(id)?;
            self.agent_base(&t, Some(&p), false)?;
            check(
                message["role"] == "assistant"
                    && message
                        .get("content")
                        .is_some_and(|v| v.is_null() || v.is_string())
                    && message.to_string().len() <= ASSISTANT_MESSAGE_BYTES
                    && message
                        .get("toolCalls")
                        .is_none_or(|v| v.is_array() && items(v).len() <= MAX_CALLS_PER_TURN),
                "protocol",
                "模型响应不符合工具调用协议。",
            )?;
            let checked_turn = owner_decision::required(&t, &p, &messages);
            if checked_turn {
                remove(&mut t, &["openQuestion"]);
            }
            let delegated = owner_decision::delegated(&t) || is_inbox(&t) && t["trigger"] == "due";
            if draft || is_inbox(&t) && t["trigger"] == "message" || delegated {
                let choice = reply_choice(&message)?;
                if choice["basis"] == "humanRequired" {
                    return self.suggest_human(&mut t, &choice);
                }
                // A request to compose or revise is not an answer. This also
                // lets the writer stop when it discovers another open choice.
                if owner_decision::is_question(&choice) {
                    return self.ask_owner(&mut t, &choice);
                }
                if human_handling::active(&t) && !choice.is_null() {
                    // A skipped or emoji-only response cannot address an
                    // explicit request for help writing, or close the work.
                    self.agent_tx(|| self.return_to_human(&mut t, true))?;
                    return self.changed();
                }
                check(
                    !delegated || choice.is_null(),
                    "protocol",
                    "委托任务需要明确的后续操作或向本人提问。",
                )?;
                if t.get("rewrite").is_some() {
                    self.finish_rewrite(&t, Some(&message))?;
                    return self.changed();
                }
                if !choice.is_null() {
                    if t["renewedAtMs"].is_i64()
                        && !(owner_decision::decision_answer(&t) && choice == json!({"skip":true}))
                    {
                        extend(
                            &mut t,
                            json!({"status":"waiting_owner","ownerReview":"draft_failed","reason":"未生成回复。来信已保留，可重新起草。"}),
                        );
                        remove(
                            &mut t,
                            &["question", "questionKind", "suggestions", "autoRuleId"],
                        );
                        self.save_context(id, &json!([]))?;
                    } else if let Some(emoji) = choice.get("reaction") {
                        return self.offer_reaction(&mut t, &p, &messages, emoji);
                    } else if yes(&choice["skip"]) {
                        let resolved = yes(&choice["reactionResolved"])
                            && match self.verify_reply_reactions(&mut t, &p, true)? {
                                reactions::Check::Confirmed => true,
                                reactions::Check::Requeued => return self.changed(),
                                reactions::Check::Unknown => false,
                            };
                        if resolved {
                            extend(
                                &mut t,
                                json!({"status":"cancelled","reactionResolved":true,
                                "reason":"已用表情回应，本轮无需再回复。","pendingCalls":[]}),
                            );
                            inc(&mut t, "informationVersion", 1);
                        } else {
                            hold_for_owner(
                                &mut t,
                                "skip",
                                "模型建议无需回复，请确认是否结束此事项。",
                                self.now(),
                            );
                        }
                        self.save_context(id, &json!([]))?;
                    }
                    t["updatedAtMs"] = json!(self.now());
                    self.save_task(&t)?;
                    return self.changed();
                }
            }
            if draft {
                if items(&message["toolCalls"]).is_empty() && valid_reply_text(&message["content"])
                {
                    message["toolCalls"] = json!([{"id":self.id(),"name":"messages_reply","arguments":{"chatId":t["chatId"],"text":message["content"],"parentMessageId":latest(&t),"sourceDocumentIds":[]}}]);
                }
                check(
                    items(&message["toolCalls"]).len() == 1
                        && message["toolCalls"][0]["name"] == "messages_reply",
                    "protocol",
                    "自动起草只接受一条回复。",
                )?;
            }
            if !items(&message["toolCalls"]).is_empty() {
                let calls = message["toolCalls"]
                    .as_array_mut()
                    .ok_or_else(|| safe_error("protocol"))?;
                let mut seen = std::collections::HashSet::new();
                for call in calls.iter_mut() {
                    check(
                        stable_id(&call["id"])
                            && seen.insert(s(&call["id"]).to_owned())
                            && TOOLS.iter().any(|x| x["name"] == call["name"])
                            && call["arguments"].is_object(),
                        "protocol",
                        "模型工具调用缺少稳定标识或合法参数。",
                    )?;
                    validate_model_tool(s(&call["name"]), &call["arguments"], self.now())?;
                    // A model can echo the footer from an older conversation.
                    // Settle the unmarked text before hashing or approving it.
                    if call["name"] == "messages_reply"
                        && s(&call["arguments"]["text"]).ends_with(MARKER)
                    {
                        call["arguments"]["text"] = json!(no_marker(&call["arguments"]["text"]));
                    }
                    allow(
                        !crate::topic::taken_over(&p, &t) || call["name"] != "messages_reply",
                        "此会话由你回复，代理已暂停发送。",
                    )?;
                    if call["name"] == "messages_reply"
                        && let Some(thread) = crate::topic::id(&t)
                    {
                        let args = &mut call["arguments"];
                        if args["parentMessageId"].is_null() {
                            args["parentMessageId"] = latest(&t).clone();
                        }
                        allow(
                            has(&t["source"]["messageIds"], &args["parentMessageId"]),
                            "回复必须关联原话题中的来信。",
                        )?;
                        args["threadId"] = json!(thread);
                        validate_tool("messages_reply", args, self.now())?;
                    }
                }
                if checked_turn
                    && t["autoRuleId"].is_string()
                    && let [call] = calls.as_slice()
                    && call["name"] == "messages_reply"
                {
                    self.agent.automatic_reply = Some(owner_decision::automatic_binding(
                        &t,
                        &p,
                        &call["arguments"],
                    ));
                }
                t["pendingCalls"] = message["toolCalls"].clone();
                push(&mut messages, message)?;
                self.agent_tx(|| {
                    self.save_task(&t)?;
                    self.save_context(id, &messages)
                })?;
                continue;
            }
            let verified = self
                .known_ops(id)?
                .into_iter()
                .filter(|op| op["status"] == "verified")
                .collect::<Vec<_>>();
            t["result"] = json!({"summary":s(&message["content"])});
            if !items(&t["steps"])
                .iter()
                .any(|x| x["name"] != "model" && x["status"] == "completed")
            {
                extend(
                    &mut t,
                    json!({"status":"waiting_owner","reason":"模型未提出可执行的工具步骤，请检查模型的工具调用能力。"}),
                )
            } else if t["source"]["type"] == "owner_gui"
                || !verified.iter().any(|op| op["toolName"] == "messages_reply")
            {
                t["status"] = json!("waiting_information");
                t["reason"] = json!(if t["source"]["type"] == "message" {
                    "已处理当前信息，尚未完成原会话回复；等待补充或本人处理。"
                } else {
                    "事项仍待实际交付或本人确认，已发送的提醒、模型说明和时间到期均不作为完成依据。"
                });
            } else {
                extend(
                    &mut t,
                    json!({"status":"completed","reason":null,"result":{"summary":message["content"].as_str().unwrap_or("任务动作已执行并核对。"),"evidence":{"operationIds":verified.iter().map(|o|&o["operationId"]).collect::<Vec<_>>()}}}),
                );
            }
            t["updatedAtMs"] = json!(self.now());
            self.save_task(&t)?;
            return self.changed();
        }
        fail("permission", "本轮执行已达安全上限，请核对进度。")
    }
}
