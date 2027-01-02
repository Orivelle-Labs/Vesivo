//! Single-writer desktop coordinator. All external work crosses the bounded
//! Host interface. Opening storage is passive until the supervisor starts it.
#![recursion_limit = "256"]
use rusqlite::{Connection, OptionalExtension, params};
pub use serde_json::{Value, json};
pub type V = Value;
use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
    sync::Arc,
};
mod agent;
pub use agent::agent_model_tools;
pub use agent::limits as agent_limits;
pub use agent::{
    MAX_REPLY_CHARS, MEMORY_ORGANIZATION_PROMPT, ModelPurpose, OWNER_DECISION_PROMPT,
    OWNER_FACT_REVIEW_PROMPT, REPLY_REVIEW_BYTES, REPLY_REVIEW_PROMPT, TASK_EXTRACTION_PROMPT,
    TaskKind, is_delegation_prompt, memory_organization_input, memory_organization_weekly_slot,
    owner_decision_turn, task_purpose, valid_communication_request, valid_completed_deletion,
    valid_delegation_request, valid_local_task_change, valid_memory_resolution, valid_reply_text,
};
mod diagnostics;
pub use diagnostics::{ModelProtocolDiagnostic, valid_diagnostic_request};
pub mod cloud;
mod feishu;
pub mod platform;
#[cfg(windows)]
pub mod windows_job;
pub use feishu::{
    feishu_directory, feishu_profile_operation, valid_feishu_log_id, valid_timezone,
    verified_feishu_protection,
};
mod focus;
mod inbox;
mod learning;
mod request;
mod service;
mod storage;
mod topic;
pub use topic::valid as valid_thread_id;
pub mod vision;
pub use inbox::{feishu_paragraph_text, reconcile_account_set};
pub use learning::conversation::{
    SUMMARY_PROMPT, matches_summary_prompt, retired_summary_policy, valid_summary_filter,
    valid_summary_selection,
};
pub use learning::{
    LEARNING_BATCH_LIMIT, LEARNING_PROMPT, learning_hints, plan_binding as learning_plan_binding,
    valid_category as valid_memory_category,
};
pub use request::{UPDATE_CONNECTION, UPDATE_SLEEP, internal_method, protective_control};
pub use storage::Owner;

/// A login may wait for a browser for minutes. Dropping this single-use
/// handle must cancel and join its CLI; database access remains on the coordinator.
pub type LoginWait = Box<dyn FnMut() -> Result<Option<V>> + Send>;
pub trait Host: Send + Sync {
    fn wait_login(&self, code: &str, slot: Option<uuid::Uuid>) -> Result<LoginWait> {
        let mut result = Some(self.call(
            "cli",
            json!({"name":"completeLogin","params":{"deviceCode":code},"slot":slot}),
        )?);
        Ok(Box::new(move || Ok(result.take())))
    }
    fn call(&self, kind: &str, params: V) -> Result<V>;
    /// Re-encode one already-authorized local JPEG after an explicit size
    /// rejection. Never fetch the original again or write it to disk.
    fn smaller_jpeg(&self, _encoded: &str) -> Option<String> {
        None
    }
    fn emit(&self, event: V);
    /// Only while running a watch analysis, a summary or a reply review.
    /// None of these paths can execute a tool proposed by the model.
    fn set_analyzing(&self, _active: bool) {}
    fn interruption_pending(&self) -> bool {
        self.cancelled()
    }
    /// Yield between jobs while an installer is waiting. Do not cancel
    /// dispatched requests or discard their receipts.
    fn update_pending(&self) -> bool {
        false
    }
    // A single revision published solely to record interrupted work. Never
    // called for a permission, identity or configuration change.
    fn interrupted_progress(&self, _previous_revision: u64) {}
    fn cancelled(&self) -> bool {
        false
    }
    fn now(&self) -> i64 {
        chrono::Utc::now().timestamp_millis()
    }
    fn id(&self) -> String {
        uuid::Uuid::new_v4().to_string()
    }
    /// The Windows account is a separate, on-demand service. A configuration
    /// erase must confirm that it is reachable again before any local change.
    #[cfg(windows)]
    fn profile_cleanup_ready(&self) -> bool {
        self.profile_ready()
    }
    fn profile_ready(&self) -> bool {
        false
    }
}
pub struct Service {
    db: Connection,
    root: PathBuf,
    host: Arc<dyn Host>,
    connection: V,
    ephemeral: V,
    model: V,
    preferences: V,
    external_profile: V,
    config_instance: String,
    profile_instance: String,
    paused: bool,
    sleeping: bool,
    stopping: bool,
    maintenance: bool,
    prepared_update: Option<String>,
    epoch: u64,
    startup_handled: bool,
    migrating_profile: bool,
    initializing: bool,
    inbox: inbox::Inbox,
    feishu: feishu::Feishu,
    diagnostics: diagnostics::Diagnostics,
    agent: agent::Agent,
    focus_alert: Cell<Option<&'static str>>,
    focus_version: RefCell<String>,
    memory_version: RefCell<String>,
    proposal_version: RefCell<String>,
    _owner: Owner,
}
pub type Result<T> = std::result::Result<T, Error>;
#[derive(Debug, Clone, serde::Serialize)]
pub struct Error {
    pub kind: String,
    pub message: String,
}
impl Error {
    pub fn new(kind: &str, message: impl Into<String>) -> Self {
        Self {
            kind: kind.into(),
            message: message.into(),
        }
    }
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} {}", self.kind, self.message)
    }
}
impl std::error::Error for Error {}
impl From<std::io::Error> for Error {
    fn from(_: std::io::Error) -> Self {
        safe_error("storage")
    }
}
impl From<rusqlite::Error> for Error {
    fn from(_: rusqlite::Error) -> Self {
        safe_error("storage")
    }
}
impl From<serde_json::Error> for Error {
    fn from(_: serde_json::Error) -> Self {
        safe_error("storage")
    }
}
pub fn fail<T>(kind: &str, message: impl Into<String>) -> Result<T> {
    Err(Error::new(kind, message))
}
pub fn safe_error(kind: &str) -> Error {
    let msg = match kind {
        "auth" => "本人登录不可用，请恢复连接或重新授权。",
        "permission" => "当前许可、平台权限或组织策略不允许此操作。",
        "network" => "网络连接失败，已有配置和数据已保留。",
        "protocol" => "连接组件返回了无法识别的结果，已停止本次操作。",
        "rate_limit" => "平台请求受限，本次额度已记录。",
        "storage" => "本机保存未完成，请检查数据目录的访问权限。",
        "process" => "操作已停止或连接组件不可用。",
        "unknown" => "操作结果仍待核对，请先恢复已有结果。",
        "validation" | "conflict" | "unsupported" => "操作未完成，请检查当前状态。",
        _ => return safe_error("process"),
    };
    Error::new(kind, msg)
}
pub fn s(v: &V) -> &str {
    v.as_str().unwrap_or_default()
}
pub fn n(v: &V) -> i64 {
    v.as_i64().unwrap_or_default()
}
pub fn yes(v: &V) -> bool {
    v == true
}
pub fn items(v: &V) -> &[V] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
pub fn parse(value: &str) -> Result<V> {
    Ok(serde_json::from_str(value)?)
}
pub fn stable_id(v: &V) -> bool {
    (1..=160).contains(&s(v).len())
        && s(v)
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_.:-".contains(&c))
}
pub fn binding_key(b: &V) -> Result<String> {
    let a = [
        "platform",
        "tenantId",
        "appId",
        "userOpenId",
        "configInstance",
    ]
    .map(|k| &b[k]);
    if b["platform"] != "feishu" || a.iter().any(|v| s(v).trim().is_empty()) {
        return fail("validation", "本人账号绑定不完整。");
    }
    Ok(sha256(serde_json::to_vec(&a)?))
}
pub fn sha256(data: impl AsRef<[u8]>) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(data))
}
pub fn digest(v: &V) -> String {
    fn canonical(x: &V) -> V {
        match x {
            V::Object(o) => {
                // JS Object.keys().sort() compares UTF-16 code units. Integer
                // indices are enumerated ahead of string properties by JSON.stringify.
                let index = |k: &str| {
                    k.parse::<u32>()
                        .ok()
                        .filter(|n| *n < u32::MAX && n.to_string() == k)
                        .unwrap_or(u32::MAX)
                };
                let mut keys: Vec<_> = o.keys().collect();
                keys.sort_by(|a, b| {
                    index(a)
                        .cmp(&index(b))
                        .then_with(|| a.encode_utf16().cmp(b.encode_utf16()))
                });
                V::Object(
                    keys.into_iter()
                        .map(|k| (k.clone(), canonical(&o[k])))
                        .collect(),
                )
            }
            V::Array(a) => V::Array(a.iter().map(canonical).collect()),
            V::Number(num)
                if num.is_f64()
                    && num
                        .as_f64()
                        .is_some_and(|v| v.fract() == 0. && v.abs() <= 9_007_199_254_740_991.) =>
            {
                json!(num.as_f64().unwrap() as i64)
            }
            _ => x.clone(),
        }
    }
    if let Some(text) = v.as_str() {
        sha256(text)
    } else {
        sha256(canonical(v).to_string())
    }
}
pub fn model_ready(m: &V) -> bool {
    m["ready"]
        .as_bool()
        .unwrap_or_else(|| m["protocol"] != "codex-app-server" && yes(&m["keyConfigured"]))
}
fn deadline(p: &V) -> i64 {
    if yes(&p["draftOnly"])
        && p.get("expiresAtMs") == Some(&V::Null)
        && p["actions"] == json!(["reply"])
    {
        i64::MAX
    } else {
        n(&p["expiresAtMs"])
    }
}
fn nonempty_text(v: &V, max: usize) -> bool {
    let t = s(v);
    !t.trim().is_empty() && t.len() <= max && !t.bytes().any(|c| matches!(c,0..=8|11|12|14..=31))
}
fn merged(mut base: V, patch: &V) -> V {
    if let (Some(dst), Some(src)) = (base.as_object_mut(), patch.as_object()) {
        dst.extend(src.clone())
    }
    base
}
trait DbExists {
    fn exists(&self, sql: &str, params: impl rusqlite::Params) -> rusqlite::Result<bool>;
}
impl DbExists for Connection {
    fn exists(&self, sql: &str, params: impl rusqlite::Params) -> rusqlite::Result<bool> {
        self.prepare(sql)?.exists(params)
    }
}

#[cfg(test)]
mod regression;
