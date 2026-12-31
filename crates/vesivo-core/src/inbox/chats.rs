use super::*;

const ACTIONS: [&str; 4] = ["read_context", "search_documents", "reply", "create_tasks"];
pub(crate) fn supported(c: &V) -> bool {
    c["chatType"] == "group" && matches!(s(&c["chatMode"]), "group" | "topic")
        || c["chatType"] == "p2p"
            && c["chatMode"] == "p2p"
            && c["p2pTargetType"] == "user"
            && platform_id(&c["p2pTargetId"], "ou_")
}

fn chat_view(
    c: &V,
    permission: Option<&V>,
    active: bool,
    default_marker: bool,
    now: i64,
) -> Result<V> {
    let p = permission.unwrap_or(&V::Null);
    if !c.is_object() || permission.is_some() && !p.is_object() {
        return fail("storage", "本地会话或权限记录无效。");
    }
    let selectable = supported(c);
    let included =
        selectable && (permission.is_none() || yes(&p["selected"]) && p["decision"] == "allowed");
    let expired = !p["expiresAtMs"].is_null() && n(&p["expiresAtMs"]) <= now;
    let mode = p["readMode"].as_str().unwrap_or_else(|| {
        if permission.is_none() {
            "inherit"
        } else if yes(&p["actions"]["read_context"]) {
            "custom"
        } else {
            "off"
        }
    });
    let mut actions = json!({});
    for action in ACTIONS {
        actions[action] = json!(yes(&p["actions"][action]));
    }
    actions["read_context"] = json!(
        included
            && (mode == "inherit" && active || mode == "custom" && yes(&actions["read_context"]))
    );
    let name = s(&c["name"]).trim();
    let mut view = json!({"chatId":c["chatId"],"chatType":c["chatType"],"chatMode":c["chatMode"],
        "name":if name.is_empty(){"未命名会话"}else{name},"selectable":selectable,"selected":included,
        "paused":yes(&p["paused"]),"marker":p["marker"].as_bool().unwrap_or(default_marker),
        "actions":actions,"readMode":mode,"permissionRevision":n(&p["revision"]),
        "decision":if expired{"expired"}else if included{"allowed"}else if p["decision"]=="revoked"{"revoked"}else{"denied"},
        "expiresAtMs":p["expiresAtMs"]});
    if !selectable {
        view["unsupportedReason"] = json!("仅支持可核实的个人私聊、普通群和话题群。");
    }
    if c["chatType"] == "group" && matches!(s(&c["groupMessageType"]), "chat" | "thread") {
        view["groupMessageType"] = c["groupMessageType"].clone();
    }
    if c["chatType"] == "group" && c["muted"].is_boolean() {
        view["muted"] = c["muted"].clone();
    }
    if included {
        if n(&c["lastMessageAtMs"]) > 0 {
            view["lastMessageAtMs"] = c["lastMessageAtMs"].clone();
        }
        if c["activity"].is_object() {
            view["activity"] = c["activity"].clone();
        }
    }
    Ok(view)
}

impl Service {
    pub(super) fn mark_read(&self, p: &V) -> Result<()> {
        let id = s(&p["activityId"]);
        if !platform_id(&p["chatId"], "oc_") || uuid::Uuid::parse_str(id).is_err() {
            return fail("validation", "会话或来信标识无效。");
        }
        self.require_identity()?;
        // Only acknowledge the exact local activity the reader displayed.
        // Keep its preview, position and any pending reply intact.
        let key = self.active_key()?;
        let chat = s(&p["chatId"]);
        let changed = self.atomic(|| {
            let changed = self.db.execute(
                "UPDATE discovered SET chat_json=json_set(chat_json,'$.activity.unreadCount',0)
                 WHERE account_key=? AND chat_id=? AND json_extract(chat_json,'$.activity.id')=?
                 AND ((json_extract(chat_json,'$.activity.kind')='message' AND json_extract(chat_json,'$.activity.unreadCount')>0)
                   OR (json_extract(chat_json,'$.activity.kind')='discovered' AND json_type(chat_json,'$.activity.unreadCount') IS NULL))",
                params![key, chat, id],
            )?;
            if changed > 0 {
                self.clear_unread(&key, chat)?;
            }
            Ok(changed)
        })?;
        if changed > 0 {
            self.changed()?;
        }
        Ok(())
    }

    pub(super) fn pin_chat(&self, p: &V) -> Result<()> {
        self.require_identity()?;
        let id = s(&p["chatId"]);
        if !self.chats()?.iter().any(|chat| {
            chat["chatId"] == id && chat["chatType"] == "group" && self.chat_allowed(chat)
        }) {
            return fail("permission", "请先核对该群的会话设置。");
        }
        // A pin changes only the owner's local list. Keep the read permission,
        // activity (including its unread count), and agent settings untouched.
        let hours = n(&p["hours"]);
        let until = (hours > 0).then(|| self.now() + hours * 3_600_000);
        let changed = self.db.execute(
            "UPDATE discovered SET chat_json=CASE WHEN ?1 IS NULL
                THEN json_remove(chat_json,'$.pinnedUntilMs')
                ELSE json_set(chat_json,'$.pinnedUntilMs',?1) END
             WHERE account_key=?2 AND chat_id=?3 AND json_extract(chat_json,'$.chatId')=?3",
            params![until, self.active_key()?, id],
        )?;
        if changed != 1 {
            return fail("conflict", "群聊已变化，请刷新后再试。");
        }
        self.changed()
    }

    pub(crate) fn chats(&self) -> Result<Vec<V>> {
        self.chat_rows(false)
    }
    pub(crate) fn chat_rows(&self, owner_view: bool) -> Result<Vec<V>> {
        let key = self.active_key()?;
        if key.is_empty() {
            return Ok(vec![]);
        }
        let now = self.now();
        let global = read_deadline(&self.global_read()?) > now;
        let mut q=self.db.prepare("SELECT d.chat_json,p.permission_json FROM discovered d LEFT JOIN permissions p ON p.account_key=d.account_key AND p.chat_id=d.chat_id WHERE d.account_key=? ORDER BY d.chat_id")?;
        let mut rows = q.query([&key])?;
        let mut out = Vec::new();
        while let Some(row) = rows.next()? {
            let item = parse(&row.get::<_, String>(0)?)?;
            let permission = row
                .get::<_, Option<String>>(1)?
                .as_deref()
                .map(parse)
                .transpose()?;
            let mut view = chat_view(
                &item,
                permission.as_ref(),
                global,
                yes(&self.preferences["defaultMarker"]),
                now,
            )?;
            // Only the verified owner UI needs a change signal. Do not pass
            // raw open IDs, or couple identity to a name or preference edit.
            if owner_view && self.chat_allowed(&view) {
                if item["chatType"] == "group" && n(&item["pinnedUntilMs"]) > now {
                    view["pinnedUntilMs"] = item["pinnedUntilMs"].clone();
                }
                view["communicationBinding"] = json!(digest(&json!([
                    "communication-binding",
                    key,
                    item["chatId"],
                    item["chatType"],
                    item["p2pTargetId"]
                ])));
            }
            out.push(view);
        }
        Ok(out)
    }
    pub(super) fn permission(&self, chat: &str) -> Result<V> {
        let raw: Option<String> = self
            .db
            .query_row(
                "SELECT permission_json FROM permissions WHERE account_key=? AND chat_id=?",
                params![self.active_key()?, chat],
                |r| r.get(0),
            )
            .optional()?;
        Ok(raw.as_deref().map(parse).transpose()?.unwrap_or(V::Null))
    }
    pub(crate) fn contact_names(&self) -> Result<HashMap<String, String>> {
        let mut q=self.db.prepare("SELECT chat_json FROM discovered WHERE account_key=? AND json_extract(chat_json,'$.chatType')='p2p'")?;
        let mut rows = q.query([self.active_key()?])?;
        let mut names = HashMap::new();
        while let Some(r) = rows.next()? {
            let c = parse(&r.get::<_, String>(0)?)?;
            if supported(&c) && required(&c["name"]) {
                names.insert(
                    s(&c["p2pTargetId"]).to_owned(),
                    s(&c["name"]).trim().to_owned(),
                );
            }
        }
        Ok(names)
    }
    // Topic-mode groups have an entry point even before the first message.
    // In a regular chat a thread can be older than the loaded history page.
    // Use the partial thread index, stopping at the first readable match.
    pub(crate) fn topic_indicators(&self, chats: &mut [V], grants: &[V]) -> Result<()> {
        let now = self.now();
        let mut allowed = HashMap::new();
        for g in grants.iter().filter(|g| {
            g["decision"] == "allowed"
                && read_deadline(g) > now
                && integer(&g["earliestReadSec"], 0, i64::MAX)
                && (!yes(&g["automatic"]) || integer(&g["approvedAtMs"], 0, i64::MAX))
        }) {
            let mut since = n(&g["earliestReadSec"])
                .saturating_mul(1000)
                .max(retention::cutoff(now));
            if yes(&g["automatic"]) {
                since = since.max(n(&g["approvedAtMs"]).saturating_add(1));
            }
            for chat in items(&g["chatIds"]) {
                allowed
                    .entry((s(chat), g["scope"] == "global"))
                    .or_insert(since);
            }
        }
        if allowed.is_empty() {
            return Ok(());
        }
        let store = self.current_store()?;
        let mut q = store.db.prepare_cached(concat!(
            "WITH visible AS (",
            include_str!("data/visible.sql"),
            ") SELECT 1 FROM chats c JOIN visible v ON v.created >= c.history_start_sec*1000
               WHERE c.account_key=?1 AND c.chat_id=?2 AND c.chat_type='group' LIMIT 1"
        ))?;
        for c in chats.iter_mut().filter(|c| {
            c["chatType"] == "group"
                && !topic::required(c)
                && c["decision"] == "allowed"
                && yes(&c["selected"])
                && !yes(&c["paused"])
                && yes(&c["actions"]["read_context"])
                && self.has_message_scope(c)
        }) {
            let id = s(&c["chatId"]);
            if let Some(since) = allowed.get(&(id, c["readMode"] == "inherit"))
                && q.exists(params![store.key, id, since, now])?
            {
                c["hasTopics"] = json!(true);
            }
        }
        Ok(())
    }
    pub(crate) fn activity_previews(&self, chats: &mut [V]) -> Result<()> {
        if !self.verified_connection() || self.active_key()?.is_empty() {
            return Ok(());
        }
        let store = self.current_store()?;
        let time = |v: &V| {
            v["lastMessageAtMs"]
                .as_i64()
                .unwrap_or_else(|| n(&v["activity"]["atMs"]))
        };
        let mut active: Vec<_> = chats
            .iter_mut()
            .filter(|c| {
                !yes(&c["muted"])
                    && c["activity"].is_object()
                    && (n(&c["lastMessageAtMs"]) > 0 || c["activity"]["kind"] == "message")
            })
            .collect();
        active.sort_by_key(|v| std::cmp::Reverse((n(&v["activity"]["unreadCount"]) > 0, time(v))));
        if active.is_empty() {
            return Ok(());
        }
        let mut q=store.db.prepare("SELECT message_json FROM messages WHERE account_key=? AND chat_id=? AND baseline=0 AND json_extract(message_json,'$.createTimeMs')=? ORDER BY first_seen_ms DESC LIMIT 1")?;
        let names = self.contact_names()?;
        for c in active.into_iter().take(40) {
            let Some(raw) = q
                .query_row(params![store.key, s(&c["chatId"]), time(c)], |r| {
                    r.get::<_, String>(0)
                })
                .optional()?
            else {
                continue;
            };
            let m = parse(&raw)?;
            let text = if m["msgType"] == "image" {
                "[图片]"
            } else {
                m["text"].as_str().unwrap_or_else(|| s(&m["richText"]))
            };
            if yes(&m["bodyDeleted"])
                || yes(&m["deleted"])
                || text.is_empty()
                || m["msgType"] == "system"
            {
                continue;
            }
            let preview = display::resolve(text, &m, &store.owner, &names);
            c["activity"]["preview"] = json!(preview.chars().take(90).collect::<String>());
            if store.classify(&m)? != "peer" {
                c["activity"]["senderName"] = json!("我");
            } else if c["chatType"] == "group" {
                c["activity"]["messageId"] = m["messageId"].clone();
                c["activity"]["mentionedMe"] = json!(mentions_owner(&m, &store.owner));
                if yes(&m["mentionsAll"]) {
                    c["activity"]["mentionsAll"] = json!(true);
                }
                if let Some(name) = names.get(s(&m["sender"]["id"])) {
                    c["activity"]["senderName"] = json!(name);
                }
            }
        }
        Ok(())
    }

    // The mute lookup is optional. A failed request retains previously
    // observed mute flags, including for groups outside the current page.
    fn refresh_mute(&mut self, chat_list: &[V], include_older: bool) -> Result<V> {
        let mut ids: Vec<String> = Vec::new();
        for c in chat_list
            .iter()
            .filter(|c| c["chatType"] == "group" && supported(c))
        {
            let id = s(&c["chatId"]).to_owned();
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        if include_older && ids.len() < 100 {
            let mut q=self.db.prepare("SELECT chat_id FROM discovered WHERE account_key=? AND json_extract(chat_json,'$.chatMode') IN ('group','topic') ORDER BY chat_id")?;
            let cached = q
                .query_map([self.active_key()?], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let mut cursor = self.inbox.mute_cursor;
            for _ in 0..cached.len() {
                if ids.len() >= 100 {
                    break;
                }
                let id = &cached[cursor % cached.len()];
                cursor += 1;
                if !ids.contains(id) {
                    ids.push(id.clone());
                }
            }
            self.inbox.mute_cursor = if cached.is_empty() {
                0
            } else {
                cursor % cached.len()
            };
        }
        if ids.is_empty() || self.cancelled() {
            return Ok(V::Null);
        }
        if let Ok(r) = self.feishu("groupMuteStatus", &json!({"chatIds":ids}))
            && yes(&r["ok"])
            && r["identity"] == "user"
        {
            return Ok(r["data"].clone());
        }
        Ok(V::Null)
    }
    pub(super) fn discover(&mut self, p: &V) -> Result<V> {
        self.require_identity()?;
        let kind = s(&p["chatType"]);
        let recent = yes(&p["recent"]);
        let mixed = kind == "all" && recent;
        let first = s(&p["pageToken"]).is_empty();
        // The group search starts at the top of its own directory. Even its
        // first page can contain old groups outside the mixed recent page.
        let announce = first && !(recent && kind == "group");
        if p.get("recent").is_some() && !recent
            || !mixed && !matches!(kind, "group" | "p2p")
            || p.get("pageToken")
                .is_some_and(|t| !t.is_string() || s(t).encode_utf16().count() > 8192)
        {
            return fail("validation", "会话分页参数无效。");
        }
        let epoch = self.epoch;
        let key = self.active_key()?;
        let current = |state: &Self| -> Result<()> {
            if state.cancelled() || epoch != state.epoch || state.active_key()? != key {
                return fail("process", "发现已取消。");
            }
            Ok(())
        };
        current(self)?;
        self.assert_current_binding()?;
        current(self)?;
        if !self.has_scope("im:chat:read") {
            return fail("permission", "平台尚未授予会话发现能力。");
        }
        let mut args = json!({"chatType":kind,"pageSize":if recent&&!mixed {30}else{50}});
        if recent {
            args["recent"] = json!(true);
        }
        if !first {
            args["pageToken"] = p["pageToken"].clone();
        }
        let r = self.feishu("listChats", &args)?;
        current(self)?;
        if !yes(&r["ok"]) || r["identity"] != "user" {
            return Err(safe_error(
                r["kind"]
                    .as_str()
                    .filter(|k| *k != "success")
                    .unwrap_or("protocol"),
            ));
        }
        let page = &r["data"];
        let token = &page["nextPageToken"];
        if !page["items"].is_array()
            || !page["hasMore"].is_boolean()
            || yes(&page["hasMore"])
                && (s(token).is_empty() || token == &p["pageToken"] || s(token).len() > 4096)
        {
            return fail("protocol", "会话分页结果无效。");
        }
        let records = items(&page["items"]);
        if records.iter().any(|chat| {
            !platform_id(&chat["chatId"], "oc_")
                || !matches!(s(&chat["chatType"]), "p2p" | "group")
                || !mixed && chat["chatType"] != kind
                || !chat["chatMode"].is_string()
        }) {
            return fail("protocol", "会话类型无法核对。");
        }
        let muted = self.refresh_mute(records, mixed && first)?;
        current(self)?;
        // Don't rewrite an identical directory. A changed row, mute flag or
        // inherited policy makes this discovery a real revision boundary.
        let before = self.db.total_changes();
        self.inbox_atomic(|service|{
            let mut baseline=HashSet::new();
            let types=if mixed{vec!["p2p","group"]}else{vec![kind]};
            // A quiet first mixed page establishes both baselines even when
            // the first page contains only one kind of conversation.
            for ty in types {
                let k=format!("chatBaseline:{key}:{ty}");
                let known = yes(&service.get(&k,json!(false))?);
                if known || service.db.prepare("SELECT 1 FROM discovered WHERE account_key=? AND json_extract(chat_json,'$.chatType')=? LIMIT 1")?.exists(params![key,ty])? {
                    baseline.insert(ty);
                }
                if first && !known {service.set(&k,&json!(true))?;}
            }
            for chat in records {
                let id=s(&chat["chatId"]);
                let old=service.db.query_row("SELECT chat_json FROM discovered WHERE account_key=? AND chat_id=?",params![key,id],|r|r.get::<_,String>(0)).optional()?;
                let mut record=chat.clone();
                let map=record.as_object_mut().ok_or_else(||safe_error("protocol"))?;
                for key in ["activity","lastMessageAtMs","muted","pinnedUntilMs"] {map.remove(key);}
                if let Some(old)=old {
                    let prev=parse(&old)?;
                    if chat["chatType"]=="group" && prev["chatType"]=="group"
                        && chat["chatMode"]==prev["chatMode"] && supported(chat)
                        && n(&prev["pinnedUntilMs"])>service.now() {
                        record["pinnedUntilMs"]=prev["pinnedUntilMs"].clone();
                    }
                    // The list endpoint may only supply chat_mode. Keep a
                    // previously checked message mode until details refresh.
                    if chat["chatMode"]=="group" && prev["chatMode"]=="group" && chat["groupMessageType"].is_null()
                        && prev["messageModeCheckedAtMs"].is_i64() {
                        for key in ["groupMessageType","messageModeCheckedAtMs"] {
                            if let Some(value)=prev.get(key){record[key]=value.clone();}
                        }
                    }
                    for key in ["activity","lastMessageAtMs","muted"] {
                        if key=="muted" && chat["chatType"]!="group" {continue;}
                        if let Some(value)=prev.get(key){record[key]=value.clone();}
                    }
                    if record == prev {continue;}
                    if prev["chatType"]!=record["chatType"] || prev["p2pTargetId"]!=record["p2pTargetId"]
                        || prev["p2pTargetType"]!=record["p2pTargetType"] {
                        service.invalidate_communication(&key,id)?;
                    }
                } else if announce && baseline.contains(s(&chat["chatType"])) && supported(chat) {
                    record["activity"]=json!({"kind":"discovered","id":service.id(),"atMs":service.now()});
                }
                service.db.execute("INSERT INTO discovered VALUES (?,?,?) ON CONFLICT(account_key,chat_id) DO UPDATE SET chat_json=excluded.chat_json",params![key,id,record.to_string()])?;
            }
            if let Some(map)=muted.as_object(){
                for (id,value) in map.iter().filter(|(_,v)|v.is_boolean()) {
                    service.db.execute("UPDATE discovered SET chat_json=json_set(chat_json,'$.muted',json(?1)) WHERE account_key=?2 AND chat_id=?3 AND json_extract(chat_json,'$.chatMode') IN ('group','topic') AND json_type(chat_json,'$.muted') IS NOT ?1",params![value.to_string(),key,id])?;
                }
            }
            if !service.default_policy(&key)?.is_null(){service.agent_sync_read_policies(None,false)?;}
            current(service)
        })?;
        if self.db.total_changes() == before {
            self.publish_read_progress(Self::changed)?;
        } else {
            self.changed()?;
        }
        let snapshot = self.snapshot()?;
        let index: HashMap<_, _> = items(&snapshot["chats"])
            .iter()
            .map(|v| (s(&v["chatId"]), v))
            .collect();
        let mut seen = HashSet::new();
        let ordered: Vec<_> = records
            .iter()
            .map(|c| s(&c["chatId"]))
            .filter(|id| seen.insert(*id))
            .filter_map(|id| index.get(id))
            .collect();
        Ok(
            json!({"snapshot":snapshot,"page":{"items":ordered,"hasMore":page["hasMore"],"nextPageToken":token}}),
        )
    }

    pub(super) fn save_permission(&self, id: &str, v: &V) -> Result<()> {
        self.db.execute("INSERT INTO permissions VALUES (?,?,?) ON CONFLICT(account_key,chat_id) DO UPDATE SET permission_json=excluded.permission_json",params![self.active_key()?,id,v.to_string()])?;
        Ok(())
    }
    pub(super) fn update_chat(&mut self, p: &V) -> Result<()> {
        self.require_identity()?;
        let id = s(&p["chatId"]);
        let error = || Error::new("validation", "会话许可设置无效。");
        if !platform_id(&p["chatId"], "oc_")
            || ["selected", "paused", "marker"]
                .iter()
                .any(|k| !p[*k].is_boolean())
            || !p["actions"].as_object().is_some_and(|obj| {
                obj.iter()
                    .all(|(k, v)| ACTIONS.contains(&k.as_str()) && v.is_boolean())
            })
            || !matches!(s(&p["decision"]), "allowed" | "denied" | "revoked")
            || !p
                .get("expiresAtMs")
                .is_some_and(|v| v.is_null() || integer(v, 1, i64::MAX))
        {
            return Err(error());
        }
        let key = self.active_key()?;
        let raw = self
            .db
            .query_row(
                "SELECT chat_json FROM discovered WHERE account_key=? AND chat_id=?",
                params![key, id],
                |r| r.get::<_, String>(0),
            )
            .optional()?;
        if !raw
            .as_deref()
            .map(parse)
            .transpose()?
            .as_ref()
            .is_some_and(supported)
        {
            return fail("permission", "不能选择未发现、未知类型或未支持的会话。");
        }
        let previous = self.permission(id)?;
        if !p["expiresAtMs"].is_null()
            && n(&p["expiresAtMs"]) <= self.now()
            && (previous["expiresAtMs"] != p["expiresAtMs"]
                || !previous["selected"].is_boolean()
                || !previous["paused"].is_boolean()
                || !previous["actions"].is_object()
                || p["decision"] == "allowed"
                || yes(&p["selected"]) && !yes(&previous["selected"])
                || yes(&previous["paused"]) && !yes(&p["paused"])
                || ACTIONS
                    .iter()
                    .any(|a| yes(&p["actions"][*a]) && !yes(&previous["actions"][*a])))
        {
            return Err(error());
        }
        if p.get("readMode")
            .is_some_and(|v| !matches!(s(v), "inherit" | "off"))
        {
            return fail("validation", "读取设置无效。");
        }
        let excluded = !yes(&p["selected"]) || p["decision"] != "allowed";
        if p.get("processing")
            .is_some_and(|v| excluded || !matches!(s(v), "inherit" | "off"))
        {
            return fail("validation", "处理设置无效。");
        }
        let mode = if excluded {
            "inherit"
        } else {
            p["readMode"].as_str().unwrap_or_else(|| {
                if yes(&p["actions"]["read_context"]) {
                    "custom"
                } else if previous["selected"] == false {
                    "inherit"
                } else {
                    "off"
                }
            })
        };
        self.stop();
        let mut permission = p.clone();
        permission
            .as_object_mut()
            .ok_or_else(error)?
            .remove("processing");
        permission["readMode"] = json!(mode);
        for action in ACTIONS {
            permission["actions"][action] = json!(
                !excluded
                    && yes(&p["actions"][action])
                    && (action != "read_context" || mode == "custom")
            );
        }
        permission["revision"] = json!(self.revision()?);
        permission["source"] = json!("user_settings");
        permission["approvedAtMs"] = json!(self.now());
        self.inbox_atomic(|service|{
            service.save_permission(id,&permission)?;
            if !yes(&permission["actions"]["read_context"]){service.revoke_all(Some(id))?;}
            if excluded {
                service.clear_unread(&key,id)?;
                service.db.execute("UPDATE discovered SET chat_json=json_remove(chat_json,'$.activity','$.lastMessageAtMs','$.pinnedUntilMs') WHERE account_key=? AND chat_id=?",params![key,id])?;
                service.agent_exclude_chat(id)?;
            } else {
                service.agent_apply_chat_rules(id,p["processing"].as_str())?;
            }
            Ok(())
        })?;
        self.changed()?;
        self.agent_kick();
        Ok(())
    }
}
