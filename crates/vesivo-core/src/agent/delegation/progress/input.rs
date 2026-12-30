use super::*;

pub(super) struct Input {
    pub body: V,
    pub routes: Vec<V>,
    pub policies: Vec<V>,
    pub fresh: Vec<V>,
}

impl Input {
    pub fn route(&self, index: &V) -> Result<&V> {
        if !integer(index, 1, self.routes.len() as i64) {
            return fail("protocol", "联系对象超出了本次可用范围。");
        }
        Ok(&self.routes[n(index) as usize - 1])
    }

    pub fn citations<'a>(&'a self, answer: &V) -> Result<Vec<&'a V>> {
        let refs = &answer["evidence"];
        check(
            list(refs, |x| integer(x, 1, self.fresh.len() as i64), 12),
            "protocol",
            "进展缺少可核对的原文。",
        )?;
        Ok(items(refs)
            .iter()
            .map(|i| &self.fresh[n(i) as usize - 1])
            .collect())
    }

    fn add(&mut self, c: &V, chat: &V, policy: V, active: bool) -> Result<()> {
        let index = self.routes.len() + 1;
        let name = excerpt(s(&chat["name"]), 80);
        self.routes.push(c.clone());
        self.policies.push(policy);
        push(
            &mut self.body["contacts"],
            json!({"index":index,"name":name,"type":chat["chatType"],
            "confirmed":active,"sent":stable_id(&c["sentId"]),"topic":topic::valid(&c["threadId"])}),
        )
    }

    fn line(&self, m: &V, body: &str) -> Result<V> {
        let index = self
            .routes
            .iter()
            .position(|c| c["chatId"] == m["chatId"] && topic::same(c, m))
            .ok_or_else(|| safe_error("conflict"))?;
        let at = m["createTimeMs"].as_i64().unwrap_or(n(&m["atMs"]));
        Ok(json!({"contact":index+1,"atMs":at,"text":body}))
    }

    // A group-wide reminder does not address the last person to speak.
    // Only use a group alias for a fresh, unambiguous reply in this topic.
    fn add_communication(
        &mut self,
        v: &Service,
        account: &str,
        expansion: Option<&str>,
    ) -> Result<()> {
        let owner = v.binding()?;
        let eligible = |m: &V| {
            yes(&m["eligibleForReply"])
                && !yes(&m["mentionsAll"])
                && items(&m["mentionOpenIds"])
                    .iter()
                    .all(|id| *id == owner["userOpenId"])
        };
        for (i, route) in self.routes.iter_mut().enumerate() {
            let id = s(&route["chatId"]);
            // Keep the identity and preference version local. Never expose
            // either a raw user ID or a stable identifier to the model.
            let version = v.communication_version(account, id)?;
            if route["binding"].is_null() && Some(id) != expansion {
                route["communicationVersion"] = json!(version);
                continue;
            }
            let mut messages = self
                .fresh
                .iter()
                .filter(|m| m["chatId"] == route["chatId"] && topic::same(m, route));
            let source = messages
                .next()
                .filter(|m| {
                    eligible(m)
                        && messages.all(|other| other["sender"] == m["sender"] && eligible(other))
                })
                .and_then(|m| m["messageId"].as_str());
            let prefs = v.communication_context(account, id, source)?;
            if !prefs.is_null() {
                self.body["contacts"][i]["communication"] = prefs;
            }
            route["communicationVersion"] = json!(version);
            if let Some(mid) = source {
                route["addressSource"] = json!(mid);
            }
        }
        Ok(())
    }

    // A short back-and-forth already has a clear audience. Remove only an
    // exact, delimited repetition of that person's own verified salutation.
    pub fn continuation<'a>(&self, target: &V, draft: &'a str) -> &'a str {
        let i = n(target) as usize - 1;
        let alias = s(&self.body["contacts"][i]["communication"]["alias"]);
        if alias.is_empty()
            || self.body["ownerAnswer"].is_string()
            || !items(&self.body["new"])
                .iter()
                .any(|row| row["contact"] == *target)
            || n(&self.routes[i]["sentAt"]) < n(&self.body["now"]) - HOUR
            || s(&self.body["goal"]).contains("每次")
        {
            return draft;
        }
        draft
            .trim_start()
            .split_once(['，', ',', '：', ':', '！', '!'])
            .filter(|(opening, rest)| opening.trim() == alias && !rest.trim().is_empty())
            .map_or(draft, |(_, rest)| rest.trim_start())
    }

    pub fn communication_current(&self, v: &Service, account: &str) -> Result<bool> {
        for route in &self.routes {
            if let Some(version) = route["communicationVersion"].as_str()
                && version != v.communication_version(account, s(&route["chatId"]))?
            {
                return Ok(false);
            }
        }
        Ok(true)
    }

    // Never make an inference on a clipped reply: a follow-up condition,
    // correction or request for the owner may come at the end.
    pub(super) fn add_update(&mut self, m: V, quoted: bool) -> Result<()> {
        check(
            m["source"] == "peer"
                && m["sender"]["type"] == "user"
                && stable_id(&m["messageId"])
                && stable_id(&m["sender"]["id"])
                && !yes(&m["deleted"])
                && !yes(&m["bodyDeleted"])
                && !yes(&m["baseline"])
                && self.routes.iter().any(|route| {
                    route["binding"].is_object()
                        && route["chatId"] == m["chatId"]
                        && topic::same(route, &m)
                }),
            "conflict",
            "进展消息已撤回或变更。",
        )?;
        let content = vision::content(&m);
        allow(
            !planning::untrusted_instruction(content),
            "新消息涉及改变委托范围，请本人核对。",
        )?;
        let mut row = self.line(&m, &inbox::model_mentions(content, &m, &HashMap::new()))?;
        row["index"] = json!(self.fresh.len() + 1);
        row["quoted"] = json!(quoted);
        let i = self
            .fresh
            .iter()
            .position(|old| old["sender"] == m["sender"])
            .unwrap_or(self.fresh.len());
        row["member"] = json!(i + 1);
        self.fresh.push(m);
        push(&mut self.body["new"], row)
    }

    pub(super) fn fit_budget(&mut self) -> Result<()> {
        // Drop the oldest history before considering any output. Never
        // hide new evidence, the goal or an owner decision to fit a request.
        while json!({"messages":[{"role":"system","content":PROGRESS_PROMPT},{"role":"user",
            "content":self.body.to_string()}],"tools":[]})
        .to_string()
        .len()
            > MODEL_BYTES
        {
            let history = self.body["history"]
                .as_array_mut()
                .ok_or_else(|| safe_error("conflict"))?;
            if history.is_empty() {
                return fail("permission", "待核对的记录过长，请本人处理。");
            }
            history.remove(0);
        }
        Ok(())
    }

    // Only look at new context in the proposed destination when the owner
    // explicitly asks to re-check that proposal. It is not delivery proof.
    fn add_refresh_context(&mut self, v: &Service, t: &V, refresh: &V) -> Result<()> {
        self.body["refresh"] = json!(true);
        let Some(index) = self
            .routes
            .iter()
            .position(|r| r["chatId"] == refresh["chatId"] && topic::same(r, refresh))
        else {
            return fail("permission", "原联系对象或授权已变化。");
        };
        let id = s(&refresh["chatId"]);
        let scopes = planning::scopes(v, s(&t["accountKey"]))?;
        let scope = scopes.get(id).ok_or_else(|| safe_error("permission"))?;
        let since = n(&refresh["since"]).max(n(&t["createdAtMs"]));
        let mut rows = v.list_messages(id, None)?;
        rows.retain(|m| {
            scope.readable(m, v.now())
                && topic::same(m, refresh)
                && n(&m["createTimeMs"]).max(n(&m["firstSeenMs"])) >= since
                && one_of(&m["source"], &["peer", "self_unattributed"])
                && m["msgType"] == "text"
        });
        rows.sort_by_key(|m| n(&m["createTimeMs"]));
        let mut latest = vec![];
        for m in rows.iter().skip(rows.len().saturating_sub(10)) {
            let content = vision::content(m);
            allow(
                !planning::untrusted_instruction(content),
                "新消息涉及改变委托范围，请本人核对。",
            )?;
            latest.push(
                json!({"atMs":m["createTimeMs"],"fromOwner":m["source"]=="self_unattributed",
                "text":inbox::model_mentions(content,m,&HashMap::new())}),
            );
        }
        self.body["latest"] = json!({"contact":index+1, "messages":latest});
        Ok(())
    }

    pub fn build(v: &Service, t: &V) -> Result<Self> {
        let state = &t["delegationState"];
        let account = s(&t["accountKey"]);
        let now = v.now();
        let local =
            DateTime::from_timestamp_millis(now).map(|ts| ts.with_timezone(&Local).to_rfc3339());
        let mut input = Self {
            routes: vec![],
            policies: vec![],
            fresh: vec![],
            body: json!({"goal":t["instruction"],"completionCriteria":t["completionCriteria"],
                "task":selected(&t["delegation"],&["kind","originalDue","estimate","blocker","summary","plan","reminderLimit","reminderIntervalMinutes"]),
                "now":now,"localTime":local,"ownerAnswer":state["answer"],
                "due":n(&t["dueAtMs"])>0 && n(&t["dueAtMs"])<=now,
                "reminders":n(&state["reminders"]),"contacts":[],"history":[],"new":[]}),
        };
        for c in items(&state["contacts"]) {
            let id = s(&c["chatId"]);
            let policy = v.policy(account, id)?;
            allow(
                c["binding"] == binding(&policy),
                "会话授权已变化，请重新核对。",
            )?;
            input.add(c, &v.agent_chat(id)?, policy, true)?;
        }
        allow(!input.routes.is_empty(), "委托尚未确认。")?;
        let mut previous = vec![];
        for e in items(&state["history"]).iter().rev().take(8) {
            let (author, body) = if e["kind"] == "sent" {
                let op = v
                    .sent_operation(t, e)?
                    .ok_or_else(|| safe_error("conflict"))?;
                (
                    "已核对的代发",
                    no_marker(&op["arguments"]["text"]).to_owned(),
                )
            } else {
                let m = v
                    .delegation_source(e)?
                    .ok_or_else(|| safe_error("conflict"))?;
                (
                    "对方",
                    inbox::model_mentions(vision::content(&m), &m, &HashMap::new()),
                )
            };
            let mut row = input.line(e, &short(&body, 900))?;
            if body.len() > 900 {
                row["truncated"] = json!(true);
            }
            row["author"] = json!(author);
            previous.push(row);
        }
        previous.reverse();
        input.body["history"] = json!(previous);
        for e in items(&state["pending"]) {
            let m = v
                .delegation_source(e)?
                .ok_or_else(|| safe_error("conflict"))?;
            input.add_update(m, e["match"] == 5)?;
        }
        let mut context = Vec::new();
        if state["answer"].is_string() || state["refresh"].is_object() {
            let mut basis = vec![];
            for e in items(&state["basis"]) {
                let m = v
                    .delegation_source(e)?
                    .ok_or_else(|| safe_error("conflict"))?;
                let text = inbox::model_mentions(vision::content(&m), &m, &HashMap::new());
                basis.push(input.line(e, &text)?);
                context.push(m);
            }
            input.body["basis"] = json!(basis);
        }
        let mut preferred = None;
        if one_of(&t["delegation"]["kind"], &["track", "coordinate"]) && input.routes.len() < 6 {
            context.extend_from_slice(&input.fresh);
            let directory = v.delegation_expansion_choices(account, t, &context)?;
            if directory.ambiguous {
                input.body["ambiguousContact"] = json!(true);
            }
            preferred = directory.preference_target;
            for (p, c) in directory.contacts {
                if directory.addressed && preferred.as_deref() == c["chatId"].as_str() {
                    input.body["addressedContact"] = json!(input.routes.len() + 1);
                }
                input.add(&selected(&c, &["chatId"]), &c, p, false)?;
            }
        }
        if state["refresh"].is_object() {
            input.add_refresh_context(v, t, &state["refresh"])?;
        }
        if let Some(contact) = state["requestedContact"].as_str() {
            let index = input
                .routes
                .iter()
                .position(|r| r["chatId"] == contact && r["binding"].is_null())
                .ok_or_else(|| safe_error("permission"))?;
            input.body["requestedContact"] = json!(index + 1);
        }
        input.add_communication(
            v,
            account,
            state["refresh"]["chatId"].as_str().or(preferred.as_deref()),
        )?;
        input.fit_budget()?;
        Ok(input)
    }
}
