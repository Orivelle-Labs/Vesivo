//! Refresh a scheduled row, resume due work and prepare one execution under the current policy.
use super::*;

impl Service {
    pub(super) fn tick_task(&mut self, account: &str, id: &str) -> Result<()> {
        let mut t = self.agent_task(id)?;
        if delegation::managed(&t) {
            self.tick_delegation(t)?;
            return Ok(());
        }
        if t["status"] == "paused" && t["pauseSource"] == "runtime" {
            t["status"] = json!("queued");
            remove(&mut t, &["pauseSource"]);
            self.save_task(&t)?;
        }
        if t["status"] == "waiting_information"
            && !t["dueAtMs"].is_null()
            && n(&t["dueAtMs"]) <= self.now()
        {
            let p = self.policy(account, s(&t["chatId"]))?;
            if !contains(&p["actions"], "follow_up")
                || crate::topic::taken_over(&p, &t) && is_reply_task(&t)
                || t["trigger"] == "due" && t["dueAtMs"] == t["lastDueAtMs"]
            {
                return Ok(());
            }
            t["lastDueAtMs"] = t["dueAtMs"].clone();
            // Answers apply to the prior step only. Re-evaluate the next
            // action against the original delegation and current context.
            remove(
                &mut t,
                &[
                    "ownerNote",
                    "ownerQuestion",
                    "priorOwnerAnswers",
                    "autoRuleId",
                ],
            );
            extend(
                &mut t,
                json!({"dueAtMs":null,"status":"queued","trigger":"due","reason":null,"pendingCalls":[]}),
            );
            inc(&mut t, "followUpGeneration", 1);
            self.agent_tx(|| {
                self.save_context(s(&t["taskId"]), &json!([]))?;
                self.save_task(&t)
            })?;
        }
        if t["status"] == "queued" {
            if let Some(at) = self.image_due(&t).filter(|at| *at > self.now()) {
                self.agent.next = Some(self.agent.next.unwrap_or(i64::MAX).min(at));
                return Ok(());
            }
            self.run_task(t)?
        }
        Ok(())
    }

    pub(in crate::agent) fn run_task(&mut self, t: V) -> Result<()> {
        self.agent.automatic_reply = None;
        self.agent.deadline = Some(self.now() + TASK_TIMEOUT_MS);
        let result = if !t["learning"].is_null() || !t["review"].is_null() {
            self.analysis_only(|service| service.run_steps(&t))
        } else {
            self.run_steps(&t)
        };
        self.agent.automatic_reply = None;
        let timed_out = self.agent.deadline.take().is_some_and(|d| self.now() >= d);
        match result {
            Ok(()) => Ok(()),
            Err(error) => self.recover_run(&t, error, timed_out),
        }
    }

    fn run_steps(&mut self, initial: &V) -> Result<()> {
        let mut t = initial.clone();
        let id = s(&initial["taskId"]);
        if text(&t["question"], 1000) || human_handling::held(&t) {
            // A restart, policy change or generic resume is not an answer.
            t["status"] = json!("waiting_owner");
            remove(&mut t, &["autoRuleId"]);
            self.save_task(&t)?;
            return self.changed();
        }
        let p = self.agent_base(&t, None, true)?;
        extend(
            &mut t,
            json!({"status":"running","reason":null,"updatedAtMs":self.now()}),
        );
        self.save_task(&t)?;
        self.progress()?;
        if !t["learning"].is_null() {
            return self.summarize(t, &p);
        }
        if !t["review"].is_null() {
            return self.run_review(t, &p);
        }
        if yes(&t["rewrite"]["restoreOnly"]) {
            self.finish_rewrite(&t, None)?;
            return self.changed();
        }
        if t.get("rewrite").is_some() {
            self.rewrite_source(&t, &p)?;
        }
        let mut messages = self.a_context(id)?;
        let fresh = items(&messages).is_empty();
        if fresh {
            messages = self.initial_context(&mut t, &p)?;
            if t.get("rewrite").is_some() {
                self.rewrite_source(&t, &p)?;
            }
        } else if is_reply_task(&t) || owner_decision::delegated(&t) {
            self.check_reply_topic(&t)?;
        }
        if fresh || self.refresh_memory_context(&mut t, &mut messages)? {
            self.agent_tx(|| {
                self.save_context(id, &messages)?;
                self.save_task(&t)
            })?;
        }
        if t["cloudGeneration"].is_string() && items(&t["cloudDocuments"]).is_empty() {
            self.progress()?;
        }
        self.run_turns(id, t, p, messages)
    }
}
