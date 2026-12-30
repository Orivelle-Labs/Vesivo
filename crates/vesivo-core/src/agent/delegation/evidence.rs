//! A task stores references, not copies of conversations. Withdrawn, edited,
//! or out-of-scope messages cannot authorize a draft or a completion.
use super::*;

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

fn same(e: &V, m: &V) -> bool {
    e["chatId"] == m["chatId"]
        && e["messageId"] == m["messageId"]
        && (e["fingerprint"].is_null()
            || topic::same(e, m) && e["fingerprint"] == reference(m)["fingerprint"])
}

impl Service {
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
    pub(super) fn bind_delegation_target(&self, t: &mut V) -> Result<()> {
        let p = self.policy(s(&t["accountKey"]), s(&t["chatId"]))?;
        t["delegationState"]["target"] = binding(&p);
        t["delegationState"]["cursor"] = self.delegation_cursor(t)?;
        Ok(())
    }
    pub(super) fn delegation_target_valid(&self, t: &V) -> Result<bool> {
        let target = &t["delegationState"]["target"];
        Ok(target["chatId"] == t["chatId"]
            && target["accountKey"] == t["accountKey"]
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

    pub(super) fn delegation_history_valid(&self, t: &V) -> Result<bool> {
        let state = &t["delegationState"];
        let contacts = items(&state["contacts"]);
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
    pub(in crate::agent) fn present_delegation(&self, t: &mut V, detail: bool) -> Result<()> {
        if !managed(t) {
            return Ok(());
        }
        t["delegation"]["confirmed"] = json!(t["delegationState"]["confirmedAt"].is_i64());
        if detail && !yes(&t["bodyDeleted"]) {
            let scopes = planning::scopes(self, s(&t["accountKey"]))?;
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
                        let text = view["text"].as_str().unwrap_or_else(|| vision::content(m));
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
