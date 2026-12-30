//! A confirmed work item has no standing send permission. The first message
//! in every destination gets a one-use owner approval. A later routine check
//! can use the account's current rule only for the exact, freshly reviewed
//! proposal, with a verified owner-approved send as its scope evidence.
use super::*;

const REVIEW: &str = "本次跟进需要你核对收件人和正文。";
const STALE: &str = "委托、消息或授权已变化，请重新核对。";

// Only goal, destination and permissions survive a change of turn. In
// particular, a receipt in the project group cannot authorize a private chat.
fn scope(t: &V, p: &V) -> String {
    let mut route = super::binding(p);
    // A previously approved private turn must not authorize a different
    // peer. An old receipt without this binding stays valid for readback,
    // but cannot establish automatic follow-up permission after upgrade.
    if t["delegationState"]["recipient"].is_string() {
        route["recipient"] = t["delegationState"]["recipient"].clone();
    }
    digest(&json!([
        t["accountKey"],
        t["taskId"],
        t["businessKey"],
        t["chatId"],
        t["threadId"],
        t["instruction"],
        t["completionCriteria"],
        selected(
            &t["delegation"],
            &[
                "kind",
                "originChatId",
                "plan",
                "originalDue",
                "reminderLimit",
                "reminderIntervalMinutes",
            ]
        ),
        t["delegationState"]["key"],
        t["delegationState"]["confirmedAt"],
        route
    ]))
}

fn binding(t: &V) -> String {
    digest(&json!([
        t["taskId"],
        t["accountKey"],
        t["businessKey"],
        t["chatId"],
        t["threadId"],
        t["instruction"],
        t["completionCriteria"],
        t["informationVersion"],
        t["dueAtMs"],
        t["ownerNote"],
        t["reviewFollowUp"],
        reply_turn(t),
        t["source"],
        t["delegation"],
        t["delegationState"],
        t["delegationDelivery"],
        t["autoRuleId"],
        t["pendingCalls"]
    ]))
}

// A second, deliberately narrow format check after the task model's separate
// review. Ambiguous wording goes to the owner. Never rewrite it to make it pass.
fn question(body: &str) -> bool {
    static EXTRA: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"(?i)[\p{Cc}\p{Cf}<>＠@\\。！!;；#]|://|www\.|[a-z0-9_-]+\.[a-z]{2,}|[0-9]{7,}",
            r"|同意|批准|接受|承诺|保证|我来|我会|我们会|转告|转发|密码|验证码|身份证|银行卡|手机号|地址",
            r"|薪资|病假|病情|请假原因|附件|链接|确认改为|改成|agree|approv|promise|password|token"
        )).unwrap()
    });
    body.trim_end().ends_with(['?', '？']) && body.chars().count() <= 320 && !EXTRA.is_match(body)
}

impl Service {
    // Inbox message IDs form a single turn. A focus item can cite unrelated
    // messages as context, so only its explicit reply target owns that turn.
    // Never dismiss or rewrite the owner's other draft on their behalf.
    pub(super) fn check_delegation_origin_reply(&self, t: &V) -> Result<()> {
        let mid = latest(t);
        if !stable_id(mid) {
            return Ok(());
        }
        for reply in self.agent_tasks(s(&t["accountKey"]), Some(s(&t["chatId"])))? {
            if !is_reply_task(&reply) || !topic::same(t, &reply) {
                continue;
            }
            let same_turn = if is_inbox(&reply) {
                has(&reply["source"]["messageIds"], mid)
            } else {
                reply["focusDraft"]
                    .get("target")
                    .unwrap_or_else(|| latest(&reply))
                    == mid
            };
            if !same_turn {
                continue;
            }
            check(
                reply["status"] != "unknown" && !self.uncertain(s(&reply["taskId"]))?,
                "conflict",
                "原消息已有待核对的回复，请先在会话中核对发送结果。",
            )?;
            check(
                one_of(&reply["status"], &["completed", "cancelled"])
                    || yes(&reply["bodyDeleted"])
                    || yes(&reply["localOnly"])
                    || yes(&reply["humanReplied"])
                    || reply["status"] == "paused" && reply["pauseSource"] == "takeover",
                "conflict",
                "原消息仍有待处理的回复，请先在会话中处理或选择「无需回复」。",
            )?;
        }
        Ok(())
    }

    // A verified platform receipt is necessary but only a previous owner
    // approval for this same purpose is sufficient. Automatic messages cannot
    // grant further permissions. Deletion or policy changes fail closed.
    fn delegation_origin(&self, t: &V, scope: &str) -> Result<V> {
        let owner_id = &t["delegationDelivery"]["ownerOperationId"];
        for e in items(&t["delegationState"]["history"])
            .iter()
            .rev()
            .filter(|e| {
                e["kind"] == "sent"
                    && e["chatId"] == t["chatId"]
                    && topic::same(t, e)
                    && (owner_id.is_null() || e["operationId"] == *owner_id)
            })
        {
            let op = self
                .sent_operation(t, e)?
                .ok_or_else(|| Error::new("permission", REVIEW))?;
            if op["result"]["delegationScope"] == scope
                && stable_id(&e["messageId"])
                && self.verified_owner_reply(&op, &e["messageId"])?
            {
                return Ok(e["operationId"].clone());
            }
        }
        fail("permission", REVIEW)
    }

    pub(in crate::agent) fn confirmed_delegation_scope(
        &self,
        t: &V,
        p: &V,
        op: &V,
        result: &V,
    ) -> Result<Option<String>> {
        let key = scope(t, p);
        let mid = &result["evidence"]["platformMessageId"];
        Ok((t["delegationDelivery"]["scope"] == key
            && op["taskId"] == t["taskId"]
            && op["chatId"] == t["chatId"]
            && topic::same(t, &op["arguments"])
            && stable_id(mid)
            && self.verified_owner_reply(op, mid)?)
        .then_some(key))
    }

    fn check_routine(&self, t: &V, p: &V, c: &V, rule: &V, args: &V) -> Result<()> {
        let d = &t["delegationDelivery"];
        let state = &t["delegationState"];
        // Newly received evidence may sit after the last sent message.
        // Identical wording in a different destination is a separate turn.
        let repeated = state["lastDraft"] == text_hash(&t["delegation"]["draft"])
            && items(&state["history"])
                .iter()
                .rev()
                .find(|e| e["kind"] == "sent")
                .is_some_and(|e| e["chatId"] == t["chatId"] && topic::same(e, t));
        let quiet_until = match topic::id(t) {
            Some(id) => &p["topicQuietUntil"][id],
            None => &p["autoUntil"],
        };
        allow(
            d["kind"] == "follow"
                && !repeated
                && one_of(&t["delegation"]["kind"], &["ask", "track", "coordinate"])
                && rule["delivery"] == "auto"
                && stable_id(&rule["id"])
                && t["autoRuleId"] == rule["id"]
                && integer(&rule["afterMs"], 1, n(&d["preparedAtMs"]))
                && includes_chat(s(&rule["scope"]), c)
                && (yes(&p["inherited"]) && yes(&p["draftOnly"])
                    || contains(&p["actions"], "follow_up"))
                && contains(&self.connection["scopeGranted"], feishu::REACTION_READ)
                && n(quiet_until) <= self.now()
                && !yes(&state["reviewOnly"])
                && !yes(&state["ownerDecision"])
                && state["answer"].is_null()
                && t["ownerNote"].is_null()
                && t["ownerQuestion"].is_null()
                && t["openQuestion"].is_null()
                && !draft_for_review(t)
                && question(no_marker(&args["text"])),
            REVIEW,
        )
    }

    // The only caller setting confirm=true is the trusted, version-checked
    // owner action. No IPC or model output can supply an approval or rule ID.
    pub(in crate::agent) fn prepare_delegation_message(
        &self,
        t: &mut V,
        body: &str,
        parent: Option<&str>,
        kind: &str,
        confirm: bool,
    ) -> Result<()> {
        let id = s(&t["taskId"]);
        let saved = self.agent_task(id)?;
        let communication = self.communication_version(s(&t["accountKey"]), s(&t["chatId"]))?;
        let stage = if kind == "decision" { "follow" } else { kind };
        allow(
            managed(t)
                && managed(&saved)
                && t["source"]["type"] == "owner_gui"
                && t["status"] == "waiting_owner"
                && saved["status"] == "waiting_owner"
                && binding(t) == binding(&saved)
                && t["delegationState"]
                    .get("communicationVersion")
                    .is_none_or(|version| *version == communication)
                && stable_id(&t["delegationState"]["key"])
                && integer(&t["delegationState"]["confirmedAt"], 1, self.now())
                && !yes(&t["bodyDeleted"])
                && !yes(&t["localOnly"])
                && t["question"].is_null()
                && !human_handling::active(t)
                && items(&t["pendingCalls"]).is_empty()
                && !self.uncertain(id)?
                && matches!(kind, "first" | "expand" | "follow" | "decision")
                && t["delegation"]["stage"] == stage
                && (confirm || kind == "follow" && t["delegation"]["draft"] == body),
            STALE,
        )?;
        let p = self.agent_base(t, None, true)?;
        let c = self.agent_chat(s(&t["chatId"]))?;
        allow(
            t["delegationState"]["target"] == super::binding(&p)
                && contains(&p["actions"], "reply")
                && !topic::taken_over(&p, t)
                && contains(&self.connection["scopeGranted"], "im:message.send_as_user")
                && (parent.is_some() || !topic::required(&c) && t["threadId"].is_null())
                && parent == latest(t).as_str(),
            "请核对会话、话题和文字发送权限。",
        )?;
        valid(
            text(&json!(body), 4000) && !body.contains("（由 Vesivo 代回复）"),
            "请核对消息正文。",
        )?;
        let mut args = json!({"chatId":t["chatId"],"parentMessageId":parent,
            "text":body,"sourceDocumentIds":[]});
        if !t["threadId"].is_null() {
            args["threadId"] = t["threadId"].clone();
        }
        validate_tool("messages_reply", &args, self.now())?;
        self.check_reply_topic(t)?;
        let now = self.now();
        let expires = policy_deadline(&p).min(now + if confirm { 600_000 } else { 120_000 });
        let mut next = t.clone();
        let key = scope(t, &p);
        remove(&mut next, &["autoRuleId", "delegationDelivery"]);
        next["delegation"]["draft"] = json!(body);
        next["delegation"]["stage"] = json!("sending");
        next["delegationDelivery"] = json!({"kind":kind,"scope":key,
            "preparedAtMs":now,"expiresAtMs":expires,"communicationVersion":communication});
        if parent.is_some() {
            let sources =
                self.dispatch_sources(&json!({"task":next,"policy":p,"arguments":args}))?;
            next["delegationDelivery"]["sourceVersion"] = approvals::reply_source_version(&sources);
        }
        let generation = if t["trigger"] == "due" {
            "followUpGeneration"
        } else {
            "messageGeneration"
        };
        inc(&mut next, generation, 1);
        next["pendingCalls"] = json!([{"name":"messages_reply","id":self.id(),"arguments":args}]);
        if !confirm {
            let rule = self.reply_settings(s(&t["accountKey"]))?;
            next["autoRuleId"] = rule["id"].clone();
            self.check_routine(&next, &p, &c, &rule, &args)?;
            next["delegationDelivery"]["ownerOperationId"] = self.delegation_origin(t, &key)?;
        }
        let bound = binding(&next);
        self.agent_tx(|| {
            self.invalidate(s(&t["accountKey"]), s(&t["chatId"]), Some(id))?;
            self.save_context(id, &json!([]))?;
            if confirm {
                let mut a =
                    self.request_approval(&mut next, &p, "messages_reply", &args, REVIEW)?;
                extend(
                    &mut a,
                    json!({"status":"approved","approvedAtMs":self.now(),
                    "delegationBinding":bound, "expiresAtMs":expires}),
                );
                self.save_approval(&a, s(&t["accountKey"]))?;
            }
            extend(
                &mut next,
                json!({"status":"queued","reason":null,"updatedAtMs":self.now()}),
            );
            self.save_task(&next)
        })?;
        // The durable approval records what the owner confirmed. Dispatch
        // also needs a live, one-use permit, retired on stop or sleep.
        self.agent
            .delegation_deliveries
            .borrow_mut()
            .insert(id.to_owned(), bound);
        *t = next;
        Ok(())
    }

    // Re-run on each authorization check, including immediately before the
    // platform send. Reload the plan so a stale caller cannot redirect it.
    pub(in crate::agent) fn delegation_message_grant(
        &self,
        t: &V,
        p: &V,
        args: &V,
        a: &V,
        rule: &V,
        c: &V,
    ) -> Result<V> {
        let d = &t["delegationDelivery"];
        let bound = binding(t);
        let current = self.agent_task(s(&t["taskId"]))?;
        allow(
            t["delegation"]["stage"] == "sending"
                && current["status"] == "running"
                && !yes(&current["bodyDeleted"])
                && current["question"].is_null()
                && t["source"]["type"] == "owner_gui"
                && binding(&current) == bound
                && d["scope"] == scope(t, p)
                && d["communicationVersion"]
                    == self.communication_version(s(&t["accountKey"]), s(&t["chatId"]))?
                && integer(&d["preparedAtMs"], 1, self.now())
                && n(&d["expiresAtMs"]) > self.now()
                && contains(&p["actions"], "reply")
                && contains(&self.connection["scopeGranted"], "im:message.send_as_user")
                && items(&t["pendingCalls"]).len() == 1
                && t["pendingCalls"][0]["name"] == "messages_reply"
                && t["pendingCalls"][0]["arguments"] == *args
                && args["text"] == t["delegation"]["draft"],
            STALE,
        )?;
        if !a.is_null() {
            allow(
                a["delegationBinding"] == bound
                    && t["autoRuleId"].is_null()
                    && integer(&a["approvedAtMs"], n(&a["createdAtMs"]), self.now()),
                STALE,
            )?;
            return Ok(V::Null);
        }
        self.check_routine(t, p, c, rule, args)?;
        allow(
            self.agent.automatic_reply.as_ref() == Some(&bound)
                && self.delegation_origin(t, s(&d["scope"]))? == d["ownerOperationId"],
            REVIEW,
        )?;
        Ok(json!({"kind":"follow_up","id":rule["id"],"binding":bound,
            "expiresAtMs":d["expiresAtMs"],"ownerOperationId":d["ownerOperationId"]}))
    }

    // A reminder with no parent has no incoming reaction to check. For an
    // actual quoted message use only its verified ID, even in unmentioned groups.
    pub(in crate::agent) fn delegation_check_reactions(
        &mut self,
        t: &V,
        p: &V,
        args: &V,
    ) -> Result<()> {
        if let Some(mid) = args["parentMessageId"].as_str() {
            self.dispatch_sources(&json!({"task":t,"policy":p,"arguments":args}))?;
            let data = self.read_reply_reactions(s(&p["readGrantId"]), s(&t["chatId"]), &[mid])?;
            allow(data[mid] == json!([]), REVIEW)?;
        }
        Ok(())
    }

    pub(in crate::agent) fn dispatch_delegation(&mut self, t: &mut V) -> Result<()> {
        let id = s(&t["taskId"]).to_owned();
        let current = self.agent_task(&id)?;
        let bound = binding(t);
        allow(
            managed(t)
                && current["status"] == "queued"
                && t["status"] == "queued"
                && t["delegation"]["stage"] == "sending"
                && bound == binding(&current)
                && !self.uncertain(&id)?,
            STALE,
        )?;
        let permit = self.agent.delegation_deliveries.get_mut().remove(&id);
        allow(permit.as_ref() == Some(&bound), STALE)?;
        // An inbox or focus draft may have appeared after the owner clicked.
        if t["delegationDelivery"]["kind"] == "first" {
            self.check_delegation_origin_reply(t)?;
        }
        let p = self.agent_base(t, None, true)?;
        let call = t["pendingCalls"][0].clone();
        allow(call["name"] == "messages_reply", STALE)?;
        t["status"] = json!("running");
        self.save_task(t)?;
        self.agent.automatic_reply = t["autoRuleId"].is_string().then_some(bound);
        let dispatched = self.execute_tool(t, &p, &call);
        self.agent.automatic_reply = None;
        if self.uncertain(&id)? {
            // Never return an uncertain attempt as a draft or retry option.
            *t = self.agent_task(&id)?;
            t["delegation"]["stage"] = json!("unknown");
            extend(
                t,
                json!({"status":"unknown","reason":safe_reason("unknown")}),
            );
            self.save_task(t)?;
            return self.delegation_changed(t, false);
        }
        allow(
            dispatched? && t["status"] != "running" && t["delegation"]["stage"] != "sending",
            STALE,
        )
    }
}
