use super::*;
use std::collections::HashSet;

fn has_reply_plan(task: &V) -> bool {
    is_reply_task(task)
        || items(&task["pendingCalls"])
            .iter()
            .any(|call| reply_action(s(&call["name"])))
}

fn reply_time(t: &V) -> i64 {
    let source = t["lastMessageMs"].as_i64().unwrap_or(n(&t["createdAtMs"]));
    // An explicit redraft or newly requested watch draft may target an
    // earlier message. The later owner action takes priority on replay.
    source
        .max(n(&t["renewedAtMs"]))
        .max(n(&t["focusDraft"]["at"]))
}

fn active_plan(t: &V) -> bool {
    has_reply_plan(t)
        && (!final_state(t) || is_reply_task(t) && t["status"] == "failed")
        && t["status"] != "unknown"
        && !yes(&t["localOnly"])
        && !yes(&t["bodyDeleted"])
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
    // Persist the stop together with the operation that requested it. Pending
    // drafts remain visible, but previous approvals must not dispatch on resume.
    pub(crate) fn disable_agent(&self) -> Result<()> {
        self.db.execute(
            "UPDATE agent_approvals SET approval_json=json_set(approval_json,'$.status','expired')
             WHERE account_key=? AND json_extract(approval_json,'$.status')='approved'",
            [self.active_key()?],
        )?;
        self.aset("enabled", &json!(false))
    }
    pub(crate) fn agent_enable_inbox_drafts(&self, g: &V) -> Result<()> {
        allow(!yes(&g["collectionPaused"]), "请先恢复自动收集。")?;
        self.set_policy(&json!({"enabled":true,"expiresAtMs":g["expiresAtMs"],"readGrantId":g["grantId"],"modelConsent":true,"actions":["reply"],"documentIds":[],"documentSources":{},"disclosureDocumentIds":[],"calendarId":null,"attendeeIds":[]}),true)?;
        self.aset("enabled", &json!(true))
    }
    pub(crate) fn agent_remove_inbox_policy(&self, grant: &str) -> Result<()> {
        let account = self.active_key()?;
        if self.default_policy(&account)?["readGrantId"] == grant {
            self.save_default_policy(&account, &V::Null)?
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
            self.save_default_policy(&account, &value)?;
            self.agent_sync_read_policies(None, false)
        } else {
            extend(
                &mut value,
                json!({"followRead":!g["scope"].is_null(),"chatRevision":n(&chat["permissionRevision"]),"takenOver":yes(&old["takenOver"]),"autoUntil":old["autoUntil"],
                "usage":old.get("usage").cloned().unwrap_or_else(zero_usage),"reservedTokens":n(&old["reservedTokens"])}),
            );
            extend(&mut value, selected(&old, &["topicQuietUntil"]));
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
            self.save_default_policy(&account, &global)?;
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
            extend(&mut next, selected(old, &["topicQuietUntil"]));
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
        self.delegation_policy_changed(account, chat)?;
        for mut t in self.agent_tasks(account, Some(chat))? {
            if delegation::managed(&t)
                || final_state(&t)
                || t["status"] == "unknown"
                || yes(&t["bodyDeleted"])
                || yes(&t["localOnly"])
            {
                continue;
            }
            if human_handling::active(&t) {
                self.return_to_human(&mut t, false)?;
                continue;
            }
            extend(
                &mut t,
                json!({"pendingCalls":[],"documentEvidence":{},"updatedAtMs":self.now()}),
            );
            inc(&mut t, "informationVersion", 1);
            if t["rewrite"].is_object() {
                hold_for_owner(&mut t, "scope", "会话策略已更新，请重新核对。", self.now());
            } else if !t["ownerReview"].is_null() || t["question"].is_string() {
                // Replacing a grant must not revive a discarded suggestion.
                t["status"] = json!("waiting_owner");
            } else if !t["focusDraft"].is_null() {
                hold_for_owner(&mut t, "scope", "会话策略已更新，请重新核对。", self.now());
            } else if t["status"] != "paused" {
                if yes(&p["revoked"])
                    || !yes(&p["enabled"])
                    || yes(&p["readBlocked"])
                    || topic::taken_over(p, &t) && is_reply_task(&t)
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
        if taken {
            self.delegation_takeover(p, owner)?;
        }
        let timed = owner.is_some()
            && contains(&p["actions"], "reply")
            && (!yes(&p["takenOver"]) || !p["autoUntil"].is_null());
        let mut tasks = self.agent_tasks(s(&p["accountKey"]), Some(s(&p["chatId"])))?;
        let cutoff = owner.map(|m| n(&m["createTimeMs"]));
        if let Some(m) = owner {
            tasks.retain(|t| topic::same(t, m));
            if let Some(thread) = topic::id(m) {
                if timed {
                    let now = self.now();
                    if let Some(map) = p["topicQuietUntil"].as_object_mut() {
                        map.retain(|_, until| n(until) > now);
                    }
                    let until =
                        n(&p["topicQuietUntil"][thread]).max(n(&m["createTimeMs"]) + 30 * 60_000);
                    if until > now {
                        p["topicQuietUntil"][thread] = json!(until);
                    }
                    self.save_policy(p)?;
                }
                self.change_reply_plans(p, tasks, taken, cutoff)?;
                return Ok(());
            }
        }
        p["autoUntil"] = if timed {
            json!(
                n(&p["autoUntil"]).max(n(&owner.unwrap_or(&V::Null)["createTimeMs"]) + 30 * 60000)
            )
        } else {
            V::Null
        };
        let follow_up = timed
            && tasks.iter().any(|t| {
                is_reply_task(t) && active_plan(t) && reply_time(t) > cutoff.unwrap_or_default()
            });
        p["takenOver"] = json!(taken && !follow_up);
        // Handoff changes reply ownership, not read/model consent. Keep the
        // policy version bound to in-flight watches, learning and other work.
        // Retire affected plans and their approvals individually below.
        self.save_policy(p)?;
        self.change_reply_plans(p, tasks, taken, cutoff)?;
        Ok(())
    }

    // The caller commits the event, plans, approvals and contexts together.
    fn change_reply_plans(
        &self,
        p: &V,
        tasks: Vec<V>,
        taken: bool,
        cutoff: Option<i64>,
    ) -> Result<bool> {
        let account = s(&p["accountKey"]);
        let chat = s(&p["chatId"]);
        let mut changed = false;
        if taken {
            let plans: HashSet<_> = tasks
                .iter()
                .filter(|t| {
                    has_reply_plan(t)
                        && cutoff.is_none_or(|at| active_plan(t) && reply_time(t) <= at)
                })
                .map(|t| s(&t["taskId"]))
                .collect();
            if !plans.is_empty() || cutoff.is_none() {
                self.invalidate_matching(account, chat, |a| {
                    (cutoff.is_none() && reply_action(s(&a["toolName"])))
                        || plans.contains(s(&a["taskId"]))
                })?;
            }
        }
        for mut t in tasks {
            if delegation::managed(&t) {
                continue;
            }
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
                if let Some(at) = cutoff
                    && reply_time(&t) > at
                {
                    // A delayed owner event may land after a newer incoming
                    // turn. Keep that turn and any review already in progress.
                    if is_inbox(&t)
                        && !t["autoRuleId"].is_null()
                        && reply_time(&t) < at + 30 * 60_000
                    {
                        remove(&mut t, &["autoRuleId"]);
                        t["reviewFollowUp"] = json!(true);
                        self.save_task(&t)?;
                        changed = true;
                    }
                    continue;
                }
                let id = s(&t["taskId"]).to_owned();
                remove(&mut t, &["autoRuleId"]);
                if human_handling::active(&t) {
                    // Speaking can supersede the unsent text, but says
                    // nothing about completion of the separate real work.
                    if !human_handling::held(&t) || t["rewrite"].is_object() {
                        self.return_to_human(&mut t, false)?;
                        changed = true;
                    }
                    continue;
                }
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
                } else if cutoff.is_some() || !t["focusDraft"].is_null() || yes(&p["draftOnly"]) {
                    let uncertain = self.uncertain(&id)?;
                    if let Some(at) = cutoff
                        && !t["focusDraft"].is_null()
                    {
                        t["ownerSpokeAtMs"] = json!(at);
                    }
                    remove(
                        &mut t,
                        &[
                            "question",
                            "questionKind",
                            "suggestions",
                            "noReplyOption",
                            "ownerReview",
                            "ownerNote",
                            "openQuestion",
                            "ownerQuestion",
                            "priorOwnerAnswers",
                            "rewrite",
                            "pauseSource",
                            "renewedAtMs",
                            "reviewFollowUp",
                        ],
                    );
                    extend(
                        &mut t,
                        json!({
                            "status":if uncertain {"unknown"} else {"cancelled"},
                            "reason":if uncertain {safe_reason("unknown")}
                                else if cutoff.is_some() {"你已发言，已取消本轮回复"} else {"已接管"},
                            "pendingCalls":[],"documentEvidence":{},"contextMessageIds":[]
                        }),
                    );
                    inc(&mut t, "informationVersion", 1);
                    self.save_context(&id, &json!([]))?;
                } else if t["status"] != "paused" || t["pauseSource"] == "takeover" {
                    if t["rewrite"].is_object() {
                        remove(&mut t, &["rewrite"]);
                        self.save_context(&id, &json!([]))?;
                    }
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
            changed = true;
        }
        Ok(changed)
    }

    // v1.2.12 saved a message's thread but did not copy it to the reply.
    // A regular group message can also acquire a thread after first delivery.
    // Resolve the target before matching owner speech, without transferring
    // a pending approval or an automatic send to a different destination.
    pub(super) fn restore_reply_topics(&self, tasks: &mut [V], messages: &[V]) -> Result<bool> {
        if tasks.is_empty() {
            return Ok(false);
        }
        let threads: HashMap<_, _> = messages
            .iter()
            .filter(|m| topic::valid(&m["threadId"]) && yes(&m["eligibleForReply"]))
            .map(|m| (s(&m["messageId"]), m))
            .collect();
        let mut changed = false;
        for t in tasks {
            if !active_plan(t) || !is_reply_task(t) || !t["threadId"].is_null() {
                continue;
            }
            let Some(anchor) = threads.get(s(latest(t))) else {
                continue;
            };
            if t["chatId"] != anchor["chatId"] || self.uncertain(s(&t["taskId"]))? {
                continue;
            }
            self.agent_tx(|| {
                t["threadId"] = anchor["threadId"].clone();
                self.invalidate(s(&t["accountKey"]), s(&t["chatId"]), Some(s(&t["taskId"])))?;
                if !items(&t["pendingCalls"]).is_empty() || t["rewrite"].is_object() {
                    hold_for_owner(
                        t,
                        "scope",
                        "原消息已归入话题，请核对后重新起草。",
                        self.now(),
                    );
                } else {
                    remove(t, &["autoRuleId"]);
                    inc(t, "informationVersion", 1);
                }
                t["contextMessageIds"] = json!([]);
                self.save_context(s(&t["taskId"]), &json!([]))?;
                self.save_task(t)
            })?;
            changed = true;
        }
        Ok(changed)
    }

    // Legacy rows can describe either an older unanswered question or a
    // later follow-up. Only actual, locally available owner evidence counts.
    // Do not replay ingestion, change handoff state or contact the model.
    pub(super) fn reconcile_owner_replies(&self, only: Option<&str>) -> Result<()> {
        let account = self.active_key()?;
        let owner = self.binding()?["userOpenId"].clone();
        let mut chats = HashMap::<String, Vec<V>>::new();
        for t in self.agent_tasks(&account, only)? {
            if active_plan(&t) {
                chats.entry(s(&t["chatId"]).to_owned()).or_default().push(t);
            }
        }
        let mut changed = false;
        for (chat, mut tasks) in chats {
            let messages = self.list_messages(&chat, None)?;
            changed |= self.restore_reply_topics(&mut tasks, &messages)?;
            let echoes = self.possible_reply_echoes(&account, &chat, messages.iter())?;
            let mut spoken = HashMap::<Option<&str>, i64>::new();
            for m in messages
                .iter()
                .filter(|m| owner_spoke(m, &owner, &echoes, self.now()))
            {
                let at = spoken.entry(topic::id(m)).or_default();
                *at = (*at).max(n(&m["createTimeMs"]));
            }
            let mut affected = HashMap::<i64, Vec<V>>::new();
            for t in tasks {
                if let Some(&at) = spoken.get(&topic::id(&t))
                    && reply_time(&t) <= at
                {
                    affected.entry(at).or_default().push(t);
                }
            }
            if !affected.is_empty() {
                let p = self.policy(&account, &chat)?;
                if p["chatId"] == chat && p["accountKey"] == account {
                    changed |= self.agent_tx(|| {
                        let mut changed = false;
                        for (at, tasks) in affected {
                            changed |= self.change_reply_plans(&p, tasks, true, Some(at))?;
                        }
                        Ok(changed)
                    })?;
                }
            }
        }
        if changed {
            self.changed()?;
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
        self.delegation_policy_changed(&account, chat)?;
        for mut t in self.agent_tasks(&account, Some(chat))? {
            if delegation::managed(&t)
                || final_state(&t)
                || t["status"] == "unknown"
                || t["status"] == "paused" && !t["rewrite"].is_object()
            {
                continue;
            }
            if t["rewrite"].is_object() {
                remove(&mut t, &["rewrite", "pauseSource"]);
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
                remove(&mut a, &["previousDraft", "rewriteFailed"]);
                self.save_approval(&a, account)?;
            }
        }
        Ok(())
    }
}
