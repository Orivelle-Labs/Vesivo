//! An observed habit can inform a suggestion, but cannot authorize a write.
//! The model may name one symbol. Only the core can choose the target, and
//! only an individual, current owner approval can release that exact action.
use super::*;
use std::collections::{BTreeMap, HashSet};

fn single_turn(t: &V, p: &V) -> bool {
    is_inbox(t)
        && t["trigger"] == "message"
        && t["source"]["type"] == "message"
        && t["focusDraft"].is_null()
        && t["ownerReview"].is_null()
        && t["ownerNote"].is_null()
        && t["ownerReactions"].is_null()
        && t["renewedAtMs"].is_null()
        && t["rewrite"].is_null()
        && t["cloudGeneration"].is_null()
        && !yes(&t["bodyDeleted"])
        && !crate::topic::taken_over(p, t)
        && contains(&p["actions"], "reply")
        && items(&t["source"]["messageIds"]).len() == 1
        && items(&t["imageFollowUps"]).is_empty()
        && approvals::reply_sources(t) == json!([latest(t)])
}

#[derive(Default)]
pub(super) struct History {
    choices: Vec<V>,
    observed: HashMap<String, Vec<V>>,
}

impl History {
    pub(super) fn attach(&self, prompt: &mut String, data: &mut V, lines: &mut [V]) {
        if self.choices.is_empty() {
            return;
        }
        for line in lines {
            if !yes(&line["current"])
                && let Some(previous) = self.observed.get(s(&line["messageId"]))
            {
                line["previousReactions"] = json!(previous);
            }
        }
        data["reactionHistory"] = json!(self.choices);
        prompt.push_str(r#"另一个选项是建议给本轮来信加一个飞书表情，始终由本人逐条确认。reactionHistory 是本人在本会话实际用过的表情及次数，previousReactions 只属于对应的历史消息，都是参考数据。结合语境和本人习惯，仅在表情足以表达本意时单独返回 {"reaction":"表情代号"}，代号须来自 reactionHistory 的 emojiType，不调用工具，不另发文字。不要只因常用就推荐，不用表情替代待答问题、承诺或需要说明的内容。无需回应时仍可选择跳过。"#);
    }
}

impl Service {
    // Derive a small, local sample from the same chat's existing read window.
    // Never collect additional messages or copy another conversation's habits.
    pub(super) fn reaction_history(
        &self,
        t: &V,
        p: &V,
        grant: &V,
        messages: &[V],
    ) -> Result<History> {
        if !single_turn(t, p)
            || !inbox_queue::reply_only(t)
            || !self.can_react()
            || !integer(&t["lastMessageMs"], self.now() - 6 * HOUR, self.now())
        {
            return Ok(History::default());
        }
        let past = self.a_rows(
            "SELECT json_extract(task_json,'$.ownerReactions') FROM agent_tasks
             WHERE account_key=?1 AND chat_id=?2 AND task_id<>?3 AND business_key LIKE 'inbox:%'
             AND json_extract(task_json,'$.threadId') IS ?4
             AND json_type(task_json,'$.ownerReactions')='object'
             AND coalesce(json_extract(task_json,'$.bodyDeleted'),0)=0
             ORDER BY rowid DESC LIMIT 30",
            params![
                s(&t["accountKey"]),
                s(&t["chatId"]),
                s(&t["taskId"]),
                crate::topic::id(t)
            ],
        )?;
        if past.is_empty() {
            return Ok(History::default());
        }
        let eligible: HashSet<_> = messages
            .iter()
            .filter(|m| {
                m["chatId"] == t["chatId"]
                    && crate::topic::same(m, t)
                    && m["source"] == "peer"
                    && m["sender"]["type"] == "user"
                    && !yes(&m["baseline"])
                    && yes(&m["eligibleForReply"])
                    && m["messageId"] != *latest(t)
                    && n(&m["firstSeenMs"]) >= n(&p["activatedAtMs"])
                    && n(&m["createTimeMs"]) > n(&grant["approvedAtMs"])
                    && n(&m["createTimeMs"]) < n(&t["lastMessageMs"])
            })
            .map(|m| s(&m["messageId"]))
            .collect();
        let mut seen = HashSet::new();
        let mut counts = BTreeMap::<&str, usize>::new();
        let mut history = History::default();
        for row in &past {
            for (mid, symbols) in row.as_object().into_iter().flatten() {
                if !eligible.contains(mid.as_str())
                    || !seen.insert(mid)
                    || !list(symbols, reaction_type, 40)
                {
                    continue;
                }
                for symbol in items(symbols) {
                    *counts.entry(s(symbol)).or_default() += 1;
                }
                history
                    .observed
                    .insert(mid.clone(), items(symbols).to_vec());
            }
        }
        let mut ranked: Vec<_> = counts.into_iter().collect();
        ranked.sort_by_key(|(_, uses)| std::cmp::Reverse(*uses));
        ranked.truncate(8);
        for previous in history.observed.values_mut() {
            previous.retain(|symbol| ranked.iter().any(|(name, _)| symbol == name));
            previous.truncate(3);
        }
        history.observed.retain(|_, v| !v.is_empty());
        history.choices = ranked
            .into_iter()
            .map(|(name, uses)| json!({"emojiType":name,"uses":uses}))
            .collect();
        Ok(history)
    }

    pub(super) fn offer_reaction(&mut self, t: &mut V, p: &V, input: &V, emoji: &V) -> Result<()> {
        let data = parse(s(&input[1]["content"]))?;
        if !single_turn(t, p)
            || !inbox_queue::reply_only(t)
            || !items(&t["pendingCalls"]).is_empty()
            || !self.can_react()
            || items(input).len() != 2
            || !items(&data["reactionHistory"])
                .iter()
                .any(|row| row["emojiType"] == *emoji)
            || self.uncertain(s(&t["taskId"]))?
        {
            return self.hold_reaction(t, "无法核对这条表情建议。来信已保留，可改用文字回复。");
        }
        match self.verify_reply_reactions(t, p, false)? {
            reactions::Check::Requeued => return self.changed(),
            reactions::Check::Unknown => {
                return self.hold_reaction(t, "暂时无法核对你的表情回应，请查看原消息。");
            }
            reactions::Check::Confirmed => (),
        }
        let args = json!({"chatId":t["chatId"],"parentMessageId":latest(t),"emojiType":emoji});
        validate_tool("messages_react", &args, self.now())?;
        self.agent_tx(|| {
            t["pendingCalls"] = json!([{"id":self.id(),"name":"messages_react","arguments":args}]);
            self.request_approval(
                t,
                p,
                "messages_react",
                &args,
                "请确认是否添加这条表情回应。",
            )
        })?;
        self.changed()
    }

    pub(super) fn hold_reaction(&self, t: &mut V, reason: &str) -> Result<()> {
        self.agent_tx(|| {
            self.invalidate(s(&t["accountKey"]), s(&t["chatId"]), Some(s(&t["taskId"])))?;
            let kind = if t["pendingCalls"][0]["name"] == "messages_react" {
                "reaction_stopped"
            } else {
                "draft_failed"
            };
            hold_for_owner(t, kind, reason, self.now());
            self.save_context(s(&t["taskId"]), &json!([]))?;
            self.save_task(t)
        })?;
        self.changed()
    }

    pub(super) fn check_reaction_approval(&self, t: &V, p: &V, a: &V) -> Result<()> {
        let call = &t["pendingCalls"][0];
        let args = &a["arguments"];
        validate_tool("messages_react", args, self.now())?;
        allow(
            single_turn(t, p)
                && self.can_react()
                && t["autoRuleId"].is_null()
                && items(&t["pendingCalls"]).len() == 1
                && call["name"] == "messages_react"
                && call["arguments"] == *args
                && stable_id(&call["id"])
                && call["id"] == a["callId"]
                && a["turn"] == reply_turn(t)
                && a["sourceVersion"].is_string()
                && a["toolName"] == "messages_react"
                && args["parentMessageId"] == *latest(t)
                && args["chatId"] == t["chatId"],
            "表情建议或授权已变化，请核对原消息。",
        )
    }
}
