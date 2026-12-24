use super::*;
use std::collections::HashSet;

fn has_reply_plan(task: &V) -> bool {
    is_reply_task(task)
        || items(&task["pendingCalls"])
            .iter()
            .any(|call| call["name"] == "messages_reply")
}

impl Service {
    pub(super) fn agent_owner(&self) -> Result<String> {
        let key = self.active_key()?;
        check(
            self.verified_connection() && !key.is_empty(),
            "auth",
            "请先恢复本人连接并核对账号。",
        )?;
        Ok(key)
    }
    pub(super) fn local_owner(&self) -> Result<String> {
        let key = self.active_key()?;
        check(
            !key.is_empty() && !self.binding()?.is_null(),
            "auth",
            "请先选择具有完整本机绑定记录的本人账号。",
        )?;
        Ok(key)
    }
    pub(super) fn agent_chat(&self, id: &str) -> Result<V> {
        let chat = self
            .chats()?
            .into_iter()
            .find(|x| x["chatId"] == id)
            .unwrap_or_default();
        allow(
            self.chat_allowed(&chat),
            "此会话未获当前有效的选择与操作范围。",
        )?;
        Ok(chat)
    }
    pub(super) fn chat_allowed(&self, c: &V) -> bool {
        yes(&c["selectable"])
            && yes(&c["selected"])
            && c["decision"] == "allowed"
            && !yes(&c["paused"])
            && (c["expiresAtMs"].is_null() || n(&c["expiresAtMs"]) > self.now())
    }
    pub(super) fn reply_settings(&self, account: &str) -> Result<V> {
        self.aget(
            &format!("replySettings:{account}"),
            json!({"scope":"both","delivery":"review"}),
        )
    }
    pub(crate) fn agent_enable_inbox_drafts(&self, g: &V) -> Result<()> {
        self.set_policy(&json!({"enabled":true,"expiresAtMs":g["expiresAtMs"],"readGrantId":g["grantId"],"modelConsent":true,"actions":["reply"],"documentIds":[],"documentSources":{},"disclosureDocumentIds":[],"calendarId":null,"attendeeIds":[]}),true)?;
        self.aset("enabled", &json!(true))
    }
    pub(crate) fn agent_remove_inbox_policy(&self, grant: &str) -> Result<()> {
        let account = self.active_key()?;
        if self.default_policy(&account)?["readGrantId"] == grant {
            self.set_task_extraction(&account, &json!(false))?;
            self.aset(&format!("defaultPolicy:{account}"), &V::Null)?
        }
        Ok(())
    }
    pub(super) fn set_policy(&self, p: &V, global: bool) -> Result<()> {
        let keys = [
            "chatId",
            "enabled",
            "expiresAtMs",
            "readGrantId",
            "modelConsent",
            "actions",
            "documentIds",
            "documentSources",
            "disclosureDocumentIds",
            "calendarId",
            "attendeeIds",
        ];
        fields(p, &keys[usize::from(global)..], &[])?;
        let account = self.agent_owner()?;
        let chat = if global {
            V::Null
        } else {
            self.agent_chat(s(&p["chatId"]))?
        };
        let now = self.now();
        valid(
            p["enabled"].is_boolean()
                && p["modelConsent"].is_boolean()
                && (global && p["expiresAtMs"].is_null()
                    || integer(&p["expiresAtMs"], now + 1, now + 30 * DAY))
                && stable_id(&p["readGrantId"])
                && list(&p["actions"], |a| one_of(a, ACTIONS), 50)
                && list(&p["documentIds"], doc_id, 10)
                && list(&p["disclosureDocumentIds"], doc_id, 10)
                && items(&p["disclosureDocumentIds"])
                    .iter()
                    .all(|id| has(&p["documentIds"], id))
                && list(&p["attendeeIds"], attendee_id, 20)
                && (p["calendarId"].is_null() || calendar_id(&p["calendarId"])),
            "代理策略需要完整、有限且一致的范围。",
        )?;
        valid(
            p["documentSources"].as_object().is_some_and(|o| {
                o.len() == items(&p["documentIds"]).len()
                    && o.keys().all(|k| contains(&p["documentIds"], k))
            }),
            "每份获准资料都需要本人提供的准确来源链接。",
        )?;
        let mut wikis = 0;
        for id in items(&p["documentIds"]) {
            let id = s(id);
            let url = s(&p["documentSources"][id]);
            let u =
                url::Url::parse(url).map_err(|_| Error::new("validation", "文档来源链接无效。"))?;
            let direct = u.scheme() == "https"
                && u.host_str()
                    .is_some_and(|h| h == "feishu.cn" || h.ends_with(".feishu.cn"))
                && u.username().is_empty()
                && u.password().is_none()
                && u.port().is_none()
                && u.query().is_none()
                && u.fragment().is_none()
                && u.path() == format!("/docx/{id}");
            let wiki = wiki_source_node(url).is_some();
            valid(
                u.as_str() == url && (direct || wiki && valid_document_source(id, url)),
                "文档来源须为规范的飞书 docx 或本人选定的 wiki 链接。",
            )?;
            if wiki {
                wikis += 1;
            }
        }
        valid(wikis <= 1, "每个策略最多选择 1 个知识库来源。")?;
        let g = self
            .grants()?
            .into_iter()
            .find(|g| g["grantId"] == p["readGrantId"])
            .unwrap_or_default();
        allow(
            g["decision"] == "allowed"
                && (if global {
                    g["scope"] == "global"
                } else {
                    has(&g["chatIds"], &p["chatId"])
                })
                && read_deadline(&g) > now
                && (if p["expiresAtMs"].is_null() {
                    continuous_inbox(&g)
                } else {
                    n(&p["expiresAtMs"]) <= read_deadline(&g)
                }),
            "策略需要有效读取许可，且不能晚于其期限。",
        )?;
        allow(
            model_ready(&self.model) && !s(&self.model["fingerprint"]).is_empty(),
            "请先配置并核对模型，策略才能绑定具体模型与传输范围。",
        )?;
        let old = if global {
            self.default_policy(&account)?
        } else {
            self.policy(&account, s(&p["chatId"]))?
        };
        let mut value = p.clone();
        extend(
            &mut value,
            json!({"policyId":old["policyId"].as_str().map(str::to_owned).unwrap_or_else(||self.id()),"version":n(&old["version"])+1,
            "accountKey":account,"source":"owner_gui","revoked":false,"modelFingerprint":self.model["fingerprint"],
            "createdAtMs":old["createdAtMs"].as_i64().unwrap_or(now),"activatedAtMs":now}),
        );
        if global {
            value["draftOnly"] = json!(true);
            self.aset(&format!("defaultPolicy:{account}"), &value)?;
            self.agent_sync_read_policies(None, false)
        } else {
            extend(
                &mut value,
                json!({"followRead":!g["scope"].is_null(),"chatRevision":n(&chat["permissionRevision"]),"takenOver":yes(&old["takenOver"]),"autoUntil":old["autoUntil"],
                "usage":old.get("usage").cloned().unwrap_or_else(zero_usage),"reservedTokens":n(&old["reservedTokens"])}),
            );
            self.replace_policy(&value)
        }
    }
    pub(crate) fn agent_apply_chat_rules(
        &self,
        chat: &str,
        processing: Option<&str>,
    ) -> Result<()> {
        if processing != Some("off") {
            return self.agent_sync_read_policies(Some(chat), processing == Some("inherit"));
        }
        let mut p = self
            .policies(&self.active_key()?)?
            .into_iter()
            .find(|p| p["chatId"] == chat)
            .ok_or_else(|| Error::new("conflict", "会话策略已变化。"))?;
        extend(
            &mut p,
            json!({"revoked":true,"enabled":false,"inherited":false}),
        );
        inc(&mut p, "version", 1);
        self.replace_policy(&p)
    }
    pub(crate) fn agent_sync_read_policies(&self, only: Option<&str>, reset: bool) -> Result<()> {
        let account = self.active_key()?;
        if account.is_empty() {
            return Ok(());
        }
        let mut global = self.default_policy(&account)?;
        let existing: HashMap<_, _> = self
            .policies(&account)?
            .into_iter()
            .map(|p| (s(&p["chatId"]).to_owned(), p))
            .collect();
        if global.is_null() && existing.is_empty() {
            return Ok(());
        }
        let grants = self.grants()?;
        if !global.is_null()
            && let Some(g) = grants
                .iter()
                .find(|g| g["scope"] == "global" && g["decision"] == "allowed")
            && g["grantId"] != global["readGrantId"]
        {
            global["readGrantId"] = g["grantId"].clone();
            self.aset(&format!("defaultPolicy:{account}"), &global)?;
        }
        let mut by_chat = HashMap::new();
        for g in &grants {
            if g["decision"] == "allowed" && read_deadline(g) > self.now() {
                for id in items(&g["chatIds"]) {
                    by_chat.entry(s(id)).or_insert(g);
                }
            }
        }
        for chat in self.chats()? {
            let id = s(&chat["chatId"]);
            if only.is_some_and(|o| o != id) {
                continue;
            }
            let old = existing.get(id).unwrap_or(&V::Null);
            let inherit = reset || old.is_null() || yes(&old["inherited"]);
            if !inherit && (yes(&old["revoked"]) || !yes(&old["followRead"])) {
                continue;
            }
            let src = if inherit { &global } else { old };
            if src.is_null()
                || !yes(&chat["selectable"])
                || !yes(&chat["selected"])
                || yes(&src["draftOnly"]) && chat["readMode"] != "inherit"
            {
                if !old.is_null() && (reset || !yes(&old["revoked"])) {
                    let mut p = old.clone();
                    extend(
                        &mut p,
                        json!({"revoked":true,"enabled":false,"readBlocked":true,"inherited":inherit,"version":n(&old["version"])+1}),
                    );
                    self.replace_policy(&p)?;
                }
                continue;
            }
            let grant = by_chat.get(id).copied().unwrap_or(&V::Null);
            let revision = n(&chat["permissionRevision"]);
            let blocked = grant.is_null()
                || chat["decision"] != "allowed"
                || yes(&chat["paused"])
                || yes(&src["draftOnly"]) && !yes(&grant["automatic"]);
            if !old.is_null()
                && !reset
                && !yes(&old["revoked"])
                && (!inherit
                    || old["templateId"] == global["policyId"]
                        && old["templateVersion"] == global["version"])
                && old["chatRevision"] == revision
                && yes(&old["readBlocked"]) == blocked
                && (grant.is_null() || old["readGrantId"] == grant["grantId"])
            {
                continue;
            }
            let mut next = src.clone();
            extend(
                &mut next,
                json!({"chatId":id,"policyId":old["policyId"].as_str().map(str::to_string).unwrap_or_else(||self.id()),"version":n(&old["version"])+1,
                "inherited":inherit,"templateId":inherit.then_some(&global["policyId"]),"templateVersion":inherit.then_some(&global["version"]),"readBlocked":blocked,
                "chatRevision":revision,"readGrantId":grant.get("grantId").unwrap_or(&src["readGrantId"]),"takenOver":yes(&old["takenOver"]),"autoUntil":old["autoUntil"],
                "createdAtMs":old["createdAtMs"].as_i64().unwrap_or_else(||self.now()),"activatedAtMs":self.now()+i64::from(reset&&yes(&old["revoked"])&&!yes(&old["inherited"])),
                "usage":old.get("usage").cloned().unwrap_or_else(zero_usage),"reservedTokens":n(&old["reservedTokens"])}),
            );
            if old.is_null() {
                self.save_policy(&next)?
            } else {
                self.replace_policy(&next)?
            }
        }
        Ok(())
    }
    pub(super) fn replace_policy(&self, p: &V) -> Result<()> {
        let account = s(&p["accountKey"]);
        let chat = s(&p["chatId"]);
        self.save_policy(p)?;
        self.invalidate(account, chat, None)?;
        for mut t in self.agent_tasks(account, Some(chat))? {
            if final_state(&t)
                || t["status"] == "unknown"
                || yes(&t["bodyDeleted"])
                || yes(&t["localOnly"])
            {
                continue;
            }
            extend(
                &mut t,
                json!({"pendingCalls":[],"documentEvidence":{},"updatedAtMs":self.now()}),
            );
            inc(&mut t, "informationVersion", 1);
            if !t["ownerReview"].is_null() {
                // Replacing a grant must not revive a discarded suggestion.
                t["status"] = json!("waiting_owner");
            } else if !t["focusDraft"].is_null() {
                hold_for_owner(&mut t, "scope", "会话策略已更新，请重新核对。", self.now());
            } else if t["status"] != "paused" {
                if yes(&p["revoked"])
                    || !yes(&p["enabled"])
                    || yes(&p["readBlocked"])
                    || yes(&p["takenOver"]) && is_reply_task(&t)
                {
                    extend(
                        &mut t,
                        json!({"status":"paused","reason":"会话策略或读取已停用。"}),
                    )
                } else {
                    extend(
                        &mut t,
                        json!({"status":"queued","reason":"策略已更新，待按新范围重新核验。"}),
                    )
                }
            }
            self.save_task(&t)?;
            self.save_context(s(&t["taskId"]), &json!([]))?;
        }
        Ok(())
    }
    pub(super) fn takeover(&self, p: &mut V, taken: bool, owner: Option<&V>) -> Result<()> {
        let timed = owner.is_some()
            && contains(&p["actions"], "reply")
            && (!yes(&p["takenOver"]) || !p["autoUntil"].is_null());
        p["autoUntil"] = if timed {
            json!(
                n(&p["autoUntil"]).max(n(&owner.unwrap_or(&V::Null)["createTimeMs"]) + 30 * 60000)
            )
        } else {
            V::Null
        };
        p["takenOver"] = json!(taken);
        // Handoff changes reply ownership, not read/model consent. Keep the
        // policy version bound to in-flight watches, learning and other work.
        // Retire affected plans and their approvals individually below.
        self.save_policy(p)?;
        let account = s(&p["accountKey"]);
        let chat = s(&p["chatId"]);
        let tasks = self.agent_tasks(account, Some(chat))?;
        if taken {
            // A plan containing a reply must be reconsidered as a whole.
            // Independent task approvals stay valid, even in the same chat.
            let plans: HashSet<_> = tasks
                .iter()
                .filter(|t| has_reply_plan(t))
                .map(|t| s(&t["taskId"]))
                .collect();
            self.invalidate_matching(account, chat, |a| {
                a["toolName"] == "messages_reply" || plans.contains(s(&a["taskId"]))
            })?;
        }
        let single_direct = owner.is_some()
            && self.agent_chat(chat)?["chatType"] == "p2p"
            && tasks
                .iter()
                .filter(|t| {
                    is_inbox(t)
                        && !yes(&t["bodyDeleted"])
                        && !one_of(&t["status"], &["completed", "cancelled"])
                })
                .count()
                == 1;
        for mut t in tasks {
            let conversation = is_reply_task(&t);
            if (final_state(&t) && !(conversation && t["status"] == "failed"))
                || t["status"] == "unknown"
                || yes(&t["localOnly"])
                || yes(&t["bodyDeleted"])
            {
                continue;
            }
            if taken {
                if !has_reply_plan(&t) {
                    continue;
                }
                let id = s(&t["taskId"]).to_owned();
                remove(&mut t, &["autoRuleId"]);
                if !conversation {
                    // A delegated task can itself be waiting for a message.
                    // Drop the draft, keep the task, its due date and receipts.
                    self.save_context(&id, &json!([]))?;
                    t["pendingCalls"] = json!([]);
                    inc(&mut t, "informationVersion", 1);
                    if self.uncertain(&id)? {
                        extend(
                            &mut t,
                            json!({"status":"unknown","reason":safe_reason("unknown")}),
                        );
                    } else if t["status"] != "paused" {
                        extend(
                            &mut t,
                            json!({"status":"waiting_information","reason":"由你回复，任务继续跟进。"}),
                        );
                    }
                } else if owner.is_some() || !t["focusDraft"].is_null() || yes(&p["draftOnly"]) {
                    let uncertain = self.uncertain(s(&t["taskId"]))?;
                    let matched = owner.is_none_or(|m| {
                        let quoted = stable_id(&m["parentId"]);
                        let plain =
                            !quoted && s(&m["rootId"]).is_empty() && s(&m["threadId"]).is_empty();
                        n(&m["createTimeMs"]) >= n(&t["lastMessageMs"])
                            && (quoted && m["parentId"] == *latest(&t)
                                || plain
                                    && single_direct
                                    && m["msgType"] == "text"
                                    && !s(&m["text"]).trim().is_empty()
                                    && t["ownerReview"].is_null())
                    });
                    if uncertain || matched {
                        extend(
                            &mut t,
                            json!({"status":if uncertain{"unknown"}else{"cancelled"},
                            "pendingCalls":[],"reason":if uncertain{safe_reason("unknown")}else if owner.is_some(){"本人已回复"}else{"已接管"}}),
                        );
                        inc(&mut t, "informationVersion", 1);
                    } else {
                        hold_for_owner(
                            &mut t,
                            "owner_speaking",
                            "这条消息还需要回复吗？",
                            self.now(),
                        );
                    }
                    self.save_context(&id, &json!([]))?;
                } else if t["status"] != "paused" || t["pauseSource"] == "takeover" {
                    inc(&mut t, "informationVersion", 1);
                    extend(
                        &mut t,
                        json!({"status":"paused","reason":"由你回复","pauseSource":"takeover"}),
                    )
                }
            } else if t["pauseSource"] == "takeover" {
                extend(
                    &mut t,
                    json!({"status":"queued","reason":null,"pendingCalls":[]}),
                );
                remove(&mut t, &["pauseSource"]);
                self.save_context(s(&t["taskId"]), &json!([]))?;
            } else {
                continue;
            }
            t["updatedAtMs"] = json!(self.now());
            self.save_task(&t)?;
        }
        Ok(())
    }
    pub(crate) fn agent_exclude_chat(&self, chat: &str) -> Result<()> {
        let account = self.agent_owner()?;
        self.focus_remove(&account, chat, false)?;
        let mut p = self.policy(&account, chat)?;
        if !p.is_null() && !yes(&p["revoked"]) {
            extend(
                &mut p,
                json!({"revoked":true,"enabled":false,"inherited":true}),
            );
            inc(&mut p, "version", 1);
            self.save_policy(&p)?
        }
        self.invalidate(&account, chat, None)?;
        for mut t in self.agent_tasks(&account, Some(chat))? {
            if final_state(&t) || one_of(&t["status"], &["unknown", "paused"]) {
                continue;
            }
            extend(
                &mut t,
                json!({"status":"paused","reason":"会话已排除。","updatedAtMs":self.now(),"pendingCalls":[]}),
            );
            self.save_task(&t)?;
            self.save_context(s(&t["taskId"]), &json!([]))?;
        }
        Ok(())
    }
    pub(super) fn invalidate(&self, account: &str, chat: &str, task: Option<&str>) -> Result<()> {
        self.invalidate_matching(account, chat, |a| task.is_none_or(|id| a["taskId"] == id))
    }
    fn invalidate_matching(
        &self,
        account: &str,
        chat: &str,
        matches: impl Fn(&V) -> bool,
    ) -> Result<()> {
        for mut a in self.approvals(account)? {
            if a["chatId"] == chat && one_of(&a["status"], &["pending", "approved"]) && matches(&a)
            {
                a["status"] = json!("expired");
                self.save_approval(&a, account)?;
            }
        }
        Ok(())
    }
}
