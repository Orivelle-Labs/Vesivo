//! A task stores references, not copies of conversations. Withdrawn, edited,
//! or out-of-scope messages cannot authorize a draft or a completion.
use super::*;

pub(super) fn recipient_stamp(account: &str, chat: &str, peer: &str) -> V {
    json!(digest(&json!([account, chat, peer])))
}

pub(super) fn reference(m: &V) -> V {
    let mut e = selected(m, &["chatId", "threadId", "messageId"]);
    e["atMs"] = m["createTimeMs"].clone();
    e["fingerprint"] = json!(digest(&json!([
        m["source"],
        m["sender"],
        m["parentId"],
        m["rootId"],
        m["createTimeMs"],
        vision::content_hash(m)
    ])));
    e
}

pub(super) fn record_peer(t: &mut V, m: &V) -> Result<()> {
    let history = &mut t["delegationState"]["history"];
    if !items(history)
        .iter()
        .any(|e| e["messageId"] == m["messageId"])
    {
        let mut e = reference(m);
        e["sender"] = m["sender"]["id"].clone();
        e["kind"] = json!("peer");
        push(history, e)?;
    }
    Ok(())
}

pub(super) fn same(e: &V, m: &V) -> bool {
    e["chatId"] == m["chatId"]
        && e["messageId"] == m["messageId"]
        && (e["fingerprint"].is_null()
            || topic::same(e, m) && e["fingerprint"] == reference(m)["fingerprint"])
}

impl Service {
    pub(super) fn delegation_platform_id(&self, t: &V) -> Result<Option<V>> {
        let ids = self.uncertain_ids(s(&t["taskId"]))?;
        if ids.len() != 1 {
            return Ok(None);
        }
        self.uncertain_message_id(&ids[0], s(&t["chatId"]))
    }
    pub(super) fn delegation_source(&self, e: &V) -> Result<Option<V>> {
        let id = s(&e["chatId"]);
        let scopes = planning::scopes(self, &self.active_key()?)?;
        let Some(scope) = scopes.get(id) else {
            return Ok(None);
        };
        Ok(self
            .list_messages(id, Some(&json!([e["messageId"]])))?
            .into_iter()
            .find(|m| same(e, m) && scope.readable(m, self.now()) && m["source"] == "peer"))
    }

    // Protect the first draft against a reply, new owner action or source
    // retraction between showing the plan and pressing the button.
    fn delegation_cursor(&self, t: &V) -> Result<V> {
        let id = s(&t["chatId"]);
        let scopes = planning::scopes(self, s(&t["accountKey"]))?;
        let scope = scopes.get(id).ok_or_else(|| safe_error("permission"))?;
        let mut recent = self.list_messages(id, None)?;
        recent.retain(|m| {
            topic::same(m, t)
                && scope.readable(m, self.now())
                && one_of(&m["source"], &["peer", "self_unattributed"])
        });
        recent.sort_by_key(|m| std::cmp::Reverse((n(&m["createTimeMs"]), n(&m["firstSeenMs"]))));
        let parent = latest(t);
        if stable_id(parent) && !recent.iter().any(|m| m["messageId"] == *parent) {
            return fail("conflict", "相关会话或消息已变化，请重新生成计划。");
        }
        let refs = recent
            .iter()
            .enumerate()
            .filter(|(i, m)| *i < 10 || m["messageId"] == *parent)
            .map(|(_, m)| reference(m))
            .collect::<Vec<_>>();
        Ok(json!(digest(&json!(refs))))
    }
    // The permission revision represents the local chat, not necessarily
    // its current peer. Keep a separate, non-displayable identity stamp
    // which survives a new salutation for that same person.
    pub(super) fn delegation_recipient(&self, account: &str, chat: &str) -> Result<V> {
        Ok(self
            .communication_recipient(account, chat)?
            .map_or(V::Null, |peer| recipient_stamp(account, chat, &peer)))
    }

    // Run once per pre-1.2.15 route, inside startup recovery and before
    // discovery can overwrite the previous directory. Missing identity is
    // distinct from a group (null) and cannot bind to a later discovery.
    pub(in crate::agent) fn restore_delegation_recipients(
        &self,
        t: &mut V,
        uncertain: bool,
    ) -> Result<bool> {
        let state = &t["delegationState"];
        if (!state["target"].is_object() || state.get("recipient").is_some())
            && items(&state["contacts"])
                .iter()
                .all(|c| c.get("recipient").is_some())
        {
            return Ok(false);
        }
        let account = s(&t["accountKey"]).to_owned();
        let legacy = |chat: &str| -> Result<V> {
            let Some(row) = self.communication_chat(&account, chat)? else {
                return Ok(json!("unverified"));
            };
            if row["chatType"] == "group" {
                return Ok(V::Null);
            }
            let peer = &row["p2pTargetId"];
            if items(&t["delegationState"]["history"])
                .iter()
                .any(|e| e["kind"] == "peer" && e["chatId"] == chat && e["sender"] != *peer)
            {
                return Ok(json!("unverified"));
            }
            Ok(recipient_stamp(&account, chat, s(peer)))
        };
        let mut state = state.clone();
        if state["target"].is_object() && state.get("recipient").is_none() {
            state["recipient"] = legacy(s(&state["target"]["chatId"]))?;
        }
        if let Some(contacts) = state["contacts"].as_array_mut() {
            for c in contacts.iter_mut().filter(|c| c.get("recipient").is_none()) {
                c["recipient"] = legacy(s(&c["chatId"]))?;
            }
        }
        t["delegationState"] = state;
        if uncertain || t["status"] == "unknown" {
            // Retain the original delivery and its operation for readback.
            return Ok(true);
        }
        if items(&t["delegationState"]["contacts"]).is_empty() {
            // The old proposal has no preference version. Do not invent
            // consent for a different name, person or observe-only plan.
            remove(&mut t["delegation"], &["draft"]);
            let why = "升级后请重新选择联系对象并生成计划，旧稿未发送。";
            t["question"] = json!(why);
            if one_of(&t["status"], &["paused", "failed"]) {
                t["delegationState"]["previous"] = json!("clarify");
            } else {
                owner(t, "clarify", why);
            }
            bump(t, self.now());
        } else if !self.delegation_recipients_current(t)? {
            self.pause_delegation(t, "无法核对原联系人，请检查会话后重新委托。", "scope")?;
            bump(t, self.now());
        } else {
            t["delegationState"]["reviewOnly"] = json!(true);
        }
        Ok(true)
    }

    pub(super) fn delegation_recipients_current(&self, t: &V) -> Result<bool> {
        for c in items(&t["delegationState"]["contacts"]) {
            let current = self.delegation_recipient(s(&t["accountKey"]), s(&c["chatId"]))?;
            if c.get("recipient") != Some(&current) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    pub(super) fn bind_delegation_target(&self, t: &mut V) -> Result<()> {
        let account = s(&t["accountKey"]);
        let chat = s(&t["chatId"]);
        let p = self.policy(account, chat)?;
        let version = self.communication_version(account, chat)?;
        let recipient = self.delegation_recipient(account, chat)?;
        t["delegationState"]["target"] = binding(&p);
        t["delegationState"]["communicationVersion"] = json!(version);
        t["delegationState"]["recipient"] = recipient;
        t["delegationState"]["cursor"] = self.delegation_cursor(t)?;
        t["delegationState"]["proposedAt"] = json!(self.now());
        Ok(())
    }
    pub(super) fn delegation_target_valid(&self, t: &V) -> Result<bool> {
        let target = &t["delegationState"]["target"];
        Ok(target["chatId"] == t["chatId"]
            && target["accountKey"] == t["accountKey"]
            && t["delegationState"]["communicationVersion"]
                == self.communication_version(s(&t["accountKey"]), s(&t["chatId"]))?
            && self.delegation_origin_current(t)?
            && self.delegation_bindings_current(std::slice::from_ref(target))?
            && self.delegation_cursor(t)? == t["delegationState"]["cursor"])
    }

    pub(super) fn sent_operation(&self, t: &V, e: &V) -> Result<Option<V>> {
        let op = self.agent_operation(s(&e["operationId"]))?;
        Ok((op["status"] == "verified"
            && op["toolName"] == "messages_reply"
            && op["taskId"] == t["taskId"]
            && op["accountKey"] == t["accountKey"]
            && op["chatId"] == e["chatId"]
            && topic::same(&op["arguments"], e)
            && op["result"]["evidence"]["platformMessageId"] == e["messageId"]
            && text(&op["arguments"]["text"], 4000 + MARKER.len()))
        .then_some(op))
    }

    // A recalled source cannot be restored by asking for permission again.
    // Remove it and its derived facts together. Keep the original goal,
    // the accepted deadline and both operation ledgers intact.
    pub(super) fn repair_delegation_sources(&self, t: &mut V) -> Result<bool> {
        let mut removed = false;
        for key in ["history", "pending", "clues"] {
            let mut kept = vec![];
            for e in items(&t["delegationState"][key]) {
                let valid = if e["kind"] == "sent" {
                    self.sent_operation(t, e)?.is_some()
                        && !self
                            .list_messages(s(&e["chatId"]), Some(&json!([e["messageId"]])))?
                            .iter()
                            .any(|m| {
                                yes(&m["deleted"]) || yes(&m["bodyDeleted"]) || !topic::same(m, e)
                            })
                } else {
                    self.delegation_source(e)?
                        .is_some_and(|m| !planning::untrusted_instruction(vision::content(&m)))
                };
                if valid {
                    kept.push(e.clone());
                } else if key != "clues" {
                    removed = true;
                }
            }
            t["delegationState"][key] = json!(kept);
        }
        let mut contacts = t["delegationState"]["contacts"].clone();
        for c in contacts
            .as_array_mut()
            .ok_or_else(|| safe_error("conflict"))?
        {
            if stable_id(&c["sentId"])
                && !items(&t["delegationState"]["history"]).iter().any(|e| {
                    e["kind"] == "sent"
                        && e["messageId"] == c["sentId"]
                        && e["chatId"] == c["chatId"]
                })
            {
                remove(c, &["sentId", "sentAt"]);
            }
            if stable_id(&c["messageId"])
                && self
                    .delegation_source(c)?
                    .is_none_or(|m| !topic::same(&m, c) || !yes(&m["eligibleForReply"]))
            {
                remove(c, &["messageId"]);
                removed = true;
            }
        }
        t["delegationState"]["contacts"] = contacts;
        if removed {
            remove(
                &mut t["delegation"],
                &["summary", "blocker", "estimate", "draft", "candidates"],
            );
            remove(
                &mut t["delegationState"],
                &["answer", "ownerDecision", "cursor", "basis", "refresh"],
            );
            t["dueAtMs"] = V::Null;
        }
        Ok(removed)
    }

    pub(super) fn delegation_history_valid(&self, t: &V) -> Result<bool> {
        let state = &t["delegationState"];
        let contacts = items(&state["contacts"]);
        if !self.delegation_recipients_current(t)? {
            return Ok(false);
        }
        let bindings = contacts
            .iter()
            .map(|c| c["binding"].clone())
            .collect::<Vec<_>>();
        if !bindings.is_empty() && !self.delegation_bindings_current(&bindings)? {
            return Ok(false);
        }
        let scopes = planning::scopes(self, s(&t["accountKey"]))?;
        for (id, refs) in grouped(t, false) {
            let Some(scope) = scopes.get(id) else {
                return Ok(false);
            };
            let ids = refs.iter().map(|e| &e["messageId"]).collect::<Vec<_>>();
            let rows = self.list_messages(id, Some(&json!(ids)))?;
            for e in refs {
                let row = rows.iter().find(|m| m["messageId"] == e["messageId"]);
                if e["kind"] == "sent" {
                    if self.sent_operation(t, e)?.is_none()
                        || row.is_some_and(|m| {
                            yes(&m["deleted"]) || yes(&m["bodyDeleted"]) || !topic::same(m, e)
                        })
                    {
                        return Ok(false);
                    }
                } else if !row.is_some_and(|m| {
                    scope.readable(m, self.now()) && m["source"] == "peer" && same(e, m)
                }) {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }

    /// Only tasks.get needs the full, authorized timeline. Lists and progress
    /// snapshots must not contain transient permits, policy stamps or notes.
    pub(in crate::agent) fn present_delegations(
        &self,
        tasks: &mut [V],
        detail: bool,
    ) -> Result<()> {
        let mut scopes = HashMap::new();
        if let Some(t) = tasks.iter().find(|t| {
            managed(t) && !yes(&t["bodyDeleted"]) && (detail || t["status"] == "completed")
        }) {
            scopes = planning::scopes(self, s(&t["accountKey"]))?;
        }
        for t in tasks {
            self.present_delegation(t, detail, &scopes)?;
        }
        Ok(())
    }

    fn present_delegation(
        &self,
        t: &mut V,
        detail: bool,
        scopes: &HashMap<String, planning::Scope>,
    ) -> Result<()> {
        if !managed(t) {
            return Ok(());
        }
        t["delegation"]["confirmed"] = json!(t["delegationState"]["confirmedAt"].is_i64());
        if can_select_contact(t) {
            t["delegation"]["canSelectContact"] = json!(true);
        }
        // A first proposal can go stale without a task version change. Show
        // the same check as confirm, including plans that only observe.
        let stage = &t["delegation"]["stage"];
        if t["status"] == "waiting_owner"
            && one_of(stage, &["first", "observe", "follow", "expand"])
            && (stage != "observe" && t["delegation"]["draft"].is_null()
                || detail
                    && (!self.delegation_target_valid(t).unwrap_or(false)
                        || !self.delegation_history_valid(t).unwrap_or(false)))
        {
            t["delegation"]["needsRefresh"] = json!(true);
        }
        if t["status"] == "unknown"
            && !self.active_key()?.is_empty()
            && let Ok(id) = self.delegation_platform_id(t)
        {
            t["delegation"]["canRecheck"] = json!(id.is_some());
        }
        self.present_feedback(t, detail, scopes)?;
        if detail && !yes(&t["bodyDeleted"]) {
            let mut sources = Vec::new();
            let mut events = Vec::new();
            for (id, refs) in grouped(t, true) {
                let Some(scope) = scopes.get(id) else {
                    continue;
                };
                let ids = refs.iter().map(|e| &e["messageId"]).collect::<Vec<_>>();
                let raw = self.list_messages(id, Some(&json!(ids)))?;
                let page = self.message_views(id, Some(&json!(ids)), 0, ids.len())?;
                for e in refs {
                    let mut event = selected(e, &["chatId", "threadId", "messageId", "atMs"]);
                    if e["state"].is_string() {
                        event["feedback"] = json!(true);
                    }
                    if e["kind"] == "clue" {
                        event["clue"] = json!(true);
                    }
                    let row = raw.iter().find(|m| m["messageId"] == e["messageId"]);
                    let view = items(&page["messages"])
                        .iter()
                        .find(|m| m["messageId"] == e["messageId"]);
                    if e["kind"] == "sent" {
                        if row.is_some_and(|m| yes(&m["deleted"]) || yes(&m["bodyDeleted"])) {
                            continue;
                        }
                        let Some(op) = self.sent_operation(t, e)? else {
                            continue;
                        };
                        let body = no_marker(&op["arguments"]["text"]);
                        extend(
                            &mut event,
                            json!({"author":"我 · 青雀代发","text":excerpt(body,500)}),
                        );
                        sources.push(merged(selected(e,&["chatId","threadId","messageId"]),
                            &json!({"createTimeMs":e["atMs"],"source":"self","msgType":"text","text":body})));
                    } else if let (Some(m), Some(view)) = (row, view) {
                        if !scope.readable(m, self.now()) || !same(e, m) {
                            continue;
                        }
                        let name = view["senderName"]
                            .as_str()
                            .or(scope.chat["name"].as_str())
                            .unwrap_or("对方");
                        let text = e["proof"]
                            .as_str()
                            .or_else(|| view["text"].as_str())
                            .unwrap_or_else(|| vision::content(m));
                        extend(&mut event, json!({"author":name,"text":excerpt(text,500)}));
                        sources.push(selected(
                            view,
                            &[
                                "messageId",
                                "chatId",
                                "threadId",
                                "threadTitle",
                                "source",
                                "createTimeMs",
                                "senderName",
                                "text",
                                "msgType",
                                "deleted",
                                "bodyDeleted",
                            ],
                        ));
                    } else {
                        continue;
                    }
                    events.push(event);
                }
            }
            sources.sort_by_key(|m| n(&m["createTimeMs"]));
            events.sort_by_key(|e| n(&e["atMs"]));
            t["sourceMessages"] = json!(sources);
            t["delegation"]["events"] = json!(events);
        }
        remove(
            t,
            &[
                "delegationState",
                "delegationDelivery",
                "autoRuleId",
                "pendingCalls",
            ],
        );
        Ok(())
    }
}

fn grouped(t: &V, clues: bool) -> HashMap<&str, Vec<&V>> {
    let mut map = HashMap::new();
    for e in items(&t["delegationState"]["history"]).iter().chain(
        items(&t["delegationState"]["clues"])
            .iter()
            .filter(|_| clues),
    ) {
        map.entry(s(&e["chatId"])).or_insert_with(Vec::new).push(e);
    }
    map
}
