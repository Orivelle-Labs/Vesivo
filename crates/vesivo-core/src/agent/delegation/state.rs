use super::*;

pub(super) fn short(value: &str, bytes: usize) -> String {
    value[..value.floor_char_boundary(bytes)].to_owned()
}

pub(super) fn bump(t: &mut V, now: i64) {
    t["updatedAtMs"] = json!(now);
    inc(t, "informationVersion", 1);
}

pub(super) fn set_route(t: &mut V, route: &V) {
    t["chatId"] = json!(s(&route["chatId"]));
    remove(t, &["threadId"]);
    if topic::valid(&route["threadId"]) {
        t["threadId"] = route["threadId"].clone();
    }
    let ids = if stable_id(&route["messageId"]) {
        json!([route["messageId"]])
    } else {
        json!([])
    };
    t["source"] = json!({"type":"owner_gui","messageIds":ids});
}

pub(super) fn origin(t: &mut V) -> Result<()> {
    let first = t["delegationState"]["contacts"][0].clone();
    allow(chat_id(&first["chatId"]), "原委托对象已变化。")?;
    set_route(t, &first);
    Ok(())
}

pub(super) fn can_select_contact(t: &V) -> bool {
    t["delegation"]["stage"] == "decision"
        && t["status"] == "waiting_owner"
        && one_of(&t["delegation"]["kind"], &["track", "coordinate"])
        && !items(&t["delegationState"]["basis"]).is_empty()
        && items(&t["delegationState"]["contacts"]).len() < 6
}

pub(super) fn owner(t: &mut V, stage: &str, reason: &str) {
    t["status"] = json!("waiting_owner");
    t["reason"] = json!(reason);
    t["delegation"]["stage"] = json!(stage);
}

pub(super) fn waiting(t: &mut V, why: &str) {
    t["status"] = json!("waiting_information");
    t["reason"] = json!(why);
    t["delegation"]["stage"] = json!("waiting");
    remove(&mut t["delegation"], &["draft"]);
    remove(t, &["question", "suggestions", "pauseSource"]);
}

pub(super) fn finish(t: &mut V, why: &str, now: i64, kind: &str) {
    let ids = items(&t["delegationState"]["history"])
        .iter()
        .filter(|e| e["kind"] != "clue")
        .map(|e| &e["messageId"])
        .collect::<Vec<_>>();
    t["result"] =
        json!({"summary":why,"evidence":{"confirmedBy":kind,"confirmedAtMs":now,"messageIds":ids}});
    extend(t, json!({"reason":why,"status":"completed","dueAtMs":null}));
    remove(t, &["question", "suggestions", "pauseSource"]);
    extend(
        &mut t["delegation"],
        json!({"stage":"completed","summary":why}),
    );
    remove(&mut t["delegation"], &["draft", "blocker"]);
    remove(
        &mut t["delegationState"],
        &[
            "pending",
            "checkAt",
            "answer",
            "previous",
            "basis",
            "refresh",
            "proposedAt",
            "requestedContact",
            "ownerDecision",
            "cursor",
        ],
    );
}

pub(super) fn reminder_limit(t: &V) -> i64 {
    t["delegation"]["reminderLimit"]
        .as_i64()
        .unwrap_or(2)
        .clamp(0, 2)
}

pub(super) fn reminder_interval(t: &V) -> i64 {
    n(&t["delegation"]["reminderIntervalMinutes"]).clamp(240, 365 * 24 * 60) * 60_000
}

pub(super) fn schedule(t: &mut V, now: i64) {
    if n(&t["dueAtMs"]) <= now {
        t["dueAtMs"] = json!(now + DAY);
    }
    let sent = n(&t["delegationState"]["lastSentAt"]);
    if sent > 0 && n(&t["delegationState"]["reminders"]) < reminder_limit(t) {
        t["dueAtMs"] = json!(n(&t["dueAtMs"]).max(sent + reminder_interval(t)));
    }
}

pub(super) fn add_contact(t: &mut V, now: i64, mid: Option<&V>) -> Result<()> {
    let chat = t["chatId"].clone();
    let mut route = selected(t, &["chatId", "threadId"]);
    route["binding"] = t["delegationState"]["target"].clone();
    if let Some(recipient) = t["delegationState"].get("recipient") {
        route["recipient"] = recipient.clone();
    }
    if stable_id(latest(t)) {
        route["messageId"] = latest(t).clone();
    }
    let contact = items(&t["delegationState"]["contacts"])
        .iter()
        .position(|c| c["chatId"] == chat && topic::same(c, t));
    if let Some(i) = contact {
        extend(&mut t["delegationState"]["contacts"][i], route);
    } else {
        route["since"] = json!(now);
        push(&mut t["delegationState"]["contacts"], route)?;
    }
    if let Some(mid) = mid {
        let contacts = &mut t["delegationState"]["contacts"];
        let i = contact.unwrap_or_else(|| items(contacts).len() - 1);
        contacts[i]["sentId"] = mid.clone();
        contacts[i]["sentAt"] = json!(now);
    }
    let routes = items(&t["delegationState"]["contacts"])
        .iter()
        .map(|c| selected(c, &["chatId", "threadId"]))
        .collect::<Vec<_>>();
    t["delegation"]["contacts"] = json!(routes);
    Ok(())
}

impl Service {
    /// Run in the preference writer's transaction. Retire both the durable
    /// approval and the one-use dispatch permit, never a platform receipt.
    /// Changing settings alone must neither call a model nor send anything.
    pub(in crate::agent) fn invalidate_communication_delegations(
        &self,
        account: &str,
        chat_id: &str,
    ) -> Result<()> {
        for mut t in self.agent_tasks(account, Some(chat_id))? {
            if !managed(&t)
                || yes(&t["bodyDeleted"])
                || yes(&t["taskDeleted"])
                || one_of(&t["status"], &["unknown", "completed", "cancelled"])
                || (!t["delegation"]["draft"].is_string() && t["delegation"]["stage"] != "observe")
                || self.uncertain(s(&t["taskId"]))?
            {
                continue;
            }
            let paused = one_of(&t["status"], &["paused", "failed"]);
            let first = items(&t["delegationState"]["contacts"]).is_empty();
            let previous = if t["delegation"]["stage"] == "sending" {
                t["delegationDelivery"]["kind"].clone()
            } else {
                t["delegation"]["stage"].clone()
            };
            self.retire_delegation_send(&mut t)?;
            remove(&mut t["delegation"], &["draft"]);
            remove(
                &mut t["delegationState"],
                &["cursor", "communicationVersion"],
            );
            if first {
                let why = "沟通偏好已更新，请选定联系人后重新生成计划。";
                remove(&mut t["delegationState"], &["confirmedAt"]);
                t["question"] = json!(why);
                if paused {
                    t["delegationState"]["previous"] = json!("clarify");
                } else {
                    owner(&mut t, "clarify", why);
                }
            } else {
                t["delegationState"]["reviewOnly"] = json!(true);
                if !paused {
                    let stage = if previous == "decision" {
                        "follow"
                    } else {
                        s(&previous)
                    };
                    owner(&mut t, stage, "沟通偏好已更新，请重新核对后再发送。");
                }
            }
            bump(&mut t, self.now());
            self.save_task(&t)?;
        }
        Ok(())
    }

    pub(in crate::agent) fn pause_delegation(
        &self,
        t: &mut V,
        why: &str,
        source: &str,
    ) -> Result<()> {
        let mut previous = t["delegation"]["stage"].clone();
        if previous == "sending" {
            previous = t["delegationDelivery"]["kind"].clone();
            if items(&t["delegationState"]["contacts"]).is_empty() {
                previous = json!("first");
                remove(&mut t["delegationState"], &["confirmedAt"]);
            }
        }
        if previous != "paused" {
            t["delegationState"]["previous"] = previous;
        }
        self.retire_delegation_send(t)?;
        t["delegation"]["stage"] = json!("paused");
        extend(
            t,
            json!({"status":"paused","reason":why,"pauseSource":source}),
        );
        Ok(())
    }

    pub(in crate::agent) fn delegation_delivered(
        &self,
        t: &mut V,
        op: &V,
        result: &V,
    ) -> Result<()> {
        let mid = &result["evidence"]["platformMessageId"];
        let now = self.now();
        let sent = op["createdAtMs"]
            .as_i64()
            .filter(|v| *v > 0 && *v <= now)
            .unwrap_or(now);
        allow(
            stable_id(mid)
                && op["taskId"] == t["taskId"]
                && t["chatId"] == op["chatId"]
                && topic::same(t, &op["arguments"])
                && result["status"] == "verified",
            "发送回执与委托不一致。",
        )?;
        add_contact(t, sent, Some(mid))?;
        let mut e = selected(t, &["chatId", "threadId"]);
        extend(
            &mut e,
            json!({"kind":"sent","messageId":mid,"operationId":op["operationId"],"atMs":sent}),
        );
        push(&mut t["delegationState"]["history"], e)?;
        let silent = t["trigger"] == "due" && t["delegationDelivery"]["kind"] == "follow";
        if silent {
            inc(&mut t["delegationState"], "reminders", 1);
        }
        t["delegationState"]["lastSentAt"] = json!(sent);
        t["delegationState"]["lastDraft"] = json!(text_hash(&t["delegation"]["draft"]));
        remove(
            &mut t["delegationState"],
            &[
                "checkAt",
                "answer",
                "ownerDecision",
                "cursor",
                "reviewOnly",
                "basis",
                "refresh",
                "proposedAt",
                "requestedContact",
            ],
        );
        remove(t, &["trigger", "pauseSource"]);
        bump(t, now);
        if t["delegation"]["kind"] == "notify" {
            // A reply can arrive while the original platform receipt is unknown.
            // Move its references to observation before finish clears active work.
            let pending = std::mem::take(&mut t["delegationState"]["pending"]);
            finish(t, "已通知对方，发送结果已核对。", now, "platform_readback");
            if !items(&pending).is_empty() {
                t["delegationState"]["feedback"] = json!({"queue":pending,"due":now});
            }
        } else if yes(&t["delegationState"]["overflow"]) {
            remove(&mut t["delegationState"], &["overflow"]);
            let question = "回执核对期间有较多新消息，请查看原会话后决定如何继续。";
            t["question"] = json!(question);
            remove(&mut t["delegation"], &["draft"]);
            owner(t, "decision", question);
        } else {
            waiting(t, "消息已发送，等待对方回复。");
            if !items(&t["delegationState"]["pending"]).is_empty() {
                t["delegationState"]["checkAt"] = json!(now);
                t["delegationState"]["reviewOnly"] = json!(true);
            }
            schedule(t, now);
        }
        Ok(())
    }
}
