use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductRequest {
    pub request_id: String,
    pub method: String,
    pub params: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_revision: Option<u64>,
}

#[derive(Debug, Clone)]
pub struct NativeError {
    pub kind: &'static str,
    pub message: &'static str,
}
impl NativeError {
    pub fn new(kind: &'static str, message: &'static str) -> Self {
        Self { kind, message }
    }
}
pub type NativeResult<T> = Result<T, NativeError>;
pub fn error_reply(id: &str, revision: u64, e: NativeError) -> Value {
    json!({"requestId":id,"revision":revision,"ok":false,"error":{"kind":e.kind,"message":e.message}})
}

fn decode<T: DeserializeOwned>(v: &Value) -> NativeResult<T> {
    serde_json::from_value(v.clone())
        .map_err(|_| NativeError::new("validation", "请求字段不符合当前客户端协议。"))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Prepare {
    accept_shared_storage: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Start {
    mode: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Discover {
    chat_type: String,
    page_token: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ChatUpdate {
    chat_id: String,
    selected: bool,
    paused: bool,
    marker: bool,
    actions: BTreeMap<String, bool>,
    decision: String,
    expires_at_ms: Option<u64>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Grant {
    chat_ids: Vec<String>,
    earliest_read_sec: u64,
    expires_at_ms: u64,
    max_windows_per_chat: u32,
    max_messages_per_window: u32,
    max_requests_per_window: u32,
    min_interval_ms: u64,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Revoke {
    grant_id: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ReadRun {
    grant_id: String,
    chat_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pause {
    paused: bool,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Preferences {
    appearance: String,
    default_marker: bool,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Messages {
    chat_id: String,
    offset: Option<u32>,
    limit: Option<u32>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Operations {
    offset: Option<u32>,
    limit: Option<u32>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Confirm {
    confirm: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModelSave {
    pub protocol: String,
    pub endpoint: String,
    pub model: String,
    pub api_key: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ModelTest {
    confirm_cost: bool,
}

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 160
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
}
fn chat_id(value: &str) -> bool {
    value.starts_with("oc_") && valid_id(value)
}
fn ensure(ok: bool) -> NativeResult<()> {
    if ok {
        Ok(())
    } else {
        Err(NativeError::new(
            "validation",
            "请求超出当前客户端允许的范围。",
        ))
    }
}

pub fn validate_request(r: &ProductRequest) -> NativeResult<()> {
    ensure(valid_id(&r.request_id))?;
    match r.method.as_str() {
        "snapshot"
        | "connection.openBrowser"
        | "connection.complete"
        | "connection.confirmIdentity"
        | "connection.cancel"
        | "connection.disconnect"
        | "data.deleteBodies"
        | "model.delete"
        | "app.quit" => {
            decode::<Empty>(&r.params)?;
        }
        "connection.prepare" => {
            let p: Prepare = decode(&r.params)?;
            let _ = p.accept_shared_storage;
        }
        "connection.start" => {
            let p: Start = decode(&r.params)?;
            ensure(["create", "restore"].contains(&p.mode.as_str()))?;
        }
        "chats.discover" => {
            let p: Discover = decode(&r.params)?;
            ensure(
                ["p2p", "group"].contains(&p.chat_type.as_str())
                    && p.page_token
                        .as_ref()
                        .is_none_or(|v| !v.is_empty() && v.len() <= 4096),
            )?;
        }
        "chats.update" => {
            let p: ChatUpdate = decode(&r.params)?;
            ensure(
                chat_id(&p.chat_id)
                    && ["allowed", "denied", "revoked"].contains(&p.decision.as_str())
                    && p.actions.keys().all(|k| {
                        ["read_context", "search_documents", "reply", "create_tasks"]
                            .contains(&k.as_str())
                    }),
            )?;
            let _ = (p.selected, p.paused, p.marker, p.expires_at_ms);
        }
        "reading.grant" => {
            let p: Grant = decode(&r.params)?;
            ensure(
                !p.chat_ids.is_empty()
                    && p.chat_ids.len() <= 50
                    && p.chat_ids.iter().all(|c| chat_id(c))
                    && p.earliest_read_sec > 0
                    && p.expires_at_ms > 0
                    && (1..=1000).contains(&p.max_windows_per_chat)
                    && (1..=1000).contains(&p.max_messages_per_window)
                    && (1..=100).contains(&p.max_requests_per_window)
                    && (1000..=86400000).contains(&p.min_interval_ms),
            )?;
        }
        "reading.revoke" => {
            let p: Revoke = decode(&r.params)?;
            ensure(valid_id(&p.grant_id))?;
        }
        "reading.run" => {
            let p: ReadRun = decode(&r.params)?;
            ensure(valid_id(&p.grant_id) && chat_id(&p.chat_id))?;
        }
        "runtime.pause" => {
            let p: Pause = decode(&r.params)?;
            let _ = p.paused;
        }
        "preferences.save" => {
            let p: Preferences = decode(&r.params)?;
            ensure(["system", "light", "dark"].contains(&p.appearance.as_str()))?;
            let _ = p.default_marker;
        }
        "data.messages" => {
            let p: Messages = decode(&r.params)?;
            ensure(
                chat_id(&p.chat_id)
                    && p.limit.is_none_or(|v| (1..=100).contains(&v))
                    && p.offset.is_none_or(|v| v <= 10000000),
            )?;
        }
        "data.operations" => {
            let p: Operations = decode(&r.params)?;
            ensure(
                p.limit.is_none_or(|v| (1..=100).contains(&v))
                    && p.offset.is_none_or(|v| v <= 10000000),
            )?;
        }
        "data.clearConfiguration" | "data.eraseAll" => {
            let p: Confirm = decode(&r.params)?;
            ensure(
                p.confirm
                    == if r.method == "data.eraseAll" {
                        "ERASE_ALL_LOCAL_DATA"
                    } else {
                        "CLEAR_LOCAL_CONFIGURATION"
                    },
            )?;
        }
        "model.save" => {
            let p: ModelSave = decode(&r.params)?;
            ensure(
                p.protocol == "openai-chat-completions"
                    && !p.model.trim().is_empty()
                    && p.model.len() <= 256
                    && !p.model.chars().any(char::is_control)
                    && p.endpoint.len() <= 2048
                    && p.api_key.as_ref().is_none_or(|k| {
                        !k.is_empty() && k.len() <= 8192 && !k.chars().any(char::is_control)
                    }),
            )?;
        }
        "model.test" => {
            let p: ModelTest = decode(&r.params)?;
            ensure(p.confirm_cost)?;
        }
        _ => return Err(NativeError::new("unsupported", "第二阶段未开放此能力。")),
    }
    if !["snapshot", "data.messages", "data.operations", "app.quit"].contains(&r.method.as_str()) {
        ensure(r.expected_revision.is_some())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn request(method: &str, params: Value) -> ProductRequest {
        ProductRequest {
            request_id: "test-1".into(),
            method: method.into(),
            params,
            expected_revision: Some(1),
        }
    }
    #[test]
    fn rejects_arbitrary_commands_and_internal_capabilities() {
        for m in [
            "shell",
            "api",
            "sendText",
            "runtime.shutdown",
            "native.bump",
            "runtime.sleep",
        ] {
            assert!(validate_request(&request(m, json!({}))).is_err());
        }
    }
    #[test]
    fn rejects_extra_fields_and_permission_injection() {
        assert!(
            validate_request(&request(
                "connection.openBrowser",
                json!({"url":"https://evil.test"})
            ))
            .is_err()
        );
        assert!(validate_request(&request("chats.update",json!({"chatId":"oc_x","selected":true,"paused":false,"marker":false,"actions":{"admin":true},"decision":"allowed","expiresAtMs":null}))).is_err());
    }
    #[test]
    fn requires_exact_cost_consent_and_revisions() {
        assert!(validate_request(&request("model.test", json!({"confirmCost":false}))).is_err());
        let mut r = request("model.delete", json!({}));
        r.expected_revision = None;
        assert!(validate_request(&r).is_err());
    }
    #[test]
    fn invalid_types_and_unbounded_reading_are_rejected() {
        assert!(validate_request(&request("runtime.pause", json!({"paused":"yes"}))).is_err());
        assert!(validate_request(&request("reading.grant",json!({"chatIds":["oc_x"],"earliestReadSec":1,"expiresAtMs":2,"maxWindowsPerChat":999999,"maxMessagesPerWindow":1,"maxRequestsPerWindow":1,"minIntervalMs":1000}))).is_err());
    }
}
