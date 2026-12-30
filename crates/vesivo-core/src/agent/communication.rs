//! Per-recipient writing preferences. Settings never grant access to a
//! conversation, extend a read window, or change who may receive a message.
use super::*;
mod language;
mod schema;
mod suggestions;
pub use schema::valid_communication_request;
pub(crate) use schema::valid_salutation;
pub(super) use suggestions::Change;
pub(super) const COMMUNICATION_GUIDANCE: &str = include_str!("communication-guidance.txt");

fn member_key(account: &str, chat: &str, id: &str) -> String {
    digest(&json!(["group-member", account, chat, id]))
}
fn actual_role(p: &V) -> &str {
    match s(&p["role"]) {
        "自定义" => s(&p["customrole"]),
        "未设置" => "",
        role => role,
    }
}
fn setting_key(account: &str, chat: &V) -> String {
    if chat["chatType"] == "p2p" {
        format!("communication:{account}:p2p:{}", s(&chat["p2pTargetId"]))
    } else {
        format!("communication:{account}:group:{}", s(&chat["chatId"]))
    }
}
fn version(key: &str, chat_id: &str, record: &V) -> String {
    digest(&json!([key, chat_id, record["revision"]]))
}

impl Service {
    pub(super) fn communication_chat(&self, account: &str, chat_id: &str) -> Result<Option<V>> {
        let raw = self
            .db
            .query_row(
                "SELECT chat_json FROM discovered WHERE account_key=? AND chat_id=?",
                params![account, chat_id],
                |r| r.get::<_, String>(0),
            )
            .optional()?;
        Ok(raw
            .as_deref()
            .map(parse)
            .transpose()?
            .filter(|c| c["chatId"] == chat_id && inbox::supported_chat(c)))
    }

    pub(crate) fn communication_recipient(
        &self,
        account: &str,
        chat_id: &str,
    ) -> Result<Option<String>> {
        Ok(self
            .communication_chat(account, chat_id)?
            .filter(|c| c["chatType"] == "p2p")
            .map(|c| s(&c["p2pTargetId"]).to_owned()))
    }

    pub(crate) fn communication_version(&self, account: &str, chat_id: &str) -> Result<String> {
        let Some(chat) = self.communication_chat(account, chat_id)? else {
            return Ok(digest(&json!(["unbound", account, chat_id])));
        };
        let key = setting_key(account, &chat);
        Ok(version(&key, chat_id, &self.aget(&key, V::Null)?))
    }

    pub(crate) fn communication_profile(&self, account: &str, chat_id: &str) -> Result<V> {
        let Some(c) = self
            .communication_chat(account, chat_id)?
            .filter(|c| c["chatType"] == "p2p")
        else {
            return Ok(V::Null);
        };
        let mut record = self.aget(&setting_key(account, &c), V::Null)?;
        Ok(if schema::profile(&record["profile"]) {
            record["profile"].take()
        } else {
            V::Null
        })
    }

    // Batch local search. The caller must intersect this map with its own
    // authorized chat set, and never send the whole directory to a model.
    pub(super) fn communication_profiles(&self, account: &str) -> Result<HashMap<String, V>> {
        let mut by_person = HashMap::new();
        let prefix = format!("communication:{account}:p2p:");
        let mut stmt = self
            .db
            .prepare("SELECT key,value FROM agent_settings WHERE key GLOB ?")?;
        let mut rows = stmt.query([format!("{prefix}*")])?;
        while let Some(row) = rows.next()? {
            let mut record = parse(&row.get::<_, String>(1)?)?;
            if schema::profile(&record["profile"]) {
                by_person.insert(row.get::<_, String>(0)?, record["profile"].take());
            }
        }
        if by_person.is_empty() {
            return Ok(HashMap::new());
        }
        let mut profiles = HashMap::new();
        let mut stmt=self.db.prepare("SELECT chat_id,json_extract(chat_json,'$.p2pTargetId') FROM discovered
            WHERE account_key=? AND json_extract(chat_json,'$.chatType')='p2p'
            AND json_extract(chat_json,'$.chatMode')='p2p' AND json_extract(chat_json,'$.p2pTargetType')='user'
            AND json_type(chat_json,'$.p2pTargetId')='text' AND chat_id=json_extract(chat_json,'$.chatId')")?;
        let mut rows = stmt.query([account])?;
        while let Some(row) = rows.next()? {
            let key = format!("{prefix}{}", row.get::<_, String>(1)?);
            if let Some(profile) = by_person.get(&key) {
                profiles.insert(row.get::<_, String>(0)?, profile.clone());
            }
        }
        Ok(profiles)
    }

    pub(crate) fn project_communication(&self, account: &str, chats: &mut [V]) -> Result<()> {
        let profiles = self.communication_profiles(account)?;
        for chat in chats
            .iter_mut()
            .filter(|c| self.chat_allowed(c) && c["chatType"] == "p2p")
        {
            if let Some(profile) = profiles.get(s(&chat["chatId"])) {
                let mut summary = selected(profile, &["alias", "never", "style"]);
                summary["role"] = json!(actual_role(profile));
                chat["communication"] = summary;
            }
        }
        Ok(())
    }

    fn communication_details(&self, account: &str, id: &str) -> Result<V> {
        let chat = self.agent_chat(id)?;
        let source = self
            .communication_chat(account, id)?
            .ok_or_else(|| safe_error("permission"))?;
        let key = setting_key(account, &source);
        let record = self.aget(&key, V::Null)?;
        let mut data = json!({"chatId":id,"version":version(&key,id,&record)});
        if chat["chatType"] == "p2p" {
            data["profile"] = if schema::profile(&record["profile"]) {
                record["profile"].clone()
            } else {
                schema::defaults()
            };
        } else {
            let mut members = Vec::new();
            for (user, name) in self.communication_senders(&chat)? {
                let k = member_key(account, id, &user);
                members.push(json!({"key":k,"name":name,"alias":s(&record["members"][&k])}));
            }
            // A bulk reset must never clear people the owner did not see.
            data["version"] = json!(digest(&json!([data["version"], members])));
            data["members"] = V::Array(members);
        }
        Ok(data)
    }

    fn save_communication(&self, account: &str, p: &V) -> Result<()> {
        let id = s(&p["chatId"]);
        let current = self.communication_details(account, id)?;
        check(
            p["version"] == current["version"],
            "conflict",
            "沟通偏好或联系人已变化，请重新打开后再保存。",
        )?;
        let mut next = V::Null;
        if current["profile"].is_object() {
            valid(schema::profile(&p["profile"]), "请核对私聊沟通偏好。")?;
            if p["profile"] == current["profile"] {
                return Ok(());
            }
            if p["profile"] != schema::defaults() {
                next = p["profile"].clone();
            }
        } else {
            valid(
                p["members"].is_array() || yes(&p["clearMembers"]),
                "请核对群内称呼。",
            )?;
            let allowed: std::collections::HashSet<_> = items(&current["members"])
                .iter()
                .map(|m| s(&m["key"]))
                .collect();
            let key = format!("communication:{account}:group:{id}");
            let stored = self.aget(&key, V::Null)?;
            let mut members = stored["members"].as_object().cloned().unwrap_or_default();
            if yes(&p["clearMembers"]) {
                allow(!allowed.is_empty(), "请先核对本群的可见成员。")?;
                members.retain(|k, _| !allowed.contains(k.as_str()));
            }
            for m in items(&p["members"]) {
                let key = s(&m["key"]);
                allow(allowed.contains(key), "成员或可见范围已变化，请重新核对。")?;
                if m["alias"] == "" {
                    members.remove(key);
                } else {
                    members.insert(key.to_owned(), m["alias"].clone());
                }
            }
            if !members.is_empty() {
                next = V::Object(members);
            }
            if next == stored["members"] {
                return Ok(());
            }
        }
        self.write_communication(account, id, next)
    }

    // Called inside a savepoint. A blank value keeps only the revision so
    // an editor from before a set/clear cycle cannot overwrite the result.
    fn write_communication(&self, account: &str, id: &str, value: V) -> Result<()> {
        let c = self
            .communication_chat(account, id)?
            .ok_or_else(|| safe_error("permission"))?;
        let person = c["chatType"] == "p2p";
        let mut record = json!({"revision":self.id()});
        if !value.is_null() {
            record[if person { "profile" } else { "members" }] = value;
        }
        self.aset(&setting_key(account, &c), &record)?;
        if person {
            let mut stmt=self.db.prepare("SELECT chat_id FROM discovered WHERE account_key=? AND json_extract(chat_json,'$.chatType')='p2p' AND json_extract(chat_json,'$.p2pTargetId')=?")?;
            let ids = stmt
                .query_map(params![account, s(&c["p2pTargetId"])], |r| {
                    r.get::<_, String>(0)
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            for chat in ids {
                self.invalidate_communication(account, &chat)?;
            }
        } else {
            self.invalidate_communication(account, id)?;
        }
        Ok(())
    }

    pub(super) fn communication_request(&mut self, method: &str, p: &V) -> Result<V> {
        let account = self.agent_owner()?;
        match method {
            "communication.get" => self.communication_details(&account, s(&p["chatId"])),
            "communication.suggestions" => self.communication_suggestions(&account),
            "communication.resolve" => self.resolve_communication(&account, p),
            "communication.save" => {
                self.agent_tx(|| self.save_communication(&account, p))?;
                self.changed()?;
                Ok(V::Null)
            }
            _ => Err(safe_error("unsupported")),
        }
    }
}

impl Service {
    // A saved writer turn contains a JSON string, not another SQLite
    // column. Only remove its preference object, never the transcript,
    // approved tool arguments, operation IDs or uncertain receipts.
    fn scrub_communication(&self, id: &str, history: &mut V) -> Result<()> {
        if history[1]["role"] == "user"
            && let Ok(mut data) = parse(s(&history[1]["content"]))
            && data.get("communication").is_some()
        {
            remove(&mut data, &["communication"]);
            history[1]["content"] = json!(data.to_string());
            self.save_context(id, history)?;
        }
        Ok(())
    }

    pub(crate) fn clear_communication_configuration(&self) -> Result<()> {
        self.agent_tx(|| {
            self.db.execute(
                "DELETE FROM agent_settings WHERE key GLOB 'communication:*'",
                [],
            )?;
            let mut stmt = self.db.prepare(
                "SELECT task_id FROM agent_contexts WHERE instr(messages_json,'communication')>0",
            )?;
            let ids = stmt
                .query_map([], |row| row.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            for id in ids {
                self.scrub_communication(&id, &mut self.a_context(&id)?)?;
            }
            Ok(())
        })
    }

    /// Retire unsent text together with its approval. A confirmed send or
    /// uncertain receipt must still reconcile through the original operation.
    pub(crate) fn invalidate_communication(&self, account: &str, chat: &str) -> Result<()> {
        self.invalidate_communication_delegations(account, chat)?;
        for mut t in self.agent_tasks(account, Some(chat))? {
            if delegation::managed(&t)
                || final_state(&t)
                || t["status"] == "unknown"
                || yes(&t["bodyDeleted"])
                || yes(&t["taskDeleted"])
                || yes(&t["localOnly"])
            {
                continue;
            }
            let pending = items(&t["pendingCalls"])
                .iter()
                .any(|call| call["name"] == "messages_reply");
            let rewrite = t["rewrite"].is_object();
            if !pending && !rewrite && t["communicationVersion"].is_null() {
                continue;
            }
            let id = s(&t["taskId"]).to_owned();
            if self.uncertain(&id)? {
                continue;
            }
            remove(&mut t, &["communicationVersion"]);
            if pending || rewrite {
                self.invalidate(account, chat, Some(&id))?;
                remove(
                    &mut t,
                    &["rewrite", "autoRuleId", "draftCheck", "reviewFollowUp"],
                );
                extend(
                    &mut t,
                    json!({"pendingCalls":[],"reason":"沟通偏好或联系人已变化，旧稿未发送，请重新起草。","updatedAtMs":self.now()}),
                );
                if is_reply_task(&t) && t["status"] != "paused" {
                    t["status"] = json!("waiting_owner");
                    t["ownerReview"] = json!(if t["focusDraft"].is_null() {
                        "scope"
                    } else {
                        "focus"
                    });
                } else if t["status"] != "paused" {
                    t["status"] = json!("paused");
                }
                inc(&mut t, "informationVersion", 1);
                self.save_context(&id, &json!([]))?;
            } else {
                let mut history = self.a_context(&id)?;
                if items(&t["pendingCalls"]).is_empty() && items(&history).len() <= 2 {
                    self.save_context(&id, &json!([]))?;
                } else {
                    self.scrub_communication(&id, &mut history)?;
                }
            }
            self.save_task(&t)?;
        }
        Ok(())
    }
}
