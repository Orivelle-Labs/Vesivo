//! Each command has a distinct output contract. In particular the bare auth
//! objects are never accepted as evidence for a write, and CLI diagnostics,
//! credentials, hints and unrelated personal information are not forwarded.
use super::*;
mod rich;
#[cfg(test)]
mod web_trial;
fn scope(v: &V) -> bool {
    let t = s(v);
    (1..=120).contains(&t.len())
        && t.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_.:-".contains(&b))
}
fn failure(e: &V, write: bool) -> V {
    let (typ, sub) = (s(&e["type"]), s(&e["subtype"]));
    let kind = if sub == "rate_limit" {
        "rate_limit"
    } else {
        match typ {
            "validation" => "validation",
            "authentication" | "config" => "auth",
            "authorization" | "policy" | "confirmation" => "permission",
            "network" => "network",
            "api" => "business",
            "internal" => "process",
            _ => "protocol",
        }
    };
    let uncertain = write
        && (matches!(kind, "network" | "process" | "protocol")
            || typ == "policy"
            || typ == "api" && matches!(sub, "server_error" | "timeout"));
    let mut out = stopped(kind, uncertain);
    if e["code"].is_number()
        || !s(&e["code"]).is_empty() && s(&e["code"]).bytes().all(|b| b.is_ascii_digit())
    {
        out["code"] = e["code"].clone();
    }
    if !sub.is_empty() && sub.bytes().all(|b| b.is_ascii_lowercase() || b == b'_') {
        out["subtype"] = json!(sub);
    }
    if let Some(v) = uint(&e["retry_after_seconds"]).filter(|v| *v <= 86400) {
        out["retryAfterMs"] = json!(v * 1000);
    }
    if let Some(arr) = e["missing_scopes"].as_array() {
        out["missingScopes"] = V::Array(arr.iter().filter(|v| scope(v)).cloned().collect());
    }
    out
}

pub(super) fn handle(
    name: &str,
    p: &V,
    plan: &Plan,
    output: std::result::Result<Output, Fault>,
) -> V {
    let write = plan.write && !plan.dry;
    let output = match output {
        Ok(v) if v.exit.is_some() => v,
        Err(Fault::Spawn) => return stopped("process", false),
        _ => return stopped(if write { "unknown" } else { "process" }, write),
    };
    let success = output.exit == Some(0);
    if matches!(name, "configInit" | "requireDpop" | "preferDpop") {
        return if success {
            ok(json!({}))
        } else {
            fail("process")
        };
    }
    let raw: V = serde_json::from_slice(&output.stdout).unwrap_or(V::Null);
    if matches!(name, "beginLogin" | "completeLogin") {
        return login(name, &raw, &output.stderr, output.exit.unwrap());
    }
    if name == "authStatus" && success {
        return status(&raw, p["preferred"] == true);
    }
    let err: V = serde_json::from_slice(&output.stderr).unwrap_or(V::Null);
    let envelope = if err["ok"] == false { &err } else { &raw };
    if envelope["ok"] == false && envelope["error"].is_object() {
        return failure(&envelope["error"], write);
    }
    if !success
        || raw["ok"] != true
        || raw["identity"] != "user"
        || !raw["data"].is_object()
        || plan.dry && raw["dry_run"] != true
    {
        return stopped("protocol", write);
    }
    if plan.dry {
        let mut verified;
        let preview = if name == "addMessageReaction" {
            let (url, body) = build::reaction_request(p);
            verified = json!({"api":[{"method":"POST","url":url,"body":body}]});
            if raw["data"]["api"] != verified["api"] {
                return stopped("protocol", false);
            }
            let app = &raw["data"]["context"]["app_id"];
            if id(app, "cli_") && s(app).len() <= 124 {
                verified["context"] = json!({"app_id":app});
            }
            &verified
        } else {
            &raw["data"]
        };
        return json!({"ok":true,"kind":"success","identity":"user","data":{"preview":preview},"meta":{"dryRun":true}});
    }
    if name == "addMessageReaction" && raw.get("dry_run").is_some_and(|v| v != false) {
        return stopped("protocol", true);
    }
    let data = &raw["data"];
    normalize(name, p, data).unwrap_or_else(|| {
        let mut err = stopped("protocol", write);
        if matches!(name, "sendText" | "replyText") && id(&data["message_id"], "om_") {
            err["platformMessageId"] = data["message_id"].clone();
        }
        err
    })
}
fn official(value: &V) -> Option<String> {
    let u = url::Url::parse(value.as_str()?).ok()?;
    if u.scheme() != "https"
        || !u.username().is_empty()
        || u.password().is_some()
        || u.port().is_some()
        || u.fragment().is_some()
    {
        return None;
    }
    match u.host_str()? {
        "open.feishu.cn" if u.path() == "/page/cli" => Some(u.into()),
        "accounts.feishu.cn" if u.path().starts_with("/oauth/") => Some(u.into()),
        _ => None,
    }
}
fn short_name(value: &V) -> V {
    value.as_str().map_or(V::Null, |x| {
        let units: Vec<_> = x.encode_utf16().take(100).collect();
        V::String(String::from_utf16_lossy(&units))
    })
}
fn login(name: &str, raw: &V, stderr: &[u8], exit: i32) -> V {
    if exit == 0
        && (1..8192).contains(&s(&raw["device_code"]).len())
        && uint(&raw["expires_in"]).is_some_and(|v| (1..=3600).contains(&v))
    {
        let Some(url) = official(&raw["verification_url"]) else {
            return fail("permission");
        };
        return json!({"ok":true,"type":"pending","deviceCode":raw["device_code"],"url":url,"expiresIn":raw["expires_in"]});
    }
    let scopes = |v: &V| v.as_array().is_some_and(|a| a.iter().all(scope));
    if matches!(exit, 0 | 3)
        && raw["event"] == "authorization_complete"
        && id(&raw["user_open_id"], "ou_")
        && scopes(&raw["granted"])
        && (raw["missing"].is_null() || scopes(&raw["missing"]))
    {
        return json!({"ok":true,"type":"complete","userOpenId":raw["user_open_id"],"displayName":short_name(&raw["user_name"]),"granted":raw["granted"],"missing":raw["missing"].as_array().cloned().unwrap_or_default(),"refreshIssued":raw["refresh_token_issued"]==true,"expiresAt":raw["expires_at"].as_str()});
    }
    let structured = |v: &V| v["ok"] == false && v["error"].is_object();
    // The pinned CLI prints an indented JSON envelope, sometimes after
    // progress or clock warnings. Only parse a complete top-level object.
    let start = stderr
        .windows(2)
        .rposition(|w| w == b"\n{")
        .map_or(0, |i| i + 1);
    let from_stderr = serde_json::from_slice::<V>(&stderr[start..])
        .ok()
        .filter(&structured)
        .or_else(|| {
            stderr
                .rsplit(|b| *b == b'\n')
                .filter_map(|line| serde_json::from_slice::<V>(line).ok())
                .find(&structured)
        });
    if let Some(resp) = from_stderr
        .as_ref()
        .or_else(|| structured(raw).then_some(raw))
    {
        let e = &resp["error"];
        let mut reason = failure(e, false);
        reason
            .as_object_mut()
            .unwrap()
            .retain(|key, _| matches!(key.as_str(), "ok" | "kind" | "subtype" | "missingScopes"));
        if name == "completeLogin"
            && e["type"] == "authentication"
            && e["subtype"] == "dpop_required"
            && s(&e["message"]).eq_ignore_ascii_case(
                r#"Token Endpoint returned "Bearer" token_type for a DPoP request"#,
            )
        {
            // No server-provided message, token type or remediation command
            // crosses the adapter boundary.
            reason["reason"] = json!("bearer_issued");
        } else if e["type"] == "authentication"
            && e["message"] == "authorization failed: Authorization denied by user"
        {
            reason["kind"] = json!("permission");
            reason["reason"] = json!("owner_declined");
        } else if e["subtype"] == "token_expired"
            || matches!(
                s(&e["message"]),
                "authorization failed: Device code expired, please try again"
                    | "authorization failed: Authorization timed out, please try again"
            )
        {
            reason["kind"] = json!("expired");
        } else if e["type"] == "internal" && e["subtype"] == "storage" {
            reason["kind"] = json!("storage");
        }
        return reason;
    }
    if raw["event"] == "authorization_failed" && raw["error"].is_string() {
        return match s(&raw["error"]) {
            "Authorization denied by user" => {
                json!({"ok":false,"kind":"permission","reason":"owner_declined"})
            }
            "Device code expired, please try again"
            | "Authorization timed out, please try again" => fail("expired"),
            _ => fail("auth"),
        };
    }
    fail("protocol")
}

fn status(raw: &V, preferred: bool) -> V {
    let u = &raw["identities"]["user"];
    if !u.is_object() || !raw["appId"].is_string() || !matches!(s(&raw["brand"]), "feishu" | "lark")
    {
        return fail("protocol");
    }
    if u["available"] != true {
        if u["error"].is_object() {
            return failure(&u["error"], false);
        }
        // CLI 1.0.100 reports a failed local key lookup at the top level,
        // sometimes without a structured identities.user.error.
        if raw["dpopKeyStatus"] == "missing" && s(&raw["tokenType"]).eq_ignore_ascii_case("dpop") {
            return json!({"ok":false,"kind":"auth","subtype":"dpop_key_unavailable"});
        }
        return json!({"ok":false,"kind":"auth","status":u["status"].as_str().unwrap_or("missing")});
    }
    if !id(&u["openId"], "ou_") || raw["brand"] != "feishu" {
        return fail("auth");
    }
    // The worker supplies the expected policy. A missing mode in an older
    // status response can never opt a profile into Bearer compatibility.
    if (preferred && raw["dpopMode"] != "preferred")
        || (!preferred && raw.get("dpopMode").is_some_and(|mode| mode != "required"))
    {
        return json!({"ok":false,"kind":"auth","subtype":"dpop_mode"});
    }
    if s(&raw["tokenType"]).eq_ignore_ascii_case("bearer")
        && preferred
        && (raw["credentialSource"] != "local"
            || !matches!(s(&u["status"]), "ready" | "needs_refresh")
            || chrono::DateTime::parse_from_rfc3339(s(&u["expiresAt"])).is_err()
            || (u["status"] == "needs_refresh" && s(&u["refreshExpiresAt"]).is_empty())
            || (u.get("refreshExpiresAt").is_some()
                && chrono::DateTime::parse_from_rfc3339(s(&u["refreshExpiresAt"])).is_err())
            || ["dpopKeyStatus", "dpopKeyProvider", "dpopKeySecurityLevel"]
                .iter()
                .any(|k| raw.get(k).is_some()))
    {
        return json!({"ok":false,"kind":"auth","subtype":"dpop_metadata"});
    }
    let scopes: Vec<_> = s(&u["scope"]).split_whitespace().collect();
    let mut out = json!({"appId":raw["appId"],"brand":"feishu","userOpenId":u["openId"],"status":u["status"].as_str(),"scopes":scopes,"expiresAt":u["expiresAt"].as_str(),"refreshExpiresAt":u["refreshExpiresAt"].as_str(),"refreshTokenPresent":!s(&u["refreshExpiresAt"]).is_empty(),"tokenType":raw["tokenType"].as_str()});
    for k in ["dpopKeyStatus", "dpopKeyProvider", "dpopKeySecurityLevel"] {
        let t = s(&raw[k]);
        if (1..=64).contains(&t.len())
            && t.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
        {
            out[k] = json!(t);
        }
    }
    ok(out)
}

fn millis(raw: &V) -> Option<u64> {
    if raw.is_string() && s(raw).bytes().all(|b| b.is_ascii_digit()) {
        s(raw)
            .parse::<u64>()
            .ok()
            .filter(|v| *v <= 9_007_199_254_740_991)
    } else {
        uint(raw)
    }
}

// Feishu can return 10-digit seconds or 13-digit milliseconds for action_time.
// Only a truncated second needs an inclusive upper bound. A true .000 is exact.
fn reaction_item(emoji: &V, raw: &V) -> Option<V> {
    if !token(s(emoji), 1, 64) || s(raw).starts_with('0') {
        return None;
    }
    let time = millis(raw)?;
    match time {
        1_000_000_000..=9_999_999_999 => {
            let at = time * 1000;
            Some(json!({"emojiType":emoji,"actionTimeMs":at,"actionTimeMaxMs":at+999}))
        }
        1_000_000_000_000..=9_999_999_999_999 => {
            Some(json!({"emojiType":emoji,"actionTimeMs":time}))
        }
        _ => None,
    }
}

// A missing key means unknown. Only a complete first page can establish
// that the owner has no reaction. Counts alone never identify an operator.
fn owner_reactions(row: &V, owner: &V, counts: Option<&V>, cursor: Option<&V>) -> Option<V> {
    let next = match row["has_more"].as_bool()? {
        true if cursor != Some(&row["page_token"]) => {
            Some(build::reaction_token(&row["page_token"])?)
        }
        false if row["page_token"].is_null() || row["page_token"] == "" => None,
        _ => return None,
    };
    let items = row["message_reaction_items"].as_array()?;
    if items.len() > 10 || items.is_empty() && next.is_some() {
        return None;
    }
    let paged = cursor.is_some() || next.is_some();
    let total = if let Some(counts) = counts {
        let total = counts["reaction_count"]
            .as_array()?
            .iter()
            .try_fold(0_u64, |sum, item| sum.checked_add(millis(&item["count"])?))?;
        let minimum = items.len() as u64 + u64::from(cursor.is_some()) + u64::from(next.is_some());
        if total < minimum || !paged && total != minimum {
            return None;
        }
        Some(total)
    } else {
        None
    };
    let mut mine = Vec::new();
    for item in items {
        let operator = &item["operator"];
        let who = &operator["operator_id"];
        match s(&operator["operator_type"]) {
            "app" => continue,
            "user" if id(who, "ou_") && s(who).len() <= 160 => {
                if who != owner {
                    continue;
                }
            }
            _ => return None,
        }
        mine.push(reaction_item(&item["emoji_type"], &item["action_time"])?);
    }
    if paged {
        // Count every operator for cross-page completeness. Keep only the
        // owner's emoji and timestamps in the items sent to the coordinator.
        Some(json!({"items":mine,"count":items.len(),"total":total,"nextPageToken":next}))
    } else {
        Some(V::Array(mine))
    }
}

fn message_reactions(p: &V, data: &V) -> Option<V> {
    let rows = |key: &str| match &data[key] {
        V::Null => Some(&[][..]),
        V::Array(a) if a.len() <= 20 => Some(a.as_slice()),
        _ => None,
    };
    let details = rows("success_msg_reaction_details")?;
    let counts = rows("success_msg_reaction_counts")?;
    let failures = rows("fail_msg_reaction_details")?;
    let mut out = json!({});
    for mid in p["messageIds"].as_array()? {
        if failures.iter().any(|row| row["message_id"] == *mid) {
            continue;
        }
        let mut pages = details.iter().filter(|row| row["message_id"] == *mid);
        let mut totals = counts.iter().filter(|row| row["message_id"] == *mid);
        let Some(page) = pages.next() else { continue };
        let total = totals.next();
        if pages.next().is_none()
            && totals.next().is_none()
            && let Some(mine) =
                owner_reactions(page, &p["userOpenId"], total, p["pageTokens"].get(s(mid)))
        {
            out[s(mid)] = mine;
        }
    }
    Some(out)
}

fn message(raw: &V, fallback: &V) -> Option<V> {
    let chat = if raw["chat_id"].is_null() {
        fallback
    } else {
        &raw["chat_id"]
    };
    if !id(&raw["message_id"], "om_")
        || !id(chat, "oc_")
        || !raw["thread_id"].is_null()
            && raw["thread_id"] != ""
            && !vesivo_core::valid_thread_id(&raw["thread_id"])
    {
        return None;
    }
    let time = millis(&raw["create_time"])?;
    let typ = raw["msg_type"].as_str()?;
    let sender = &raw["sender"];
    if !(sender.is_object() || typ == "system" && sender.is_null())
        || ["id", "sender_type"]
            .iter()
            .any(|k| sender.get(*k).is_some_and(|v| !v.is_string()))
    {
        return None;
    }
    let sid = sender["id"].as_str().filter(|x| !x.trim().is_empty());
    let st = sender["sender_type"]
        .as_str()
        .filter(|x| !x.trim().is_empty());
    if typ != "system" && (sid.is_none() || st.is_none()) {
        return None;
    }
    let mut result = json!({"messageId":raw["message_id"],"chatId":chat,"sender":{"id":sid,"type":st.unwrap_or("system")},"createTimeMs":time,"msgType":typ});
    if !s(&sender["id_type"]).is_empty() {
        result["sender"]["idType"] = sender["id_type"].clone();
    }
    if let Some(arr) = raw["mentions"].as_array() {
        if arr.iter().any(|m| m["id"] == "all" || m["key"] == "@_all") {
            result["mentionsAll"] = json!(true);
        }
        let mut seen = HashSet::new();
        let ids: Vec<_> = arr
            .iter()
            .filter(|m| {
                m["id_type"] == "open_id" && id(&m["id"], "ou_") && seen.insert(s(&m["id"]))
            })
            .map(|m| &m["id"])
            .collect();
        if !ids.is_empty() {
            result["mentionOpenIds"] = json!(ids);
        }
    }
    if let Some(t) = millis(&raw["update_time"]) {
        result["updateTimeMs"] = json!(t);
    }
    if raw["deleted"].is_boolean() {
        result["deleted"] = raw["deleted"].clone();
    }
    for (key, to) in [
        ("parent_id", "parentId"),
        ("root_id", "rootId"),
        ("thread_id", "threadId"),
    ] {
        if !s(&raw[key]).is_empty() {
            result[to] = raw[key].clone();
        }
    }
    // Feishu may replace recalled text with a non-JSON placeholder. Keep the
    // validated message metadata, never the old body or its replacement.
    if raw["deleted"] != true
        && let Some(body) = raw["body"]["content"].as_str()
    {
        let mut links = Vec::new();
        let from_user = st == Some("user");
        if typ == "text" {
            let content: V = serde_json::from_str(body).ok()?;
            let text = content["text"].as_str()?;
            result["text"] = json!(text);
            // Only treat genuine paragraph boundaries like whitespace. The
            // exact Feishu text above remains the source for receipt checks.
            let readable = vesivo_core::feishu_paragraph_text(text);
            if from_user {
                vesivo_core::cloud::extract(&readable, &mut links);
            }
            // A Feishu placeholder can arrive without a mentions entry. It can
            // open a review, but text alone cannot authorize automatic delivery.
            if result["mentionsAll"] != true && rich::all_placeholder(&readable) {
                result["mentionsAll"] = json!(true);
                result["unverifiedAll"] = json!(true);
            }
        } else if typ == "image" {
            if let Ok(content) = serde_json::from_str::<V>(body)
                && vesivo_core::vision::key(s(&content["image_key"]))
            {
                result["imageKeys"] = json!([content["image_key"]]);
            }
        } else if matches!(typ, "post" | "interactive")
            && let Ok(content) = serde_json::from_str::<V>(body)
            && let Some(text) = rich::extract(&content, from_user.then_some(&mut links))
        {
            if typ == "post" {
                if rich::post_mentions_all(&content) {
                    result["mentionsAll"] = json!(true);
                }
                if let Some(keys) = rich::post_images(&content) {
                    result["imageKeys"] = keys;
                }
            }
            // Never treat a display body as a verified outbound text.
            result["richText"] = json!(text);
        }
        if !links.is_empty() {
            result["cloudLinks"] = json!(links);
        }
        if result["text"].is_string() || result["richText"].is_string() {
            let refs: Vec<_> = vesivo_core::items(&raw["mentions"])
                .iter()
                .filter(|m| rich::mention_key(s(&m["key"])))
                .map(|m| {
                    let mut entry = json!({"key":m["key"],"name":short_name(&m["name"])});
                    if m["id"] == "all" {
                        entry["name"] = json!("所有人");
                    } else if m["id_type"] == "open_id" && id(&m["id"], "ou_") {
                        entry["openId"] = m["id"].clone();
                    }
                    entry
                })
                .collect();
            if !refs.is_empty() {
                result["mentionRefs"] = V::Array(refs);
            }
        }
    }
    Some(result)
}
fn chat(raw: &V, kind: &str) -> Option<V> {
    let mode = s(&raw["chat_mode"]);
    if !id(&raw["chat_id"], "oc_")
        || !matches!(mode, "p2p" | "group" | "topic")
        || kind != "all" && (kind == "p2p") != (mode == "p2p")
    {
        return None;
    }
    let mut out = json!({"chatId":raw["chat_id"],"chatType":if mode=="p2p"{"p2p"}else{"group"},"chatMode":mode});
    if mode == "group" && matches!(s(&raw["group_message_type"]), "thread" | "chat") {
        out["groupMessageType"] = raw["group_message_type"].clone();
    }
    if raw["name"].is_string() {
        out["name"] = raw["name"].clone();
    }
    for (k, to) in [
        ("p2p_target_type", "p2pTargetType"),
        ("p2p_target_id", "p2pTargetId"),
    ] {
        if !raw[k].is_null() && raw[k] != "" {
            out[to] = json!(raw[k].as_str()?);
        }
    }
    Some(out)
}
fn free_busy(p: &V, d: &V) -> Option<V> {
    let lists = &d["freebusy_lists"];
    let row = &lists[0];
    let omitted = row
        .as_object()
        .is_some_and(|r| r.len() == 1 && row["user_id"] == p["userId"]);
    let empty = p["verifiedOwnerPrimary"] == true
        && (d.as_object()?.is_empty()
            || d.as_object()?.len() == 1
                && lists
                    .as_array()
                    .is_some_and(|a| a.is_empty() || a.len() == 1 && omitted));
    let mut value =
        json!({"userId":p["userId"],"busy":[],"startTime":p["startTime"],"endTime":p["endTime"]});
    if empty {
        value["source"] = json!("empty_success");
        value["scope"] = json!("owner_primary_availability_only");
        return Some(ok(value));
    }
    if lists.as_array()?.len() != 1 || row["user_id"] != p["userId"] {
        return None;
    }
    let mut busy = Vec::new();
    for t in row["freebusy_items"].as_array()? {
        range(&t["start_time"], &t["end_time"])?;
        busy.push(json!({"startTime":t["start_time"],"endTime":t["end_time"]}));
    }
    if busy.len() > 500 {
        return Some(fail("unsupported"));
    }
    value["busy"] = V::Array(busy);
    Some(ok(value))
}
fn normalize(name: &str, p: &V, d: &V) -> Option<V> {
    Some(ok(match name {
        "messageImage" => {
            // A receipt is never a path authority. The reader opens only
            // the fixed name in its own new directory.
            if s(&d["saved_path"]).is_empty() {
                return None;
            }
            json!({"size":uint(&d["size_bytes"])?})
        }
        "userInfo" => {
            if !id(&d["open_id"], "ou_") || s(&d["tenant_key"]).is_empty() {
                return None;
            }
            let mut info = json!({"userOpenId":d["open_id"],"tenantId":d["tenant_key"]});
            if d["name"].is_string() {
                info["displayName"] = short_name(&d["name"]);
            }
            info
        }
        "searchMentions" => {
            // A search hit identifies a candidate only. Never persist its
            // highlighted text, identifiers of other people or chat metadata.
            let more = d["has_more"].as_bool()?;
            let rows = d["items"].as_array()?;
            if rows.len() > p["pageSize"].as_u64().unwrap_or(50) as usize {
                return None;
            }
            let mut ids = Vec::with_capacity(rows.len());
            for item in rows {
                let value = &item["meta_data"]["message_id"];
                if !id(value, "om_") || s(value).len() > 160 {
                    return None;
                }
                ids.push(value);
            }
            let token = if more {
                let token = if s(&d["page_token"]).is_empty() {
                    &d["next_page_token"]
                } else {
                    &d["page_token"]
                };
                if !(1..=8192).contains(&s(token).encode_utf16().count())
                    || *token == p["pageToken"]
                {
                    return None;
                }
                token.clone()
            } else {
                V::Null
            };
            json!({"items":ids,"hasMore":more,"nextPageToken":token})
        }
        "listMessages" | "listChats" | "listAttendees" => {
            let more = d["has_more"].as_bool()?;
            if more && s(&d["page_token"]).is_empty() {
                return None;
            }
            let mut rows = Vec::new();
            for raw in d["items"].as_array()? {
                rows.push(match name {
                    "listMessages" => {
                        let msg = message(raw, &p["chatId"])?;
                        if msg["chatId"] != p["chatId"]
                            || p.get("threadId").is_some_and(|id| {
                                raw["chat_id"] != p["chatId"] || msg["threadId"] != *id
                            })
                        {
                            return None;
                        }
                        msg
                    }
                    "listChats" => chat(raw, s(&p["chatType"]))?,
                    _ => {
                        if raw["type"] != "user" || !id(&raw["user_id"], "ou_") {
                            return None;
                        }
                        json!({"userId":raw["user_id"],"rsvpStatus":raw["rsvp_status"].as_str()?})
                    }
                });
            }
            let mut out = json!({"hasMore":more,"nextPageToken":if more{d["page_token"].clone()}else{V::Null}});
            out[if name == "listAttendees" {
                "attendees"
            } else {
                "items"
            }] = V::Array(rows);
            out
        }
        "groupMessageType" => {
            if d["chat_mode"] != "group"
                || !matches!(s(&d["group_message_type"]), "thread" | "chat")
                || d.get("chat_id").is_some_and(|id| id != &p["chatId"])
            {
                return None;
            }
            json!({"chatId":p["chatId"],"groupMessageType":d["group_message_type"]})
        }
        "groupMuteStatus" => {
            let mut out = json!({});
            for v in d["items"].as_array()? {
                if !p["chatIds"].as_array()?.contains(&v["chat_id"]) {
                    continue;
                }
                let key = s(&v["chat_id"]);
                if out.get(key).is_some() {
                    return None;
                }
                out[key] = json!(v["is_muted"].as_bool()?);
            }
            if let Some(list) = d.get("invalid_id_list") {
                for v in list.as_array()? {
                    out.as_object_mut()?.remove(s(&v["id"]));
                }
            }
            out
        }
        "messageReactions" => message_reactions(p, d)?,
        "addMessageReaction" => {
            build::reaction_token(&d["reaction_id"])?;
            if d["operator"]["operator_type"] != "user"
                || d["operator"]["operator_id"] != p["userOpenId"]
                || d["reaction_type"]["emoji_type"] != p["emojiType"]
                || d.get("message_id").is_some_and(|v| v != &p["messageId"])
            {
                return None;
            }
            let mut added = reaction_item(&p["emojiType"], &d["action_time"])?;
            added["messageId"] = p["messageId"].clone();
            added
        }
        "messageReadStatus" => {
            let requested = p["messageIds"].as_array()?;
            let mut status = json!({});
            for item in d["items"].as_array()? {
                let mid = &item["message_id"];
                if !requested.contains(mid) {
                    continue;
                }
                if status.get(s(mid)).is_some() {
                    return None;
                }
                status[s(mid)] = json!(item["is_read"].as_bool()?);
            }
            if !d["invalid_message_ids"].is_null() {
                for mid in d["invalid_message_ids"].as_array()? {
                    status.as_object_mut()?.remove(mid.as_str()?);
                }
            }
            status
        }
        "getMessage" => {
            let raw = d["items"]
                .as_array()?
                .iter()
                .find(|m| m["message_id"] == p["messageId"])?;
            json!({"message":message(raw,&V::Null)?})
        }
        "sendText" | "replyText" => json!({"message":message(d,&V::Null)?}),
        "resolveWiki" | "cloudWiki" => {
            let node = &d["node"];
            if node["node_token"] != p["nodeToken"]
                || !matches!(s(&node["node_type"]), "origin" | "shortcut")
                || !token(s(&node["obj_token"]), 8, 128)
                || !node["obj_type"].is_string()
                || node["title"].as_str()?.encode_utf16().count() > 1000
            {
                return None;
            }
            if name == "cloudWiki" {
                return Some(ok(
                    json!({"documentId":node["obj_token"],"type":node["obj_type"],"nodeToken":p["nodeToken"],"title":node["title"]}),
                ));
            }
            if node["obj_type"] != "docx" {
                return Some(fail("unsupported"));
            }
            json!({"documentId":node["obj_token"],"sourceUrl":p["sourceUrl"],"sourceType":"wiki","nodeToken":p["nodeToken"],"title":node["title"]})
        }
        "cloudLegacy" | "cloudSheets" | "cloudValues" | "cloudTables" | "cloudFields"
        | "cloudRecords" | "cloudView" | "cloudSlides" | "cloudSlidePicture" => {
            cloud::normalize(name, p, d)?
        }
        "cloudBlocks" => {
            let more = d["has_more"].as_bool()?;
            if d["items"].as_array()?.len() > 200 || more && s(&d["page_token"]).is_empty() {
                return None;
            }
            json!({"has_more":more,"page_token":d["page_token"],"items":d["items"]})
        }
        "cloudMedia" | "cloudFile" => {
            if !d["file_token"].is_null() && d["file_token"] != p["token"] {
                return None;
            }
            json!({"size":d["size_bytes"].as_u64().or(d["size"].as_u64())})
        }
        "documentMeta" => {
            let doc = &d["document"];
            if doc["document_id"] != p["documentId"]
                || doc["title"].as_str()?.encode_utf16().count() > 1000
            {
                return None;
            }
            json!({"documentId":doc["document_id"],"title":doc["title"],"revision":if doc["revision_id"].is_number(){doc["revision_id"].clone()}else{V::Null}})
        }
        "documentBody" => {
            if !d["content"].is_string() || s(&d["content"]).encode_utf16().count() > 24000 {
                return Some(fail("unsupported"));
            }
            json!({"content":d["content"]})
        }
        "getCalendar" => {
            if d["calendar_id"] != p["calendarId"]
                || !d["type"].is_string()
                || !d["role"].is_string()
            {
                return None;
            }
            if !matches!(s(&d["type"]), "primary" | "shared")
                || !matches!(s(&d["role"]), "owner" | "writer")
            {
                return Some(fail("permission"));
            }
            json!({"calendarId":p["calendarId"],"type":d["type"],"role":d["role"]})
        }
        "freeBusy" => return free_busy(p, d),
        "createEvent" => {
            if !token(s(&d["event"]["event_id"]), 1, 256) {
                return None;
            }
            json!({"eventId":d["event"]["event_id"]})
        }
        "inviteAttendees" => json!({"accepted":true}),
        "getEvent" => {
            let event = &d["event"];
            if event["event_id"] != p["eventId"] || event["status"] == "cancelled" {
                return None;
            }
            let mut data = json!({"eventId":p["eventId"],"calendarId":p["calendarId"],"summary":event["summary"].as_str()?,"startTimeSec":millis(&event["start_time"]["timestamp"])?,"endTimeSec":millis(&event["end_time"]["timestamp"])?,"timeZone":event["start_time"]["timezone"],"endTimeZone":event["end_time"]["timezone"]});
            if s(&event["app_link"]).starts_with("https://applink.feishu.cn/") {
                data["sourceUrl"] = event["app_link"].clone();
            }
            data
        }
        _ => return None,
    }))
}
