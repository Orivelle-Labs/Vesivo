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
    pub(crate) http_diagnostic: Option<crate::http_rejection::HttpDiagnostic>,
    pub(crate) api_local_diagnostic: Option<crate::agent_model::ApiLocalDiagnostic>,
    pub(crate) protocol_diagnostic: Option<vesivo_core::ModelProtocolDiagnostic>,
}
impl NativeError {
    pub fn new(kind: &'static str, message: &'static str) -> Self {
        Self {
            kind,
            message,
            http_diagnostic: None,
            api_local_diagnostic: None,
            protocol_diagnostic: None,
        }
    }
    pub(crate) fn with_protocol_diagnostic(
        mut self,
        diagnostic: vesivo_core::ModelProtocolDiagnostic,
    ) -> Self {
        self.protocol_diagnostic = Some(diagnostic);
        self
    }
    pub(crate) fn with_http_diagnostic(
        mut self,
        diagnostic: crate::http_rejection::HttpDiagnostic,
    ) -> Self {
        self.http_diagnostic = Some(diagnostic);
        self
    }
    pub(crate) fn with_api_local_diagnostic(
        mut self,
        diagnostic: crate::agent_model::ApiLocalDiagnostic,
    ) -> Self {
        self.api_local_diagnostic = Some(diagnostic);
        self
    }
    pub(crate) fn private_model_error(&self) -> Value {
        let mut value = json!({"kind":self.kind,"message":self.message});
        if let Some(diagnostic) = self.http_diagnostic {
            value["httpDiagnostic"] = json!(diagnostic);
        }
        if let Some(diagnostic) = self.protocol_diagnostic {
            value["protocolDiagnostic"] = json!(diagnostic);
        }
        value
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
    accept_independent_storage: bool,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Start {
    mode: String,
    #[serde(default)]
    require_dpop: bool,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ArchivePreparation {
    attempt_id: String,
    confirm: bool,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Discover {
    chat_type: String,
    #[serde(default)]
    recent: bool,
    page_token: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ChatUpdate {
    processing: Option<String>,
    read_mode: Option<String>,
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
    scope: Option<String>,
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
    restore_message_id: Option<String>,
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
    automatic_updates: Option<bool>,
    close_behavior: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Messages {
    chat_id: String,
    thread_id: Option<String>,
    query: Option<String>,
    hit_index: Option<u32>,
    anchor_message_id: Option<String>,
    summary: Option<Value>,
    offset: Option<u32>,
    limit: Option<u32>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Topics {
    chat_id: String,
    thread_id: Option<String>,
    filter: Option<String>,
    query: Option<String>,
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
#[derive(Clone, Default, PartialEq, Eq, serde::Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ModelRoutes {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reply: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub learning: Option<String>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelPurpose {
    Default,
    Reply,
    Task,
    Review,
    Learning,
}
impl ModelRoutes {
    pub fn iter(&self) -> impl Iterator<Item = &str> {
        [&self.reply, &self.task, &self.review, &self.learning]
            .into_iter()
            .filter_map(|v| v.as_deref())
    }
    pub fn valid(&self) -> bool {
        self.iter().all(crate::model::valid_model)
    }
    pub fn select(self, purpose: ModelPurpose) -> Option<String> {
        match purpose {
            ModelPurpose::Default => None,
            ModelPurpose::Reply => self.reply,
            ModelPurpose::Task => self.task,
            ModelPurpose::Review => self.review,
            ModelPurpose::Learning => self.learning,
        }
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModelSave {
    #[serde(default)]
    pub models: ModelRoutes,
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
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModelList {
    #[serde(default)]
    pub background: bool,
    pub endpoint: Option<String>,
    pub api_key: Option<String>,
    pub model_fingerprint: Option<String>,
    pub attempt_id: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlanSave {
    pub catalog_id: String,
    pub model: String,
    #[serde(default)]
    pub models: ModelRoutes,
}
#[cfg(test)]
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CodexInspect {
    pub installation_id: String,
    pub confirm_local_access: bool,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LoginStart {
    #[serde(default)]
    pub new_account: bool,
    pub confirm_independent_login: bool,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LoginAttempt {
    pub attempt_id: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[cfg(test)]
pub struct CodexSave {
    #[serde(default)]
    pub models: ModelRoutes,
    pub inspection_id: String,
    pub model: String,
    pub accept_local_instructions: bool,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AgentPolicy {
    chat_id: Option<String>,
    enabled: bool,
    expires_at_ms: u64,
    read_grant_id: String,
    model_consent: bool,
    actions: Vec<String>,
    document_ids: Vec<String>,
    document_sources: BTreeMap<String, String>,
    disclosure_document_ids: Vec<String>,
    calendar_id: Option<String>,
    attendee_ids: Vec<String>,
}
fn text(v: &Value, max: usize) -> bool {
    v.as_str()
        .is_some_and(|s| !s.trim().is_empty() && s.len() <= max && !s.contains('\0'))
}
fn ids(v: &Value, max: usize, f: impl Fn(&str) -> bool) -> bool {
    v.as_array().is_some_and(|a| {
        a.len() <= max
            && a.iter().all(|v| v.as_str().is_some_and(&f))
            && a.iter()
                .map(Value::to_string)
                .collect::<std::collections::HashSet<_>>()
                .len()
                == a.len()
    })
}
fn fields(v: &Value, names: &[&str]) -> NativeResult<()> {
    ensure(v.as_object().is_some_and(|o| {
        o.keys().all(|k| names.contains(&k.as_str())) && names.iter().all(|k| o.contains_key(*k))
    }))
}
fn document_source(id: &str, source: &str) -> bool {
    url::Url::parse(source).is_ok_and(|u| {
        u.scheme() == "https"
            && u.host_str()
                .is_some_and(|h| h == "feishu.cn" || h.ends_with(".feishu.cn"))
            && u.username().is_empty()
            && u.password().is_none()
            && u.port().is_none()
            && u.query().is_none()
            && u.fragment().is_none()
            && u.path() == format!("/docx/{id}")
    })
}
fn wiki_source(source: &str) -> bool {
    source.len() <= 2048
        && url::Url::parse(source).is_ok_and(|u| {
            u.scheme() == "https"
                && u.as_str() == source
                && u.host_str()
                    .is_some_and(|h| h == "feishu.cn" || h.ends_with(".feishu.cn"))
                && u.username().is_empty()
                && u.password().is_none()
                && u.port().is_none()
                && u.query().is_none()
                && u.fragment().is_none()
                && u.path().strip_prefix("/wiki/").is_some_and(|token| {
                    (8..=128).contains(&token.len())
                        && token
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
                })
        })
}
fn memory_category(value: &Value) -> bool {
    value
        .as_str()
        .is_some_and(vesivo_core::valid_memory_category)
}

fn memory_scope(p: &Value) -> bool {
    ids(&p["allowedChatIds"], 50, chat_id)
        && match p["scope"].as_str() {
            Some("chat") => true,
            Some("global") => p["allowedChatIds"].as_array().is_some_and(Vec::is_empty),
            _ => false,
        }
}

fn validate_agent(method: &str, p: &Value) -> NativeResult<()> {
    match method {
        "agent.focusSave" => {
            fields(
                p,
                &[
                    "chatId",
                    "instruction",
                    "role",
                    "notify",
                    "link",
                    "until",
                    "modelFingerprint",
                ],
            )?;
            ensure(
                p["chatId"].as_str().is_some_and(chat_id)
                    && (p["instruction"] == "" || text(&p["instruction"], 1600))
                    && (p["role"] == "" || text(&p["role"], 600))
                    && p["notify"].is_boolean()
                    && p["link"].is_boolean()
                    && (p["until"].is_null() || p["until"].is_u64())
                    && p["modelFingerprint"]
                        .as_str()
                        .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())),
            )?;
        }
        "agent.focusManage" => {
            fields(p, &["chatId", "action"])?;
            ensure(
                p["chatId"].as_str().is_some_and(chat_id)
                    && matches!(p["action"].as_str(), Some("remove" | "retry")),
            )?;
        }
        "agent.focusAction" => {
            fields(p, &["itemId", "version", "action"])?;
            ensure(
                p["itemId"].as_str().is_some_and(valid_id)
                    && p["version"].as_u64().is_some_and(|n| n > 0)
                    && matches!(
                        p["action"].as_str(),
                        Some(
                            "seen"
                                | "track"
                                | "ignore"
                                | "restore"
                                | "useful"
                                | "irrelevant"
                                | "draft"
                                | "delete"
                        )
                    ),
            )?;
        }
        "agent.focusList" | "agent.focusSource" => {
            if method == "agent.focusList" {
                if let Some(chat) = p.get("chatId") {
                    fields(p, &["day", "offset", "chatId"])?;
                    ensure(chat.as_str().is_some_and(chat_id))?;
                } else {
                    fields(p, &["day", "offset"])?;
                }
                ensure(p["offset"].as_u64().is_some_and(|n| n <= 10_000_000))?;
            } else {
                fields(p, &["day", "itemId"])?;
                ensure(p["itemId"].as_str().is_some_and(valid_id))?;
            }
            ensure(p["day"].as_str().is_some_and(|s| {
                s.is_empty()
                    || s.len() == 10
                        && s.bytes().enumerate().all(|(i, b)| {
                            if i == 4 || i == 7 {
                                b == b'-'
                            } else {
                                b.is_ascii_digit()
                            }
                        })
            }))?;
        }
        "agent.learnNow" => {
            if let Some(selection) = p.get("selection") {
                fields(p, &["modelFingerprint", "selection"])?;
                ensure(vesivo_core::valid_summary_selection(selection))?;
            } else if let Some(token) = p.get("confirmation") {
                fields(p, &["modelFingerprint", "confirmation"])?;
                ensure(
                    token
                        .as_str()
                        .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())),
                )?;
            } else {
                fields(p, &["modelFingerprint"])?;
            }
            ensure(
                p["modelFingerprint"]
                    .as_str()
                    .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())),
            )?;
        }
        "agent.learning" => {
            let mut keys = vec!["enabled", "hour", "weekDay", "modelFingerprint"];
            keys.extend(
                ["scheduled", "weekly", "weeklyHour", "includeImages"]
                    .into_iter()
                    .filter(|k| p.get(*k).is_some()),
            );
            fields(p, &keys)?;
            ensure(
                p["enabled"].is_boolean()
                    && p.get("scheduled").is_none_or(Value::is_boolean)
                    && p.get("includeImages").is_none_or(Value::is_boolean)
                    && (p["includeImages"] != true || p["enabled"] == true)
                    && p.get("weekly").is_none_or(Value::is_boolean)
                    && p.get("weeklyHour")
                        .is_none_or(|x| x.as_u64().is_some_and(|n| n < 24))
                    && p["hour"].as_u64().is_some_and(|n| n < 24)
                    && p["weekDay"].as_u64().is_some_and(|n| n < 7)
                    && if p["enabled"] == true {
                        p["modelFingerprint"].as_str().is_some_and(|s| {
                            s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
                        })
                    } else {
                        p["modelFingerprint"].is_null()
                    },
            )?;
        }
        m if m.starts_with("communication.") => {
            ensure(vesivo_core::valid_communication_request(m, p))?
        }
        "memory.organize" => {
            fields(p, &["modelFingerprint", "memoryVersion"])?;
            ensure(
                vesivo_core::stable_id(&p["memoryVersion"])
                    && p["modelFingerprint"].as_str().is_some_and(|s| {
                        s.len() == 64
                            && s.bytes()
                                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
                    }),
            )?;
        }
        "memory.resolve" => ensure(vesivo_core::valid_memory_resolution(p))?,
        "memory.manage" => {
            let mut names = vec!["memoryId", "action"];
            if let Some(version) = p.get("memoryVersion") {
                names.push("memoryVersion");
                ensure(
                    version.as_str().is_some_and(valid_id)
                        && matches!(
                            p["action"].as_str(),
                            Some("enable" | "disable" | "global" | "chat")
                        ),
                )?;
            }
            if p.get("category").is_some() {
                names.extend(["category", "text"]);
                ensure(
                    p["action"] == "confirm"
                        && memory_category(&p["category"])
                        && text(&p["text"], 2000),
                )?;
            }
            if p.get("scope").is_some() {
                names.extend(["scope", "allowedChatIds"]);
                ensure(p["action"] == "confirm" && memory_scope(p))?;
            }
            fields(p, &names)?;
            ensure(
                p["memoryId"].as_str().is_some_and(valid_id)
                    && matches!(
                        p["action"].as_str(),
                        Some("confirm" | "dismiss" | "enable" | "disable" | "global" | "chat")
                    ),
            )?;
        }
        "agent.configure" => {
            fields(p, &["enabled"])?;
            ensure(p["enabled"].is_boolean())?;
        }
        "agent.policy.inherit" => {
            fields(p, &["chatId"])?;
            ensure(p["chatId"].as_str().is_some_and(chat_id))?;
        }
        "agent.replies" => {
            if let Some(value) = p.get("cloudDocuments") {
                fields(p, &["scope", "delivery", "cloudDocuments"])?;
                ensure(value.is_boolean())?;
            } else {
                fields(p, &["scope", "delivery"])?;
            }
            ensure(
                matches!(p["scope"].as_str(), Some("both" | "direct" | "mentioned"))
                    && matches!(p["delivery"].as_str(), Some("review" | "auto")),
            )?;
        }
        "agent.drafts" => {
            fields(p, &["grantId", "modelFingerprint", "confirm"])?;
            ensure(
                p["confirm"] == true
                    && p["grantId"].as_str().is_some_and(valid_id)
                    && p["modelFingerprint"].as_str().is_some_and(|s| {
                        s.len() == 64
                            && s.bytes()
                                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                    }),
            )?;
        }
        "agent.policy.save" => {
            let a: AgentPolicy = decode(p)?;
            ensure(a.chat_id.as_deref().is_some_and(chat_id))?;
            ensure(
                a.expires_at_ms > 0
                    && valid_id(&a.read_grant_id)
                    && a.actions.len() <= 7
                    && a.actions.iter().all(|s| {
                        [
                            "reply",
                            "search_documents",
                            "create_tasks",
                            "follow_up",
                            "calendar_read",
                            "calendar_create",
                            "calendar_invite",
                        ]
                        .contains(&s.as_str())
                    })
                    && a.actions
                        .iter()
                        .collect::<std::collections::HashSet<_>>()
                        .len()
                        == a.actions.len()
                    && a.document_ids.len() <= 10
                    && a.document_ids.iter().all(|s| valid_id(s))
                    && a.disclosure_document_ids.len() <= 10
                    && a.disclosure_document_ids
                        .iter()
                        .all(|s| a.document_ids.contains(s))
                    && a.document_sources.len() <= 10
                    && a.document_sources.iter().all(|(id, s)| {
                        a.document_ids.contains(id)
                            && s.len() <= 2048
                            && (document_source(id, s) || wiki_source(s))
                    })
                    && a.document_sources
                        .values()
                        .filter(|s| wiki_source(s))
                        .count()
                        <= 1
                    && a.attendee_ids.len() <= 20
                    && a.attendee_ids
                        .iter()
                        .all(|s| s.starts_with("ou_") && valid_id(s))
                    && a.calendar_id.as_ref().is_none_or(|s| {
                        !s.is_empty()
                            && s.len() <= 256
                            && s != "primary"
                            && s.bytes()
                                .all(|b| b.is_ascii_alphanumeric() || b"_-.@".contains(&b))
                    }),
            )?;
            let _ = (a.enabled, a.model_consent);
        }
        "agent.policy.revoke" => {
            fields(p, &["policyId"])?;
            ensure(p["policyId"].as_str().is_some_and(valid_id))?;
        }
        "agent.takeover" => {
            if let Some(draft) = p.get("draft") {
                fields(p, &["chatId", "takenOver", "draft"])?;
                fields(draft, &["taskId", "version"])?;
                ensure(
                    p["takenOver"] == false
                        && draft["taskId"].as_str().is_some_and(valid_id)
                        && draft["version"].is_u64(),
                )?;
            } else {
                fields(p, &["chatId", "takenOver"])?;
            }
            ensure(p["chatId"].as_str().is_some_and(chat_id) && p["takenOver"].is_boolean())?;
        }
        "tasks.local" => ensure(vesivo_core::valid_local_task_change(p))?,
        "tasks.deleteCompleted" => ensure(vesivo_core::valid_completed_deletion(p))?,
        "tasks.delegate" => ensure(vesivo_core::valid_delegation_request(p))?,
        "tasks.create" => {
            fields(
                p,
                &[
                    "chatId",
                    "title",
                    "instruction",
                    "dueAtMs",
                    "completionCriteria",
                ],
            )?;
            ensure(
                p["chatId"].as_str().is_some_and(chat_id)
                    && text(&p["title"], 240)
                    && text(&p["instruction"], 4000)
                    && text(&p["completionCriteria"], 4000)
                    && (p["dueAtMs"].is_null() || p["dueAtMs"].as_u64().is_some()),
            )?;
        }
        "tasks.update" => {
            fields(p, &["taskId", "title", "dueAtMs", "completionCriteria"])?;
            ensure(
                p["taskId"].as_str().is_some_and(valid_id)
                    && text(&p["title"], 240)
                    && text(&p["completionCriteria"], 4000)
                    && (p["dueAtMs"].is_null() || p["dueAtMs"].as_u64().is_some()),
            )?;
        }
        "tasks.control" => {
            fields(p, &["taskId", "action"])?;
            ensure(
                p["taskId"].as_str().is_some_and(valid_id)
                    && p["action"]
                        .as_str()
                        .is_some_and(|s| ["pause", "resume", "cancel", "complete"].contains(&s)),
            )?;
        }
        "tasks.get" => {
            fields(p, &["taskId"])?;
            ensure(p["taskId"].as_str().is_some_and(valid_id))?;
        }
        "tasks.capture" => {
            if let Some(title) = p.get("title") {
                fields(p, &["chatId", "messageId", "title"])?;
                ensure(text(title, 240))?;
            } else {
                fields(p, &["chatId", "messageId"])?;
            }
            ensure(
                p["chatId"].as_str().is_some_and(chat_id)
                    && p["messageId"]
                        .as_str()
                        .is_some_and(|v| v.starts_with("om_") && valid_id(v)),
            )?;
        }
        "tasks.handled" => match p["action"].as_str() {
            Some("close") => {
                fields(p, &["action", "chatId"])?;
                ensure(p["chatId"].as_str().is_some_and(chat_id))?;
            }
            Some("clear") => fields(p, &["action"])?,
            Some("undo") => {
                fields(p, &["action", "changeId"])?;
                ensure(p["changeId"].as_str().is_some_and(valid_id))?;
            }
            _ => return ensure(false),
        },
        "tasks.inbox" => {
            fields(p, &["taskId", "version", "action", "note"])?;
            ensure(
                p["taskId"].as_str().is_some_and(valid_id)
                    && p["version"].is_u64()
                    && match p["action"].as_str() {
                        Some("answer") => text(&p["note"], 1000),
                        Some("track") => text(&p["note"], 240),
                        Some(
                            "save" | "dismiss" | "redraft" | "takeover" | "replied" | "handled",
                        ) => p["note"] == "",
                        _ => false,
                    },
            )?;
        }
        "memory.list" if p["section"] == "source" || p["section"] == "proposal" => {
            fields(p, &["section", "memoryId"])?;
            ensure(p["memoryId"].as_str().is_some_and(valid_id))?;
        }
        "tasks.work" | "tasks.list" | "memory.list" => {
            let mut page = p.clone();
            if let Some(section) = page.as_object_mut().and_then(|o| o.remove("section")) {
                ensure(
                    method == "memory.list"
                        && matches!(section.as_str(), Some("proposals" | "samples")),
                )?;
            }
            let p: Operations = decode(&page)?;
            ensure(
                p.limit.is_none_or(|v| (1..=100).contains(&v))
                    && p.offset.is_none_or(|v| v <= 10000000),
            )?;
        }
        "approvals.decide" if p["decision"] == "rewrite" => {
            fields(p, &["approvalId", "decision", "replyText", "instruction"])?;
            ensure(
                p["approvalId"].as_str().is_some_and(valid_id)
                    && vesivo_core::valid_reply_text(&p["replyText"])
                    && text(&p["instruction"], 1000),
            )?;
        }
        "approvals.decide" => {
            let mut base = p.clone();
            if let Some(o) = base.as_object_mut() {
                if let Some(body) = o.remove("replyText") {
                    ensure(p["decision"] == "approve" && vesivo_core::valid_reply_text(&body))?;
                }
                if let Some(review) = o.remove("review") {
                    ensure(review.is_boolean() && p.get("replyText").is_some())?;
                }
            }
            fields(&base, &["approvalId", "decision"])?;
            ensure(
                p["approvalId"].as_str().is_some_and(valid_id)
                    && p["decision"]
                        .as_str()
                        .is_some_and(|s| ["approve", "reject", "recheck"].contains(&s)),
            )?;
        }
        "memory.save" => {
            let mut q = p.clone();
            if let Some(o) = q.as_object_mut() {
                o.remove("memoryId");
                if o.remove("scope").is_some() {
                    ensure(memory_scope(p))?;
                }
            }
            fields(
                &q,
                &[
                    "chatId",
                    "text",
                    "category",
                    "expiresAtMs",
                    "allowedChatIds",
                ],
            )?;
            ensure(memory_category(&p["category"]))?;
            ensure(
                p.get("memoryId")
                    .is_none_or(|s| s.as_str().is_some_and(valid_id))
                    && p["chatId"].as_str().is_some_and(chat_id)
                    && text(&p["text"], 2000)
                    && (p["expiresAtMs"].is_null() || p["expiresAtMs"].as_u64().is_some())
                    && ids(&p["allowedChatIds"], 50, chat_id),
            )?;
        }
        "memory.delete" => {
            fields(p, &["memoryId"])?;
            ensure(p["memoryId"].as_str().is_some_and(valid_id))?;
        }
        _ => return Err(NativeError::new("unsupported", "当前客户端未开放此能力。")),
    }
    Ok(())
}

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 160
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.:".contains(&b))
}
fn chat_id(value: &str) -> bool {
    value.starts_with("oc_") && valid_id(value)
}
fn topic_query(q: &str) -> bool {
    q.chars().count() <= 80 && !q.chars().any(char::is_control)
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
        m if m.starts_with("diagnostics.") => {
            return ensure(
                vesivo_core::valid_diagnostic_request(m, &r.params)
                    && r.expected_revision.is_none(),
            );
        }
        "update.check" => {
            decode::<Empty>(&r.params)?;
            return Ok(());
        }
        "update.cancel" => {
            fields(&r.params, &["downloadId"])?;
            return ensure(
                r.params["downloadId"]
                    .as_str()
                    .is_some_and(|id| uuid::Uuid::parse_str(id).is_ok()),
            );
        }
        "update.download" | "update.install" => {
            fields(&r.params, &["version", "confirm"])?;
            return ensure(
                uuid::Uuid::parse_str(&r.request_id).is_ok()
                    && r.params["confirm"] == true
                    && r.params["version"]
                        .as_str()
                        .is_some_and(|s| crate::updates::version(s).is_ok()),
            );
        }
        "snapshot"
        | "connection.openBrowser"
        | "connection.complete"
        | "connection.confirmIdentity"
        | "connection.cancel"
        | "connection.disconnect"
        | "data.deleteBodies"
        | "model.delete" => {
            decode::<Empty>(&r.params)?;
        }
        "connection.prepare" => {
            let p: Prepare = decode(&r.params)?;
            ensure(p.accept_independent_storage)?;
        }
        "connection.start" => {
            let p: Start = decode(&r.params)?;
            ensure(["create", "restore", "reauthorize", "replaceApp"].contains(&p.mode.as_str()))?;
            ensure(r.params.get("requireDpop").is_none() || p.require_dpop && p.mode != "restore")?;
        }
        "connection.archivePreparation" => {
            let p: ArchivePreparation = decode(&r.params)?;
            ensure(p.confirm && uuid::Uuid::parse_str(&p.attempt_id).is_ok())?;
        }
        "connection.authorizeTools" => {
            fields(&r.params, &["capabilities", "confirm"])?;
            ensure(
                r.params["confirm"] == true
                    && ids(&r.params["capabilities"], 15, |s| {
                        [
                            "reactions",
                            "message_search",
                            "documents",
                            "document_media",
                            "legacy_docs",
                            "spreadsheets",
                            "bases",
                            "cloud_files",
                            "presentations",
                            "presentation_images",
                            "wiki_nodes",
                            "reply",
                            "calendar_read",
                            "calendar_create",
                            "calendar_invite",
                        ]
                        .contains(&s)
                    })
                    && r.params["capabilities"]
                        .as_array()
                        .is_some_and(|a| !a.is_empty()),
            )?;
        }
        "documents.resolveWiki" => {
            fields(&r.params, &["sourceUrl", "confirm"])?;
            ensure(
                r.params["confirm"] == true
                    && r.params["sourceUrl"].as_str().is_some_and(wiki_source),
            )?;
        }
        "chats.discover" => {
            let p: Discover = decode(&r.params)?;
            ensure(r.params.get("recent").is_none() || p.recent)?;
            ensure(
                (["p2p", "group"].contains(&p.chat_type.as_str())
                    || (p.recent && p.chat_type == "all"))
                    && p.page_token
                        .as_ref()
                        .is_none_or(|v| !v.is_empty() && v.len() <= 4096),
            )?;
        }
        "chats.markRead" => {
            fields(&r.params, &["chatId", "activityId"])?;
            ensure(
                r.params["chatId"].as_str().is_some_and(chat_id)
                    && r.params["activityId"]
                        .as_str()
                        .is_some_and(|id| uuid::Uuid::parse_str(id).is_ok()),
            )?;
        }
        "chats.pin" => ensure(vesivo_core::valid_chat_pin(&r.params))?,
        "chats.update" => {
            let p: ChatUpdate = decode(&r.params)?;
            ensure(
                r.params.get("processing").is_none()
                    || (p.selected
                        && p.decision == "allowed"
                        && matches!(p.processing.as_deref(), Some("inherit" | "off"))),
            )?;
            ensure(
                r.params.get("readMode").is_none()
                    || matches!(p.read_mode.as_deref(), Some("inherit" | "off")),
            )?;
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
        "reading.inbox" => {
            let p = &r.params;
            if let Some(grant) = p.get("extendGrantId") {
                fields(
                    p,
                    &["confirm", "drafts", "modelFingerprint", "extendGrantId"],
                )?;
                ensure(grant.as_str().is_some_and(valid_id) && p["drafts"] == false)?;
            } else {
                fields(p, &["confirm", "drafts", "modelFingerprint"])?;
            }
            ensure(p["confirm"] == true && p["drafts"].is_boolean())?;
            ensure(if p["drafts"] == true {
                p["modelFingerprint"].as_str().is_some_and(|s| {
                    s.len() == 64
                        && s.bytes()
                            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                })
            } else {
                p["modelFingerprint"].is_null()
            })?;
        }
        "reading.grant" => {
            let p: Grant = decode(&r.params)?;
            ensure(match p.scope.as_deref() {
                Some("chat") => p.chat_ids.len() == 1,
                None => r.params.get("scope").is_none() && !p.chat_ids.is_empty(),
                _ => false,
            })?;
            ensure(
                p.chat_ids.len() <= 50
                    && p.chat_ids.iter().all(|c| chat_id(c))
                    && p.earliest_read_sec > 0
                    && p.expires_at_ms > 0
                    && (1..=1000).contains(&p.max_windows_per_chat)
                    && (1..=1000).contains(&p.max_messages_per_window)
                    && (1..=100).contains(&p.max_requests_per_window)
                    && (1000..=86400000).contains(&p.min_interval_ms),
            )?;
        }
        "reading.mentions" => {
            fields(&r.params, &["enabled"])?;
            ensure(r.params["enabled"].is_boolean())?;
        }
        "reading.pause" => {
            fields(&r.params, &["grantId", "paused"])?;
            ensure(
                r.params["grantId"].as_str().is_some_and(valid_id)
                    && r.params["paused"].is_boolean(),
            )?;
        }
        "reading.revoke" => {
            let p: Revoke = decode(&r.params)?;
            ensure(valid_id(&p.grant_id))?;
        }
        "reading.run" => {
            let p: ReadRun = decode(&r.params)?;
            ensure(
                valid_id(&p.grant_id)
                    && chat_id(&p.chat_id)
                    && (r.params.get("restoreMessageId").is_none()
                        || p.restore_message_id.as_deref().is_some_and(|id| {
                            id.starts_with("om_") && id.len() > 3 && valid_id(id)
                        })),
            )?;
        }
        "runtime.pause" => {
            let p: Pause = decode(&r.params)?;
            let _ = p.paused;
        }
        "preferences.save" => {
            let p: Preferences = decode(&r.params)?;
            ensure(["system", "light", "dark"].contains(&p.appearance.as_str()))?;
            ensure(
                r.params.get("closeBehavior").is_none()
                    || matches!(p.close_behavior.as_deref(), Some("keep_running" | "quit")),
            )?;
            let _ = (p.default_marker, p.automatic_updates);
        }
        "data.topics" => {
            let p: Topics = decode(&r.params)?;
            ensure(
                chat_id(&p.chat_id)
                    && r.params
                        .as_object()
                        .is_some_and(|obj| !obj.values().any(Value::is_null))
                    && p.filter
                        .as_deref()
                        .is_none_or(|v| matches!(v, "all" | "at" | "pending" | "mine"))
                    && p.query.as_deref().is_none_or(topic_query)
                    && (p.thread_id.is_none()
                        || p.offset.is_none()
                            && vesivo_core::valid_thread_id(&r.params["threadId"]))
                    && p.limit.is_none_or(|v| (1..=100).contains(&v))
                    && p.offset.is_none_or(|v| v <= 10000000),
            )?;
        }
        "data.messages" => {
            let p: Messages = decode(&r.params)?;
            if r.params.get("summary").is_some() {
                fields(&r.params, &["chatId", "summary"])?;
                ensure(
                    p.summary
                        .as_ref()
                        .is_some_and(vesivo_core::valid_summary_filter),
                )?;
            }
            let locate = p.query.is_some() || p.anchor_message_id.is_some();
            ensure(
                chat_id(&p.chat_id)
                    && r.params
                        .as_object()
                        .is_some_and(|obj| !obj.values().any(Value::is_null))
                    && (p.thread_id.is_none()
                        || vesivo_core::valid_thread_id(&r.params["threadId"]))
                    && (!locate || p.thread_id.is_some() && p.offset.is_none())
                    && p.query
                        .as_deref()
                        .is_none_or(|q| !q.trim().is_empty() && topic_query(q))
                    && p.hit_index
                        .is_none_or(|i| p.query.is_some() && i <= 10000000)
                    && p.anchor_message_id.as_deref().is_none_or(|id| {
                        p.query.is_none()
                            && id.strip_prefix("om_").is_some_and(|suffix| {
                                !suffix.is_empty()
                                    && id.len() <= 160
                                    && suffix.bytes().all(|c| {
                                        c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-')
                                    })
                            })
                    })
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
                p.protocol == "openai-responses"
                    && crate::model::valid_model(&p.model)
                    && p.models.valid()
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
        "model.list" => {
            ensure(r.params.is_object())?;
            let p: ModelList = decode(&r.params)?;
            if p.background {
                ensure(p.endpoint.is_some() && p.model_fingerprint.is_some())?;
            }
            ensure(
                match (&p.endpoint, &p.api_key, &p.model_fingerprint, &p.attempt_id) {
                    (Some(e), Some(k), None, None) => {
                        e.len() <= 2048 && crate::model::valid_key(k.as_bytes())
                    }
                    (_, None, Some(f), None) => {
                        f.len() == 64
                            && f.bytes().all(|b| b.is_ascii_hexdigit())
                            && p.endpoint.is_none_or(|e| e.len() <= 2048)
                    }
                    (None, None, None, Some(id)) => uuid::Uuid::parse_str(id).is_ok(),
                    _ => false,
                },
            )?;
        }
        "model.login.start" => {
            let p: LoginStart = decode(&r.params)?;
            ensure(r.params.is_object() && p.confirm_independent_login)?;
        }
        "model.login.status" | "model.login.open" | "model.login.cancel" => {
            let p: LoginAttempt = decode(&r.params)?;
            ensure(r.params.is_object() && uuid::Uuid::parse_str(&p.attempt_id).is_ok())?;
        }
        "model.saveChatGPT" => {
            let p: PlanSave = decode(&r.params)?;
            ensure(
                r.params.is_object()
                    && uuid::Uuid::parse_str(&p.catalog_id).is_ok()
                    && p.models.valid()
                    && crate::model::valid_model(&p.model),
            )?;
        }
        method
            if method.starts_with("agent.")
                || method.starts_with("tasks.")
                || method.starts_with("memory.")
                || method.starts_with("communication.")
                || method == "approvals.decide" =>
        {
            validate_agent(method, &r.params)?
        }
        _ => return Err(NativeError::new("unsupported", "当前客户端未开放此能力。")),
    }
    if ![
        "snapshot",
        "model.list",
        "model.login.start",
        "model.login.open",
        "model.login.status",
        "model.login.cancel",
        "data.messages",
        "data.topics",
        "data.operations",
        "agent.focusList",
        "agent.focusSource",
        "tasks.get",
        "tasks.list",
        "tasks.work",
        "memory.list",
        "communication.get",
        "communication.suggestions",
    ]
    .contains(&r.method.as_str())
    {
        ensure(r.expected_revision.is_some())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn communication_commands_require_exact_shapes_and_revisions_for_writes() {
        let profile = json!({"alias":"张三哥","never":false,"role":"同事","customrole":"","style":"自然随和","familiar":"一般","pron":"你","extra":"少寒暄"});
        let h = "1".repeat(64);
        for (method, p, write) in [
            ("communication.get", json!({"chatId":"oc_test"}), false),
            ("communication.suggestions", json!({}), false),
            (
                "communication.save",
                json!({"chatId":"oc_test","version":h,"profile":profile}),
                true,
            ),
            (
                "communication.save",
                json!({"chatId":"oc_test","version":h,"members":[{"key":h,"alias":"李经理"}]}),
                true,
            ),
            (
                "communication.save",
                json!({"chatId":"oc_test","version":h,"clearMembers":true}),
                true,
            ),
            (
                "communication.resolve",
                json!({"action":"confirm","id":h,"alias":"三哥"}),
                true,
            ),
            (
                "communication.resolve",
                json!({"action":"dismiss","id":h}),
                true,
            ),
            (
                "communication.resolve",
                json!({"action":"undo","changeId":"test"}),
                true,
            ),
        ] {
            let mut req = request(method, p);
            assert!(validate_request(&req).is_ok(), "{method}");
            req.expected_revision = None;
            assert_eq!(validate_request(&req).is_err(), write);
            req.expected_revision = Some(1);
            req.params["accountKey"] = json!("other");
            assert!(validate_request(&req).is_err());
        }
        for p in [
            json!({"chatId":"oc_test","version":h,"members":[{"key":h,"alias":""},{"key":h,"alias":"重复"}]}),
            json!({"chatId":"oc_test","version":h,"profile":profile,"clearMembers":true}),
            json!({"chatId":"oc_test","version":h,"members":[{"key":"ou_person","alias":"张三"}]}),
            json!({"chatId":"oc_test","version":h,"members":[]}),
        ] {
            assert!(validate_request(&request("communication.save", p)).is_err());
        }
    }
    #[test]
    fn only_responses_can_be_saved_as_api() {
        let mut params = json!({"protocol":"openai-responses","endpoint":"https://example.invalid/v1","model":"fixture","apiKey":"synthetic"});
        assert!(validate_request(&request("model.save", params.clone())).is_ok());
        for protocol in ["openai-chat-completions", "chatgpt", "codex-cli", "unknown"] {
            params["protocol"] = json!(protocol);
            assert!(validate_request(&request("model.save", params.clone())).is_err());
        }
    }
    #[test]
    fn removed_credential_actions_are_unavailable_even_with_previous_valid_parameters() {
        for (method, params) in [
            (
                "model.credential.check",
                json!({"modelFingerprint":"a".repeat(64),"confirmLocalAccess":true}),
            ),
            (
                "model.credential.cancel",
                json!({"checkRequestId":"synthetic-check"}),
            ),
        ] {
            let mut r = request(method, params);
            assert_eq!(validate_request(&r).unwrap_err().kind, "unsupported");
            r.expected_revision = None;
            assert_eq!(validate_request(&r).unwrap_err().kind, "unsupported");
        }
    }
    #[test]
    fn removed_auth_diagnostics_is_unavailable_with_or_without_revision() {
        let mut read = request("connection.authDiagnostics", json!({}));
        assert!(validate_request(&read).is_err());
        read.expected_revision = None;
        assert!(validate_request(&read).is_err());
        for invalid in [
            json!(null),
            json!([]),
            json!({"attemptId":"fixture"}),
            json!({"url":"https://example.test/private?code=SECRET"}),
            json!({"path":"/private"}),
            json!({"purpose":"codex"}),
            json!({"clear":true}),
            json!({"refresh":true}),
        ] {
            read.params = invalid;
            assert!(validate_request(&read).is_err());
        }
    }
    #[test]
    fn preparation_archive_requires_an_exact_attempt_explicit_consent_and_revision() {
        let params = json!({"attemptId":uuid::Uuid::new_v4().to_string(),"confirm":true});
        assert!(
            validate_request(&request("connection.archivePreparation", params.clone())).is_ok()
        );
        let mut no_revision = request("connection.archivePreparation", params.clone());
        no_revision.expected_revision = None;
        assert!(validate_request(&no_revision).is_err());
        for invalid in [
            json!({"attemptId":"not-a-uuid","confirm":true}),
            json!({"attemptId":params["attemptId"],"confirm":false}),
            json!({"attemptId":params["attemptId"]}),
            json!({"attemptId":params["attemptId"],"confirm":true,"deleteCredentials":true}),
            json!({"attemptId":params["attemptId"],"confirm":true,"startNew":true}),
        ] {
            assert!(validate_request(&request("connection.archivePreparation", invalid)).is_err());
        }
    }
    #[test]
    fn retired_cli_is_closed_and_catalog_uses_exactly_one_source() {
        for method in [
            "model.codex.detect",
            "model.codex.inspect",
            "model.saveCodex",
            "model.codex.login.start",
        ] {
            assert!(validate_request(&request(method, json!({}))).is_err());
        }
        let good = json!({"endpoint":"https://fixture.invalid/v1","apiKey":"only-a-fixture"});
        assert!(validate_request(&request("model.list", good.clone())).is_ok());
        let mut bg = json!({"background":true, "modelFingerprint":"a".repeat(64)});
        assert!(validate_request(&request("model.list", bg.clone())).is_err());
        bg["endpoint"] = good["endpoint"].clone();
        assert!(validate_request(&request("model.list", bg.clone())).is_ok());
        bg["apiKey"] = good["apiKey"].clone();
        assert!(validate_request(&request("model.list", bg)).is_err());
        for extra in ["url", "modelFingerprint", "attemptId", "args", "token"] {
            let mut bad = good.clone();
            bad[extra] = json!("fake");
            assert!(validate_request(&request("model.list", bad)).is_err());
        }
        for bad in [
            json!({}),
            json!({"modelFingerprint":"incomplete"}),
            json!({"endpoint":"https://fixture.invalid/v1"}),
        ] {
            assert!(validate_request(&request("model.list", bad)).is_err());
        }
    }
    #[test]
    fn independent_connection_and_browser_login_never_accept_shared_storage_or_external_inputs() {
        assert!(
            validate_request(&request(
                "connection.prepare",
                json!({"acceptIndependentStorage":true})
            ))
            .is_ok()
        );
        for params in [
            json!({"acceptSharedStorage":true}),
            json!({"acceptIndependentStorage":false}),
            json!({"acceptIndependentStorage":true,"path":"/tmp/host"}),
        ] {
            assert!(validate_request(&request("connection.prepare", params)).is_err());
        }
        assert!(
            validate_request(&request("connection.start", json!({"mode":"reauthorize"}))).is_ok()
        );
        assert!(
            validate_request(&request("connection.start", json!({"mode":"replaceApp"}))).is_ok()
        );
        for mode in ["create", "replaceApp", "reauthorize"] {
            assert!(
                validate_request(&request(
                    "connection.start",
                    json!({"mode":mode,"requireDpop":true})
                ))
                .is_ok()
            );
        }
        for params in [
            json!({"mode":"restore","requireDpop":true}),
            json!({"mode":"create","requireDpop":false}),
            json!({"mode":"create","requireDpop":null}),
            json!({"mode":"create","requireDpop":"true"}),
            json!({"mode":"create","dpopMode":"disabled"}),
            json!({"mode":"replaceApp","appId":"cli_other"}),
            json!({"mode":"replaceApp","slot":"11111111-1111-4111-8111-111111111111"}),
            json!({"mode":"replaceApp","configDir":"../feishu"}),
            json!({"mode":"replaceApp","dpopMode":"preferred"}),
            json!({"mode":"reauthorize","appId":"cli_other"}),
            json!({"mode":"reauthorize","dpopMode":"preferred"}),
            json!({"mode":"reset"}),
        ] {
            assert!(validate_request(&request("connection.start", params)).is_err());
        }
        let valid = json!({"confirmIndependentLogin":true});
        assert!(validate_request(&request("model.login.start", valid.clone())).is_ok());
        for extra in ["path", "url", "args", "token", "HOME", "CODEX_HOME"] {
            let mut invalid = valid.clone();
            invalid[extra] = json!("forbidden");
            assert!(validate_request(&request("model.login.start", invalid)).is_err());
        }
        let attempt = uuid::Uuid::new_v4().to_string();
        for method in [
            "model.login.status",
            "model.login.open",
            "model.login.cancel",
        ] {
            assert!(validate_request(&request(method, json!({"attemptId":attempt}))).is_ok());
            assert!(validate_request(&request(method, json!({"attemptId":"not-a-uuid"}))).is_err());
            assert!(
                validate_request(&request(
                    method,
                    json!({"attemptId":attempt,"url":"https://untrusted.invalid"})
                ))
                .is_err()
            );
        }
    }
    fn request(method: &str, params: Value) -> ProductRequest {
        ProductRequest {
            request_id: "test-1".into(),
            method: method.into(),
            params,
            expected_revision: Some(1),
        }
    }
    #[test]
    fn group_pin_requires_a_known_duration_and_a_revision() {
        for hours in [0, 2, 24, 168] {
            let mut r = request("chats.pin", json!({"chatId":"oc_fixture","hours":hours}));
            assert!(validate_request(&r).is_ok());
            r.expected_revision = None;
            assert!(validate_request(&r).is_err());
        }
        for p in [
            json!({"chatId":"oc_fixture"}),
            json!({"chatId":"oc_","hours":24}),
            json!({"chatId":"oc_fixture","hours":3}),
            json!({"chatId":"oc_fixture","hours":"2"}),
            json!({"chatId":"oc_fixture","hours":2,"pinnedUntilMs":1}),
        ] {
            assert!(validate_request(&request("chats.pin", p)).is_err());
        }
    }
    #[test]
    fn completed_deletion_requires_revision_and_an_explicit_selection() {
        let mut r = request(
            "tasks.deleteCompleted",
            json!({"workVersion":0,"taskIds":["a","b"]}),
        );
        assert!(validate_request(&r).is_ok());
        r.expected_revision = None;
        assert!(validate_request(&r).is_err());
        let valid = |p| validate_request(&request("tasks.deleteCompleted", p)).is_ok();
        let digest = "a".repeat(64);
        assert!(valid(
            json!({"workVersion":1,"selection":"BQ==","selectionDigest":digest})
        ));
        for p in [
            json!({"taskIds":["a"]}),
            json!({"workVersion":-1,"taskIds":["a"]}),
            json!({"workVersion":1,"taskIds":[]}),
            json!({"workVersion":1,"taskIds":["a","a"]}),
            json!({"workVersion":1,"taskIds":["bad id"]}),
            json!({"workVersion":1,"taskIds":["a"],"all":true}),
            json!({"workVersion":1,"taskIds":["a"],"accountKey":"other"}),
            json!({"workVersion":1,"taskIds":["a"],"selection":"AQ==","selectionDigest":digest}),
            json!({"workVersion":1,"selection":"AA==","selectionDigest":digest}),
            json!({"workVersion":1,"selection":"!!!!","selectionDigest":digest}),
            json!({"workVersion":1,"selection":"BQ==","selectionDigest":"not-a-digest"}),
            json!({"workVersion":1,"selection":"1".repeat(60_004),"selectionDigest":digest}),
        ] {
            assert!(!valid(p.clone()), "{p}");
        }
    }
    #[test]
    fn approval_and_rewrite_count_reply_characters_without_the_marker() {
        for mut p in [
            json!({"approvalId":"a1","decision":"approve","review":true}),
            json!({"approvalId":"a1","decision":"rewrite","instruction":"核对"}),
        ] {
            for ch in ["汉", "𠀀"] {
                for suffix in ["", "\n\n（由 Vesivo 代回复）"] {
                    let body = ch.repeat(4000);
                    p["replyText"] = json!(format!("{body}{suffix}"));
                    validate_request(&request("approvals.decide", p.clone())).unwrap();
                    p["replyText"] = json!(format!("{body}字{suffix}"));
                    assert!(validate_request(&request("approvals.decide", p.clone())).is_err());
                }
            }
        }
    }
    #[test]
    fn manual_organization_binds_revision_model_and_confirmed_list_only() {
        let fp = "a".repeat(64);
        let mut r = request(
            "memory.organize",
            json!({"modelFingerprint":fp,"memoryVersion":"v1"}),
        );
        assert!(validate_request(&r).is_ok());
        r.expected_revision = None;
        assert!(validate_request(&r).is_err());
        for p in [
            json!({}),
            json!({"modelFingerprint":fp}),
            json!({"memoryVersion":"v1"}),
            json!({"modelFingerprint":fp,"memoryVersion":""}),
            json!({"modelFingerprint":fp,"memoryVersion":"v 1"}),
            json!({"modelFingerprint":"a".repeat(63),"memoryVersion":"v1"}),
            json!({"modelFingerprint":"A".repeat(64),"memoryVersion":"v1"}),
            json!({"modelFingerprint":"g".repeat(64),"memoryVersion":"v1"}),
            json!({"modelFingerprint":fp,"memoryVersion":"v1","accountKey":"other"}),
            json!({"modelFingerprint":fp,"memoryVersion":"v1","weekly":true}),
            json!({"modelFingerprint":fp,"memoryVersion":"v1","memoryId":"p1"}),
            json!({"modelFingerprint":fp,"memoryVersion":"v1","memories":[]}),
            json!(null),
        ] {
            assert!(validate_request(&request("memory.organize", p)).is_err());
        }
    }
    #[test]
    fn memory_resolution_is_one_bound_owner_decision() {
        let id = "a".repeat(64);
        for p in [
            json!({"action":"merge","groupId":id,"text":"核对正文"}),
            json!({"action":"keep","groupId":id}),
            json!({"action":"choose","groupId":id,"memoryId":"note1"}),
            json!({"action":"undo","changeId":"latest"}),
        ] {
            let mut r = request("memory.resolve", p);
            assert!(validate_request(&r).is_ok());
            r.expected_revision = None;
            assert!(validate_request(&r).is_err());
        }
        for p in [
            json!({"action":"merge","groupId":id,"text":" "}),
            json!({"action":"merge","groupId":id,"text":"智".repeat(667)}),
            json!({"action":"merge","groupId":id,"text":"a","scope":"global"}),
            json!({"action":"merge","groupId":id,"text":"a","memoryId":"unrelated"}),
            json!({"action":"choose","groupId":id}),
            json!({"action":"keep","groupId":"short"}),
            json!({"action":"keep","groupId":id,"accountKey":"other"}),
            json!({"action":"undo","groupId":id,"changeId":"ok"}),
            json!({"action":"undo","changeId":""}),
            json!({"action":"all","groupId":id}),
        ] {
            assert!(validate_request(&request("memory.resolve", p)).is_err());
        }
    }
    #[test]
    fn diagnostic_controls_use_local_versions_and_export_only_a_confirmed_id() {
        let version = "a".repeat(64);
        let id = uuid::Uuid::new_v4();
        for (method, params) in [
            ("diagnostics.list", json!({})),
            (
                "diagnostics.configure",
                json!({"enabled":false,"days":3,"version":version}),
            ),
            (
                "diagnostics.clear",
                json!({"confirm":true,"version":version}),
            ),
            ("diagnostics.export", json!({"id":id,"confirm":true})),
        ] {
            let mut r = request(method, params);
            assert!(validate_request(&r).is_err());
            r.expected_revision = None;
            assert!(validate_request(&r).is_ok());
            r.params["extra"] = json!("hidden");
            assert!(validate_request(&r).is_err());
        }
        for p in [
            json!({"confirm":false,"id":id}),
            json!({"confirm":true,"id":"invalid"}),
            json!({"confirm":true,"id":id,"path":"summary.txt"}),
            json!({"confirm":true,"id":id,"summary":"untrusted"}),
        ] {
            let mut r = request("diagnostics.export", p);
            r.expected_revision = None;
            assert!(validate_request(&r).is_err());
        }
    }

    #[test]
    fn close_behavior_is_optional_and_closed() {
        let validate = |p| validate_request(&request("preferences.save", p)).is_ok();
        let mut prefs = json!({"appearance":"system","defaultMarker":false});
        assert!(validate(prefs.clone()));
        for value in ["keep_running", "quit"] {
            prefs["closeBehavior"] = json!(value);
            assert!(validate(prefs.clone()));
        }
        for value in [Value::Null, json!("hide"), json!(false)] {
            prefs["closeBehavior"] = value;
            assert!(!validate(prefs.clone()));
        }
    }
    #[test]
    fn focus_commands_require_model_binding_and_reject_obsolete_or_send_parameters() {
        let rule = json!({"chatId":"oc_project","instruction":"延期","role":"","until":null,"notify":false,"link":true,"modelFingerprint":"a".repeat(64)});
        assert!(validate_request(&request("agent.focusSave", rule.clone())).is_ok());
        for (key, value) in [
            ("confirm", json!(false)),
            ("confirm", json!(true)),
            ("keywords", json!(["故障"])),
            ("modelFingerprint", Value::Null),
        ] {
            let mut invalid = rule.clone();
            invalid[key] = value;
            assert!(validate_request(&request("agent.focusSave", invalid)).is_err());
        }
        for action in ["draft", "delete"] {
            assert!(
                validate_request(&request(
                    "agent.focusAction",
                    json!({"action":action,"version":1,"itemId":"abc"})
                ))
                .is_ok()
            );
        }
        assert!(
            validate_request(&request(
                "agent.focusAction",
                json!({"action":"send","version":1,"itemId":"abc"})
            ))
            .is_err()
        );
        assert!(
            validate_request(&request(
                "agent.focusAction",
                json!({"action":"draft","version":1,"itemId":"abc","chatId":"oc_new"})
            ))
            .is_err()
        );
        for (name, params) in [
            ("agent.focusList", json!({"day":"","offset":0})),
            (
                "agent.focusList",
                json!({"day":"2026-12-01","offset":0,"chatId":"oc_project"}),
            ),
            ("agent.focusSource", json!({"day":"","itemId":"abc"})),
        ] {
            let mut r = request(name, params);
            r.expected_revision = None;
            assert!(validate_request(&r).is_ok());
        }
    }
    fn policy_fixture() -> Value {
        json!({"chatId":"oc_fixture","enabled":true,"expiresAtMs":1800000000000u64,"readGrantId":"grant-1","modelConsent":true,"actions":["reply","search_documents"],"documentIds":["docFixture"],"documentSources":{"docFixture":"https://fixture.feishu.cn/docx/docFixture"},"disclosureDocumentIds":["docFixture"],"calendarId":null,"attendeeIds":[]})
    }
    #[test]
    fn topic_reads_are_local_and_mention_activation_requires_a_revision() {
        let read = |name, params| {
            let mut r = request(name, params);
            r.expected_revision = None;
            validate_request(&r).is_ok()
        };
        for params in [
            json!({"chatId":"oc_g","filter":"at","query":"登录","offset":6,"limit":6}),
            json!({"chatId":"oc_g","threadId":"omt_a","filter":"mine"}),
            json!({"chatId":"oc_g","filter":"pending","query":"你".repeat(80)}),
        ] {
            assert!(read("data.topics", params));
        }
        for params in [
            json!({"chatId":"oc_g","threadId":"omt_a","query":"登录","hitIndex":3}),
            json!({"chatId":"oc_g","threadId":"omt_a","anchorMessageId":"om_anchor","limit":30}),
        ] {
            assert!(read("data.messages", params));
        }
        for params in [
            json!({"chatId":"oc_g","filter":"unread"}),
            json!({"chatId":"oc_g","filter":null}),
            json!({"chatId":"oc_g","query":"x".repeat(81)}),
            json!({"chatId":"oc_g","threadId":"omt_a","offset":0}),
            json!({"chatId":"oc_g","chatIds":["oc_other"]}),
            json!({"chatId":"oc_g","query":"x\n"}),
            json!({"chatId":"oc_g","limit":101}),
            json!({"chatId":"oc_g","anchorMessageId":"om_a"}),
        ] {
            assert!(!read("data.topics", params));
        }
        for params in [
            json!({"chatId":"oc_g","query":"x"}),
            json!({"chatId":"oc_g","threadId":"omt_a","hitIndex":1}),
            json!({"chatId":"oc_g","threadId":"omt_a","query":" "}),
            json!({"chatId":"oc_g","threadId":"omt_a","query":"x","offset":0}),
            json!({"chatId":"oc_g","threadId":"omt_a","anchorMessageId":"om_b","query":"x"}),
            json!({"chatId":"oc_g","threadId":"omt_a","anchorMessageId":"oc_g"}),
            json!({"chatId":"oc_g","anchorMessageId":"om_b"}),
        ] {
            assert!(!read("data.messages", params));
        }
        assert!(!read("reading.mentions", json!({"enabled":true})));
        for enabled in [true, false] {
            assert!(
                validate_request(&request("reading.mentions", json!({"enabled":enabled}))).is_ok()
            );
        }
        assert!(
            validate_request(&request(
                "reading.mentions",
                json!({"enabled":true,"chatIds":["oc_other"]})
            ))
            .is_err()
        );
        assert!(
            validate_request(&request(
                "connection.authorizeTools",
                json!({"capabilities":["message_search"],"confirm":true})
            ))
            .is_ok()
        );
        assert!(
            validate_request(&request(
                "connection.authorizeTools",
                json!({"capabilities":["message_search"],"confirm":false})
            ))
            .is_err()
        );
    }
    #[test]
    fn topic_pagination_is_read_only_and_never_changes_a_reply_destination() {
        let display = |params| {
            let mut r = request("data.messages", params);
            r.expected_revision = None;
            validate_request(&r).is_ok()
        };
        assert!(display(
            json!({"chatId":"oc_chat","threadId":"omt_123","limit":30,"offset":4})
        ));
        for bad in [
            Value::Null,
            json!(""),
            json!(123),
            json!("oc_wrong"),
            json!("omt_bad/other"),
            json!("omt_".to_owned() + &"x".repeat(157)),
        ] {
            assert!(!display(json!({"chatId":"oc_chat","threadId":bad})));
        }
        assert!(!display(
            json!({"chatId":"oc_chat","threadId":"omt_x","summary":{"mode":"topic"}})
        ));
        assert!(
            validate_request(&request(
                "approvals.decide",
                json!({"approvalId":"a1","decision":"approve","threadId":"omt_redirect"})
            ))
            .is_err()
        );
    }
    #[test]
    fn selected_summary_accepts_only_evidence_and_no_category_override() {
        let params = json!({"modelFingerprint":"f".repeat(64),"selection":{
            "id":"one-shot","chatId":"oc_chat","grantId":"grant-1","scope":"b".repeat(64),
            "samples":[{"id":"om_one","hash":"a".repeat(64)}]
        }});
        let valid = |p| validate_request(&request("agent.learnNow", p)).is_ok();
        assert!(valid(params.clone()));
        for category in ["knowledge", "preference", "experience", "auto"] {
            let mut bad = params.clone();
            bad["selection"]["category"] = json!(category);
            assert!(!valid(bad));
        }
        for key in ["text", "speaker", "index", "category"] {
            let mut bad = params.clone();
            bad["selection"]["samples"][0][key] = json!("unreviewed");
            assert!(!valid(bad));
        }
        let mut bad = params.clone();
        bad["selection"]["samples"]
            .as_array_mut()
            .unwrap()
            .push(params["selection"]["samples"][0].clone());
        assert!(!valid(bad));
    }
    #[test]
    fn reply_review_and_conversation_activity_reject_forged_fields() {
        let valid =
            |method: &str, params: Value| validate_request(&request(method, params)).is_ok();
        assert!(valid(
            "reading.inbox",
            json!({"confirm":true,"drafts":false,"modelFingerprint":null})
        ));
        assert!(valid(
            "reading.pause",
            json!({"grantId":"read-1","paused":true})
        ));
        assert!(valid(
            "reading.pause",
            json!({"grantId":"read-1","paused":false})
        ));
        assert!(!valid("reading.pause", json!({"grantId":"","paused":true})));
        assert!(!valid(
            "reading.pause",
            json!({"grantId":"read-1","paused":"true"})
        ));
        assert!(!valid(
            "reading.pause",
            json!({"grantId":"read-1","paused":false,"drafts":true})
        ));
        assert!(valid(
            "reading.inbox",
            json!({"confirm":true,"drafts":false,"modelFingerprint":null,"extendGrantId":"read-1"})
        ));
        assert!(!valid(
            "reading.inbox",
            json!({"confirm":true,"drafts":true,"modelFingerprint":"b".repeat(64),"extendGrantId":"read-1"})
        ));
        assert!(!valid(
            "reading.inbox",
            json!({"confirm":true,"drafts":false,"modelFingerprint":null,"extendGrantId":""})
        ));
        assert!(valid(
            "reading.inbox",
            json!({"confirm":true,"drafts":true,"modelFingerprint":"b".repeat(64)})
        ));
        assert!(!valid(
            "reading.inbox",
            json!({"confirm":false,"drafts":true,"modelFingerprint":"a".repeat(64)})
        ));
        assert!(!valid(
            "reading.inbox",
            json!({"confirm":true,"drafts":true,"modelFingerprint":null})
        ));
        assert!(!valid(
            "reading.inbox",
            json!({"confirm":true,"drafts":false,"modelFingerprint":null,"earliestReadSec":1})
        ));
        assert!(valid(
            "chats.discover",
            json!({"chatType":"group","recent":true})
        ));
        assert!(valid(
            "chats.discover",
            json!({"chatType":"all","recent":true})
        ));
        assert!(!valid("chats.discover", json!({"chatType":"all"})));
        assert!(!valid(
            "chats.discover",
            json!({"chatType":"group","recent":"yes"})
        ));
        assert!(!valid(
            "chats.seen",
            json!({"chatId":"oc_x","activityId":"event-1"})
        ));
        assert!(valid(
            "reading.run",
            json!({"grantId":"g","chatId":"oc_x","restoreMessageId":"om_x"})
        ));
        for id in [json!("other"), json!("om_"), json!("om_../x"), Value::Null] {
            assert!(!valid(
                "reading.run",
                json!({"grantId":"g","chatId":"oc_x","restoreMessageId":id})
            ));
        }
        let activity = uuid::Uuid::new_v4().to_string();
        assert!(valid(
            "chats.markRead",
            json!({"chatId":"oc_x","activityId":activity})
        ));
        for params in [
            json!({"chatId":"oc_x"}),
            json!({"chatId":"another","activityId":activity}),
            json!({"chatId":"oc_x","activityId":"fake"}),
            json!({"chatId":"oc_x","activityId":activity,"unreadCount":0}),
        ] {
            assert!(!valid("chats.markRead", params));
        }
        assert!(valid(
            "tasks.handled",
            json!({"action":"close","chatId":"oc_x"})
        ));
        assert!(valid("tasks.handled", json!({"action":"clear"})));
        let item =
            json!({"taskId":"t1","choice":"edit","title":"整理周报","version":"a".repeat(64)});
        assert!(valid(
            "tasks.local",
            json!({"action":"review","entries":[item]})
        ));
        assert!(valid(
            "tasks.local",
            json!({"action":"create","title":"整理周报","note":"","dueAtMs":null,"dueDay":null})
        ));
        for params in [
            json!({"action":"review","entries":[item,item]}),
            json!({"action":"create","title":"整理周报","note":"","dueAtMs":null,"dueDay":null,"chatId":"oc_x"}),
            json!({"action":"reopen","taskId":"t1"}),
            json!({"action":"undo","changeId":"c1","title":"注入正文"}),
            json!({"action":"complete","taskId":"t1","version":"a".repeat(64),"pendingCalls":[]}),
        ] {
            assert!(!valid("tasks.local", params));
        }
        assert!(valid(
            "tasks.handled",
            json!({"action":"undo","changeId":activity})
        ));
        for params in [
            json!({"action":"close"}),
            json!({"action":"close","chatId":"x"}),
            json!({"action":"clear","chatId":"oc_x"}),
            json!({"action":"undo"}),
            json!({"action":"delete"}),
        ] {
            assert!(!valid("tasks.handled", params));
        }
        assert!(!valid("app.quit", json!({})));
        assert!(valid(
            "tasks.capture",
            json!({"chatId":"oc_work","messageId":"om_incoming","title":"约时间"})
        ));
        assert!(!valid(
            "tasks.capture",
            json!({"chatId":"oc_work","messageId":"om_incoming","title":""})
        ));
        assert!(valid(
            "tasks.inbox",
            json!({"taskId":"work1","version":2,"action":"redraft","note":""})
        ));
        let resume =
            json!({"chatId":"oc_work","takenOver":false,"draft":{"taskId":"work1","version":2}});
        assert!(valid("agent.takeover", resume.clone()));
        for (field, value) in [
            ("/takenOver", json!(true)),
            ("/draft/version", json!(-1)),
            ("/draft/taskId", json!("")),
            (
                "/draft",
                json!({"taskId":"work1","version":2,"note":"hidden"}),
            ),
        ] {
            let mut forged = resume.clone();
            *forged.pointer_mut(field).unwrap() = value;
            assert!(!valid("agent.takeover", forged));
        }
        assert!(!valid(
            "tasks.inbox",
            json!({"taskId":"work1","version":2,"action":"redraft","note":"send"})
        ));
        for (action, note, accepted) in [
            ("replied", "", true),
            ("replied", "send", false),
            ("handled", "", true),
            ("handled", "send", false),
        ] {
            assert_eq!(
                valid(
                    "tasks.inbox",
                    json!({"taskId":"work1","version":2,"action":action,"note":note})
                ),
                accepted
            );
        }
        assert!(valid(
            "tasks.capture",
            json!({"chatId":"oc_work","messageId":"om_incoming"})
        ));
        assert!(!valid(
            "tasks.capture",
            json!({"chatId":"oc_work","messageId":"om_incoming","text":"forged"})
        ));
        assert!(valid(
            "tasks.inbox",
            json!({"taskId":"work1","version":2,"action":"answer","note":"先确认"})
        ));
        for (title, accepted) in [("核对排期", true), (" ", false), (&"任".repeat(81), false)]
        {
            assert_eq!(
                valid(
                    "tasks.inbox",
                    json!({"taskId":"work1","version":2,"action":"track","note":title})
                ),
                accepted
            );
        }
        assert!(!valid(
            "tasks.inbox",
            json!({"taskId":"work1","version":2,"action":"send","note":"草稿"})
        ));
        let options =
            json!({"enabled":true,"hour":22,"weekDay":0,"modelFingerprint":"d".repeat(64)});
        assert!(valid(
            "agent.learnNow",
            json!({"modelFingerprint":"a".repeat(64)})
        ));
        assert!(!valid(
            "agent.learnNow",
            json!({"modelFingerprint":"a".repeat(64),"force":true})
        ));
        assert!(!valid("agent.learnNow", json!({})));
        assert!(valid("agent.learning", options.clone()));
        let mut images = options.clone();
        images["includeImages"] = json!(true);
        assert!(valid("agent.learning", images.clone()));
        images["enabled"] = json!(false);
        images["modelFingerprint"] = Value::Null;
        assert!(!valid("agent.learning", images.clone()));
        images["includeImages"] = json!("false");
        assert!(!valid("agent.learning", images));
        let note = json!({"memoryId":"note1","action":"confirm"});
        assert!(valid("memory.manage", note.clone()));
        let saved = json!({"category":"knowledge","text":"按设备名核查","chatId":"oc_test","allowedChatIds":[],"expiresAtMs":null});
        assert!(valid("memory.save", saved.clone()));
        // The renderer can change the text, but cannot assert a result.
        for (method, params) in [("memory.manage", note), ("memory.save", saved)] {
            for (field, value) in [
                ("verification", "verified"),
                ("verification", "invalidated"),
                ("verification", "automatic"),
                ("knowledgeType", "rule"),
                ("knowledgeType", "untyped"),
            ] {
                let mut choice = params.clone();
                choice[field] = json!(value);
                assert!(!valid(method, choice));
            }
        }
        let mut weekly = options.clone();
        weekly["scheduled"] = json!(false);
        weekly["weekly"] = json!(true);
        weekly["weeklyHour"] = json!(8);
        assert!(valid("agent.learning", weekly));
        for category in ["knowledge", "preference", "experience", "habit", "style"] {
            let supported = matches!(category, "knowledge" | "preference");
            assert_eq!(
                valid(
                    "memory.save",
                    json!({"category":category,"text":"内容","chatId":"oc_test","allowedChatIds":[],"expiresAtMs":null})
                ),
                supported
            );
            assert_eq!(
                valid(
                    "memory.manage",
                    json!({"memoryId":"note1","action":"confirm","category":category,"text":"内容"})
                ),
                supported
            );
        }
        assert!(!valid(
            "memory.save",
            json!({"kind":"owner_preference","text":"内容","chatId":"oc_test","allowedChatIds":[],"expiresAtMs":null})
        ));
        assert!(valid(
            "memory.manage",
            json!({"memoryId":"note1","action":"dismiss"})
        ));
        for action in ["enable", "disable", "global", "chat"] {
            assert!(valid(
                "memory.manage",
                json!({"memoryId":"note1","action":action,"memoryVersion":"v1"})
            ));
            assert!(!valid(
                "memory.manage",
                json!({"memoryId":"note1","action":action,"memoryVersion":""})
            ));
        }
        for action in ["confirm", "dismiss"] {
            assert!(!valid(
                "memory.manage",
                json!({"memoryId":"note1","action":action,"memoryVersion":"v1"})
            ));
        }
        assert!(!valid(
            "memory.manage",
            json!({"memoryId":"note1","action":"global","category":"preference","text":"内容"})
        ));
        assert!(!valid(
            "memory.manage",
            json!({"memoryId":"note1","action":"confirm","category":"other","text":"内容"})
        ));
        assert!(valid(
            "memory.manage",
            json!({"memoryId":"note1","action":"confirm","scope":"chat","allowedChatIds":["oc_a","oc_b"]})
        ));
        assert!(valid(
            "memory.manage",
            json!({"memoryId":"note1","action":"confirm","scope":"global","allowedChatIds":[]})
        ));
        assert!(valid(
            "memory.manage",
            json!({"memoryId":"note1","action":"confirm","scope":"global","category":"knowledge","text":"知识","allowedChatIds":[]})
        ));
        for params in [
            json!({"action":"dismiss","scope":"chat","allowedChatIds":[]}),
            json!({"action":"confirm","scope":"global","globalKnowledgeApproved":true,"allowedChatIds":[]}),
            json!({"action":"confirm","scope":"global","category":"knowledge","text":"知识","allowedChatIds":["oc_test"]}),
            json!({"action":"confirm","scope":"global","allowedChatIds":["oc_test"]}),
            json!({"action":"confirm","scope":"chat","allowedChatIds":["oc_a","oc_a"]}),
            json!({"action":"confirm","allowedChatIds":["oc_a"]}),
            json!({"action":"confirm","scope":"global"}),
        ] {
            let mut params = params;
            params["memoryId"] = json!("note1");
            assert!(!valid("memory.manage", params));
        }
        for category in ["style", "habit", "experience", "knowledge", "preference"] {
            assert_eq!(
                valid(
                    "memory.save",
                    json!({"chatId":"oc_test","category":category,"text":"内容","expiresAtMs":null,"scope":"global","allowedChatIds":[]})
                ),
                matches!(category, "knowledge" | "preference")
            );
        }
        for extra in [
            json!({"globalKnowledgeApproved":true}),
            json!({"allowedChatIds":["oc_test"]}),
        ] {
            let mut p = json!({"chatId":"oc_test","category":"knowledge","text":"内容",
                "expiresAtMs":null,"scope":"global","allowedChatIds":[]});
            p.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            assert!(!valid("memory.save", p));
        }
        for section in ["samples", "proposals"] {
            assert!(valid("memory.list", json!({"section":section,"limit":20})));
            assert!(!valid("tasks.list", json!({"section":section,"limit":20})));
        }
        for (key, value) in [
            ("hour", json!(24)),
            ("weekDay", json!(-1)),
            ("weekly", json!(0)),
            ("weeklyHour", json!(24)),
            ("monthDay", json!(1)),
            ("limit", json!(5)),
            ("secret", json!(true)),
        ] {
            let mut invalid = options.clone();
            invalid[key] = value;
            assert!(!valid("agent.learning", invalid));
        }
        assert!(!valid(
            "tasks.review",
            json!({"taskId":"t1","confirm":true})
        ));
        assert!(!valid(
            "memory.samples",
            json!({"sampleIds":["s1"],"confirm":true})
        ));
        assert!(!valid(
            "tasks.review",
            json!({"taskId":"t1","confirm":true,"actual":"invented"})
        ));
        let approved =
            json!({"approvalId":"a1","decision":"approve","replyText":"修改稿","review":true});
        assert!(valid("approvals.decide", approved.clone()));
        let rewrite = json!({"approvalId":"a1","decision":"rewrite","replyText":"原稿","instruction":"谢谢对方，再确认复测安排"});
        assert!(valid("approvals.decide", rewrite.clone()));
        for (key, value) in [
            ("decision", json!("approve")),
            ("decision", json!("recheck")),
            ("instruction", json!(" ")),
            ("instruction", json!("字".repeat(334))),
            ("replyText", json!("")),
            ("review", json!(false)),
            ("parentMessageId", json!("om_other")),
        ] {
            let mut changed = rewrite.clone();
            changed[key] = value;
            assert!(!valid("approvals.decide", changed));
        }
        assert!(valid(
            "approvals.decide",
            json!({"approvalId":"a1","decision":"recheck"})
        ));
        for (key, value) in [
            ("decision", json!("reject")),
            ("decision", json!("recheck")),
            ("chatId", json!("oc_new")),
            ("replyText", json!(" ")),
            ("review", json!("auto")),
        ] {
            let mut changed = approved.clone();
            changed[key] = value;
            assert!(!valid("approvals.decide", changed));
        }
    }
    #[test]
    fn cloud_setting_and_optional_permissions_are_strictly_typed() {
        let valid = |m: &str, p: Value| validate_request(&request(m, p)).is_ok();
        for value in [
            json!(true),
            json!(false),
            json!(null),
            json!(["token"]),
            json!("on"),
            json!(1),
        ] {
            assert_eq!(
                valid(
                    "agent.replies",
                    json!({"scope":"direct","delivery":"review","cloudDocuments":value})
                ),
                value.is_boolean()
            );
        }
        let mut capabilities = json!([
            "reactions",
            "documents",
            "document_media",
            "legacy_docs",
            "spreadsheets",
            "bases",
            "wiki_nodes",
            "cloud_files",
            "presentations",
            "presentation_images",
            "reply",
            "calendar_read",
            "calendar_create",
            "calendar_invite"
        ]);
        assert!(valid(
            "connection.authorizeTools",
            json!({"capabilities":capabilities,"confirm":true})
        ));
        capabilities[0] = json!("drive:drive");
        assert!(!valid(
            "connection.authorizeTools",
            json!({"capabilities":capabilities,"confirm":true})
        ));
    }
    #[test]
    fn reply_settings_do_not_grant_more_actions_or_start_processing() {
        let valid = |m: &str, p: Value| validate_request(&request(m, p)).is_ok();
        for scope in ["both", "direct", "mentioned"] {
            for delivery in ["review", "auto"] {
                assert!(valid(
                    "agent.replies",
                    json!({"scope":scope, "delivery":delivery})
                ));
            }
        }
        assert!(!valid(
            "agent.replies",
            json!({"scope":"group", "delivery":"review"})
        ));
        assert!(!valid(
            "agent.replies",
            json!({"scope":"both", "delivery":"other"})
        ));
        assert!(!valid(
            "agent.replies",
            json!({"scope":"both", "delivery":"auto", "enabled":true})
        ));
        let settings = |x: Value| json!({"scope":"both","delivery":"review","taskExtraction":x});
        for bad in [
            Value::Null,
            json!(true),
            json!(false),
            json!({"grantId":"read1","modelFingerprint":"b".repeat(64),"confirm":true}),
            json!({"confirm":true}),
            json!({"grantId":"read1","modelFingerprint":"b".repeat(64),"confirm":false}),
            json!({"grantId":"read1","modelFingerprint":"b".repeat(64),"confirm":true,"actions":["reply"]}),
        ] {
            assert!(!valid("agent.replies", settings(bad)));
        }
        assert!(valid(
            "agent.drafts",
            json!({"grantId":"read1","modelFingerprint":"b".repeat(64),"confirm":true})
        ));
        assert!(!valid(
            "agent.drafts",
            json!({"grantId":"read1","modelFingerprint":"b".repeat(64),"confirm":false})
        ));
        assert!(!valid(
            "agent.drafts",
            json!({"grantId":"read1","modelFingerprint":"","confirm":true})
        ));
    }
    #[test]
    fn global_and_individual_scopes_are_explicit_and_disjoint() {
        let mut g = json!({"chatIds":[],"earliestReadSec":1,"expiresAtMs":2,"maxWindowsPerChat":2,"maxMessagesPerWindow":1,"maxRequestsPerWindow":1,"minIntervalMs":1000});
        let valid = |p: &Value| validate_request(&request("reading.grant", p.clone())).is_ok();
        assert!(!valid(&g));
        g["scope"] = json!("global");
        assert!(!valid(&g));
        g["chatIds"] = json!(["oc_x"]);
        assert!(!valid(&g));
        g["scope"] = json!("chat");
        assert!(valid(&g));
        g["chatIds"] = json!(["oc_x", "oc_y"]);
        assert!(!valid(&g));
        let mut p = policy_fixture();
        assert!(validate_request(&request("agent.policy.default", p.clone())).is_err());
        p.as_object_mut().unwrap().remove("chatId");
        assert!(validate_request(&request("agent.policy.default", p.clone())).is_err());
        assert!(validate_request(&request("agent.policy.save", p.clone())).is_err());
        p["actions"] = json!(["admin"]);
        assert!(validate_request(&request("agent.policy.default", p)).is_err());
        assert!(
            validate_request(&request("agent.policy.inherit", json!({"chatId":"oc_x"}))).is_ok()
        );
        assert!(validate_request(&request("agent.policy.inherit", json!({"chatId":"*"}))).is_err());
    }
    #[test]
    fn retired_policy_limits_cannot_be_set_or_sent_to_the_worker() {
        let mut policy = policy_fixture();
        assert!(validate_request(&request("agent.policy.save", policy.clone())).is_ok());
        let limits = json!({"maxTaskModelCalls": 1, "maxTokens": 2048});
        policy["budget"] = limits.clone();
        assert!(validate_request(&request("agent.policy.save", policy)).is_err());
        assert!(validate_request(&request("agent.budget.save", json!({"budget":limits}))).is_err());
    }
    #[test]
    fn wiki_resolution_requires_canonical_owner_source_consent_and_cas() {
        for source in [
            "https://feishu.cn/wiki/WikiNode1".to_owned(),
            "https://fixture.feishu.cn/wiki/WikiNode1".to_owned(),
            format!("https://fixture.feishu.cn/wiki/{}", "A".repeat(128)),
        ] {
            let mut r = request(
                "documents.resolveWiki",
                json!({"sourceUrl":source,"confirm":true}),
            );
            assert!(validate_request(&r).is_ok(), "{source}");
            r.expected_revision = None;
            assert!(validate_request(&r).is_err());
        }
        for source in [
            "http://fixture.feishu.cn/wiki/WikiNode1",
            "https://fixture.feishu.cn.evil.test/wiki/WikiNode1",
            "https://evilfeishu.cn/wiki/WikiNode1",
            "https://user:pass@fixture.feishu.cn/wiki/WikiNode1",
            "https://@fixture.feishu.cn/wiki/WikiNode1",
            "https://fixture.feishu.cn:443/wiki/WikiNode1",
            "https://fixture.feishu.cn:444/wiki/WikiNode1",
            "https://fixture.feishu.cn/wiki/WikiNode1?from=other",
            "https://fixture.feishu.cn/wiki/WikiNode1#fragment",
            "https://fixture.feishu.cn/docx/docFixture",
            "https://fixture.feishu.cn/wiki/short",
            "https://fixture.feishu.cn/wiki/WikiNode1/child",
            "https://fixture.feishu.cn/wiki/WikiNode1/",
            "https://fixture.feishu.cn/wiki/%57ikiNode1",
            "https://fixture.feishu.cn/other/../wiki/WikiNode1",
            "HTTPS://fixture.feishu.cn/wiki/WikiNode1",
            "https://FIXTURE.feishu.cn/wiki/WikiNode1",
            " https://fixture.feishu.cn/wiki/WikiNode1",
            "https://fixture.feishu.cn/wiki/WikiNode1\n",
        ] {
            assert!(
                validate_request(&request(
                    "documents.resolveWiki",
                    json!({"sourceUrl":source,"confirm":true})
                ))
                .is_err(),
                "{source}"
            );
        }
        assert!(validate_request(&request("documents.resolveWiki", json!({"sourceUrl":format!("https://fixture.feishu.cn/wiki/{}", "A".repeat(129)),"confirm":true}))).is_err());
        for params in [
            json!({"sourceUrl":"https://fixture.feishu.cn/wiki/WikiNode1","confirm":false}),
            json!({"sourceUrl":"https://fixture.feishu.cn/wiki/WikiNode1","confirm":"true"}),
            json!({"sourceUrl":"https://fixture.feishu.cn/wiki/WikiNode1"}),
            json!({"sourceUrl":null,"confirm":true}),
            json!({"sourceUrl":"https://fixture.feishu.cn/wiki/WikiNode1","confirm":true,"token":"another"}),
            json!({"sourceUrl":"https://fixture.feishu.cn/wiki/WikiNode1","confirm":true,"url":"https://evil.test"}),
        ] {
            assert!(validate_request(&request("documents.resolveWiki", params)).is_err());
        }
        assert!(
            validate_request(&request(
                "documents.resolveAny",
                json!({"sourceUrl":"https://fixture.feishu.cn/wiki/WikiNode1","confirm":true})
            ))
            .is_err()
        );
    }
    #[test]
    fn wiki_policy_keeps_docx_ids_and_allows_only_one_wiki_among_ten_sources() {
        let mut policy = policy_fixture();
        policy["documentSources"]["docFixture"] = json!("https://fixture.feishu.cn/wiki/WikiNode1");
        assert!(validate_request(&request("agent.policy.save", policy.clone())).is_ok());
        let mut two = policy.clone();
        two["documentIds"]
            .as_array_mut()
            .unwrap()
            .push(json!("docOther2"));
        two["documentSources"]["docOther2"] = json!("https://fixture.feishu.cn/wiki/WikiNode2");
        assert!(validate_request(&request("agent.policy.save", two)).is_err());
        for source in [
            "https://fixture.feishu.cn/wiki/WikiNode1?hidden=1",
            "https://fixture.feishu.cn.evil.test/wiki/WikiNode1",
            "https://fixture.feishu.cn:443/wiki/WikiNode1",
        ] {
            let mut bad = policy.clone();
            bad["documentSources"]["docFixture"] = json!(source);
            assert!(validate_request(&request("agent.policy.save", bad)).is_err());
        }
        let ids = (0..10)
            .map(|n| format!("docFixture{n}"))
            .collect::<Vec<_>>();
        policy["documentIds"] = json!(ids);
        policy["disclosureDocumentIds"] = json!([]);
        policy["documentSources"] = json!({});
        for (n, id) in ids.iter().enumerate() {
            policy["documentSources"][id] = if n == 0 {
                json!("https://fixture.feishu.cn/wiki/WikiNode1")
            } else {
                json!(format!("https://fixture.feishu.cn/docx/{id}"))
            };
        }
        assert!(validate_request(&request("agent.policy.save", policy.clone())).is_ok());
        policy["documentIds"]
            .as_array_mut()
            .unwrap()
            .push(json!("docFixture10"));
        policy["documentSources"]["docFixture10"] =
            json!("https://fixture.feishu.cn/docx/docFixture10");
        assert!(validate_request(&request("agent.policy.save", policy)).is_err());
    }
    #[test]
    fn rejects_arbitrary_commands_and_internal_capabilities() {
        for m in [
            "shell",
            "api",
            "sendText",
            "runtime.startup",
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
    #[test]
    fn phase_three_policy_requires_exact_owner_document_sources_and_no_unknown_fields() {
        let policy = policy_fixture();
        assert!(validate_request(&request("agent.policy.save", policy.clone())).is_ok());
        for source in [
            "https://fixture.feishu.cn.evil.example/docx/docFixture",
            "http://fixture.feishu.cn/docx/docFixture",
            "https://user:pass@fixture.feishu.cn/docx/docFixture",
            "https://fixture.feishu.cn/docx/another",
            "https://fixture.feishu.cn/docx/docFixture?token=hidden",
        ] {
            let mut p = policy.clone();
            p["documentSources"]["docFixture"] = json!(source);
            assert!(validate_request(&request("agent.policy.save", p)).is_err());
        }
        let mut p = policy.clone();
        p["budget"]["maxWrites"] = json!(101);
        assert!(validate_request(&request("agent.policy.save", p)).is_err());
        let mut p = policy;
        p["approvedBy"] = json!("user");
        assert!(validate_request(&request("agent.policy.save", p)).is_err());
        for method in [
            "native.modelChanged",
            "model.infer",
            "agent.shell",
            "agent.tick",
        ] {
            assert!(validate_request(&request(method, json!({}))).is_err());
        }
    }
    #[test]
    fn delegation_ipc_accepts_only_the_current_action_and_revision() {
        let apply = |p| validate_request(&request("tasks.delegate", p)).is_ok();
        assert!(apply(
            json!({"action":"plan","instruction":"跟进发布","messageId":"om_fixture","chatId":"oc_fixture"})
        ));
        assert!(apply(
            json!({"action":"confirm","taskId":"work","version":1,"text":"目前进展如何？"})
        ));
        assert!(apply(
            json!({"action":"decline","taskId":"work","version":1})
        ));
        for action in ["readFeedback", "reviewFeedback"] {
            assert!(apply(json!({"action":action,"taskId":"work","version":1})));
            assert!(!apply(
                json!({"action":action,"taskId":"work","version":1,"text":"发送"})
            ));
        }
        assert!(apply(
            json!({"action":"continue","taskId":"work","version":1,"note":"核实更新情况"})
        ));
        for p in [
            json!({"action":"continue","taskId":"work","version":1,"note":"  "}),
            json!({"action":"continue","taskId":"work","version":1,"note":"再问一次","chatId":"oc_other"}),
            json!({"action":"plan","instruction":"跟进发布","previousTaskId":"work"}),
            json!({"action":"plan","instruction":"跟进发布","mode":"auto"}),
            json!({"action":"plan","instruction":"跟进发布","taskId":"work"}),
            json!({"action":"plan","instruction":"跟进发布","focusItemId":"f1","sourceTaskId":"t1"}),
            json!({"action":"plan","instruction":"跟进发布","messageId":"om_fixture"}),
            json!({"action":"plan","instruction":"跟进发布","chatId":"ou_user"}),
            json!({"action":"confirm","taskId":"work","version":1,"chatId":"oc_other"}),
            json!({"action":"confirm","taskId":"work","version":1,"toolName":"messages_reply"}),
            json!({"action":"confirm","taskId":"work","version":1,"text":"a".repeat(4001)}),
            json!({"action":"confirm","taskId":"work","version":1,"text":"  "}),
            json!({"action":"answer","taskId":"work","version":1,"note":"ok","text":"批准"}),
            json!({"action":"approveAll","taskId":"work","version":1}),
            json!({"action":"pause","taskId":"work","version":-1}),
        ] {
            assert!(!apply(p));
        }
        let mut r = request(
            "tasks.delegate",
            json!({"action":"plan","instruction":"查一下"}),
        );
        r.expected_revision = None;
        assert!(validate_request(&r).is_err());
    }
    #[test]
    fn task_memory_and_approval_ipc_rejects_changed_target_or_hidden_fields() {
        let mut r = request("tasks.get", json!({"taskId":"task-1"}));
        r.expected_revision = None;
        assert!(validate_request(&r).is_ok());
        assert!(validate_request(&request("approvals.decide",json!({"approvalId":"approval-1","decision":"approve","arguments":{"chatId":"oc_other"}}))).is_err());
        assert!(validate_request(&request("memory.save",json!({"chatId":"oc_fixture","text":"Owner preference","kind":"owner_preference","expiresAtMs":null,"allowedChatIds":["oc_fixture"],"trust":"owner"}))).is_err());
        assert!(validate_request(&request("tasks.create",json!({"chatId":"oc_fixture","title":"Task","instruction":"Follow up","dueAtMs":null,"completionCriteria":"Owner confirms"}))).is_ok());
        assert!(
            validate_request(&request(
                "tasks.control",
                json!({"taskId":"task-1","action":"resume","bypassPermission":true})
            ))
            .is_err()
        );
    }
    #[test]
    fn tool_authorization_is_explicit_capabilities_without_arbitrary_scopes() {
        assert!(
            validate_request(&request(
                "connection.authorizeTools",
                json!({"capabilities":["documents","calendar_read"],"confirm":true})
            ))
            .is_ok()
        );
        for capabilities in [
            json!(["reactions"]),
            json!(["wiki_nodes"]),
            json!([
                "documents",
                "wiki_nodes",
                "reply",
                "calendar_read",
                "calendar_create",
                "calendar_invite"
            ]),
        ] {
            assert!(
                validate_request(&request(
                    "connection.authorizeTools",
                    json!({"capabilities":capabilities,"confirm":true})
                ))
                .is_ok()
            );
        }
        for p in [
            json!({"capabilities":[],"confirm":true}),
            json!({"capabilities":["documents","documents"],"confirm":true}),
            json!({"capabilities":["documents"],"confirm":false}),
            json!({"capabilities":["admin"],"confirm":true}),
            json!({"capabilities":["documents"],"confirm":true,"scopes":["*"]}),
            json!({"capabilities":["wiki_nodes","wiki_nodes"],"confirm":true}),
            json!({"capabilities":["reactions","reactions"],"confirm":true}),
            json!({"capabilities":["im:message.reactions:read"],"confirm":true}),
            json!({"capabilities":["documents","wiki_nodes","reply","calendar_read","calendar_create","calendar_invite","admin"],"confirm":true}),
        ] {
            assert!(validate_request(&request("connection.authorizeTools", p)).is_err());
        }
    }
    #[test]
    fn paged_task_and_memory_views_are_read_only_and_bounded() {
        let mut source = request("memory.list", json!({"section":"source","memoryId":"p-1"}));
        source.expected_revision = None;
        assert!(validate_request(&source).is_ok());
        for invalid in [
            json!({"section":"source"}),
            json!({"section":"source","memoryId":""}),
            json!({"section":"source","memoryId":"p-1","offset":0}),
            json!({"section":"source","memoryId":"p-1","chatId":"oc_other"}),
            json!({"section":"proposals","memoryId":"p-1"}),
        ] {
            source.params = invalid;
            assert!(validate_request(&source).is_err());
        }
        for m in ["tasks.work", "tasks.list", "memory.list"] {
            let mut r = request(m, json!({"offset":100,"limit":100}));
            r.expected_revision = None;
            assert!(validate_request(&r).is_ok());
            r.params = json!({});
            assert!(validate_request(&r).is_ok());
            for p in [
                json!({"limit":0}),
                json!({"limit":101}),
                json!({"offset":10000001}),
                json!({"offset":-1}),
                json!({"accountKey":"other"}),
            ] {
                r.params = p;
                assert!(validate_request(&r).is_err());
            }
        }
    }
}
