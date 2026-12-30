use super::*;

// Only the last decision is reversible. Never persist a copy of the
// evidence, previous text or sender. Clearing account data drops this too.
pub(in crate::agent) struct Change {
    account: String,
    chat: String,
    version: String,
    dismissed_key: String,
    previous: Option<String>,
    id: String,
    until: i64,
}

impl Service {
    fn pending_salutations(&self, account: &str) -> Result<Vec<V>> {
        let mut candidates = Vec::new();
        let mut dismissed = self
            .db
            .prepare("SELECT 1 FROM agent_settings WHERE key=?")?;
        for mut c in self.communication_candidates(account)? {
            let key = format!("communication:{account}:review:{}", s(&c["evidenceKey"]));
            if !dismissed.exists([&key])? {
                c["dismissedKey"] = json!(key);
                candidates.push(c);
            }
        }
        Ok(candidates)
    }
    pub(super) fn communication_suggestions(&self, account: &str) -> Result<V> {
        let suggestions: Vec<_> = self
            .pending_salutations(account)?
            .iter()
            .take(100)
            .map(|c| selected(c, &["id", "chatId", "alias", "currentAlias", "proof"]))
            .collect();
        Ok(json!({"suggestions":suggestions}))
    }
    fn update_salutation(&self, account: &str, chat: &str, alias: &str) -> Result<()> {
        let mut p = self.communication_details(account, chat)?["profile"].take();
        allow(
            schema::profile(&p) && !yes(&p["never"]),
            "当前会话不能应用此称呼。",
        )?;
        p["alias"] = json!(alias);
        valid(schema::profile(&p), "请核对称呼。")?;
        self.write_communication(
            account,
            chat,
            if p == schema::defaults() { V::Null } else { p },
        )
    }
    pub(super) fn resolve_communication(&mut self, account: &str, p: &V) -> Result<V> {
        let now = self.now();
        if p["action"] == "undo" {
            let change = self
                .agent
                .communication_change
                .as_ref()
                .filter(|c| c.account == account && p["changeId"] == c.id && now < c.until)
                .ok_or_else(|| Error::new("conflict", "这次操作已无法撤销。"))?;
            self.agent_chat(&change.chat)?;
            check(
                self.communication_version(account, &change.chat)? == change.version,
                "conflict",
                "沟通偏好或联系人已变化，请重新核对。",
            )?;
            self.agent_tx(|| {
                if let Some(previous) = &change.previous {
                    self.update_salutation(account, &change.chat, previous)?;
                }
                self.db.execute(
                    "DELETE FROM agent_settings WHERE key=?",
                    [&change.dismissed_key],
                )?;
                Ok(())
            })?;
            self.agent.communication_change = None;
            self.changed()?;
            return Ok(V::Null);
        }
        // The client submits no evidence, owner, recipient or previous value.
        // Bind this click to surviving samples and the live preference version.
        let c = self
            .pending_salutations(account)?
            .into_iter()
            .find(|x| x["id"] == p["id"])
            .ok_or_else(|| Error::new("conflict", "称呼建议已变化，请重新核对。"))?;
        let chat = s(&c["chatId"]);
        self.agent_chat(chat)?;
        let key = s(&c["dismissedKey"]);
        let previous = (p["action"] == "confirm").then(|| s(&c["currentAlias"]).to_owned());
        if previous.is_some() {
            valid(p["alias"] != c["currentAlias"], "此称呼已在使用。")?;
        }
        let version = self.agent_tx(|| {
            if previous.is_some() {
                self.update_salutation(account, chat, s(&p["alias"]))?;
            }
            self.aset(key, &json!(true))?;
            self.communication_version(account, chat)
        })?;
        let id = self.id();
        self.agent.communication_change = Some(Change {
            id: id.clone(),
            account: account.to_owned(),
            chat: chat.to_owned(),
            version,
            dismissed_key: key.to_owned(),
            previous,
            until: now.saturating_add(5 * 60_000),
        });
        self.changed()?;
        Ok(json!({"changeId":id}))
    }
    pub(crate) fn expire_communication_change(&mut self) {
        if self
            .agent
            .communication_change
            .as_ref()
            .is_some_and(|c| c.until <= self.now())
        {
            self.agent.communication_change = None;
        }
    }
}
