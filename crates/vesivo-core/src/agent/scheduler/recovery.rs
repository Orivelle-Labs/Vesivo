//! Recover an interrupted turn only if the same task version still owns it. Startup recovery stays in storage.
use super::*;

impl Service {
    pub(super) fn recover_run(&mut self, t: &V, error: Error, timed_out: bool) -> Result<()> {
        if !t["learning"].is_null() {
            self.learning_error(&error);
        }
        let mut current = self.agent_task(s(&t["taskId"]))?;
        if current.is_null()
            || current["informationVersion"] != n(&t["informationVersion"])
            || final_state(&current)
            || current["status"] == "paused" && current["pauseSource"] != "runtime"
        {
            return Ok(());
        }
        // Retrying a failed or interrupted turn requires fresh review.
        remove(&mut current, &["autoRuleId"]);
        if self.uncertain(s(&t["taskId"]))? {
            extend(
                &mut current,
                json!({"status":"unknown","reason":safe_reason("unknown")}),
            )
        } else if current["rewrite"].is_object()
            && !self.cancelled()
            && !self.paused
            && !self.sleeping
        {
            if current["status"] == "running"
                && !yes(&current["rewrite"]["restoreOnly"])
                && self.finish_rewrite(&current, None).is_ok()
            {
                return self.changed();
            }
            hold_for_owner(
                &mut current,
                "draft_failed",
                "原来信或授权已变化，请核对后重新起草。",
                self.now(),
            );
            self.save_context(s(&current["taskId"]), &json!([]))?;
        } else if timed_out {
            extend(
                &mut current,
                json!({"status":"waiting_owner","reason":"本轮执行超时，进度已保留。"}),
            )
        } else if self.cancelled() || self.paused || self.sleeping {
            if current["rewrite"].is_object() {
                current["rewrite"]["restoreOnly"] = json!(true);
            }
            extend(
                &mut current,
                json!({"status":"paused","pauseSource":"runtime","reason":"当前活动已暂停，外部动作不会据此被视为未执行。"}),
            );
        } else {
            extend(
                &mut current,
                json!({"status":"waiting_owner","reason":error.message}),
            )
        }
        current["updatedAtMs"] = json!(self.now());
        self.save_task(&current)?;
        self.progress()?;
        Ok(())
    }
}
