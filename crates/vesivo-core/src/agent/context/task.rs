//! Project goals, scoped tool receipts, related work and current conversation evidence.
use super::*;

impl Service {
    pub(in crate::agent) fn known_ops(&self, id: &str) -> Result<Vec<V>> {
        let ids = self
            .db
            .prepare(
                "SELECT operation_id FROM agent_operations WHERE task_id=?
             AND status IN ('verified','accepted','unknown') ORDER BY created_ms,operation_id",
            )?
            .query_map([id], |r| r.get::<_, String>(0))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        ids.iter().map(|id| self.agent_operation(id)).collect()
    }
    pub(in crate::agent) fn context_operations(
        &self,
        t: &V,
        policy: &V,
        earliest: i64,
    ) -> Result<Vec<V>> {
        let mut known = vec![];
        for op in self.known_ops(s(&t["taskId"]))? {
            if op["accountKey"] != t["accountKey"]
                || op["chatId"] != t["chatId"]
                || op["toolName"] == "messages_reply" && !topic::same(&op["arguments"], t)
            {
                continue;
            }
            let mut v = json!({
                "operationId": op["operationId"], "toolName": op["toolName"], "status": op["status"],
                "parametersSha256": op["digest"], "createdAtMs": op["createdAtMs"],
                "platformMessageId": op["result"]["data"]["platformMessageId"],
                "eventId": op["result"]["data"]["eventId"]
            });
            if !yes(&t["bodyDeleted"]) && n(&op["createdAtMs"]) >= earliest {
                let a = &op["arguments"];
                if op["toolName"] == "messages_reply"
                    && items(&a["sourceDocumentIds"]).iter().all(|d| {
                        has(&policy["documentIds"], d) && has(&policy["disclosureDocumentIds"], d)
                    })
                {
                    extend(&mut v, selected(a, &["text"]))
                }
                if op["toolName"] == "calendar_create"
                    && policy["calendarId"].is_string()
                    && a["calendarId"] == policy["calendarId"]
                {
                    extend(&mut v, selected(a, &["startTime", "endTime", "timeZone"]))
                }
            }
            known.push(v);
        }
        Ok(known)
    }
    pub(super) fn task_context(
        &self,
        t: &mut V,
        policy: &V,
        context: Context,
        source: Vec<&V>,
        earliest: i64,
    ) -> Result<V> {
        let Context {
            chat,
            messages,
            ids,
            available,
            communication,
            history,
        } = context;
        let turn = TaskTurn::of(t);
        let inbox = turn == TaskTurn::Inbox;
        let delegated = turn == TaskTurn::Delegated;
        let last = source
            .last()
            .map(|m| n(&m["createTimeMs"]))
            .unwrap_or_else(|| self.now());
        let mut earlier: Vec<_> = messages
            .iter()
            .filter(|m| {
                !has(ids, &m["messageId"])
                    && n(&m["createTimeMs"]) <= last
                    && m["source"] != "system"
            })
            .collect();
        if inbox {
            earlier = reply_window(&source, earlier, 6, latest(t), &t["ownerReactions"]);
        } else {
            earlier.drain(..earlier.len().saturating_sub(6));
            if source.len() + earlier.len() > 16 && !items(&t["imageSources"]).is_empty() {
                let end = source.len().saturating_sub(1);
                earlier.extend(source.iter().copied().enumerate().filter_map(|(i, m)| {
                    (i == 0 || i == end || vision::content(m) != "[图片]").then_some(m)
                }));
            } else {
                earlier.extend(source.iter().copied());
            }
            earlier.drain(..earlier.len().saturating_sub(16));
        }
        earlier.sort_by_key(|m| n(&m["createTimeMs"]));
        context_ids(t, earlier.iter().copied());
        let known = self.context_operations(t, policy, earliest)?;
        let mut task = selected(
            t,
            &[
                "taskId",
                "ownerNote",
                "title",
                "instruction",
                "completionCriteria",
            ],
        );
        extend(
            &mut task,
            json!({"sourceType":t["source"]["type"],"trigger":t["trigger"].as_str().unwrap_or("owner"),"dueAtMs":t["dueAtMs"]}),
        );
        let mut chosen = earlier
            .iter()
            .map(|m| {
                let mut data = json!({
                    "messageId": m["messageId"], "text": m["text"], "source": m["source"],
                    "createdAtMs": m["createTimeMs"], "baseline": m["baseline"],
                    "sender": {"id": m["sender"]["id"], "type": m["sender"]["type"]}
                });
                match turn {
                    TaskTurn::Inbox => data["current"] = json!(has(ids, &m["messageId"])),
                    TaskTurn::Delegated => {
                        data["current"] =
                            json!(t["trigger"] == "message" && m["messageId"] == *latest(t))
                    }
                    TaskTurn::Other => {}
                }
                if yes(&m["mentionsAll"]) {
                    data["mentionsAll"] = json!(true)
                }
                data
            })
            .collect::<Vec<_>>();
        if inbox || delegated {
            add_relationships(&earlier, &mut chosen, s(&self.binding()?["userOpenId"]));
        }
        let memories = if inbox {
            reply_memories(&available, &chosen, t, 5)
                .into_iter()
                .map(task_memory)
                .collect::<Vec<_>>()
        } else {
            let mut memories: Vec<_> = available
                .into_iter()
                .filter(|m| m["category"] == "preference")
                .take(3)
                .collect();
            let query = format!(
                "{} {} {}",
                s(&t["title"]),
                s(&t["instruction"]),
                source
                    .iter()
                    .map(|m| s(&m["text"]))
                    .collect::<Vec<_>>()
                    .join(" ")
            );
            for m in self.task_memories(t, &query)? {
                if memories.len() < 5
                    && !memories.iter().any(|old| old["memoryId"] == m["memoryId"])
                {
                    memories.push(m)
                }
            }
            memories.iter().map(task_memory).collect()
        };
        // Older task rows did not carry a thread ID. A missing field must
        // never make an old topic's title visible in the plain group chat.
        let visible_ids: HashSet<_> = messages.iter().map(|m| s(&m["messageId"])).collect();
        let related = self
            .agent_tasks(s(&t["accountKey"]), Some(s(&t["chatId"])))?
            .iter()
            .filter(|other| {
                other["review"].is_null()
                    && topic::same(other, t)
                    && (chat["chatType"] != "group"
                        || items(&other["source"]["messageIds"])
                            .iter()
                            .all(|mid| visible_ids.contains(s(mid))))
                    && other["taskId"] != t["taskId"]
                    && !final_state(other)
                    && !yes(&other["bodyDeleted"])
            })
            .take(8)
            .map(|other| selected(other, &["taskId", "title", "status", "completionCriteria"]))
            .collect::<Vec<_>>();
        let mut data = json!({
            "task": task, "conversationId": t["chatId"], "now": iso(self.now())?,
            "messages": chosen, "knownOperations": known, "memories": memories,
            "policy": selected(policy, &["actions", "documentIds", "documentSources",
                "disclosureDocumentIds", "calendarId", "attendeeIds"]),
            "relatedTasks": related
        });
        if inbox || delegated {
            data["chatType"] = chat["chatType"].clone();
            data["latestMessageId"] = latest(t).clone();
            extend(
                &mut data,
                selected(t, &["ownerQuestion", "priorOwnerAnswers"]),
            );
        }
        let taken_over = topic::taken_over(policy, t);
        if taken_over && let Some(actions) = data["policy"]["actions"].as_array_mut() {
            actions.retain(|action| action != "reply");
        }
        if inbox {
            owner_decision::mark_human_scope(t, &mut data);
        }
        if !taken_over && !communication.is_null() {
            data["communication"] = communication;
        }
        if inbox {
            let mut lines = data["messages"].take();
            if let Some(rows) = lines.as_array_mut() {
                reactions::annotate(t, rows);
                history.attach(&mut data, rows);
            }
            data["messages"] = lines;
        }
        let system = prompts::task(t, &data, turn, taken_over);
        let mut input = json!([{"role":"system","content":system},{"role":"user","content":null}]);
        if inbox {
            // Pasted logs may fill the request once tool schemas are included.
            // Keep both ends and the speaker/quote metadata of every row.
            return bounded_messages(input, data, &TOOLS);
        }
        input[1]["content"] = json!(data.to_string());
        Ok(input)
    }
}
