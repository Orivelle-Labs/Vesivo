use super::*;

fn pending_conversation(t: &V) -> bool {
    (is_inbox(t) || s(&t["businessKey"]).starts_with("focus-reply:"))
        && !yes(&t["bodyDeleted"])
        && (one_of(
            &t["status"],
            &[
                "waiting_owner",
                "waiting_information",
                "failed",
                "unknown",
                "queued",
                "running",
            ],
        ) || t["status"] == "paused" && t["pauseSource"] != "takeover")
}

fn due_time(t: &V) -> i64 {
    t["dueAtMs"]
        .as_i64()
        .or_else(|| {
            let day = NaiveDate::parse_from_str(s(&t["dueDay"]), "%Y-%m-%d").ok()?;
            day.and_hms_milli_opt(23, 59, 59, 999)?
                .and_local_timezone(Local)
                .latest()
                .map(|x| x.timestamp_millis())
        })
        .unwrap_or(i64::MAX)
}
fn overview(work: &[&V], memories: &[V], now: i64) -> V {
    let mut open = work
        .iter()
        .copied()
        .filter(|t| {
            !legacy_candidate(t)
                && (!yes(&t["bodyDeleted"]) || t["status"] == "unknown")
                && !one_of(&t["status"], &["completed", "cancelled"])
        })
        .collect::<Vec<_>>();
    open.sort_by_key(|t| (due_time(t), std::cmp::Reverse(n(&t["updatedAtMs"]))));
    let day =
        |at| DateTime::from_timestamp_millis(at).map(|dt| dt.with_timezone(&Local).date_naive());
    let today = day(now);
    let due_today = open
        .iter()
        .filter(|t| t["participation"] != "confirm" && day(due_time(t)) == today)
        .count();
    let upcoming = open
        .iter()
        .take(3)
        .map(|t| {
            let mut row = selected(
                t,
                &[
                    "taskId",
                    "chatId",
                    "title",
                    "dueAtMs",
                    "dueDay",
                    "status",
                    "participation",
                    "updatedAtMs",
                ],
            );
            if delegation::managed(t) {
                row["delegated"] = json!(true);
            }
            row
        })
        .collect::<Vec<_>>();
    let mut notes = memories
        .iter()
        .filter(|m| {
            one_of(&m["source"]["type"], &["scheduled", "reply_review"])
                && learning::usable_knowledge(m)
                && !yes(&m["disabled"])
                && (m["expiresAtMs"].is_null() || n(&m["expiresAtMs"]) > now)
        })
        .collect::<Vec<_>>();
    notes.sort_by_key(|m| std::cmp::Reverse(n(&m["updatedAtMs"])));
    let notes = notes
        .into_iter()
        .take(2)
        .map(|m| {
            selected(
                m,
                &[
                    "memoryId",
                    "category",
                    "text",
                    "expiresAtMs",
                    "knowledgeType",
                    "verification",
                ],
            )
        })
        .collect::<Vec<_>>();
    let mut summary =
        json!({"openCount":open.len(),"dueToday":due_today,"upcoming":upcoming,"notes":notes});
    // A change in an existing item doesn't change openCount. Count across
    // the whole list, even when the item isn't among the three upcoming ones.
    let pending = open
        .iter()
        .filter(|t| {
            t["status"] == "waiting_information"
                && one_of(&t["participation"], &["confirm", "progress"])
        })
        .count();
    if pending > 0 {
        summary["participationPending"] = json!(pending);
    }
    summary
}

impl Service {
    pub(super) fn count_missing(&self, v: &mut V, kind: &str) -> Result<()> {
        let (sql, id) = if kind == "task" {
            (
                "SELECT count(*) FROM agent_calls WHERE task_id=? AND (status<>'completed' OR json_extract(usage_json,'$.known')=0)",
                s(&v["taskId"]),
            )
        } else {
            (
                "SELECT count(*) FROM agent_calls WHERE policy_id=? AND (status<>'completed' OR json_extract(usage_json,'$.known')=0)",
                s(&v["policyId"]),
            )
        };
        let count: i64 = self.db.query_row(sql, [id], |r| r.get(0))?;
        check(
            v["usage"].is_null() || v["usage"].is_object(),
            "storage",
            "无法读取任务用量。",
        )?;
        v["usage"]["unreportedModelCalls"] =
            json!(count.max(n(&v["usage"]["unreportedModelCalls"])));
        Ok(())
    }
    #[cfg(test)]
    pub(crate) fn agent_snapshot(&self) -> Result<V> {
        self.agent_snapshot_with_count(&self.chats()?, &self.grants()?)
            .map(|(view, _)| view)
    }
    pub(crate) fn agent_snapshot_with_count(
        &self,
        chats: &[V],
        grants: &[V],
    ) -> Result<(V, usize)> {
        let account = self.active_key()?;
        let mut policies = self.policies(&account)?;
        let now = self.now();
        let missing=self.db.prepare("SELECT policy_id,count(*) FROM agent_calls WHERE status<>'completed' OR json_extract(usage_json,'$.known')=0 GROUP BY policy_id")?.query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,i64>(1)?)))?.collect::<rusqlite::Result<HashMap<_,_>>>()?;
        for p in &mut policies {
            check(
                p.is_object() && (p["usage"].is_null() || p["usage"].is_object()),
                "storage",
                "无法读取策略用量。",
            )?;
            if let Some(mut quiet) = p.as_object_mut().and_then(|p| p.remove("topicQuietUntil"))
                && let Some(deadlines) = quiet.as_object_mut()
            {
                deadlines.retain(|id, until| {
                    crate::topic::valid(&json!(id)) && integer(until, now + 1, MAX_INT)
                });
                if !deadlines.is_empty() {
                    p["topicQuietUntil"] = quiet;
                }
            }
            let count = missing.get(s(&p["policyId"])).copied().unwrap_or_default();
            p["usage"]["unreportedModelCalls"] =
                json!(count.max(n(&p["usage"]["unreportedModelCalls"])));
        }
        let mut all = self.agent_tasks(&account, None)?;
        all.retain(|t| !yes(&t["taskDeleted"]));
        let mut visible = all
            .iter()
            .filter(|t| t["status"] == "running")
            .chain(all.iter().rev().filter(|t| t["status"] != "running"))
            .collect::<Vec<_>>();
        if visible.len() > 100 {
            // Background jobs and finished turns must not push an older owner
            // decision out of the bounded snapshot. Keep running jobs first.
            visible.sort_by_key(|t| {
                if t["status"] == "running" {
                    0
                } else if pending_conversation(t) {
                    1
                } else {
                    2
                }
            });
        }
        // Keep the cap on full tasks. Decisions beyond it need only the
        // conversation context and edit version, never a tool payload.
        let mut extra_decisions: Vec<_> = visible
            .iter()
            .skip(100)
            .filter(|t| pending_conversation(t))
            .map(|t| {
                let mut row = selected(
                    t,
                    &[
                        "taskId",
                        "chatId",
                        "businessKey",
                        "source",
                        "threadId",
                        "updatedAtMs",
                        "informationVersion",
                        "status",
                        "pauseSource",
                        "reason",
                        "incoming",
                        "question",
                        "questionKind",
                        "suggestions",
                        "renewedAtMs",
                        "ownerReview",
                        "humanHandling",
                        "humanReplied",
                        "cloudDocuments",
                        "mentionsAll",
                    ],
                );
                row["hasPendingCalls"] = json!(!items(&t["pendingCalls"]).is_empty());
                if owner_decision::show_reconsideration(t) {
                    row["canReconsiderReply"] = json!(true);
                }
                if t["rewrite"].is_object() {
                    row["rewriting"] = json!(true);
                }
                row
            })
            .collect();
        let mut tasks = visible.into_iter().take(100).cloned().collect::<Vec<_>>();
        self.present_delegations(&mut tasks, false)?;
        for t in &mut tasks {
            if owner_decision::show_reconsideration(t) {
                t["canReconsiderReply"] = json!(true);
            }
            rewrite::present_rewrite(t);
            let stage = self.agent.image_request.borrow();
            if t["status"] == "running" && stage["taskId"] == t["taskId"] && !stage.is_null() {
                t["imageRequest"] = stage.clone();
            }
            self.count_missing(t, "task")?
        }
        let mut approvals = self.approvals(&account)?;
        approvals.retain(|a| one_of(&a["status"], &["pending", "approved"]));
        self.present_incoming(
            tasks
                .iter_mut()
                .chain(&mut extra_decisions)
                .chain(&mut approvals),
        )?;
        for a in &mut approvals {
            remove(a, &["sourceVersion"]);
            if n(&a["expiresAtMs"]) <= self.now() {
                // Invalidated records were filtered out above. Never offer
                // another review for an already approved or dispatched call.
                if a["status"] == "pending" && reply_action(s(&a["toolName"])) {
                    a["canRecheck"] = json!(true);
                }
                a["status"] = json!("expired")
            }
        }
        let (mut learning, binding) =
            self.learning_preview(self.agent.manual_batches.is_empty())?;
        // This short-lived receipt lets the native supervisor bind a learnNow
        // confirmation to one task at a time. It never carries message bodies or
        // creates an executable policy, and disappears on cancellation/restart.
        if let Some(batch) = self.agent.manual_batches.front()
            && batch["accountKey"] == account
        {
            learning["manualRequest"] = json!({
                "key": batch["key"],
                "accountKey": batch["accountKey"],
                "chatId": batch["chatId"],
                "grantId": batch["learning"]["grantId"],
                "samplesSha256": digest(&batch["learning"]["samples"]),
                "binding": batch["binding"],
            });
        }
        learning["running"] = json!(
            !self.agent.manual_batches.is_empty()
                || all
                    .iter()
                    .any(|t| !t["learning"].is_null() && t["status"] == "running")
        );
        // Inbox progress publishes multiple revisions per window. A click may
        // cross those updates only while the exact scope and sample IDs stay
        // unchanged, including when a standing policy needs no confirmation.
        if let Some(binding) = binding.filter(|_| learning["running"] == false) {
            let mut preview = self.agent.manual_preview.borrow_mut();
            let since = match preview.as_ref() {
                Some(p) if p.binding == binding => p.since,
                _ => self.revision()?,
            };
            *preview = Some(ManualPreview { since, binding });
            learning["manualSinceRevision"] = json!(since);
        } else {
            self.agent.manual_preview.take();
        }
        if let Some(t) = all
            .iter()
            .rev()
            .find(|t| t["learning"]["selection"].is_object() && !yes(&t["bodyDeleted"]))
        {
            learning["conversation"] = json!({
                "id":t["learning"]["selection"]["id"], "chatId":t["chatId"],
                "status":t["status"], "reason":t["reason"],
                "proposals":learning::conversation::summary_proposals(t)
            });
        }
        if let Some(t) = all
            .iter()
            .filter(|t| {
                !t["learning"].is_null()
                    && t["learning"]["selection"].is_null()
                    && t["learning"]["generation"] == learning["generation"]
            })
            .max_by_key(|t| n(&t["updatedAtMs"]))
            && t["status"] == "waiting_owner"
        {
            learning["error"] = t["reason"].clone()
        }
        let work = all.iter().rev().filter(|t| is_work(t)).collect::<Vec<_>>();
        let mut memories = self.memories(&account)?;
        let suggestions = self.memory_suggestions(&account, &memories)?;
        let overview = overview(&work, &memories, self.now());
        memories.truncate(100);
        let enabled = yes(&self.aget("enabled", json!(false))?);
        let status = if self.stopping {
            "stopped"
        } else if self.sleeping {
            "sleeping"
        } else if self.paused
            || self.maintenance
            || !enabled
            || self.agent.stopped
            || !model_ready(&self.model)
        {
            "paused"
        } else if self.agent.active {
            "running"
        } else {
            "idle"
        };
        let rule = self.reply_settings(&account)?;
        let mut snapshot = json!({"focus":self.focus_view(&policies, chats, grants)?,"replySettings":selected(&rule,&["scope","delivery"]),"learning":learning,"overview":overview,
            "workCount":work.len(),"defaultPolicy":self.default_policy(&account)?,"enabled":enabled,"status":status,"modelFingerprint":self.model["fingerprint"],
            "policies":policies,"tasks":tasks,"memories":memories,"approvals":approvals});
        if !suggestions.is_empty() {
            snapshot["memorySuggestions"] = V::Array(suggestions);
        }
        let proposed = self.delegation_suggestions(&account)?;
        if let Some(alert) = self.agent.delegation_alert.borrow().as_ref() {
            snapshot["delegationAlert"] = alert.clone();
        }
        if !proposed.is_empty() {
            snapshot["delegationSuggestions"] = V::Array(proposed);
        }
        if !self.agent.organization.status.is_null() {
            snapshot["memoryOrganization"] = self.agent.organization.status.clone();
        }
        if !self.agent.organization.request.is_null() {
            snapshot["organizationRequest"] = self.agent.organization.request.clone();
        }
        if !self.cloud_reading(&account)?.is_null() {
            snapshot["replySettings"]["cloudDocuments"] = json!(true);
        }
        if !work.is_empty() {
            snapshot["workVersion"] = json!(self.agent.work_version.get());
        }
        let mut extraction = self.task_extraction(&account)?;
        if !extraction.is_null() {
            remove(&mut extraction, &["quoteReview"]);
            snapshot["taskExtraction"] = extraction;
        }
        if broadcast_needs_decision(&rule) {
            snapshot["broadcastNeedsDecision"] = json!(true);
        }
        let handled = self.aget(&format!("handled:{account}"), V::Null)?;
        if !handled.is_null() {
            snapshot["handledRevision"] = handled;
        }
        if !extra_decisions.is_empty() {
            snapshot["extraDecisions"] = V::Array(extra_decisions);
        }
        // Count the same history once, before the UI cap, without another JSON scan.
        Ok((snapshot, all.len()))
    }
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
            let mut t = self.agent_task(s(&t["taskId"]))?;
            if delegation::managed(&t) {
                self.tick_delegation(t)?;
                continue;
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
                let p = self.policy(&account, s(&t["chatId"]))?;
                if !contains(&p["actions"], "follow_up")
                    || crate::topic::taken_over(&p, &t) && is_reply_task(&t)
                    || t["trigger"] == "due" && t["dueAtMs"] == t["lastDueAtMs"]
                {
                    continue;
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
                    continue;
                }
                self.run_task(t)?
            }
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
    pub(super) fn run_task(&mut self, t: V) -> Result<()> {
        self.agent.automatic_reply = None;
        self.agent.deadline = Some(self.now() + TASK_TIMEOUT_MS);
        let result = if !t["learning"].is_null() || !t["review"].is_null() {
            self.analysis_only(|service| service.run_steps(&t))
        } else {
            self.run_steps(&t)
        };
        self.agent.automatic_reply = None;
        let timed_out = self.agent.deadline.take().is_some_and(|d| self.now() >= d);
        if let Err(error) = result {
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
        }
        Ok(())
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
    pub(crate) fn agent_delete_bodies(&mut self) -> Result<()> {
        self.agent.local_change = None;
        self.agent_stop();
        self.agent_tx(|| {
            self.focus_clear(true)?;
            self.clear_delegation_discovery()?;
            self.db.execute("DELETE FROM agent_settings WHERE key GLOB 'taskBatch:*'",[])?;
            for mut t in self.a_rows("SELECT task_json FROM agent_tasks", [])? {
                self.count_missing(&mut t, "task")?;
                remove(
                    &mut t,
                    &[
                        "review",
                        "delegation","delegationState","delegationDelivery","delegationAnalysis",
                        "ownerReactions",
                        "reactionResolved",
                        "focusDraft",
                        "imageSources",
                        "imageFollowUps",
                        "cloudGeneration","cloudSources","cloudDocuments",
                        "incoming",
                        "humanHandling",
                        "humanAssistance",
                        "humanAccepted",
                        "humanFollowUps",
                        "humanReplied",
                        "ownerNote",
                        "openQuestion",
                        "requiresOwnerFact",
                        "ownerQuestion",
                        "priorOwnerAnswers",
                        "rewrite",
                        "question",
                        "questionKind",
                        "suggestions",
                        "noReplyOption",
                        "decisionAnswerVersion",
                        "factAnswerVersion",
                        "lastProgress",
                        "note",
                        "participation",
                        "beforeProgress",
                        "participationStopped",
                        "extractionGeneration",
                        "extractionObject",
                        "extractionThread",
                        "topic",
                        "verb",
                        "dueDay",
                    ],
                );
                let steps = items(&t["steps"])
                    .iter()
                    .map(|s| {
                        selected(
                            s,
                            &["stepId", "name", "status", "startedAtMs", "completedAtMs"],
                        )
                    })
                    .collect::<Vec<_>>();
                if !final_state(&t) {
                    t["status"] = json!(if self.uncertain(s(&t["taskId"]))? {
                        "unknown"
                    } else {
                        "cancelled"
                    })
                }
                extend(
                    &mut t,
                    json!({"instruction":"","title":"正文已删除","completionCriteria":"","bodyDeleted":true,"pendingCalls":[],"documentEvidence":{},"steps":steps,"result":null,"reason":"本机正文已删除；外部已发送内容无法由此撤回。"}),
                );
                inc(&mut t, "informationVersion", 1);
                self.save_task(&t)?;
            }
            for mut p in self.a_rows("SELECT policy_json FROM agent_policies", [])? {
                self.count_missing(&mut p, "policy")?;
                self.save_policy(&p)?
            }
            let notes=self.a_rows(
                "SELECT memory_json FROM agent_memories WHERE deleted=0
                 UNION ALL SELECT memory_json FROM agent_memory_proposals",
                [],
            )?;
            for note in notes {
                if note["source"]["type"] == "merged" {
                    self.forget_memory_origins(s(&note["accountKey"]), &note)?;
                }
                self.forget_memory_content(s(&note["accountKey"]), &note)?;
            }
            self.db.execute_batch(
                "DELETE FROM agent_samples;
                 DELETE FROM agent_settings WHERE key LIKE 'organization:%';
                 DELETE FROM agent_memory_proposals;
                 DELETE FROM agent_contexts;
                 UPDATE agent_memories SET memory_json='{}',deleted=1;
                 UPDATE agent_approvals SET approval_json=json_set(
                   json_remove(approval_json,'$.draft','$.incoming','$.sourceVersion','$.previousDraft','$.rewriteFailed'),'$.arguments',json('{}'),'$.status','expired');
                 UPDATE agent_operations SET arguments_json='{}',result_json=NULL;
                 UPDATE agent_calls SET usage_json=NULL;"
            )?;
            self.memory_version.replace(self.id());
            self.proposal_version.replace(self.id());
            Ok(())
        })?;
        self.changed()
    }
    pub(crate) fn agent_clear(&mut self, erase: bool) -> Result<()> {
        self.agent.local_change = None;
        self.agent_stop();
        self.agent_tx(|| {
            self.focus_clear(erase)?;
            self.clear_delegation_discovery()?;
            self.aset("enabled", &json!(false))?;
            self.db.execute_batch("DELETE FROM agent_samples; DELETE FROM agent_settings WHERE key LIKE 'defaultPolicy:%' OR key LIKE 'replySettings:%' OR key LIKE 'cloudReading:%' OR key LIKE 'taskExtraction:%' OR key LIKE 'taskBatch:%' OR key LIKE 'learning:%'")?;
            for mut p in self.a_rows("SELECT policy_json FROM agent_policies", [])? {
                extend(&mut p, json!({"enabled":false,"revoked":true}));
                inc(&mut p, "version", 1);
                self.save_policy(&p)?;
            }
            if erase {
                self.db.execute_batch(
                    "DELETE FROM agent_contexts;
                     DELETE FROM agent_calls;
                     DELETE FROM agent_operations;
                     DELETE FROM agent_events;
                     DELETE FROM agent_tasks;
                     DELETE FROM agent_memories;
                     DELETE FROM agent_memory_proposals;
                     DELETE FROM agent_memory_tombstones;
                     DELETE FROM agent_memory_source_tombstones;
                     DELETE FROM agent_approvals;
                     DELETE FROM agent_policies;
                     DELETE FROM agent_settings;"
                )?;
                self.memory_version.replace(self.id());
                self.proposal_version.replace(self.id());
            }
            Ok(())
        })?;
        self.changed()
    }
}
