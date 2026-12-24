use super::*;

// Missing fields in a historic grant must not be read as explicit nulls.
pub(crate) fn continuous_inbox(g: &V) -> bool {
    g["scope"] == "global"
        && yes(&g["automatic"])
        && g.get("expiresAtMs") == Some(&V::Null)
        && g.get("maxWindowsPerChat") == Some(&V::Null)
}
pub(crate) fn read_deadline(g: &V) -> i64 {
    if continuous_inbox(g) {
        i64::MAX
    } else if integer(&g["expiresAtMs"], 0, i64::MAX) {
        n(&g["expiresAtMs"])
    } else {
        0
    }
}
pub(crate) fn has_read_window(g: &V, used: i64) -> bool {
    used >= 0
        && (continuous_inbox(g)
            || integer(&g["maxWindowsPerChat"], 1, i64::MAX) && used < n(&g["maxWindowsPerChat"]))
}
fn valid_range(p: &V, now: i64) -> bool {
    let ids = items(&p["chatIds"]);
    let custom = p["scope"] == "chat";
    (if custom {
        ids.len() == 1
    } else {
        p.get("scope").is_none() && (1..=50).contains(&ids.len())
    }) && ids.iter().all(|v| platform_id(v, "oc_"))
        && ids.iter().map(s).collect::<HashSet<_>>().len() == ids.len()
        && integer(&p["earliestReadSec"], 1, now / 1000 - 1)
        && integer(&p["expiresAtMs"], now + 1, now + 30 * 86_400_000)
        && integer(&p["maxWindowsPerChat"], 1, 1000)
        && integer(&p["maxMessagesPerWindow"], 1, 1000)
        && integer(&p["maxRequestsPerWindow"], 1, 100)
        && integer(&p["minIntervalMs"], 1000, 86_400_000)
}

impl Service {
    pub(super) fn global_read(&self) -> Result<V> {
        let raw:Option<String>=self.db.query_row("SELECT grant_json FROM grants WHERE account_key=? AND decision='allowed' AND json_extract(grant_json,'$.scope')='global' ORDER BY rowid DESC LIMIT 1",[self.active_key()?],|r|r.get(0)).optional()?;
        Ok(raw.as_deref().map(parse).transpose()?.unwrap_or(V::Null))
    }
    pub(crate) fn grants(&self) -> Result<Vec<V>> {
        let key = self.active_key()?;
        if key.is_empty() {
            return Ok(vec![]);
        }
        let mut grants = Vec::new();
        let mut q=self.db.prepare("SELECT grant_id,grant_json,decision FROM grants WHERE account_key=? ORDER BY rowid DESC")?;
        let mut rows = q.query([&key])?;
        let mut usage_statement=self.db.prepare("SELECT chat_id,windows_used,requests_used,last_started_ms FROM usage WHERE grant_id=? ORDER BY chat_id")?;
        let mut inherited: Option<Vec<V>> = None;
        while let Some(r) = rows.next()? {
            let id = r.get::<_, String>(0)?;
            let mut g = parse(&r.get::<_, String>(1)?)?;
            if g["grantId"] != id {
                return Err(safe_error("storage"));
            }
            let decision = r.get::<_, String>(2)?;
            let decision = if decision == "allowed" && read_deadline(&g) <= self.now() {
                "expired"
            } else {
                decision.as_str()
            };
            let mut usage=usage_statement.query_map([&id],|u|Ok(json!({
                "chatId":u.get::<_,String>(0)?,"windowsUsed":u.get::<_,i64>(1)?,
                "requestsUsed":u.get::<_,i64>(2)?,"lastStartedAtMs":u.get::<_,Option<i64>>(3)?
            })))?.collect::<rusqlite::Result<Vec<_>>>()?;
            if g["scope"] == "global" {
                if decision == "allowed" && inherited.is_none() {
                    inherited = Some(
                        self.chats()?
                            .into_iter()
                            .filter(|c| yes(&c["selected"]) && c["readMode"] == "inherit")
                            .map(|c| c["chatId"].clone())
                            .collect(),
                    );
                }
                let members = if decision == "allowed" {
                    inherited.as_deref().unwrap_or_default()
                } else {
                    &[]
                };
                let counters: HashMap<_, _> = usage
                    .into_iter()
                    .map(|u| (s(&u["chatId"]).to_owned(), u))
                    .collect();
                usage = members
                    .iter()
                    .map(|id| {
                        counters.get(s(id)).cloned().unwrap_or_else(||
                    json!({"chatId":id,"windowsUsed":0,"requestsUsed":0,"lastStartedAtMs":null}))
                    })
                    .collect();
                g["chatIds"] = json!(members);
            }
            g["accountAlias"] = json!(format!(
                "account-{}",
                key.get(..12).ok_or_else(|| safe_error("storage"))?
            ));
            g["decision"] = json!(decision);
            g["usage"] = V::Array(usage);
            grants.push(g);
        }
        Ok(grants)
    }
    pub(crate) fn collection_paused(&self) -> Result<bool> {
        let grant = self.global_read()?;
        Ok(yes(&grant["automatic"]) && yes(&grant["collectionPaused"]))
    }
    pub(super) fn pause_inbox(&mut self, p: &V) -> Result<()> {
        if !stable_id(&p["grantId"]) || !p["paused"].is_boolean() {
            return fail("validation", "收信开关无效。");
        }
        self.require_identity()?;
        let mut grant = self.global_read()?;
        if !yes(&grant["automatic"])
            || grant["grantId"] != p["grantId"]
            || read_deadline(&grant) <= self.now()
        {
            return fail("conflict", "收信授权已变化。");
        }
        let pause = yes(&p["paused"]);
        if !pause && (self.paused || self.sleeping) {
            return fail("permission", "请先恢复活动。");
        }
        grant["collectionPaused"] = json!(pause);
        self.inbox_atomic(|service| {
            service.replace_grant(&grant)?;
            if pause {
                service.disable_agent()?;
            }
            Ok(())
        })?;
        if pause {
            self.inbox_cancel();
            self.agent_stop();
        }
        self.changed()
    }
    fn replace_grant(&self, g: &V) -> Result<()> {
        if self.db.execute("UPDATE grants SET grant_json=? WHERE grant_id=? AND account_key=? AND decision='allowed'",params![g.to_string(),s(&g["grantId"]),self.active_key()?])?!=1 {
            return fail("conflict","收信授权已变化。");
        }
        Ok(())
    }
    fn insert_grant(&self, g: &V) -> Result<()> {
        self.db.execute(
            "INSERT INTO grants VALUES (?,?,?,'allowed')",
            params![s(&g["grantId"]), self.active_key()?, g.to_string()],
        )?;
        Ok(())
    }
    pub(super) fn start_inbox(&mut self, p: &V) -> Result<()> {
        self.require_identity()?;
        let drafts = yes(&p["drafts"]);
        if !yes(&p["confirm"])
            || !p["drafts"].is_boolean()
            || (if drafts {
                !fingerprint(&p["modelFingerprint"])
            } else {
                p.get("modelFingerprint") != Some(&V::Null)
            })
        {
            return fail("validation", "请核对收信和起草范围。");
        }
        if self.sleeping
            || feishu::READ_SCOPES
                .iter()
                .any(|scope| !self.has_scope(scope))
        {
            return fail("permission", "请先恢复连接并补全读取权限。");
        }
        if drafts
            && (!model_ready(&self.model) || self.model["fingerprint"] != p["modelFingerprint"])
        {
            return fail("permission", "模型未连接或已更换。");
        }
        let start = self.now();
        let mut previous = self.global_read()?;
        if let Some(extend) = p.get("extendGrantId") {
            if !stable_id(extend) || drafts {
                return fail("validation", "只能延长已有收信。");
            }
            if !yes(&previous["automatic"])
                || &previous["grantId"] != extend
                || !integer(&previous["expiresAtMs"], start + 1, i64::MAX)
            {
                return fail("conflict", "原收信已变更，请重新开启。");
            }
            previous["expiresAtMs"] = V::Null;
            previous["maxWindowsPerChat"] = V::Null;
            previous["revision"] = json!(self.revision()?);
            self.replace_grant(&previous)?;
            return self.changed();
        }
        if read_deadline(&previous) > start {
            return fail("conflict", "请先停止现有的全局读取。");
        }
        let id = self.id();
        let g = json!({"scope":"global","automatic":true,"grantId":id,"chatIds":[],"revision":self.revision()?,"approvedAtMs":start,"source":"user_settings",
            "earliestReadSec":start/1000,"expiresAtMs":null,"maxWindowsPerChat":null,"maxMessagesPerWindow":100,"maxRequestsPerWindow":4,"minIntervalMs":30000});
        let key = self.active_key()?;
        if drafts
            && !yes(&self.agent_get("enabled", json!(false))?)
            && self.policies(&key)?.iter().any(|v| {
                !yes(&v["inherited"])
                    && yes(&v["enabled"])
                    && !yes(&v["revoked"])
                    && n(&v["expiresAtMs"]) > start
            })
        {
            return fail("permission", "请先核对单独策略再启用代理。");
        }
        self.stop();
        self.inbox_atomic(|service| {
            if !previous.is_null() {
                service.db.execute(
                    "UPDATE grants SET decision='revoked' WHERE grant_id=? AND account_key=?",
                    params![s(&previous["grantId"]), key],
                )?;
            }
            service.insert_grant(&g)?;
            if !service.default_policy(&key)?.is_null() {
                service.save_default_policy(&key, &V::Null)?;
            }
            if drafts {
                service.agent_enable_inbox_drafts(&g)
            } else {
                service.agent_sync_read_policies(None, false)
            }
        })?;
        self.inbox.monitor = Monitor::new(&id);
        self.changed()?;
        self.agent_kick();
        Ok(())
    }
    pub(super) fn create_grant(&mut self, p: &V) -> Result<()> {
        self.require_identity()?;
        if !valid_range(p, self.now()) {
            return fail("validation", "请设置完整、有限的读取范围。");
        }
        let custom = p["scope"] == "chat";
        let ids = items(&p["chatIds"]);
        let chats = self.chats()?;
        for id in ids {
            let Some(chat) = chats.iter().find(|c| {
                &c["chatId"] == id
                    && yes(&c["selected"])
                    && yes(&c["selectable"])
                    && c["decision"] == "allowed"
            }) else {
                return fail("permission", "读取范围包含未支持或已排除的会话。");
            };
            if !custom {
                let perm = self.permission(s(id))?;
                if !yes(&perm["selected"])
                    || yes(&perm["paused"])
                    || perm["decision"] != "allowed"
                    || !yes(&perm["actions"]["read_context"])
                    || !perm["expiresAtMs"].is_null() && n(&perm["expiresAtMs"]) <= self.now()
                {
                    return fail("permission", "此会话未获当前有效的读取许可。");
                }
                if chat["readMode"] != "custom" {
                    return fail("permission", "请单独设置读取范围。");
                }
            }
        }
        let id = self.id();
        let g = merged(
            p.clone(),
            &json!({"grantId":id,"revision":self.revision()?,"approvedAtMs":self.now(),"source":"user_settings"}),
        );
        if custom {
            self.stop();
        }
        self.inbox_atomic(|service|{
            let only=custom.then(||s(&ids[0]));
            if let Some(only)=only {
                let prev=service.grants()?.into_iter().find(|x|x["scope"]=="chat"&&x["decision"]=="allowed"&&items(&x["chatIds"]).contains(&ids[0]));
                let chat=chats.iter().find(|c|c["chatId"]==only).ok_or_else(||safe_error("permission"))?;
                service.revoke_all(Some(only))?;
                let permission=json!({"chatId":only,"readMode":"custom","selected":true,"decision":"allowed","paused":chat["paused"],"marker":chat["marker"],
                    "actions":merged(chat["actions"].clone(),&json!({"read_context":true})),"expiresAtMs":null,"revision":service.revision()?,"source":"user_settings","approvedAtMs":service.now()});
                service.save_permission(only,&permission)?;
                service.insert_grant(&g)?;
                if let Some(old)=prev.filter(|x|read_deadline(x)>service.now()){
                    service.db.execute("INSERT INTO usage SELECT ?,chat_id,windows_used,requests_used,last_started_ms FROM usage WHERE grant_id=?",params![id,s(&old["grantId"])])?;
                }
            } else {service.insert_grant(&g)?;}
            for chat in ids {service.db.execute("INSERT OR IGNORE INTO usage(grant_id,chat_id) VALUES (?,?)",params![id,s(chat)])?;}
            service.agent_sync_read_policies(only,false)
        })?;
        self.changed()?;
        if custom {
            self.agent_kick();
        }
        Ok(())
    }

    pub(super) fn revoke_grant(&mut self, p: &V) -> Result<()> {
        if !stable_id(&p["grantId"]) {
            return fail("validation", "读取许可标识无效。");
        }
        self.require_identity()?;
        let id = s(&p["grantId"]);
        self.inbox_atomic(|service| {
            let global = service.global_read()?;
            if service.db.execute(
                "UPDATE grants SET decision='revoked' WHERE grant_id=? AND account_key=? AND decision='allowed'",
                params![id, service.active_key()?],
            )? != 1 {
                return fail("conflict", "收信授权已变化。");
            }
            if global["grantId"] == id && yes(&global["automatic"]) {
                service.disable_agent()?;
            }
            service.agent_remove_inbox_policy(id)?;
            service.agent_sync_read_policies(None, false)
        })?;
        self.stop();
        self.changed()?;
        self.agent_kick();
        Ok(())
    }

    pub(crate) fn revoke_all(&mut self, chat: Option<&str>) -> Result<()> {
        let key = self.active_key()?;
        if key.is_empty() {
            return Ok(());
        }
        if chat.is_none() && !self.default_policy(&key)?.is_null() {
            self.save_default_policy(&key, &V::Null)?;
            self.agent_sync_read_policies(None, false)?;
        }
        let rows = self
            .db
            .prepare(
                "SELECT grant_id,grant_json FROM grants WHERE account_key=? AND decision='allowed'",
            )?
            .query_map([&key], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for (id, raw) in rows {
            let mut grant = parse(&raw)?;
            if let Some(chat) = chat {
                let members = grant["chatIds"]
                    .as_array_mut()
                    .ok_or_else(|| safe_error("storage"))?;
                if !members.iter().any(|v| v == chat) {
                    continue;
                }
                if members.len() > 1 {
                    members.retain(|v| v != chat);
                    self.replace_grant(&grant)?;
                    continue;
                }
            }
            self.db.execute(
                "UPDATE grants SET decision='revoked' WHERE grant_id=? AND account_key=?",
                params![id, key],
            )?;
        }
        Ok(())
    }

    pub(super) fn grant_for(&self, id: &str, chat: &str) -> Result<V> {
        self.require_identity()?;
        if self.paused || self.sleeping || self.stopping || self.maintenance {
            return fail("permission", "读取已暂停。");
        }
        let raw=self.db.query_row("SELECT grant_json FROM grants WHERE grant_id=? AND account_key=? AND decision='allowed'",params![id,self.active_key()?],|r|r.get::<_,String>(0)).optional()?;
        let Some(raw) = raw else {
            return fail("permission", "读取许可已撤销或不属于当前账号。");
        };
        let g = parse(&raw)?;
        if yes(&g["automatic"]) && yes(&g["collectionPaused"]) {
            return fail("permission", "自动收集已暂停。");
        }
        let Some(c) = self.chats()?.into_iter().find(|c| {
            c["chatId"] == chat
                && yes(&c["selectable"])
                && yes(&c["selected"])
                && !yes(&c["paused"])
                && c["decision"] == "allowed"
                && yes(&c["actions"]["read_context"])
        }) else {
            return fail("permission", "此会话未获当前有效的读取许可。");
        };
        if g["grantId"] != id
            || read_deadline(&g) <= self.now()
            || (if g["scope"] == "global" {
                c["readMode"] != "inherit"
            } else {
                c["readMode"] != "custom" || !items(&g["chatIds"]).iter().any(|v| v == chat)
            })
        {
            return fail("permission", "读取许可已到期或不包含此会话。");
        }
        if !integer(&g["earliestReadSec"], 0, i64::MAX)
            || !integer(&g["maxMessagesPerWindow"], 1, 1000)
            || !integer(&g["maxRequestsPerWindow"], 1, 100)
            || !integer(&g["minIntervalMs"], 1000, 86_400_000)
            || yes(&g["automatic"]) && !integer(&g["approvedAtMs"], 0, i64::MAX)
        {
            return fail("permission", "读取许可记录不完整。");
        }
        if !self.has_message_scope(&c) {
            return fail("permission", "平台尚未授予此类型的消息读取能力。");
        }
        Ok(g)
    }

    pub(super) fn has_message_scope(&self, chat: &V) -> bool {
        self.has_scope("im:message")
            && match s(&chat["chatType"]) {
                "p2p" => self.has_scope("im:message.p2p_msg:get_as_user"),
                "group" => self.has_scope("im:message.group_msg:get_as_user"),
                _ => false,
            }
    }
}
