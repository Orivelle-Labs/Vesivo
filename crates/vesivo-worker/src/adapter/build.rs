use super::*;
impl Plan {
    pub(super) fn simple(args: &[&str]) -> Self {
        Self {
            args: args.iter().map(|x| x.to_string()).collect(),
            input: Zeroizing::new(Vec::new()),
            timeout: Duration::from_secs(30),
            cap: 1024 * 1024,
            write: false,
            dry: false,
        }
    }
    pub(super) fn api(method: &str, path: &str, params: V, body: V, write: bool) -> Self {
        let mut plan = Self::simple(&["api", method, path, "--as", "user", "--format", "json"]);
        if params.is_object() {
            plan.args.extend(["--params".into(), params.to_string()]);
        }
        if body.is_object() {
            plan.args.extend(["--data".into(), "-".into()]);
            plan.input = Zeroizing::new(serde_json::to_vec(&body).unwrap());
        }
        plan.write = write;
        plan.timeout = Duration::from_secs(20);
        plan.cap = if path.starts_with("/open-apis/im/") || path.starts_with("/open-apis/authen/") {
            8 * 1024 * 1024
        } else {
            256 * 1024
        };
        plan
    }
}
fn allowed(scope: &str) -> bool {
    matches!(
        scope,
        "im:chat:read"
            | "search:message"
            | "im:message"
            | "im:message.p2p_msg:get_as_user"
            | "im:message.group_msg:get_as_user"
            | "im:message.reactions:read"
            | "im:message.reactions:write_only"
            | "docx:document:readonly"
            | "docs:doc:readonly"
            | "sheets:spreadsheet:readonly"
            | "bitable:app:readonly"
            | "wiki:node:read"
            | "drive:file:download"
            | "slides:presentation:read"
            | "slides:presentation:screenshot"
            | "docs:document.media:download"
            | "docs:permission.member:auth"
            | "im:message.send_as_user"
            | "calendar:calendar.free_busy:read"
            | "calendar:calendar:read"
            | "calendar:calendar.event:create"
            | "calendar:calendar.event:read"
            | "calendar:calendar.event:update"
            | "calendar:calendar:readonly"
            | "calendar:calendar"
            | "offline_access"
    )
}
fn calendar(value: &V) -> Option<String> {
    let t = s(value);
    (!t.is_empty()
        && t.len() <= 256
        && t != "primary"
        && t != "."
        && t != ".."
        && t.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.@-".contains(&b)))
    .then(|| format!("/open-apis/calendar/v4/calendars/{}", t.replace('@', "%40")))
}
pub(super) fn page(params: &mut V, p: &V, max: u64) -> Option<()> {
    let size = p.get("pageSize").map_or(Some(50), uint)?;
    if !(1..=max).contains(&size) {
        return None;
    }
    params["page_size"] = json!(size);
    if let Some(token) = p.get("pageToken").filter(|v| !v.is_null()) {
        let raw = token.as_str()?;
        if raw.encode_utf16().count() > 8192 {
            return None;
        }
        if !raw.is_empty() {
            params["page_token"] = token.clone();
        }
    }
    Some(())
}

pub(super) fn reaction_token(value: &V) -> Option<&str> {
    let raw = value.as_str()?;
    ((1..=4096).contains(&raw.len()) && raw.bytes().all(|b| b.is_ascii_graphic())).then_some(raw)
}

pub(super) fn reaction_request(p: &V) -> (String, V) {
    (
        format!("/open-apis/im/v1/messages/{}/reactions", s(&p["messageId"])),
        json!({"reaction_type":{"emoji_type":p["emojiType"]}}),
    )
}

fn zone(value: &V) -> bool {
    let t = s(value);
    t.len() <= 80 && vesivo_core::valid_timezone(t)
}

pub(super) fn plan(name: &str, p: &V) -> Option<Plan> {
    let none = V::Null;
    if !p.is_object() {
        return None;
    }
    let user = json!({"user_id_type":"open_id"});
    Some(match name {
        "configInit" => {
            let (key, secret) = (s(&p["appId"]), s(&p["appSecret"]));
            let suffix = key.strip_prefix("cli_")?;
            if !(1..=120).contains(&suffix.len())
                || !suffix.bytes().all(|b| b.is_ascii_alphanumeric())
                || secret.is_empty()
                || secret.encode_utf16().count() > 4096
                || secret.contains(['\r', '\n', '\0'])
            {
                return None;
            }
            let mut plan = Plan::simple(&[
                "config",
                "init",
                "--app-id",
                key,
                "--app-secret-stdin",
                "--brand",
                "feishu",
                "--name",
                "vesivo",
            ]);
            plan.input.extend_from_slice(secret.as_bytes());
            plan.input.push(b'\n');
            plan
        }
        "requireDpop" => Plan::simple(&["config", "set", "dpop", "required"]),
        "preferDpop" => Plan::simple(&["config", "set", "dpop", "preferred"]),
        "beginLogin" => {
            let scopes = p["scopes"].as_array()?;
            if scopes.is_empty() || scopes.iter().any(|v| !allowed(s(v))) {
                return None;
            }
            let mut seen = HashSet::new();
            let req = scopes
                .iter()
                .map(s)
                .filter(|x| seen.insert(*x))
                .collect::<Vec<_>>()
                .join(" ");
            Plan::simple(&["auth", "login", "--no-wait", "--json", "--scope", &req])
        }
        "completeLogin" => {
            let code = s(&p["deviceCode"]);
            if code.is_empty()
                || code.len() >= 8192
                || code.starts_with(['-', '@'])
                || code.chars().any(char::is_control)
            {
                return None;
            }
            let mut plan = Plan::simple(&["auth", "login", "--device-code", code, "--json"]);
            plan.timeout = Duration::from_secs(660);
            plan
        }
        "authStatus" => {
            let mut plan = Plan::simple(&["auth", "status", "--json"]);
            plan.timeout = Duration::from_secs(20);
            plan.cap = 8 * 1024 * 1024;
            plan
        }
        "userInfo" => Plan::api(
            "GET",
            "/open-apis/authen/v1/user_info",
            none,
            V::Null,
            false,
        ),
        "listChats" => {
            let recent = p["recent"] == true;
            let types = match s(&p["chatType"]) {
                "all" if recent => "p2p,group",
                x @ ("p2p" | "group") => x,
                _ => return None,
            };
            let mut query = json!({"types":types,"sort_type":if recent{"ByActiveTimeDesc"}else{"ByCreateTimeAsc"},"user_id_type":"open_id"});
            page(&mut query, p, 100)?;
            Plan::api("GET", "/open-apis/im/v1/chats", query, none, false)
        }
        "groupMessageType" => {
            if p.as_object()?.len() != 1 || !id(&p["chatId"], "oc_") || s(&p["chatId"]).len() > 160
            {
                return None;
            }
            let mut plan = Plan::api(
                "GET",
                &format!("/open-apis/im/v1/chats/{}", s(&p["chatId"])),
                none,
                V::Null,
                false,
            );
            plan.timeout = Duration::from_secs(5);
            plan.cap = 256 * 1024;
            plan
        }
        "groupMuteStatus" => {
            let ids = p["chatIds"].as_array()?;
            if ids.len() > 100 || ids.iter().any(|x| !id(x, "oc_")) {
                return None;
            }
            let mut seen = HashSet::new();
            let unique: Vec<_> = ids.iter().map(s).filter(|x| seen.insert(*x)).collect();
            Plan::api(
                "POST",
                "/open-apis/im/v1/chat_user_setting/batch_get_mute_status",
                none,
                json!({"chat_ids":unique}),
                false,
            )
        }
        "messageReactions" => {
            let ids = p["messageIds"].as_array()?;
            let tokens = p.get("pageTokens");
            if p.as_object()?.len() != 2 + usize::from(tokens.is_some())
                || !id(&p["userOpenId"], "ou_")
                || s(&p["userOpenId"]).len() > 160
                || !(1..=20).contains(&ids.len())
                || tokens.is_some_and(|v| v.as_object().is_none_or(|o| o.len() != ids.len()))
            {
                return None;
            }
            // The coordinator budgets each page. One invocation issues one
            // lookup, with a cursor for every requested message or none.
            let mut seen = HashSet::new();
            let mut queries = Vec::with_capacity(ids.len());
            for mid in ids {
                if !id(mid, "om_") || s(mid).len() > 160 || !seen.insert(s(mid)) {
                    return None;
                }
                let mut query = json!({"message_id":mid});
                if let Some(tokens) = tokens {
                    query["page_token"] = json!(reaction_token(&tokens[s(mid)])?);
                }
                queries.push(query);
            }
            let mut plan = Plan::api(
                "POST",
                "/open-apis/im/v1/messages/reactions/batch_query",
                user,
                json!({"queries":queries,"page_size_per_message":10}),
                false,
            );
            plan.timeout = Duration::from_secs(5);
            plan.cap = 256 * 1024;
            plan
        }
        "addMessageReaction" => {
            let dry_run = p["dryRun"].as_bool()?;
            if p.as_object()?.len() != 4
                || !id(&p["messageId"], "om_")
                || s(&p["messageId"]).len() > 160
                || !id(&p["userOpenId"], "ou_")
                || s(&p["userOpenId"]).len() > 160
                || !token(s(&p["emojiType"]), 1, 64)
            {
                return None;
            }
            // The CLI supplies the user identity. The expected owner stays
            // local and is used only to verify the returned operator.
            let (url, body) = reaction_request(p);
            let mut plan = Plan::api("POST", &url, none, body, true);
            if dry_run {
                plan.dry = true;
                plan.args.push("--dry-run".into());
            }
            plan
        }
        "messageReadStatus" => {
            let ids = p["messageIds"].as_array()?;
            let mut seen = HashSet::new();
            if !(1..=50).contains(&ids.len())
                || ids.iter().any(|v| !id(v, "om_") || !seen.insert(s(v)))
            {
                return None;
            }
            // A user-only lookup. Keep this optional call short so a slow
            // status endpoint cannot stall normal message collection.
            let mut plan = Plan::api(
                "POST",
                "/open-apis/im/v1/messages/read_status",
                none,
                json!({"message_ids":ids}),
                false,
            );
            plan.timeout = Duration::from_secs(5);
            plan.cap = 256 * 1024;
            plan
        }
        // Never expose arbitrary search text or sender filters. The only
        // remote search is for fresh mentions in the authorized chat batch.
        "searchMentions" => {
            let ids = p["chatIds"].as_array()?;
            let start = p["startTimeSec"].as_i64()?;
            let end = p["endTimeSec"].as_i64()?;
            let mut seen = HashSet::new();
            if !p.as_object()?.keys().all(|k| {
                matches!(
                    k.as_str(),
                    "chatIds" | "startTimeSec" | "endTimeSec" | "pageSize" | "pageToken"
                )
            }) || !(1..=10).contains(&ids.len())
                || ids
                    .iter()
                    .any(|x| !id(x, "oc_") || s(x).len() > 160 || !seen.insert(s(x)))
                || start <= 0
                || end < start
                || end - start > 7 * 86400 + 2
            {
                return None;
            }
            let stamp = |sec| {
                DateTime::from_timestamp(sec, 0)
                    .map(|t| t.to_rfc3339_opts(chrono::SecondsFormat::Secs, false))
            };
            let mut params = json!({});
            page(&mut params, p, 50)?;
            let data = json!({"query":"","filter":{"chat_ids":ids,"is_at_me":true,
                "time_range":{"start_time":stamp(start)?,"end_time":stamp(end)?}}});
            let mut plan = Plan::api(
                "POST",
                "/open-apis/im/v1/messages/search",
                params,
                data,
                false,
            );
            plan.timeout = Duration::from_secs(8);
            plan
        }
        "listMessages" => {
            if !id(&p["chatId"], "oc_") {
                return None;
            }
            let mut query = if let Some(thread) = p.get("threadId") {
                // Feishu does not support start/end filters for threads. The
                // reader checks the authorized time range on every page.
                if !vesivo_core::valid_thread_id(thread)
                    || p.get("startTimeSec").is_some()
                    || p.get("endTimeSec").is_some()
                {
                    return None;
                }
                json!({"container_id_type":"thread","container_id":thread,"sort_type":"ByCreateTimeDesc","card_msg_content_type":"user_card_content"})
            } else {
                let (a, b) = (uint(&p["startTimeSec"])?, uint(&p["endTimeSec"])?);
                if b <= a {
                    return None;
                }
                json!({"container_id_type":"chat","container_id":p["chatId"],"start_time":a.to_string(),"end_time":b.to_string(),"sort_type":"ByCreateTimeAsc","card_msg_content_type":"user_card_content"})
            };
            page(&mut query, p, 50)?;
            Plan::api("GET", "/open-apis/im/v1/messages", query, none, false)
        }
        "getMessage" if id(&p["messageId"], "om_") => Plan::api(
            "GET",
            &format!("/open-apis/im/v1/messages/{}", s(&p["messageId"])),
            json!({"user_id_type":"open_id","card_msg_content_type":"user_card_content"}),
            none,
            false,
        ),
        "sendText" | "replyText" => {
            let text = s(&p["text"]);
            if !vesivo_core::valid_reply_text(&p["text"])
                || !token(s(&p["uuid"]), 1, 50)
                || p.get("dryRun").is_some_and(|v| !v.is_boolean())
            {
                return None;
            }
            let mut body = json!({"msg_type":"text","content":json!({"text":text}).to_string(),"uuid":p["uuid"]});
            let mut plan = if name == "sendText" {
                if !id(&p["chatId"], "oc_")
                    || p.get("threadId").is_some()
                    || p.get("replyInThread").is_some_and(|v| v != false)
                {
                    return None;
                }
                body["receive_id"] = p["chatId"].clone();
                Plan::api(
                    "POST",
                    "/open-apis/im/v1/messages",
                    json!({"receive_id_type":"chat_id"}),
                    body,
                    true,
                )
            } else {
                let threaded = p.get("threadId").is_some();
                if !id(&p["messageId"], "om_")
                    || threaded && !vesivo_core::valid_thread_id(&p["threadId"])
                    || p.get("replyInThread").map_or(threaded, |v| *v != threaded)
                {
                    return None;
                }
                body["reply_in_thread"] = json!(threaded);
                Plan::api(
                    "POST",
                    &format!("/open-apis/im/v1/messages/{}/reply", s(&p["messageId"])),
                    none,
                    body,
                    true,
                )
            };
            if p["dryRun"] == true {
                plan.dry = true;
                plan.args.push("--dry-run".into());
            }
            plan
        }
        "resolveWiki" | "cloudWiki" if token(s(&p["nodeToken"]), 8, 128) => Plan::api(
            "GET",
            "/open-apis/wiki/v2/spaces/get_node",
            json!({"token":p["nodeToken"]}),
            none,
            false,
        ),
        "cloudLegacy" | "cloudSheets" | "cloudValues" | "cloudTables" | "cloudFields"
        | "cloudRecords" | "cloudView" | "cloudSlides" | "cloudSlidePicture" => {
            cloud::plan(name, p)?
        }
        "cloudBlocks" if token(s(&p["documentId"]), 8, 128) => {
            let mut q = json!({"document_revision_id":p["revision"].as_i64().filter(|n|*n>=0).unwrap_or(-1)});
            page(&mut q, p, 500)?;
            q["page_size"] = json!(200);
            let mut read = Plan::api(
                "GET",
                &format!(
                    "/open-apis/docx/v1/documents/{}/blocks",
                    s(&p["documentId"])
                ),
                q,
                none,
                false,
            );
            read.cap = 8 * 1024 * 1024;
            read
        }
        "documentMeta" | "documentBody" if token(s(&p["documentId"]), 8, 128) => {
            let path = format!(
                "/open-apis/docx/v1/documents/{}{}",
                s(&p["documentId"]),
                if name == "documentBody" {
                    "/raw_content"
                } else {
                    ""
                }
            );
            Plan::api("GET", &path, none, V::Null, false)
        }
        "getCalendar" => Plan::api("GET", &calendar(&p["calendarId"])?, none, V::Null, false),
        "freeBusy" if id(&p["userId"], "ou_") => {
            range(&p["startTime"], &p["endTime"])?;
            Plan::api(
                "POST",
                "/open-apis/calendar/v4/freebusy/batch",
                user,
                json!({"time_min":p["startTime"],"time_max":p["endTime"],"user_ids":[p["userId"]],"need_rsvp_status":false}),
                false,
            )
        }
        "createEvent" => {
            let path = format!("{}/events", calendar(&p["calendarId"])?);
            let (a, b) = range(&p["startTime"], &p["endTime"])?;
            let key = s(&p["idempotencyKey"]);
            if s(&p["summary"]).trim().is_empty()
                || s(&p["summary"]).encode_utf16().count() > 300
                || !zone(&p["timeZone"])
                || !(32..=128).contains(&key.len())
                || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            {
                return None;
            }
            let time = |ms: i64| json!({"timestamp":ms.div_euclid(1000).to_string(),"timezone":p["timeZone"]});
            Plan::api(
                "POST",
                &path,
                json!({"user_id_type":"open_id","idempotency_key":key}),
                json!({"summary":p["summary"],"start_time":time(a),"end_time":time(b),"visibility":"default","attendee_ability":"none","free_busy_status":"busy","need_notification":false}),
                true,
            )
        }
        "inviteAttendees" | "getEvent" | "listAttendees" if token(s(&p["eventId"]), 1, 256) => {
            let path = format!(
                "{}/events/{}",
                calendar(&p["calendarId"])?,
                s(&p["eventId"])
            );
            match name {
                "inviteAttendees" => {
                    let ids = p["attendeeIds"].as_array()?;
                    let mut seen = HashSet::new();
                    if !(1..=20).contains(&ids.len())
                        || ids.iter().any(|v| !id(v, "ou_") || !seen.insert(s(v)))
                    {
                        return None;
                    }
                    let attendees: Vec<_> = ids
                        .iter()
                        .map(|v| json!({"type":"user","user_id":v}))
                        .collect();
                    Plan::api(
                        "POST",
                        &format!("{path}/attendees"),
                        user,
                        json!({"attendees":attendees,"need_notification":true}),
                        true,
                    )
                }
                "listAttendees" => {
                    let mut query = json!({"user_id_type":"open_id","page_size":100});
                    if let Some(v) = p.get("pageToken").filter(|v| !v.is_null()) {
                        if v.as_str()?.encode_utf16().count() > 4096 {
                            return None;
                        }
                        if v != "" {
                            query["page_token"] = v.clone();
                        }
                    }
                    Plan::api("GET", &format!("{path}/attendees"), query, none, false)
                }
                _ => Plan::api("GET", &path, user, none, false),
            }
        }
        _ => return None,
    })
}
