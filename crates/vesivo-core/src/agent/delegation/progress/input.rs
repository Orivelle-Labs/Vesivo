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
        Ok(json!({"contact":index+1,"atMs":at,"text":short(body,900)}))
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
                "task":selected(&t["delegation"],&["kind","originalDue","estimate","blocker","summary","plan"]),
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
        if one_of(&t["delegation"]["kind"], &["track", "coordinate"]) && input.routes.len() < 6 {
            for (p, c) in v.delegation_directory(account)? {
                if !topic::required(&c)
                    && !has(&state["excluded"], &c["chatId"])
                    && !input.routes.iter().any(|r| r["chatId"] == c["chatId"])
                {
                    input.add(&selected(&c, &["chatId"]), &c, p, false)?;
                }
            }
        }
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
                ("对方", vision::content(&m).to_owned())
            };
            let mut row = input.line(e, &body)?;
            row["author"] = json!(author);
            previous.push(row);
        }
        previous.reverse();
        input.body["history"] = json!(previous);
        for e in items(&state["pending"]) {
            let m = v
                .delegation_source(e)?
                .ok_or_else(|| safe_error("conflict"))?;
            let content = vision::content(&m);
            allow(
                !planning::untrusted_instruction(content),
                "新消息涉及改变委托范围，请本人核对。",
            )?;
            let mut row = input.line(&m, &inbox::model_mentions(content, &m, &HashMap::new()))?;
            row["index"] = json!(input.fresh.len() + 1);
            row["quoted"] = json!(e["match"] == 5);
            let i = input
                .fresh
                .iter()
                .position(|old| old["sender"] == m["sender"])
                .unwrap_or(input.fresh.len());
            row["member"] = json!(i + 1);
            input.fresh.push(m);
            push(&mut input.body["new"], row)?;
        }
        // Drop the oldest context first. Never truncate the goal or hide a
        // fresh contrary message to fit an inference into the transport budget.
        while json!({"messages":[{"role":"system","content":PROGRESS_PROMPT},{"role":"user",
            "content":input.body.to_string()}],"tools":[]})
        .to_string()
        .len()
            > MODEL_BYTES
        {
            let history = input.body["history"].as_array_mut().unwrap();
            if history.is_empty() {
                return fail("permission", "待核对的记录过长，请本人处理。");
            }
            history.remove(0);
        }
        Ok(input)
    }
}
