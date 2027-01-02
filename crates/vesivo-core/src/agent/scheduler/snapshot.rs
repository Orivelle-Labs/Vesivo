//! Bounded UI snapshots and usage accounting for the entire task history.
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
    pub(in crate::agent) fn count_missing(&self, v: &mut V, kind: &str) -> Result<()> {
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
}
