//! No delegated analysis can call a tool. A short-lived job binds the exact
//! prompt and serialized input to the current grants of every contributing chat.
use super::*;

pub fn is_delegation_prompt(prompt: &str) -> bool {
    matches!(
        prompt,
        planning::DELEGATION_PLAN_PROMPT
            | discovery::DELEGATION_DISCOVERY_PROMPT
            | feedback::FEEDBACK_PROMPT
            | progress::PROGRESS_PROMPT
            | progress::REVIEW_PROMPT
    )
}

pub(super) fn binding(p: &V) -> V {
    selected(
        p,
        &[
            "accountKey",
            "chatId",
            "policyId",
            "version",
            "readGrantId",
            "chatRevision",
            "modelFingerprint",
        ],
    )
}

impl Service {
    pub(super) fn delegation_bindings_current(&self, bindings: &[V]) -> Result<bool> {
        let account = self.active_key()?;
        if account.is_empty() || bindings.is_empty() || !model_ready(&self.model) {
            return Ok(false);
        }
        let grants = self.grants()?;
        let chats = self.chats()?;
        for b in bindings {
            let id = s(&b["chatId"]);
            let p = self.policy(&account, id)?;
            if binding(&p) != *b
                || p["accountKey"] != account
                || p["source"] != "owner_gui"
                || !yes(&p["enabled"])
                || yes(&p["revoked"])
                || yes(&p["readBlocked"])
                || !yes(&p["modelConsent"])
                || p["modelFingerprint"] != self.model["fingerprint"]
                || policy_deadline(&p) <= self.now()
                || !chats.iter().any(|c| {
                    c["chatId"] == id
                        && self.chat_allowed(c)
                        && p["chatRevision"] == n(&c["permissionRevision"])
                })
                || !grants.iter().any(|g| {
                    g["grantId"] == p["readGrantId"]
                        && g["decision"] == "allowed"
                        && !yes(&g["collectionPaused"])
                        && read_deadline(g) > self.now()
                        && contains(&g["chatIds"], id)
                })
            {
                return Ok(false);
            }
        }
        Ok(true)
    }

    pub(in crate::agent) fn delegation_infer(
        &self,
        policy: &V,
        prompt: &str,
        body: &V,
        policies: &[V],
    ) -> Result<V> {
        let mut bindings = vec![binding(policy)];
        for p in policies {
            let b = binding(p);
            if !bindings.contains(&b) {
                bindings.push(b);
            }
        }
        allow(
            is_delegation_prompt(prompt)
                && body.is_object()
                && bindings.len() <= 64
                && self.delegation_bindings_current(&bindings)?,
            "请先确认会话授权和模型设置。",
        )?;
        let messages = json!([{"role":"system","content":prompt},
                              {"role":"user","content":body.to_string()}]);
        valid(
            json!({"messages":messages,"tools":[]}).to_string().len() <= MODEL_BYTES,
            "必要上下文已达到本次模型传输上限，请缩小任务范围。",
        )?;
        let job = self.agent_tx(|| {
            let mut t = self.new_task(&json!({
                "chatId":policy["chatId"], "businessKey":format!("delegate-analysis:{}",self.id()),
                "title":"分析委托", "instruction":"", "completionCriteria":"",
                "source":{"type":"owner_gui","messageIds":[]}
            }))?;
            t["status"] = json!("running");
            t["delegationAnalysis"] = json!({"promptHash":sha256(prompt),
                "inputHash":text_hash(&messages[1]["content"]), "bindings":bindings});
            self.save_task(&t)?;
            Ok(t)
        })?;
        let result = (|| {
            let answer = self.infer(&job, policy, &messages, None)?;
            self.agent_base(&job, Some(policy), false)?;
            allow(
                self.delegation_bindings_current(&bindings)?,
                "相关会话或消息已变化，请重新生成计划。",
            )?;
            let parsed = serde_json::from_str::<V>(s(&answer["content"])).unwrap_or_default();
            check(
                answer["role"] == "assistant"
                    && items(&answer["toolCalls"]).is_empty()
                    && answer["toolCallId"].is_null()
                    && parsed.is_object(),
                "protocol",
                "未能核对委托结果，请重试。",
            )?;
            Ok(parsed)
        })();
        self.db.execute(
            "DELETE FROM agent_tasks WHERE task_id=? AND business_key=?",
            params![s(&job["taskId"]), s(&job["businessKey"])],
        )?;
        result
    }
}
