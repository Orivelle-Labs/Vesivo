use super::*;

// Bind a saved reply to the whole incoming turn, including image supplements.
// The store returns a stable message order. Do not retain another copy of the text.
pub(super) fn reply_sources(t: &V) -> V {
    let ids: std::collections::BTreeSet<_> = items(&t["source"]["messageIds"])
        .iter()
        .chain(items(&t["imageFollowUps"]))
        .chain(items(&t["imageSources"]))
        .chain(items(&t["cloudSources"]))
        .map(s)
        .collect();
    json!(ids)
}

pub(super) fn reply_source_version(messages: &[V]) -> V {
    let sources: Vec<_> = messages
        .iter()
        .map(|m| {
            let mut row = json!([
                m["messageId"],
                m["sender"]["id"],
                m["source"],
                m["eligibleForReply"],
                m["mentionOpenIds"],
                m["mentionsAll"],
                vision::content_hash(m)
            ]);
            // Keep saved approvals without a reply edge compatible.
            if stable_id(&m["parentId"]) {
                row.as_array_mut().unwrap().push(m["parentId"].clone());
            }
            if let Some(thread) = m.get("threadId") {
                row.as_array_mut()
                    .unwrap()
                    .push(json!({"threadId":thread,"rootId":m["rootId"]}));
            }
            row
        })
        .collect();
    json!(digest(&V::Array(sources)))
}

impl Service {
    pub(super) fn require_text_send_scope(&self) -> Result<()> {
        allow(
            contains(&self.connection["scopeGranted"], "im:message.send_as_user"),
            "请在飞书账号中添加回复权限。",
        )
    }

    pub(crate) fn agent_base(&self, t: &V, expected: Option<&V>, allow_waiting: bool) -> Result<V> {
        self.check_base(t, expected, allow_waiting, false)
    }
    // A handoff blocks drafting and dispatch, not checking an existing
    // uncertain receipt. This is only used on the read-only reconcile path.
    pub(super) fn receipt_base(&self, t: &V, expected: Option<&V>) -> Result<V> {
        let readback = t["status"] == "unknown" && self.uncertain(s(&t["taskId"]))?;
        self.check_base(t, expected, true, readback)
    }
    fn check_base(
        &self,
        t: &V,
        expected: Option<&V>,
        allow_waiting: bool,
        readback: bool,
    ) -> Result<V> {
        check(
            !self.cancelled() && self.agent.deadline.is_none_or(|d| self.now() < d),
            "process",
            "活动已取消。",
        )?;
        let manual = yes(&t["learning"]["manual"]);
        allow(
            (manual || yes(&self.aget("enabled", json!(false))?))
                && !self.paused
                && !self.maintenance
                && !self.sleeping,
            "代理当前已暂停。",
        )?;
        let a = self.active_key()?;
        check(
            self.verified_connection() && !a.is_empty() && t["accountKey"] == a,
            "auth",
            "当前本人账号或连接已变化。",
        )?;
        let chat = s(&t["chatId"]);
        let c = self.agent_chat(chat)?;
        if !readback && let Some(version) = t["communicationVersion"].as_str() {
            allow(
                version == self.communication_version(&a, chat)?,
                "联系人或沟通偏好已变化，请重新起草。",
            )?;
        }
        let p = self.policy(&a, chat)?;
        if !t["focusDraft"].is_null() {
            let d = &t["focusDraft"];
            let r = self.focus_rule(&a, chat)?;
            let item = self.focus_item(&a, s(&d["itemId"]))?;
            self.focus_check(&r)?;
            let m = self
                .list_messages(chat, Some(&json!([d["target"]])))?
                .into_iter()
                .find(|m| m["messageId"] == d["target"])
                .unwrap_or_default();
            allow(
                r["ruleId"] == d["ruleId"]
                    && contains(&p["actions"], "reply")
                    && !item.is_null()
                    && !yes(&item["ignored"])
                    && item["at"] == d["at"]
                    && items(&item["sources"]).last() == Some(&d["target"])
                    && topic::same(&m, t)
                    && yes(&m["eligibleForReply"])
                    && !yes(&m["deleted"])
                    && !yes(&m["bodyDeleted"])
                    && !yes(&m["baseline"])
                    && m["source"] == "peer"
                    && vision::content_hash(&m) == d["body"],
                "关注动态或原文已变化，请重新核对。",
            )?;
        }
        if is_reply_task(t) {
            allow(
                readback || !topic::taken_over(&p, t),
                "此会话由你回复，代理已暂停起草。",
            )?;
            allow(
                includes_chat(s(&self.reply_settings(&a)?["scope"]), &c),
                "来信不在当前回复范围内。",
            )?
        }
        if !readback && !t["cloudGeneration"].is_null() {
            self.check_cloud_grant(t)?;
        }
        let current = self.agent_task(s(&t["taskId"]))?;
        if manual {
            let scope = self.learning_manual_scope(chat, &t["learning"])?;
            let run = &self.agent.manual_run;
            allow(
                !run.is_null()
                    && run["taskId"] == t["taskId"]
                    && !scope.is_null()
                    && scope["binding"] == run["binding"]
                    && model_ready(&self.model)
                    && !current.is_null()
                    && !yes(&current["bodyDeleted"])
                    && current["informationVersion"] == t["informationVersion"]
                    && (current["status"] == "running"
                        || allow_waiting && current["status"] == "queued"),
                "本次学习授权已变化。",
            )?;
            return Ok(run["policy"].clone());
        }
        let learning = !t["learning"].is_null();
        if learning {
            let config = self.learning_config(&a)?;
            allow(
                yes(&config["enabled"])
                    && yes(&config["scheduled"])
                    && t["learning"]["generation"] == config["generation"]
                    && config["modelFingerprint"] == p["modelFingerprint"]
                    && t["learning"]["grantId"] == p["readGrantId"],
                "学习范围已变化。",
            )?;
        }
        allow(
            yes(&p["enabled"])
                && !yes(&p["readBlocked"])
                && !yes(&p["revoked"])
                && policy_deadline(&p) > self.now()
                && p["source"] == "owner_gui"
                && p["accountKey"] == a
                && p["chatId"] == chat,
            "此会话的代理授权已暂停、撤销或到期。",
        )?;
        allow(
            expected.is_none_or(|x| x["policyId"] == p["policyId"] && x["version"] == p["version"]),
            "代理授权版本已变化，请重新审阅待执行计划。",
        )?;
        allow(
            p["chatRevision"] == n(&c["permissionRevision"]),
            "会话设置已变化，需要重新保存代理策略。",
        )?;
        allow(
            yes(&p["modelConsent"])
                && model_ready(&self.model)
                && p["modelFingerprint"] == self.model["fingerprint"],
            "模型传输许可或模型配置已变化，请重新审阅策略。",
        )?;
        allow(
            self.grants()?.iter().any(|g| {
                g["grantId"] == p["readGrantId"]
                    && g["decision"] == "allowed"
                    && (readback
                        || !delegation::managed(t)
                        || !yes(&g["collectionPaused"]) && self.local_read_start_ms(&c, g).is_ok())
                    && read_deadline(g) > self.now()
                    && contains(&g["chatIds"], chat)
            }),
            "依赖的读取许可已撤销、到期或不属于此会话。",
        )?;
        allow(
            !current.is_null()
                && (allow_waiting || current["status"] == "running")
                && current["informationVersion"] == n(&t["informationVersion"])
                && current["accountKey"] == a
                && current["chatId"] == chat,
            "任务已暂停、取消或收到新信息，旧计划已停止。",
        )?;
        Ok(p)
    }
    fn matching_approval(&self, t: &V, name: &str, args: &V, p: &V, status: &str) -> Result<V> {
        let d = call_digest(name, args);
        Ok(self
            .approvals(s(&t["accountKey"]))?
            .into_iter()
            .find(|a| {
                a["taskId"] == t["taskId"]
                    && a["chatId"] == t["chatId"]
                    && a["toolName"] == name
                    && a["digest"] == d
                    && call_digest(name, &a["arguments"]) == d
                    && a["policyId"] == p["policyId"]
                    && a["policyVersion"] == p["version"]
                    && a["status"] == status
                    && (!reply_action(name)
                        || a["turn"] == reply_turn(t) && a["callId"] == t["pendingCalls"][0]["id"])
                    && n(&a["expiresAtMs"]) > self.now()
                    && a["informationVersion"] == n(&t["informationVersion"])
            })
            .unwrap_or_default())
    }
    // A generic task must not offer an approval to edit a separate,
    // owner-managed delegation. Check again for existing saved approvals.
    fn check_update_target(&self, name: &str, args: &V) -> Result<()> {
        if name == "tasks_update" {
            let target = self.current_task(s(&args["taskId"]))?;
            allow(!delegation::managed(&target), "请在原委托中更新进度。")?;
        }
        Ok(())
    }
    pub(super) fn authorize_tool(&self, t: &V, name: &str, args: &V, expected: &V) -> Result<V> {
        let p = self.agent_base(t, Some(expected), false)?;
        self.check_update_target(name, args)?;
        let delegated = delegation::managed(t);
        if delegated {
            // An owner-confirmed work item may have one bounded outbound
            // message. Its presence must not unlock generic agent tools.
            allow(
                name == "messages_reply"
                    && args["sourceDocumentIds"] == json!([])
                    && t["cloudGeneration"].is_null()
                    && t["documentEvidence"]
                        .as_object()
                        .is_none_or(|d| d.is_empty()),
                "委托只能发送本次已核对范围内的文字。",
            )?;
        }
        allow(
            !human_handling::active(t)
                || yes(&t["humanAssistance"])
                    && !yes(&t["humanReplied"])
                    && name == "messages_reply"
                    && draft_for_review(t)
                    && t["autoRuleId"].is_null(),
            "本人处理的事项只能辅助起草，发送前需确认。",
        )?;
        allow(
            !reply_action(name) || t["question"].is_null(),
            "请先回答本轮问题。",
        )?;
        let a = self.matching_approval(t, name, args, &p, "approved")?;
        if name == "messages_react" {
            allow(
                a["status"] == "approved"
                    && integer(&a["approvedAtMs"], n(&a["createdAtMs"]), self.now())
                    && self.now() - reply_review_start(t, n(&t["lastMessageMs"])) <= 6 * HOUR,
                "表情回应需要你逐条确认。",
            )?;
            self.check_reaction_approval(t, &p, &a)?;
            self.check_reply_sources(t, &a)?;
            return Ok(json!({"policy":p,"approval":a,"automatic":null}));
        }
        let mut automatic = V::Null;
        // Only a bounded exception may be requested. Other failures cannot be
        // overridden by merely adding an approval.
        macro_rules! need {($ok:expr,$msg:expr)=>{if !($ok)&&a.is_null(){return Ok(json!({"needsApproval":$msg}))}}}
        allow(
            t["focusDraft"].is_null()
                || name == "messages_reply"
                    && args["parentMessageId"] == t["focusDraft"]["target"]
                    && items(&args["sourceDocumentIds"]).is_empty(),
            "主动起草只能回复已选原消息。",
        )?;
        allow(
            !(yes(&p["draftOnly"]) || reply_draft(t, &p)) || name == "messages_reply",
            "自动起草仅可提交回复草稿。",
        )?;
        allow(
            t["cloudGeneration"].is_null()
                || matches!(
                    name,
                    "messages_reply" | "documents_read" | "documents_search"
                ),
            "来信文档仅供分析和起草。",
        )?;
        if let Some(action) = tool_definition(name)?.action.as_deref()
            && name != "messages_reply"
        {
            need!(
                contains(&p["actions"], action),
                "此动作尚未包含在长期策略内，请本人审阅一次。"
            );
        }
        match name {
            "documents_search" => allow(
                items(&args["documentIds"])
                    .iter()
                    .all(|d| has(&p["documentIds"], d)),
                "资料不在本人明确选择的读取范围内。",
            )?,
            "documents_read" => allow(
                has(&p["documentIds"], &args["documentId"]),
                "资料不在本人明确选择的读取范围内。",
            )?,
            "messages_reply" => {
                // A delegated task may continue, but never use it to send a
                // message while the owner is handling this chat's replies.
                allow(
                    !topic::taken_over(&p, t),
                    "此会话由你回复，代理已暂停发送。",
                )?;
                allow(
                    !reply_draft(t, &p)
                        || !is_inbox(t)
                        || self.now() - reply_review_start(t, n(&t["lastMessageMs"])) <= 6 * HOUR,
                    "来信已超过 6 小时，请核对后重新起草。",
                )?;
                allow(
                    args["chatId"] == t["chatId"],
                    "回复不能发送到任务原会话之外。",
                )?;
                let chat = s(&t["chatId"]);
                let parent = &args["parentMessageId"];
                let messages = if delegated && parent.is_null() {
                    Vec::new()
                } else {
                    let ids = delegated.then(|| json!([parent]));
                    self.list_messages(chat, ids.as_ref())?
                };
                let rule = self.reply_settings(s(&t["accountKey"]))?;
                let mut confirmed_recipient = true;
                if is_inbox(t) && self.agent_chat(chat)?["chatType"] == "group" {
                    let target = if parent.is_null() { latest(t) } else { parent };
                    let owner = self.binding()?;
                    let source = messages.iter().find(|m| m["messageId"] == *target);
                    allow(
                        source.is_some_and(|m| mentioned(m, &owner["userOpenId"])),
                        "仅回复 @ 我或 @ 所有人的群消息。",
                    )?;
                    confirmed_recipient =
                        source.is_some_and(|m| confirmed_mention(m, &owner["userOpenId"], &rule));
                }
                let target = messages.iter().find(|m| m["messageId"] == *parent);
                // Only the local message and task can select a thread. Neither
                // a model nor an edited approval can redirect a reply.
                let c = self.agent_chat(chat)?;
                allow(
                    topic::same(args, t)
                        && (if args["threadId"].is_null() {
                            !topic::required(&c) && target.is_none_or(|m| topic::same(m, args))
                        } else {
                            c["chatType"] == "group"
                                && topic::valid(&args["threadId"])
                                && target.is_some_and(|m| topic::same(m, args))
                                && (!is_reply_task(t) || parent == latest(t))
                        }),
                    "无法核对原消息所属的话题，已停止回复。",
                )?;
                allow(
                    parent.is_null()
                        || target.is_some_and(|m| {
                            has(&t["source"]["messageIds"], parent)
                                && m["chatId"] == chat
                                && !yes(&m["baseline"])
                                && m["source"] == "peer"
                                && yes(&m["eligibleForReply"])
                                && !yes(&m["deleted"])
                                && !yes(&m["bodyDeleted"])
                        }),
                    "自动回复只能关联本任务真实新收到的对方消息，历史基线或本人回流不能作为回复目标。",
                )?;
                let docs = &t["documentEvidence"];
                let sources = &args["sourceDocumentIds"];
                let read = docs
                    .as_object()
                    .map(|o| o.keys().collect::<Vec<_>>())
                    .unwrap_or_default();
                allow(
                    items(sources).iter().all(|id| docs.get(s(id)).is_some()),
                    "回复引用了本任务未实际读取的资料。",
                )?;
                need!(
                    read.iter()
                        .all(|id| contains(&p["disclosureDocumentIds"], id))
                        && items(sources)
                            .iter()
                            .all(|d| has(&p["disclosureDocumentIds"], d)),
                    "资料可读不代表可向此会话披露，请本人审阅具体正文与来源。"
                );
                let body = s(&args["text"]);
                allow(
                    read.iter().all(|id| contains(sources, id))
                        && items(sources).iter().all(|d| {
                            docs[s(d)]["sourceUrl"]
                                .as_str()
                                .is_some_and(|url| !url.is_empty() && body.contains(url))
                        }),
                    "资料回复必须包含实际读取且一致的来源链接。",
                )?;
                static URL: LazyLock<Regex> =
                    LazyLock::new(|| Regex::new(r"https://[^\s<>）)]+").unwrap());
                for hit in URL.find_iter(body) {
                    let url = hit.as_str();
                    allow(
                        !(url.contains("/docx/") || url.contains("/wiki/"))
                            || p["documentSources"]
                                .as_object()
                                .is_some_and(|o| o.values().any(|v| v == url)),
                        "回复中包含无法核对的文档来源链接。",
                    )?;
                }
                if t["trigger"] == "due" && !delegated {
                    need!(
                        contains(&p["actions"], "follow_up"),
                        "此策略未涵盖主动跟进，请本人审阅。"
                    );
                }
                let can_reply = contains(&p["actions"], "reply");
                if delegated {
                    automatic = self.delegation_message_grant(t, &p, args, &a, &rule, &c)?;
                } else if a.is_null()
                    && is_inbox(t)
                    && t["trigger"] == "message"
                    && rule["delivery"] == "auto"
                    && stable_id(&rule["id"])
                    && t["autoRuleId"] == rule["id"]
                    && self.agent.automatic_reply.as_ref().is_some_and(|binding| {
                        *binding == owner_decision::automatic_binding(t, &p, args)
                    })
                    && contains(&self.connection["scopeGranted"], feishu::REACTION_READ)
                    && !draft_for_review(t)
                    && confirmed_recipient
                    && can_reply
                    && t["ownerNote"].is_null()
                    && read.is_empty()
                    && t["cloudGeneration"].is_null()
                    && parent == latest(t)
                    && let Some(m) = target
                    && m["sender"]["type"] == "user"
                    && vision::reply_input(m)
                    && n(&m["createTimeMs"]) > n(&rule["afterMs"])
                    && n(&m["createTimeMs"]) + 6 * HOUR > self.now()
                    && contains(&self.connection["scopeGranted"], "im:message.send_as_user")
                {
                    automatic = json!({"id":rule["id"],"expiresAtMs":n(&m["createTimeMs"])+6*HOUR});
                }
                need!(
                    !automatic.is_null(),
                    if can_reply {
                        "请核对并确认这条回复。"
                    } else {
                        "此回复超出策略范围，请逐条核对。"
                    }
                );
            }
            "calendar_free_busy" | "calendar_create" => {
                allow(
                    !p["calendarId"].is_null() && args["calendarId"] == p["calendarId"],
                    "日历不在本人指定的范围内。",
                )?;
                if name == "calendar_create" {
                    need!(
                        contains(&p["actions"], "calendar_read"),
                        "创建会议前需要检查指定日历的忙闲信息，请审阅此次读取与创建。"
                    );
                    allow(
                        items(&args["attendeeIds"])
                            .iter()
                            .all(|id| has(&p["attendeeIds"], id)),
                        "参会人不在本人明确核对的稳定标识范围内。",
                    )?;
                    if !items(&args["attendeeIds"]).is_empty() {
                        need!(
                            contains(&p["actions"], "calendar_invite"),
                            "创建日程与邀请参会人的影响不同，请审阅具体邀请。"
                        );
                    }
                }
            }
            "tasks_create" => {
                need!(
                    t["source"]["type"] == "owner_gui",
                    "对方的愿望不能直接视为本人的承诺，请本人确认具体任务。"
                );
            }
            _ => {}
        }
        Ok(json!({"policy":p,"approval":a,"automatic":automatic}))
    }
    pub(crate) fn agent_recheck(&self, ctx: &V) -> Result<V> {
        let t = &ctx["task"];
        let p = &ctx["policy"];
        let name = s(&ctx["toolName"]);
        let args = &ctx["arguments"];
        if let Some(source) = receipt_source(name) {
            let pol = if source.reply() {
                self.receipt_base(t, Some(p))?
            } else {
                self.agent_base(t, Some(p), true)?
            };
            return Ok(json!({"policy":pol}));
        }
        let grant = self.authorize_tool(t, name, args, p)?;
        if delegation::managed(t) {
            allow(
                grant["approval"] == ctx["approval"] && grant["automatic"] == ctx["automatic"],
                "委托发送授权已变化，请重新确认。",
            )?;
        }
        allow(
            grant["needsApproval"].is_null(),
            "代理授权版本已变化，请重新审阅待执行计划。",
        )?;
        if tool_definition(name)?.external_write() {
            let op = self.agent_operation(s(&ctx["operationId"]))?;
            allow(
                op["taskId"] == t["taskId"]
                    && op["accountKey"] == t["accountKey"]
                    && op["chatId"] == t["chatId"]
                    && op["digest"] == call_digest(name, args)
                    && one_of(&op["status"], &["prepared", "executing"]),
                "外部操作账本已变化。",
            )?;
        }
        Ok(grant)
    }
    pub(super) fn request_approval(
        &self,
        t: &mut V,
        p: &V,
        name: &str,
        args: &V,
        reason: &str,
    ) -> Result<V> {
        let mut a = self.matching_approval(t, name, args, p, "pending")?;
        if a.is_null() {
            a = json!({"approvalId":self.id(),"taskId":t["taskId"],"chatId":t["chatId"],"toolName":name,"arguments":args,"digest":call_digest(name,args),"createdAtMs":self.now(),
                "policyId":p["policyId"],"policyVersion":p["version"],"expiresAtMs":policy_deadline(p).min(self.now()+600000),"status":"pending","reason":reason,"informationVersion":t["informationVersion"]});
            if reply_action(name) {
                a["turn"] = json!(reply_turn(t));
                a["callId"] = t["pendingCalls"][0]["id"].clone();
                if is_inbox(t) && (name == "messages_react" || reply_draft(t, p)) {
                    let limit = reply_review_start(t, n(&t["lastMessageMs"])) + 6 * HOUR;
                    a["expiresAtMs"] = json!(limit.min(n(&a["expiresAtMs"])));
                }
                if !t["focusDraft"].is_null()
                    && let Some(until) =
                        self.focus_rule(s(&t["accountKey"]), s(&t["chatId"]))?["until"].as_i64()
                {
                    a["expiresAtMs"] = json!(until.min(n(&a["expiresAtMs"])))
                }
                let mid = if args["parentMessageId"].is_null() {
                    latest(t)
                } else {
                    &args["parentMessageId"]
                };
                let sources = if delegation::managed(t) {
                    Some(if mid.is_null() {
                        json!([])
                    } else {
                        json!([mid])
                    })
                } else {
                    is_reply_task(t).then(|| reply_sources(t))
                };
                let messages = self.list_messages(s(&t["chatId"]), sources.as_ref())?;
                if is_reply_task(t) {
                    a["sourceVersion"] = reply_source_version(&messages);
                }
                if let Some(m) = messages.iter().find(|m| {
                    m["chatId"] == t["chatId"]
                        && m["messageId"] == *mid
                        && m["source"] == "peer"
                        && !yes(&m["baseline"])
                        && !yes(&m["bodyDeleted"])
                        && !yes(&m["deleted"])
                }) && !vision::content(m).is_empty()
                {
                    let body = vision::content(m);
                    a["incoming"] = json!(if body.encode_utf16().count() > 420 {
                        head(body, 420) + "…"
                    } else {
                        body.to_owned()
                    });
                }
            }
            self.save_approval(&a, s(&t["accountKey"]))?;
        }
        remove(t, &["autoRuleId"]);
        extend(
            t,
            json!({"status":"waiting_owner","reason":reason,"updatedAtMs":self.now()}),
        );
        self.save_task(t)?;
        Ok(a)
    }
    // A reply may cover several messages even if Feishu only quotes the last.
    // Never look up unrelated context or widen the current reading window.
    pub(crate) fn dispatch_sources(&self, ctx: &V) -> Result<Vec<V>> {
        let t = &ctx["task"];
        let parent = &ctx["arguments"]["parentMessageId"];
        let ids = if is_reply_task(t) {
            reply_sources(t)
        } else if !parent.is_null() {
            json!([parent])
        } else {
            return Ok(Vec::new());
        };
        let chat = s(&t["chatId"]);
        let grant = self
            .grants()?
            .into_iter()
            .find(|g| g["grantId"] == ctx["policy"]["readGrantId"])
            .ok_or_else(|| safe_error("permission"))?;
        let since = self.local_read_start_ms(&self.agent_chat(chat)?, &grant)?;
        let mut messages = self.list_messages(chat, Some(&ids))?;
        allow(
            !messages.is_empty()
                && messages.len() == items(&ids).len()
                && (parent.is_null() || has(&ids, parent))
                && messages.iter().all(|m| {
                    m["source"] == "peer"
                        && topic::same(t, m)
                        && !yes(&m["baseline"])
                        && yes(&m["eligibleForReply"])
                        && integer(&m["createTimeMs"], since, self.now())
                }),
            "原来信已不可用，未发送。",
        )?;
        if let Some(version) = ctx["approval"]
            .get("sourceVersion")
            .or_else(|| t["delegationDelivery"].get("sourceVersion"))
        {
            check(
                *version == reply_source_version(&messages),
                "conflict",
                "原来信已变化，未发送。",
            )?;
        }
        // Keep the quoted message closest to dispatch.
        messages.sort_by_key(|m| m["messageId"] == *parent);
        Ok(messages)
    }
    fn check_reply_sources(&self, t: &V, a: &V) -> Result<Vec<V>> {
        self.check_reply_topic(t)?;
        let sources = reply_sources(t);
        let messages = self.list_messages(s(&t["chatId"]), Some(&sources))?;
        let unchanged = match a.get("sourceVersion") {
            Some(version) => *version == reply_source_version(&messages),
            // Earlier versions stored only the target preview. It must be
            // sufficient to check the entire message without guessing.
            None => {
                messages.len() == 1
                    && messages[0]["msgType"] == "text"
                    && a["incoming"] == vision::content(&messages[0])
            }
        };
        check(
            unchanged
                && messages.len() == items(&sources).len()
                && !messages.is_empty()
                && messages
                    .iter()
                    .all(|m| topic::same(t, m) && !yes(&m["deleted"]) && !yes(&m["bodyDeleted"])),
            "conflict",
            "原来信已变化或无法核对，请查看最新消息后重新起草。",
        )?;
        Ok(messages)
    }
    // A verified send proves what the owner said, but its approval preview
    // can outlive an edited or recalled question. Reuse the original turn
    // binding and return only the actual target, never its neighbours.
    pub(crate) fn learning_reply_target(&self, op: &V, approval: &V) -> Result<Option<V>> {
        let task = self.agent_task(s(&op["taskId"]))?;
        if task["accountKey"] != op["accountKey"]
            || task["chatId"] != op["chatId"]
            || yes(&task["bodyDeleted"])
        {
            return Ok(None);
        }
        let messages = match self.check_reply_sources(&task, approval) {
            Ok(rows) => rows,
            // A sent edit can outlive access to its original topic. Exclude
            // that sample from learning without blocking unrelated previews.
            Err(e) if matches!(e.kind.as_str(), "conflict" | "permission") => return Ok(None),
            Err(e) => return Err(e),
        };
        let target = op["arguments"]["parentMessageId"]
            .as_str()
            .unwrap_or_else(|| s(latest(&task)));
        Ok(messages
            .into_iter()
            .find(|m| m["messageId"] == target && m["source"] == "peer"))
    }
    pub(super) fn check_draft_target(&self, t: &V, a: &V) -> Result<()> {
        let args = &a["arguments"];
        let chat = s(&t["chatId"]);
        let id = s(&t["taskId"]);
        allow(
            stable_id(&a["callId"])
                && (is_inbox(t) || !t["focusDraft"].is_null())
                && t["source"]["type"] == "message"
                && !yes(&t["bodyDeleted"])
                && t["ownerReview"].is_null()
                && t["question"].is_null()
                && reply_action(s(&a["toolName"]))
                && (a["toolName"] != "messages_reply" || topic::same(t, args))
                && args["chatId"] == t["chatId"]
                && !self.uncertain(id)?,
            "草稿已变化，请重新核对。",
        )?;
        let target = args["parentMessageId"].as_str().unwrap_or(s(latest(t)));
        let messages = self.check_reply_sources(t, a)?;
        let owner = self.binding()?;
        let group = is_inbox(t) && self.agent_chat(chat)?["chatType"] == "group";
        allow(
            !target.is_empty()
                && contains(&t["source"]["messageIds"], target)
                && messages.iter().any(|m| {
                    m["messageId"] == target
                        && m["chatId"] == chat
                        && m["source"] == "peer"
                        && yes(&m["eligibleForReply"])
                        && !yes(&m["baseline"])
                        && (!group || mentioned(m, &owner["userOpenId"]))
                }),
            "原来信已变化，请重新核对。",
        )?;
        Ok(())
    }
    // Inside the approval transaction, replace only a timed-out review.
    // Never queue the task, modify its text, or reuse the old approval ID.
    fn recheck_draft(&self, t: &mut V, p: &V, a: &V) -> Result<()> {
        self.invalidate(s(&t["accountKey"]), s(&t["chatId"]), Some(s(&t["taskId"])))?;
        t["draftCheck"] = json!({"version":t["informationVersion"],"at":self.now()});
        let mut fresh =
            self.request_approval(t, p, s(&a["toolName"]), &a["arguments"], s(&a["reason"]))?;
        if a.get("previousDraft").is_some() || a.get("rewriteFailed").is_some() {
            extend(&mut fresh, selected(a, &["previousDraft", "rewriteFailed"]));
            self.save_approval(&fresh, s(&t["accountKey"]))?;
        }
        Ok(())
    }
    pub(super) fn decide_approval(&self, params: &V) -> Result<()> {
        fields(
            params,
            &["approvalId", "decision"],
            &["replyText", "review", "instruction"],
        )?;
        let rewrite = params["decision"] == "rewrite";
        valid(
            stable_id(&params["approvalId"])
                && if rewrite {
                    text(&params["instruction"], 1000)
                        && valid_reply_text(&params["replyText"])
                        && params.get("review").is_none()
                } else {
                    params.get("instruction").is_none()
                        && one_of(&params["decision"], &["approve", "reject", "recheck"])
                },
            "审批决定无效。",
        )?;
        let account = self.agent_owner()?;
        let approvals = self.approvals(&account)?;
        let mut a = approvals
            .iter()
            .find(|a| a["approvalId"] == params["approvalId"])
            .cloned()
            .unwrap_or_default();
        let recheck = params["decision"] == "recheck";
        allow(
            a["status"] == "pending"
                && if recheck {
                    reply_action(s(&a["toolName"]))
                        && (1..=self.now()).contains(&n(&a["expiresAtMs"]))
                } else {
                    n(&a["expiresAtMs"]) > self.now()
                },
            "此项审批已失效或不属于当前账号。",
        )?;
        let mut t = self.current_task(s(&a["taskId"]))?;
        allow(
            !delegation::managed(&t),
            "请在原委托中核对目标、收件人和发送正文。",
        )?;
        let p = self.policy(&account, s(&a["chatId"]))?;
        allow(
            !yes(&p["readBlocked"])
                && !yes(&p["revoked"])
                && yes(&p["enabled"])
                && (!topic::taken_over(&p, &t)
                    || !is_reply_task(&t) && !reply_action(s(&a["toolName"])))
                && p["version"] == a["policyVersion"]
                && p["policyId"] == a["policyId"]
                && policy_deadline(&p) > self.now()
                && t["informationVersion"] == a["informationVersion"]
                && t["status"] == "waiting_owner"
                && t["chatId"] == a["chatId"]
                && a["digest"] == call_digest(s(&a["toolName"]), &a["arguments"]),
            "任务或授权范围已变化，旧审批不能继续使用。",
        )?;
        let approved = params["decision"] == "approve";
        if approved {
            self.check_update_target(s(&a["toolName"]), &a["arguments"])?;
        }
        let send = approved && a["toolName"] == "messages_reply";
        let reaction = a["toolName"] == "messages_react";
        valid(
            send || rewrite && a["toolName"] == "messages_reply"
                || !rewrite && params.get("replyText").is_none() && params.get("review").is_none(),
            "仅确认回复时可修改正文。",
        )?;
        if send || recheck || rewrite || approved && reaction {
            self.agent_base(&t, Some(&p), true)?;
            if send {
                self.require_text_send_scope()?;
            }
            if reaction {
                self.check_reaction_approval(&t, &p, &a)?;
            }
            let call = &t["pendingCalls"][0];
            allow(
                call["name"] == a["toolName"]
                    && stable_id(&call["id"])
                    && call_digest(s(&a["toolName"]), &call["arguments"]) == a["digest"]
                    && (a.get("callId").is_none()
                        || a["callId"] == call["id"] && a["turn"] == reply_turn(&t)),
                "草稿已变化，请重新核对。",
            )?;
            if recheck || rewrite || reaction {
                allow(
                    items(&t["pendingCalls"]).len() == 1
                        && approvals
                            .iter()
                            .rev()
                            .find(|x| x["taskId"] == t["taskId"])
                            .is_some_and(|x| x["approvalId"] == a["approvalId"]),
                    "草稿已变化，请重新核对。",
                )?;
                self.check_draft_target(&t, &a)?;
                if recheck {
                    return self.recheck_draft(&mut t, &p, &a);
                }
            }
            if !rewrite && !reaction && is_reply_task(&t) && a.get("sourceVersion").is_some() {
                self.check_reply_sources(&t, &a)?;
            }
            allow(
                !(reaction || reply_draft(&t, &p))
                    || !is_inbox(&t)
                    || self.now() - reply_review_start(&t, n(&t["lastMessageMs"])) <= 6 * HOUR,
                "来信已超过 6 小时，请核对后重新起草。",
            )?;
            if rewrite {
                return self.begin_rewrite(&t, &a, params);
            }
            a["callId"] = call["id"].clone();
            a["turn"] = json!(reply_turn(&t));
            valid(
                params.get("review").is_none()
                    || params["review"].is_boolean() && params.get("replyText").is_some(),
                "复盘选择无效。",
            )?;
            // Run legacy drafts through the same context, link and digest
            // checks as an edit, even when the owner confirmed by ID alone.
            let submitted = params.get("replyText").unwrap_or(&a["arguments"]["text"]);
            valid(
                !send || valid_reply_text(submitted),
                "请填写有效的回复正文。",
            )?;
            let body = no_marker(submitted);
            if send && body != s(&a["arguments"]["text"]) {
                let mut args = a["arguments"].clone();
                args["text"] = json!(body);
                validate_tool("messages_reply", &args, self.now())?;
                let mut context = self.a_context(s(&t["taskId"]))?;
                let plan = context
                    .as_array_mut()
                    .and_then(|messages| {
                        messages.iter_mut().rev().find(|m| m["role"] == "assistant")
                    })
                    .and_then(|m| m.get_mut("toolCalls"))
                    .and_then(V::as_array_mut)
                    .and_then(|calls| calls.iter_mut().find(|x| x["id"] == call["id"]))
                    .ok_or_else(|| Error::new("permission", "草稿已失效。"))?;
                allow(
                    plan["name"] == call["name"]
                        && call_digest("messages_reply", &plan["arguments"]) == a["digest"],
                    "草稿已失效。",
                )?;
                for source in items(&args["sourceDocumentIds"]) {
                    let id = s(source);
                    let url = t["documentEvidence"][id]["sourceUrl"]
                        .as_str()
                        .or_else(|| p["documentSources"][id].as_str());
                    allow(
                        url.is_some_and(|u| !u.is_empty() && body.contains(u)),
                        "请保留已引用的资料链接。",
                    )?;
                }
                if yes(&params["review"]) && body != no_marker(&a["arguments"]["text"]) {
                    a["draft"] = a["arguments"]["text"].clone()
                }
                t["pendingCalls"][0]["arguments"] = args.clone();
                plan["arguments"] = args.clone();
                a["digest"] = json!(call_digest("messages_reply", &args));
                a["arguments"] = args;
                self.save_context(s(&t["taskId"]), &context)?;
            }
            a["approvedAtMs"] = json!(self.now());
        }
        remove(&mut a, &["previousDraft", "rewriteFailed"]);
        a["status"] = json!(if approved { "approved" } else { "rejected" });
        self.save_approval(&a, &account)?;
        if approved {
            extend(&mut t, json!({"status":"queued","reason":null}))
        } else {
            extend(
                &mut t,
                json!({"status":"paused","reason":"本人未批准此动作，任务已暂停。","pauseSource":"owner"}),
            );
            if reply_action(s(&a["toolName"])) && (is_inbox(&t) || !t["focusDraft"].is_null()) {
                if human_handling::active(&t) {
                    return self.return_to_human(&mut t, false);
                }
                hold_for_owner(
                    &mut t,
                    "declined",
                    if reaction {
                        "未添加表情，来信仍待处理。"
                    } else {
                        "已放弃这份草稿，来信仍待处理。"
                    },
                    self.now(),
                );
                self.save_context(s(&t["taskId"]), &json!([]))?
            }
        }
        if approved && !a["resumeOperationId"].is_null() {
            let op = self.agent_operation(s(&a["resumeOperationId"]))?;
            allow(
                op["taskId"] == t["taskId"]
                    && op["toolName"] == "calendar_create"
                    && op["digest"] == a["digest"]
                    && !yes(&t["bodyDeleted"]),
                "待恢复的日程操作已变化。",
            )?;
            self.finish_operation(
                s(&op["operationId"]),
                "prepared",
                &json!({"resumeApprovedBy":a["approvalId"]}),
            )?;
            if !items(&t["pendingCalls"]).iter().any(|c| {
                c["name"] == op["toolName"]
                    && call_digest(s(&c["name"]), &c["arguments"]) == op["digest"]
            }) {
                let call =
                    json!({"id":self.id(),"name":op["toolName"],"arguments":op["arguments"]});
                let mut messages = self.a_context(s(&t["taskId"]))?;
                if items(&messages).is_empty() {
                    messages = self.initial_context(&mut t, &p)?;
                }
                push(
                    &mut messages,
                    json!({"role":"assistant","content":null,"toolCalls":[call]}),
                )?;
                t["pendingCalls"] = json!([call]);
                self.save_context(s(&t["taskId"]), &messages)?;
            }
        }
        t["updatedAtMs"] = json!(self.now());
        self.save_task(&t)
    }
}
