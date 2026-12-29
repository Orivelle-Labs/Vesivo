use super::*;
pub(super) const MAX_INT: i64 = 9_007_199_254_740_991;
pub(super) const ACTIONS: &[&str] = &[
    "reply",
    "search_documents",
    "create_tasks",
    "follow_up",
    "calendar_read",
    "calendar_create",
    "calendar_invite",
];
pub(super) const EXTERNAL: &[&str] = &[
    "documents_search",
    "documents_read",
    "messages_reply",
    "messages_react",
    "calendar_free_busy",
    "calendar_create",
];
pub(super) const WRITE: &[&str] = &["messages_reply", "messages_react", "calendar_create"];
pub(super) const MODEL_BYTES: usize = 24_000;
pub(super) static TOOLS: LazyLock<Vec<V>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("tools.json")).expect("embedded tool schemas")
});
pub(super) fn tools(only: Option<&str>) -> Vec<V> {
    TOOLS
        .iter()
        .filter(|t| only.is_none_or(|name| t["name"] == name))
        .cloned()
        .collect()
}
pub(super) fn tool_action(name: &str) -> Option<&'static str> {
    Some(match name {
        "documents_search" | "documents_read" => "search_documents",
        "messages_reply" | "messages_react" => "reply",
        "tasks_create" | "tasks_update" => "create_tasks",
        "calendar_free_busy" => "calendar_read",
        "calendar_create" => "calendar_create",
        _ => return None,
    })
}
pub(super) fn integer(x: &V, min: i64, max: i64) -> bool {
    x.as_i64().is_some_and(|i| i >= min && i <= max)
}
pub(super) fn future(x: &V, now: i64) -> bool {
    x.is_null() || integer(x, now + 1, MAX_INT)
}
pub(super) fn text(x: &V, max: usize) -> bool {
    let v = s(x);
    !v.trim().is_empty()
        && v.len() <= max
        && !v.bytes().any(|b| b < 32 && ![9, 10, 13].contains(&b))
}
pub(super) fn list(x: &V, predicate: impl Fn(&V) -> bool, max: usize) -> bool {
    let a = items(x);
    x.is_array()
        && a.len() <= max
        && a.iter()
            .enumerate()
            .all(|(idx, i)| predicate(i) && !a[..idx].contains(i))
}
fn token(x: &str, prefix: &str, max: usize) -> bool {
    x.strip_prefix(prefix).is_some_and(|id| {
        !id.is_empty()
            && id.len() <= max
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    })
}
pub(super) fn chat_id(v: &V) -> bool {
    token(s(v), "oc_", 156)
}
pub(super) fn reaction_type(v: &V) -> bool {
    token(s(v), "", 64)
}
pub(super) fn doc_id(v: &V) -> bool {
    token(s(v), "", 160)
}
pub(super) fn attendee_id(v: &V) -> bool {
    token(s(v), "ou_", 156)
}
pub(super) fn calendar_id(v: &V) -> bool {
    let x = s(v);
    x != "primary"
        && !x.is_empty()
        && x.len() <= 256
        && x.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.@-".contains(&b))
}
pub(super) fn fields(v: &V, required: &[&str], optional: &[&str]) -> Result<()> {
    valid(
        v.as_object().is_some_and(|o| {
            required.iter().all(|&k| o.contains_key(k))
                && o.keys()
                    .all(|k| required.contains(&k.as_str()) || optional.contains(&k.as_str()))
        }),
        "操作参数不完整或包含未支持的字段。",
    )
}
fn instant(v: &V) -> Option<i64> {
    let t = s(v);
    if t.len() > 80 {
        return None;
    }
    DateTime::parse_from_rfc3339(t)
        .or_else(|_| DateTime::parse_from_str(&t.replace('Z', "+00:00"), "%Y-%m-%dT%H:%M%:z"))
        .ok()
        .map(|dt| dt.timestamp_millis())
}
fn zone(v: &V) -> bool {
    crate::feishu::valid_timezone(s(v))
}
// The provider may choose only fields in tools.json. A thread ID is a
// private routing decision made by the core, never a model suggestion.
pub(super) fn validate_model_tool(name: &str, a: &V, now: i64) -> Result<()> {
    valid(a.get("threadId").is_none(), "模型不能指定回复话题。")?;
    validate_tool(name, a, now)
}

pub(super) fn validate_tool(name: &str, a: &V, now: i64) -> Result<()> {
    // Only the core can bind an observed symbol to the current incoming
    // message. The provider's tool schema never grants this capability.
    if name == "messages_react" {
        fields(a, &["chatId", "parentMessageId", "emojiType"], &[])?;
        return valid(
            chat_id(&a["chatId"])
                && token(s(&a["parentMessageId"]), "om_", 156)
                && reaction_type(&a["emojiType"]),
            "表情或原消息无效。",
        );
    }
    let Some(tool) = TOOLS.iter().find(|x| x["name"] == name) else {
        return fail("unsupported", "模型请求了未支持的工具。");
    };
    fields(
        a,
        &items(&tool["parameters"]["required"])
            .iter()
            .map(s)
            .collect::<Vec<_>>(),
        if name == "messages_reply" {
            &["threadId"]
        } else {
            &[]
        },
    )?;
    match name {
        "documents_search" => valid(
            text(&a["query"], 200)
                && list(&a["documentIds"], doc_id, 10)
                && !items(&a["documentIds"]).is_empty(),
            "文档查询或资料范围无效。",
        ),
        "documents_read" => valid(doc_id(&a["documentId"]), "文档标识无效。"),
        "messages_reply" => valid(
            chat_id(&a["chatId"])
                && valid_reply_text(&a["text"])
                && (a["parentMessageId"].is_null()
                    || token(s(&a["parentMessageId"]), "om_", usize::MAX))
                && a.get("threadId")
                    .is_none_or(|v| crate::topic::valid(v) && !a["parentMessageId"].is_null())
                && list(&a["sourceDocumentIds"], doc_id, 10),
            "回复目标、正文或来源无效。",
        ),
        "tasks_create" => valid(
            text(&a["title"], 240)
                && text(&a["instruction"], 4000)
                && text(&a["completionCriteria"], 4000)
                && stable_id(&a["businessKey"])
                && future(&a["dueAtMs"], now),
            "承诺任务需要明确事项、完成条件和有效时间。",
        ),
        "tasks_update" => valid(
            stable_id(&a["taskId"])
                && text(&a["title"], 240)
                && text(&a["completionCriteria"], 4000)
                && future(&a["dueAtMs"], now)
                && one_of(&a["status"], &["waiting_information", "completed"])
                && list(&a["completionMessageIds"], stable_id, 50),
            "任务变更或完成依据无效。",
        ),
        "tasks_wait" => valid(
            text(&a["reason"], 800)
                && (a["dueAtMs"].is_null() || integer(&a["dueAtMs"], now + 60000, now + 90 * DAY)),
            "等待原因或下次跟进时间无效。",
        ),
        "memory_search" => valid(text(&a["query"], 200), "记忆查询无效。"),
        "memory_remember" => valid(
            text(&a["text"], 2000)
                && list(&a["sourceMessageIds"], stable_id, 50)
                && !items(&a["sourceMessageIds"]).is_empty()
                && future(&a["expiresAtMs"], now),
            "记忆必须包含有效来源和适用时间。",
        ),
        "calendar_create" | "calendar_free_busy" => {
            let start = instant(&a["startTime"]);
            let end = instant(&a["endTime"]);
            valid(
                calendar_id(&a["calendarId"])
                    && start.is_some()
                    && end.is_some()
                    && zone(&a["timeZone"]),
                "日历、时间或时区无效。",
            )?;
            let (start, end) = (start.unwrap_or_default(), end.unwrap_or_default());
            valid(
                start >= now
                    && end > start
                    && end - start
                        <= if name == "calendar_create" {
                            8 * HOUR
                        } else {
                            14 * DAY
                        },
                "日程时间必须为有限未来范围。",
            )?;
            valid(
                name != "calendar_create"
                    || text(&a["summary"], 240) && list(&a["attendeeIds"], attendee_id, 20),
                "会议主题或参会人标识无效。",
            )
        }
        _ => fail("unsupported", "模型请求了未支持的工具。"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn closed_tool_surface() {
        assert_eq!(TOOLS.len(), 10);
        let mut a = json!({"chatId":"oc_c","text":"你好","sourceDocumentIds":[],"parentMessageId":"om_001"});
        assert!(validate_tool("messages_reply", &a, 0).is_ok());
        let mut threaded = merged(a.clone(), &json!({"threadId":"omt_123"}));
        assert!(validate_tool("messages_reply", &threaded, 0).is_ok());
        assert!(validate_model_tool("messages_reply", &threaded, 0).is_err());
        threaded["parentMessageId"] = V::Null;
        assert!(validate_tool("messages_reply", &threaded, 0).is_err());
        threaded["parentMessageId"] = json!("om_001");
        for id in [V::Null, json!(""), json!("omt_"), json!("om_invalid")] {
            threaded["threadId"] = id;
            assert!(validate_tool("messages_reply", &threaded, 0).is_err());
        }
        a["approvalId"] = json!("forged");
        assert!(validate_tool("messages_reply", &a, 0).is_err());
        assert!(validate_tool("messages_reconcile", &a, 0).is_err());
        let mut proposal =
            json!({"text":"试运行","sourceMessageIds":["om_one"],"expiresAtMs":null});
        assert!(validate_tool("memory_remember", &proposal, 0).is_ok());
        proposal["category"] = json!("preference");
        assert!(validate_tool("memory_remember", &proposal, 0).is_err());
        remove(&mut proposal, &["category"]);
        proposal["kind"] = json!("relationship");
        assert!(validate_tool("memory_remember", &proposal, 0).is_err());
        assert!(!list(&json!(["a", "a"]), doc_id, 10));
        assert!(!text(&json!("😀😀"), 7));
        assert!(!text(&json!("a\u{0001}"), 40));
    }
    #[test]
    fn open_ended_only_for_reply() {
        assert_eq!(
            policy_deadline(&json!({"expiresAtMs":null,"draftOnly":true,"actions":["reply"]})),
            i64::MAX
        );
        assert_eq!(
            policy_deadline(
                &json!({"expiresAtMs":null,"draftOnly":true,"actions":["reply","calendar_read"]})
            ),
            0
        );
        assert_eq!(
            policy_deadline(&json!({"draftOnly":true,"actions":["reply"]})),
            0
        );
    }
    #[test]
    fn calendar_limits() {
        let mut a = json!({"calendarId":"owner@host","startTime":"2031-05-14T09:00:00+08:00","endTime":"2031-05-14T10:00:00+08:00","timeZone":"UTC","attendeeIds":["ou_alice"],"summary":"例会"});
        assert!(validate_tool("calendar_create", &a, 0).is_ok());
        a["endTime"] = json!("2031-05-14T18:00:00+08:00");
        assert!(validate_tool("calendar_create", &a, 0).is_err());
    }
}
