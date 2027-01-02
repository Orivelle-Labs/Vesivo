//! Single-writer scheduler. Each cycle observes the same cancellation epoch
//! between jobs. Pending owner requests, focus and background work are serial.
use super::*;

mod maintenance;
mod recovery;
mod snapshot;
mod task;
mod turns;

impl Service {
    pub(crate) fn agent_stop(&mut self) {
        self.agent.delegation_deliveries.get_mut().clear();
        self.agent.delegation_resumed_at = 0;
        self.agent.organization = Default::default();
        self.agent.memory_change.take();
        self.agent.communication_change = None;
        self.agent.images.get_mut().clear();
        self.agent.reaction_cursor.clear();
        self.agent.image_request.take();
        self.agent.focus_due.set(None);
        self.agent.stopped = true;
        self.agent.requested = false;
        self.agent.manual_preview.take();
        self.learning_end(Code::Cancelled);
        self.agent.manual_batches.clear();
        self.agent.next = None;
    }
    pub(crate) fn agent_kick(&mut self) {
        self.agent.focus_due.set(None);
        self.agent.stopped = false;
        self.agent.requested = true;
        self.agent.next = None;
    }
    fn continuing(&mut self, epoch: u64) -> Result<bool> {
        if self.host.update_pending() {
            // agent_cycle consumed its wake-up. Preserve the remaining work
            // if the installer gives the coordinator back to this process.
            self.agent.requested = true;
            return Ok(false);
        }
        Ok(!self.agent.stopped
            && !self.cancelled()
            && self.epoch == epoch
            && !self.paused
            && !self.sleeping
            && !self.maintenance
            && self.verified_connection()
            && model_ready(&self.model)
            && yes(&self.aget("enabled", json!(false))?))
    }
    // These accepted requests can span several ticks. Their remaining
    // batches are held in memory, unlike ordinary scheduled tasks.
    pub(crate) fn update_batches_pending(&self) -> bool {
        self.agent.organization.running() || !self.agent.manual_batches.is_empty()
    }
    pub(crate) fn agent_tick(&mut self) -> Result<()> {
        if self.agent.active || self.cancelled() {
            return Ok(());
        }
        if self.agent.organization.running() {
            // Only one model batch per turn, allowing pending edits, pauses
            // and other protective controls to intervene between calls.
            self.agent.active = true;
            let result = self.analysis_only(|service| service.run_organization_batch());
            self.agent.active = false;
            result?;
            if !self.agent.organization.running() {
                self.progress()?;
            }
            return Ok(());
        }
        if self.agent.stopped {
            return Ok(());
        }
        let due = self.agent.requested || self.agent.next.is_some_and(|d| d <= self.now());
        let batch = if self.agent.manual_batches.is_empty() {
            self.focus_take()?
        } else {
            None
        };
        if self.agent.focus_dirty.replace(false) {
            self.changed()?;
        }
        if !due && batch.is_none() {
            return Ok(());
        }
        self.agent.active = true;
        let result = if let Some((batch, trace)) = batch {
            self.analysis_only(|service| service.analyze_focus(&batch, trace))
        } else {
            self.agent_cycle()
        };
        self.agent.active = false;
        if result.is_err() && !self.agent.stopped && !self.agent.requested {
            self.agent.next = Some(self.now() + 1000)
        }
        result
    }
    fn agent_cycle(&mut self) -> Result<()> {
        if self.agent.delegation_resumed_at == 0 {
            self.agent.delegation_resumed_at = self.now();
        }
        self.agent.requested = false;
        self.agent.next = None;
        let epoch = self.epoch;
        let account = self.active_key()?;
        if let Some(manual) = self.agent.manual_batches.front().cloned() {
            // Publish each receipt until its one inference has finished. Never
            // refill the queue from rows that arrived after the user's click.
            let result = (|| {
                if manual["accountKey"] != account
                    || !model_ready(&self.model)
                    || self.learning_manual_scope(s(&manual["chatId"]), &manual["learning"])?["binding"]
                        != manual["binding"]
                {
                    return Ok(false);
                }
                self.run_learning(&manual)
            })();
            if matches!(result, Ok(true)) {
                self.agent.manual_batches.pop_front();
                if self.agent.manual_batches.is_empty() {
                    self.learning_end(Code::Ok);
                }
            } else {
                self.learning_end(
                    result
                        .as_ref()
                        .err()
                        .map_or(Code::ScopeChanged, |e| Code::error(&e.kind)),
                );
                self.agent.manual_batches.clear();
            }
            self.agent.requested =
                !self.agent.manual_batches.is_empty() || yes(&self.aget("enabled", json!(false))?);
            self.progress()?;
            return result.map(|_| ());
        }
        if !self.continuing(epoch)? {
            return Ok(());
        }
        self.ingest(None)?;
        self.retire_stale(true)?;
        let chats = self.chats()?;
        let grants = self.grants()?;
        let policies = self.policies(&account)?;
        let chats: HashMap<_, _> = chats.iter().map(|x| (s(&x["chatId"]), x)).collect();
        let grants: HashMap<_, _> = grants.iter().map(|x| (s(&x["grantId"]), x)).collect();
        let inbox_only = yes(&self.default_policy(&account)?["draftOnly"])
            && policies.iter().all(|p| {
                yes(&p["draftOnly"])
                    || !yes(&p["enabled"])
                    || yes(&p["revoked"])
                    || grants
                        .get(s(&p["readGrantId"]))
                        .is_some_and(|g| yes(&g["automatic"]))
                        && !contains(&p["actions"], "follow_up")
            });
        if !inbox_only {
            self.agent.next = Some(self.now() + 1000)
        } else {
            let c = self.learning_config(&account)?;
            if yes(&c["enabled"]) && (yes(&c["scheduled"]) || yes(&c["weekly"])) {
                self.agent.next = Some(self.now() + 60000)
            }
        }
        // At most one finite read per cycle, including failures.
        let start = policies
            .iter()
            .position(|p| p["chatId"] == self.agent.last_read)
            .map_or(0, |i| i + 1);
        for i in 0..policies.len() {
            let p = &policies[(start + i) % policies.len()];
            let chat = s(&p["chatId"]);
            let grant = s(&p["readGrantId"]);
            let (Some(c), Some(g)) = (chats.get(chat), grants.get(grant)) else {
                continue;
            };
            if p["chatRevision"] != n(&c["permissionRevision"])
                || !yes(&p["enabled"])
                || yes(&p["readBlocked"])
                || yes(&p["revoked"])
                || !yes(&p["modelConsent"])
                || p["modelFingerprint"] != self.model["fingerprint"]
                || policy_deadline(p) <= self.now()
            {
                continue;
            }
            let Some(u) = items(&g["usage"]).iter().find(|u| u["chatId"] == chat) else {
                continue;
            };
            if yes(&g["automatic"])
                || self
                    .agent
                    .images
                    .borrow()
                    .values()
                    .any(|job| job.matches_chat(chat))
                || !contains(&g["chatIds"], chat)
                || g["decision"] != "allowed"
                || read_deadline(g) <= self.now()
                || n(&u["windowsUsed"]) >= n(&g["maxWindowsPerChat"])
                || !u["lastStartedAtMs"].is_null()
                    && self.now() - n(&u["lastStartedAtMs"]) < n(&g["minIntervalMs"])
                || !self.chat_allowed(c)
            {
                continue;
            }
            if !self.continuing(epoch)? {
                return Ok(());
            }
            self.agent.last_read = chat.to_owned();
            let _ = self.read_window(grant, chat);
            if !self.continuing(epoch)? {
                return Ok(());
            }
            self.agent_ingest(chat)?;
            break;
        }
        let mut feedback = Vec::new();
        for t in self.agent_tasks(&account, None)? {
            if !self.continuing(epoch)? {
                return Ok(());
            }
            if t["status"] == "completed" && delegation::managed(&t) {
                if t["delegationState"]["feedback"]["due"].is_i64() {
                    feedback.push(t);
                }
                continue;
            }
            if yes(&t["localOnly"])
                || !t["learning"].is_null()
                || !t["focusAnalysis"].is_null()
                || !t["extraction"].is_null()
                || !t["delegationAnalysis"].is_null()
            {
                continue;
            }
            self.tick_task(&account, s(&t["taskId"]))?;
        }
        if self.continuing(epoch)? {
            self.extract_next(&account)?;
        }
        if self.continuing(epoch)? {
            self.tick_feedback(&account, feedback)?;
        }
        if self.continuing(epoch)? {
            self.delegation_discover(&account)?;
        }
        if self.continuing(epoch)? {
            let next = self.learning_next(false)?;
            if !next.is_null() {
                self.learning_begin(Operation::Scheduled);
                let result = self.run_learning(&next);
                self.learning_end(match &result {
                    Ok(true) => Code::Ok,
                    Ok(false) => Code::ScopeChanged,
                    Err(e) => Code::error(&e.kind),
                });
                result?;
                if self.continuing(epoch)? {
                    self.agent.requested = true
                }
            }
        }
        Ok(())
    }
    pub(super) fn analysis_only(
        &mut self,
        run: impl FnOnce(&mut Self) -> Result<()>,
    ) -> Result<()> {
        self.host.set_analyzing(true);
        let result = run(self);
        self.host.set_analyzing(false);
        result
    }
}
