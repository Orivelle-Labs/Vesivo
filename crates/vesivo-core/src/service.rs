use super::*;
use std::collections::{HashMap, HashSet};
impl Service {
    pub(crate) fn now(&self) -> i64 {
        self.host.now()
    }
    pub(crate) fn id(&self) -> String {
        self.host.id()
    }
    pub(crate) fn cancelled(&self) -> bool {
        self.stopping || self.host.cancelled()
    }
    pub(crate) fn stop(&mut self) {
        self.inbox_cancel();
        self.epoch = self.epoch.wrapping_add(1);
        self.agent_stop();
        self.interrupt_connection();
        self.ephemeral = V::Null;
    }
    pub(crate) fn changed(&self) -> Result<()> {
        self.atomic(|| {
            self.set("connection", &self.connection)?;
            self.bump()
        })?;
        if !self.initializing {
            self.host
                .emit(json!({"event":"state","snapshot":self.snapshot()?}));
        }
        Ok(())
    }
    /// Use only for task and read-window bookkeeping when external work ends.
    /// A stop request can interrupt that work before it reaches the queue.
    /// Keep publishing the actual state and revision, including unknown sends.
    pub(crate) fn progress(&self) -> Result<()> {
        let previous = ((self.stopping || self.host.interruption_pending())
            && self.verified_connection())
        .then(|| self.revision())
        .transpose()?;
        self.changed()?;
        if let Some(revision) = previous {
            self.host.interrupted_progress(revision as u64);
        }
        Ok(())
    }
    pub(crate) fn task_usage(&self, task: &mut V) -> Result<()> {
        let count:i64=self.db.query_row("SELECT COALESCE(SUM(reserved_tokens),0) FROM agent_calls WHERE task_id=? AND (status<>'completed' OR (usage_json IS NOT NULL AND json_extract(usage_json,'$.known')=0))",[s(&task["taskId"])],|r|r.get(0))?;
        task["usage"]["unknownTokenReservations"] =
            json!(count.max(n(&task["usage"]["unknownTokenReservations"])));
        Ok(())
    }
    pub fn snapshot(&self) -> Result<V> {
        let account = self.active_key()?;
        let verified = self.verified_connection();
        let mut chats = self.chat_rows(verified)?;
        let grants = self.grants()?;
        let (mut agent, task_count) = self.agent_snapshot_with_count(&chats, &grants)?;
        if let Some(policies) = agent["policies"].as_array_mut() {
            for p in policies {
                p["usage"]["unknownTokenReservations"] = json!(n(&p["reservedTokens"]))
            }
        }
        if let Some(tasks) = agent["tasks"].as_array_mut() {
            for t in tasks {
                self.task_usage(t)?
            }
        }
        if verified && !account.is_empty() {
            self.project_communication(&account, &mut chats)?;
            self.activity_previews(&mut chats)?;
            self.topic_indicators(&mut chats, &grants)?;
        }
        let policies: HashMap<_, _> = items(&agent["policies"])
            .iter()
            .map(|p| (s(&p["chatId"]), p))
            .collect();
        for c in &mut chats {
            c["takenOver"] = json!(
                policies
                    .get(s(&c["chatId"]))
                    .is_some_and(|p| yes(&p["takenOver"]))
            )
        }
        let now = self.now();
        let mut available = HashSet::new();
        for g in &grants {
            if g["decision"] != "allowed" || inbox::read_deadline(g) <= now {
                continue;
            }
            let members: HashSet<_> = items(&g["chatIds"]).iter().map(s).collect();
            for u in items(&g["usage"]) {
                if members.contains(s(&u["chatId"]))
                    && inbox::has_read_window(g, n(&u["windowsUsed"]))
                {
                    available.insert((s(&g["grantId"]), s(&u["chatId"])));
                }
            }
        }
        let scopes = items(&self.connection["scopeGranted"]);
        let mut autonomous = false;
        let mut send = false;
        let mut calendar = false;
        if yes(&agent["enabled"])
            && agent["status"] != "paused"
            && !self.paused
            && !self.maintenance
            && !self.stopping
            && !self.sleeping
            && verified
            && model_ready(&self.model)
        {
            for c in &chats {
                let Some(p) = policies.get(s(&c["chatId"])) else {
                    continue;
                };
                if !yes(&p["enabled"])
                    || yes(&p["readBlocked"])
                    || yes(&p["revoked"])
                    || deadline(p) <= now
                    || !yes(&p["modelConsent"])
                    || p["modelFingerprint"] != self.model["fingerprint"]
                    || !yes(&c["selected"])
                    || yes(&c["paused"])
                    || !yes(&c["selectable"])
                    || c["decision"] != "allowed"
                    || (!c["expiresAtMs"].is_null() && n(&c["expiresAtMs"]) <= now)
                    || c["permissionRevision"] != p["chatRevision"]
                    || !available.contains(&(s(&p["readGrantId"]), s(&c["chatId"])))
                {
                    continue;
                }
                autonomous = true;
                calendar |= items(&p["actions"]).iter().any(|a| a == "calendar_create")
                    && scopes.iter().any(|v| {
                        matches!(s(v), "calendar:calendar.event:create" | "calendar:calendar")
                    });
                let automatic = agent["replySettings"]["delivery"] == "auto"
                    && items(&p["actions"]).iter().any(|a| a == "reply")
                    && (!yes(&p["takenOver"])
                        || c["chatType"] == "group" && n(&p["autoUntil"]) > 0)
                    && agent::includes_chat(s(&agent["replySettings"]["scope"]), c);
                send |= scopes.iter().any(|v| v == "im:message.send_as_user")
                    && (automatic
                        || items(&agent["approvals"]).iter().any(|a| {
                            a["toolName"] == "messages_reply"
                                && !topic::taken_over(p, &a["arguments"])
                                && a["policyId"] == p["policyId"]
                                && a["policyVersion"] == p["version"]
                                && a["status"] == "approved"
                                && !s(&a["turn"]).is_empty()
                                && !s(&a["callId"]).is_empty()
                                && n(&a["expiresAtMs"]) > now
                        }));
            }
        }
        let mut runtime = json!({"status":if self.sleeping{"sleeping"}else if self.paused{"paused"}else if agent["status"]=="running"{"running"}else if self.reading(){"reading"}else{"idle"},
            "paused":self.paused,"sleeping":self.sleeping,"activeReads":usize::from(self.reading()),"engine":"rust","cliVersion":"1.0.100","externalProfile":self.external_profile});
        let view = self.inbox_view(&grants)?;
        if !view.is_null() {
            runtime["inbox"] = view;
        }
        if verified && !account.is_empty() {
            runtime["mentionInbox"] = self.mention_inbox_view(&account, &chats, &grants)?;
        }
        let mut data = self.data_counts()?;
        data["taskCount"] = json!(if account.is_empty() { 0 } else { task_count });
        for (name, sql) in [
            (
                "memoryCount",
                "SELECT count(*) FROM agent_memories WHERE account_key=? AND deleted=0",
            ),
            (
                "proposalCount",
                "SELECT count(*) FROM agent_memory_proposals WHERE account_key=? AND coalesce(json_extract(memory_json,'$.disabled'),0)=0",
            ),
        ] {
            data[name] = json!(if account.is_empty() {
                0
            } else {
                self.db.query_row(sql, [&account], |r| r.get::<_, i64>(0))?
            });
        }
        data["workCount"] = json!(n(&agent["workCount"]));
        // The renderer groups all pages together. These process-local
        // versions also change on edits that leave counts and times intact.
        if !account.is_empty() {
            data["memoryVersion"] = json!(*self.memory_version.borrow());
            data["proposalVersion"] = json!(*self.proposal_version.borrow());
        }
        Ok(
            json!({"schemaVersion":2,"communicationAvailable":verified && !account.is_empty(),"revision":self.revision()?,"phase":3,"autonomousEnabled":autonomous,"writesEnabled":send||calendar,
            "runtime":runtime,"connection":self.connection_view(send),"chats":chats,"readGrants":grants,"preferences":self.preferences,"data":data,"model":null,"agent":agent}),
        )
    }
    pub fn tick(&mut self) -> Result<()> {
        self.expire_local_change();
        self.expire_communication_change();
        if self.sleeping
            || self.maintenance
            || self.cancelled()
            || self.host.update_pending()
            || !self.startup_handled
        {
            return Ok(());
        }
        if self.prepared_update.is_some() {
            // Finish only work that already has an owner. In particular do
            // not start the next inbox poll between two model batches.
            if self.restoring_connection() {
                self.connection_tick()?;
            } else if self.update_batches_pending() && !self.paused && self.verified_connection() {
                self.agent_tick()?;
            }
            return Ok(());
        }
        self.cleanup_diagnostics();
        self.retention_tick()?;
        if self.cancelled() || self.host.update_pending() {
            return Ok(());
        }
        self.connection_tick()?;
        if self.paused
            || !self.verified_connection()
            || self.cancelled()
            || self.host.update_pending()
        {
            return Ok(());
        }
        self.inbox_tick()?;
        if !self.cancelled() && !self.host.update_pending() && self.verified_connection() {
            self.mention_tick()?;
        }
        if !self.cancelled() && !self.host.update_pending() {
            self.agent_tick()?;
        }
        Ok(())
    }
}
