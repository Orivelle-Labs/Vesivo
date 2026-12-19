//! Private, bounded worker-to-native inference. No saved secret crosses this boundary.
use crate::protocol::ModelPurpose;
use crate::{
    model::{ModelStore, resource},
    protocol::{NativeError, NativeResult},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU8, AtomicU16, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::sync::Notify;

pub const TOOL_NAMES: &[&str] = &[
    "documents_search",
    "documents_read",
    "messages_reply",
    "tasks_create",
    "tasks_update",
    "tasks_wait",
    "memory_search",
    "memory_remember",
    "calendar_free_busy",
    "calendar_create",
];
const MAX_RESPONSE: usize = 262144;
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: Value,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Message {
    pub role: String,
    pub content: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_calls: Vec<ToolCall>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Tool {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModelRequest {
    pub call_id: String,
    pub task_id: String,
    pub account_key: String,
    pub chat_id: String,
    pub policy_id: String,
    pub policy_version: u64,
    pub model_fingerprint: String,
    pub messages: Vec<Message>,
    pub tools: Vec<Tool>,
    pub max_output_tokens: u32,
    pub timeout_ms: u64,
}

fn invalid() -> NativeError {
    NativeError::new("protocol", "模型工具协议不完整或超出允许范围，任务已停止。")
}
fn cancelled() -> NativeError {
    NativeError::new("process", "模型推理已停止，已用请求额度保留。")
}
#[derive(Clone, Copy, Debug)]
#[repr(u8)]
pub(crate) enum CredentialStage {
    NotStarted,
    GateWait,
    MetadataCheck,
    VaultCall,
    ResultFence,
}

#[derive(Default)]
pub(crate) struct CredentialProgress {
    marker: AtomicU8,
    deadline_observed: AtomicBool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ApiLocalStage {
    CredentialNotStarted,
    GateWait,
    MetadataCheck,
    VaultCall,
    ResultFence,
    HttpPrepare,
    HttpWaitEntered,
    ResponseHeadersReceived,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ApiTermination {
    Stopped,
    Deadline,
    ReturnedError,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct ApiLocalDiagnostic {
    pub(crate) stage: ApiLocalStage,
    pub(crate) termination: ApiTermination,
}
#[derive(Default)]
struct ApiProgress {
    credential: Arc<CredentialProgress>,
    http_stage: AtomicU8,
    deadline_observed: AtomicBool,
    frozen: Mutex<Option<ApiLocalDiagnostic>>,
}
impl ApiProgress {
    fn stage(&self) -> ApiLocalStage {
        match self.http_stage.load(Ordering::SeqCst) {
            1 => ApiLocalStage::HttpPrepare,
            2 => ApiLocalStage::HttpWaitEntered,
            3 => ApiLocalStage::ResponseHeadersReceived,
            _ => match self.credential.stage() {
                CredentialStage::NotStarted => ApiLocalStage::CredentialNotStarted,
                CredentialStage::GateWait => ApiLocalStage::GateWait,
                CredentialStage::MetadataCheck => ApiLocalStage::MetadataCheck,
                CredentialStage::VaultCall => ApiLocalStage::VaultCall,
                CredentialStage::ResultFence => ApiLocalStage::ResultFence,
            },
        }
    }
    fn advance_http(&self, stage: u8) {
        let frozen = self.frozen.lock().unwrap_or_else(|e| e.into_inner());
        if frozen.is_none() {
            self.http_stage.store(stage, Ordering::SeqCst);
        }
    }
    fn freeze(&self, termination: ApiTermination) -> ApiLocalDiagnostic {
        let mut frozen = self.frozen.lock().unwrap_or_else(|e| e.into_inner());
        *frozen.get_or_insert_with(|| ApiLocalDiagnostic {
            stage: self.stage(),
            termination,
        })
    }
    fn frozen(&self) -> Option<ApiLocalDiagnostic> {
        *self.frozen.lock().unwrap_or_else(|e| e.into_inner())
    }
}

macro_rules! credential_message {
    ($stage:literal, $termination:literal) => {
        concat!(
            "模型凭据读取未完成（",
            $stage,
            "/",
            $termination,
            "），模型请求未发送。"
        )
    };
}

impl CredentialProgress {
    pub(crate) fn set(&self, stage: CredentialStage) {
        self.marker.store(stage as u8, Ordering::SeqCst);
    }

    fn stage(&self) -> CredentialStage {
        match self.marker.load(Ordering::SeqCst) {
            1 => CredentialStage::GateWait,
            2 => CredentialStage::MetadataCheck,
            3 => CredentialStage::VaultCall,
            4 => CredentialStage::ResultFence,
            _ => CredentialStage::NotStarted,
        }
    }

    // This samples the last Rust marker. It does not establish OS entry or
    // identify the exact component that is currently blocked.
    fn timeout(&self) -> NativeError {
        self.deadline_observed.store(true, Ordering::SeqCst);
        let message = match self.stage() {
            CredentialStage::NotStarted => credential_message!("not_started", "timeout"),
            CredentialStage::GateWait => credential_message!("gate_wait", "timeout"),
            CredentialStage::MetadataCheck => credential_message!("metadata_check", "timeout"),
            CredentialStage::VaultCall => credential_message!("vault_call", "timeout"),
            CredentialStage::ResultFence => credential_message!("result_fence", "timeout"),
        };
        NativeError::new("auth", message)
    }

    fn job_failure(&self) -> NativeError {
        let message = match self.stage() {
            CredentialStage::NotStarted => credential_message!("not_started", "job_failure"),
            CredentialStage::GateWait => credential_message!("gate_wait", "job_failure"),
            CredentialStage::MetadataCheck => credential_message!("metadata_check", "job_failure"),
            CredentialStage::VaultCall => credential_message!("vault_call", "job_failure"),
            CredentialStage::ResultFence => credential_message!("result_fence", "job_failure"),
        };
        NativeError::new("auth", message)
    }
}

const RETURNED_CREDENTIAL_MESSAGES: [&str; 5] = [
    credential_message!("vault_call", "returned_item_not_found"),
    credential_message!("vault_call", "returned_user_cancelled"),
    credential_message!("vault_call", "returned_interaction_not_allowed"),
    credential_message!("vault_call", "returned_auth_failed"),
    credential_message!("vault_call", "returned_other"),
];

pub(crate) fn credential_security_error(status: i32) -> NativeError {
    // Public Apple SDK SecBase.h constants. Neither raw OSStatus nor error
    // text is retained. Unknown statuses remain a fixed failure bucket.
    let index = match status {
        -25300 => 0, // errSecItemNotFound
        -128 => 1,   // errSecUserCanceled
        -25308 => 2, // errSecInteractionNotAllowed
        -25293 => 3, // errSecAuthFailed
        _ => 4,
    };
    NativeError::new("auth", RETURNED_CREDENTIAL_MESSAGES[index])
}

pub(crate) fn credential_vault_error(mut error: NativeError) -> NativeError {
    // Only failures returned by Vault.get_for_inference enter this normalization.
    // Metadata, binding and cancellation errors keep their existing semantics.
    if error.kind == "auth" && !RETURNED_CREDENTIAL_MESSAGES.contains(&error.message) {
        error.message = RETURNED_CREDENTIAL_MESSAGES[4];
    }
    error
}
fn api_timeout() -> NativeError {
    NativeError::new("network", "模型请求超时，任务已保留，未自动重试。")
}
const HTTP_ERROR_PREFIX: &[u8] = "模型服务返回 HTTP ".as_bytes();
const HTTP_ERROR_SUFFIX: &[u8] = "，本轮请求未完成。".as_bytes();
const HTTP_ERROR_MESSAGE_LEN: usize = HTTP_ERROR_PREFIX.len() + 3 + HTTP_ERROR_SUFFIX.len();
// NativeError holds static text. Generate the finite StatusCode vocabulary at
// compile time rather than retaining provider text or leaking formatted strings.
const fn http_error_messages() -> [[u8; HTTP_ERROR_MESSAGE_LEN]; 900] {
    let mut messages = [[0; HTTP_ERROR_MESSAGE_LEN]; 900];
    let mut index = 0;
    while index < messages.len() {
        let mut offset = 0;
        while offset < HTTP_ERROR_PREFIX.len() {
            messages[index][offset] = HTTP_ERROR_PREFIX[offset];
            offset += 1;
        }
        let code = index + 100;
        messages[index][offset] = b'0' + (code / 100) as u8;
        messages[index][offset + 1] = b'0' + (code / 10 % 10) as u8;
        messages[index][offset + 2] = b'0' + (code % 10) as u8;
        let mut suffix = 0;
        while suffix < HTTP_ERROR_SUFFIX.len() {
            messages[index][offset + 3 + suffix] = HTTP_ERROR_SUFFIX[suffix];
            suffix += 1;
        }
        index += 1;
    }
    messages
}
static HTTP_ERROR_MESSAGES: [[u8; HTTP_ERROR_MESSAGE_LEN]; 900] = http_error_messages();
fn http_status_error(status: reqwest::StatusCode) -> NativeError {
    let code = status.as_u16();
    let message = std::str::from_utf8(&HTTP_ERROR_MESSAGES[usize::from(code) - 100])
        .expect("static HTTP diagnostic is UTF-8");
    NativeError::new(
        match code {
            401 | 403 => "auth",
            429 => "rate_limit",
            500..=599 => "network",
            _ => "unsupported",
        },
        message,
    )
    .with_http_diagnostic(crate::http_rejection::HttpDiagnostic::unknown(code))
}
fn id(v: &str) -> bool {
    !v.is_empty()
        && v.len() <= 160
        && v.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.:".contains(&b))
}
fn object(v: &Value, max: usize) -> bool {
    v.is_object() && v.to_string().len() <= max
}
impl ModelRequest {
    pub fn validate(&self) -> NativeResult<()> {
        if ![&self.call_id, &self.task_id, &self.policy_id]
            .iter()
            .all(|v| id(v))
            || !self.chat_id.starts_with("oc_")
            || !id(&self.chat_id)
            || self.account_key.len() != 64
            || !self.account_key.bytes().all(|b| b.is_ascii_hexdigit())
            || self.model_fingerprint.len() != 64
            || !self
                .model_fingerprint
                .bytes()
                .all(|b| b.is_ascii_hexdigit())
            || self.policy_version == 0
            || !(1..=2048).contains(&self.max_output_tokens)
            || !(1000..=60000).contains(&self.timeout_ms)
            || self.messages.is_empty()
            || self.messages.len() > 64
            || self.tools.is_empty()
            || self.tools.len() > TOOL_NAMES.len()
        {
            return Err(invalid());
        }
        let mut tools = HashSet::new();
        for t in &self.tools {
            if !TOOL_NAMES.contains(&t.name.as_str())
                || !tools.insert(t.name.clone())
                || t.description.len() > 2048
                || !object(&t.parameters, 16384)
                || t.parameters["type"] != "object"
            {
                return Err(invalid());
            }
        }
        let mut chars = 0;
        let mut pending = HashSet::new();
        let mut call_ids = HashSet::new();
        for m in &self.messages {
            chars += m.content.as_ref().map_or(0, String::len);
            if !["system", "user", "assistant", "tool"].contains(&m.role.as_str())
                || m.tool_calls.len() > 8
                || m.content.as_ref().is_some_and(|s| s.len() > 24000)
                || (m.role != "assistant" && !m.tool_calls.is_empty())
                || (m.role != "tool" && m.tool_call_id.is_some())
                || (m.role != "assistant" && m.content.is_none())
            {
                return Err(invalid());
            }
            if m.role == "tool" {
                if !m.tool_call_id.as_ref().is_some_and(|c| pending.remove(c)) {
                    return Err(invalid());
                }
            } else {
                if !pending.is_empty() {
                    return Err(invalid());
                }
                for c in &m.tool_calls {
                    if !id(&c.id)
                        || !call_ids.insert(c.id.clone())
                        || !tools.contains(&c.name)
                        || !object(&c.arguments, 8192)
                    {
                        return Err(invalid());
                    }
                    chars += c.arguments.to_string().len();
                    pending.insert(c.id.clone());
                }
            }
        }
        if !pending.is_empty()
            || chars > 24000
            || serde_json::to_vec(self).map_err(|_| invalid())?.len() > 131072
        {
            return Err(invalid());
        }
        Ok(())
    }
    fn wire(&self, model: &str) -> Value {
        let messages:Vec<Value>=self.messages.iter().map(|m|{let mut v=json!({"role":m.role,"content":m.content});if !m.tool_calls.is_empty(){v["tool_calls"]=json!(m.tool_calls.iter().map(|c|json!({"id":c.id,"type":"function","function":{"name":c.name,"arguments":c.arguments.to_string()}})).collect::<Vec<_>>())}if let Some(id)=&m.tool_call_id{v["tool_call_id"]=json!(id)}v}).collect();
        json!({"model":model,"messages":messages,"tools":self.tools.iter().map(|t|json!({"type":"function","function":{"name":t.name,"description":t.description,"parameters":t.parameters}})).collect::<Vec<_>>(),"tool_choice":"auto","parallel_tool_calls":false,"max_tokens":self.max_output_tokens,"stream":false})
    }
}
#[derive(Default)]
pub struct ModelCalls {
    active: Mutex<HashMap<String, Arc<Cancel>>>,
    cancelled: Mutex<VecDeque<String>>,
    generation: AtomicU64,
    credential_check_generation: AtomicU64,
    api_credential_in_flight: Arc<AtomicBool>,
    credential_checks: Mutex<CredentialChecks>,
    credential_check_audit_in_flight: Arc<AtomicBool>,
    api_diagnostics: Mutex<ApiDiagnostics>,
}
const MAX_RETAINED_API_DIAGNOSTICS: usize = 16;
#[derive(Default)]
struct ApiDiagnostics {
    records: HashMap<String, Arc<ApiProgress>>,
    finished: VecDeque<String>,
}
struct ApiRegistration<'a> {
    calls: &'a ModelCalls,
    id: String,
    progress: Arc<ApiProgress>,
    succeeded: bool,
}
impl Drop for ApiRegistration<'_> {
    fn drop(&mut self) {
        let mut records = self
            .calls
            .api_diagnostics
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if !records
            .records
            .get(&self.id)
            .is_some_and(|p| Arc::ptr_eq(p, &self.progress))
        {
            return;
        }
        // Unexpected future drops have no invented termination. Only an
        // observed terminal snapshot is retained; success needs no extra audit.
        if self.succeeded || self.progress.frozen().is_none() {
            records.records.remove(&self.id);
            records.finished.retain(|id| id != &self.id);
            return;
        }
        records.finished.push_back(self.id.clone());
        while records.finished.len() > MAX_RETAINED_API_DIAGNOSTICS {
            if let Some(id) = records.finished.pop_front() {
                records.records.remove(&id);
            }
        }
    }
}
impl ModelCalls {
    fn clear_api_record(&self, id: &str) {
        let mut records = self
            .api_diagnostics
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        records.records.remove(id);
        records.finished.retain(|old| old != id);
    }
    fn register_api(&self, id: &str) -> ApiRegistration<'_> {
        let progress = Arc::new(ApiProgress::default());
        let mut records = self
            .api_diagnostics
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        records.finished.retain(|old| old != id);
        records.records.insert(id.to_owned(), progress.clone());
        ApiRegistration {
            calls: self,
            id: id.to_owned(),
            progress,
            succeeded: false,
        }
    }
    fn freeze_api(&self, id: Option<&str>) {
        let records = self
            .api_diagnostics
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        for (key, progress) in &records.records {
            if id.is_none_or(|id| id == key) {
                progress.freeze(ApiTermination::Stopped);
            }
        }
    }
}
const MAX_CREDENTIAL_CHECK_RECORDS: usize = 256;
#[derive(Default)]
struct CredentialChecks {
    records: HashMap<String, CredentialCheckRecord>,
    admission_closed: bool,
}
enum CredentialCheckRecord {
    PreCancelled,
    Active(Arc<Cancel>),
    Finished,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CredentialCheckReason {
    Timeout,
    Stopped,
    ItemNotFound,
    UserCancelled,
    InteractionNotAllowed,
    AuthFailed,
    Unavailable,
    ConfigurationChanged,
    JobFailed,
}
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub(crate) enum CredentialCheckReply {
    Readable,
    Unconfirmed { reason: CredentialCheckReason },
}
impl CredentialCheckReason {
    pub(crate) fn reply(self) -> CredentialCheckReply {
        CredentialCheckReply::Unconfirmed { reason: self }
    }
}
/// This handle exists before waiting on the global model/maintenance gate.
/// Its namespace never shares cancellation IDs with production model calls.
pub(crate) struct LocalCredentialCheck {
    store: Arc<ModelStore>,
    id: String,
    fingerprint: String,
    generation: u64,
    deadline: Instant,
    cancel: Arc<Cancel>,
    progress: Arc<CredentialProgress>,
}
impl Drop for LocalCredentialCheck {
    fn drop(&mut self) {
        self.cancel.cancel();
        let mut checks = self
            .store
            .calls
            .credential_checks
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if matches!(checks.records.get(&self.id), Some(CredentialCheckRecord::Active(c)) if Arc::ptr_eq(c, &self.cancel))
        {
            checks
                .records
                .insert(self.id.clone(), CredentialCheckRecord::Finished);
        }
    }
}
impl LocalCredentialCheck {
    pub(crate) fn fence_reply(
        &self,
        reply: CredentialCheckReply,
        current: impl Fn() -> bool,
    ) -> CredentialCheckReply {
        if !matches!(reply, CredentialCheckReply::Readable) {
            return reply;
        }
        if let Err(reason) = self.status() {
            return reason.reply();
        }
        if !current() {
            return CredentialCheckReason::Stopped.reply();
        }
        let fingerprint = self.store.fingerprint();
        if let Err(reason) = self.status() {
            return reason.reply();
        }
        if !current() {
            return CredentialCheckReason::Stopped.reply();
        }
        match fingerprint {
            Ok(Some(value)) if value == self.fingerprint => reply,
            Ok(_) => CredentialCheckReason::ConfigurationChanged.reply(),
            Err(_) => CredentialCheckReason::Unavailable.reply(),
        }
    }
    pub(crate) fn status(&self) -> Result<(), CredentialCheckReason> {
        if self.cancel.cancelled.load(Ordering::SeqCst)
            || self
                .store
                .calls
                .credential_check_generation
                .load(Ordering::SeqCst)
                != self.generation
        {
            Err(CredentialCheckReason::Stopped)
        } else if Instant::now() >= self.deadline {
            Err(CredentialCheckReason::Timeout)
        } else {
            Ok(())
        }
    }
    pub(crate) async fn wait<T>(
        &self,
        future: impl std::future::Future<Output = T>,
    ) -> Result<T, CredentialCheckReason> {
        self.status()?;
        let result = tokio::select! {
            biased;
            _ = self.cancel.notify.notified() => return Err(CredentialCheckReason::Stopped),
            _ = tokio::time::sleep_until(tokio::time::Instant::from_std(self.deadline)) => return Err(CredentialCheckReason::Timeout),
            value = future => value,
        };
        self.status()?;
        Ok(result)
    }
    /// The existing worker audit may outlive this check's deadline. It gets its
    /// own cap until actual completion; its late result cannot start a read.
    pub(crate) async fn audit<T: Send + 'static>(
        &self,
        job: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, CredentialCheckReason> {
        self.status()?;
        let flag = self.store.calls.credential_check_audit_in_flight.clone();
        if flag
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return Err(CredentialCheckReason::Unavailable);
        }
        let lease = CredentialLease(flag);
        let (sender, receiver) = tokio::sync::oneshot::channel();
        let cancel = self.cancel.clone();
        let deadline = self.deadline;
        std::thread::Builder::new()
            .name("vesivo-credential-audit".into())
            .spawn(move || {
                let _lease = lease;
                // Do not start a queued audit after cancellation or expiry either.
                if cancel.cancelled.load(Ordering::SeqCst)
                    || sender.is_closed()
                    || Instant::now() >= deadline
                {
                    return;
                }
                let _ = sender.send(job());
            })
            .map_err(|_| CredentialCheckReason::JobFailed)?;
        self.wait(receiver)
            .await?
            .map_err(|_| CredentialCheckReason::JobFailed)
    }
    pub(crate) async fn read(&self, current: impl Fn() -> bool) -> CredentialCheckReply {
        if let Err(reason) = self.status() {
            return reason.reply();
        }
        if !current() {
            return CredentialCheckReason::Stopped.reply();
        }
        let result = self
            .wait(self.store.api_credential(
                &self.fingerprint,
                &self.cancel,
                self.deadline,
                &self.progress,
            ))
            .await;
        let (saved, key) = match result {
            Err(reason) => return reason.reply(),
            Ok(Err(error)) => return credential_check_error(error).reply(),
            Ok(Ok(value)) => value,
        };
        if let Err(reason) = self.status() {
            return reason.reply();
        }
        if !current() {
            return CredentialCheckReason::Stopped.reply();
        }
        if self.store.fingerprint().ok().flatten().as_deref() != Some(self.fingerprint.as_str()) {
            return CredentialCheckReason::ConfigurationChanged.reply();
        }
        // No endpoint validation, client construction, model call, or returned
        // bytes. Match production's key encoding acceptance, then erase it.
        let readable = std::str::from_utf8(&key).is_ok();
        drop(key);
        drop(saved);
        if readable {
            self.fence_reply(CredentialCheckReply::Readable, current)
        } else {
            CredentialCheckReason::Unavailable.reply()
        }
    }
}
fn credential_check_error(error: NativeError) -> CredentialCheckReason {
    use CredentialCheckReason::*;
    if error.kind == "auth" {
        for (message, reason) in RETURNED_CREDENTIAL_MESSAGES.iter().zip([
            ItemNotFound,
            UserCancelled,
            InteractionNotAllowed,
            AuthFailed,
            Unavailable,
        ]) {
            if error.message == *message {
                return reason;
            }
        }
        for stage in [
            CredentialStage::NotStarted,
            CredentialStage::GateWait,
            CredentialStage::MetadataCheck,
            CredentialStage::VaultCall,
            CredentialStage::ResultFence,
        ] {
            let progress = CredentialProgress::default();
            progress.set(stage);
            if error.message == progress.timeout().message {
                return Timeout;
            }
            if error.message == progress.job_failure().message {
                return JobFailed;
            }
        }
    }
    match error.kind {
        "process" => Stopped,
        "conflict" if error.message == "已有模型凭据读取尚未结束，请等待当前操作完成。" => {
            Unavailable
        }
        "conflict" | "validation" | "unsupported" => ConfigurationChanged,
        _ => Unavailable,
    }
}
struct CredentialLease(Arc<AtomicBool>);
impl Drop for CredentialLease {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}
#[derive(Default)]
struct Cancel {
    cancelled: AtomicBool,
    notify: Notify,
}
struct ActiveCall<'a> {
    calls: &'a ModelCalls,
    id: String,
    cancel: Arc<Cancel>,
}
impl Drop for ActiveCall<'_> {
    fn drop(&mut self) {
        self.cancel.cancel();
        self.calls
            .active
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.id);
    }
}
impl Cancel {
    fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        self.notify.notify_one();
    }
}
impl ModelStore {
    pub(crate) fn idle_for_update(&self) -> bool {
        !self.login.pending()
            && !self.calls.api_credential_in_flight.load(Ordering::SeqCst)
            && !self
                .calls
                .credential_check_audit_in_flight
                .load(Ordering::SeqCst)
            && self
                .calls
                .active
                .try_lock()
                .is_ok_and(|jobs| jobs.is_empty())
            && self.calls.credential_checks.try_lock().is_ok_and(|checks| {
                !checks
                    .records
                    .values()
                    .any(|record| matches!(record, CredentialCheckRecord::Active(_)))
            })
    }
    pub(crate) fn begin_credential_check(
        self: &Arc<Self>,
        id: &str,
        fingerprint: &str,
    ) -> NativeResult<LocalCredentialCheck> {
        self.register_credential_check(id, fingerprint, Instant::now() + Duration::from_secs(60))
    }
    #[cfg(test)]
    pub(crate) fn credential_check_fixture(
        self: &Arc<Self>,
        id: &str,
        fingerprint: &str,
        duration: Duration,
    ) -> NativeResult<LocalCredentialCheck> {
        self.register_credential_check(id, fingerprint, Instant::now() + duration)
    }
    #[cfg(test)]
    pub(crate) fn credential_audit_pending(&self) -> bool {
        self.calls
            .credential_check_audit_in_flight
            .load(Ordering::SeqCst)
    }
    fn register_credential_check(
        self: &Arc<Self>,
        id: &str,
        fingerprint: &str,
        deadline: Instant,
    ) -> NativeResult<LocalCredentialCheck> {
        let mut checks = self
            .calls
            .credential_checks
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let pre_cancelled = matches!(
            checks.records.get(id),
            Some(CredentialCheckRecord::PreCancelled)
        );
        if (!pre_cancelled && checks.records.contains_key(id))
            || checks.admission_closed
            || (!pre_cancelled && checks.records.len() >= MAX_CREDENTIAL_CHECK_RECORDS)
            || checks
                .records
                .values()
                .any(|r| matches!(r, CredentialCheckRecord::Active(_)))
        {
            return Err(NativeError::new(
                "conflict",
                "本机凭据核对尚未结束或此请求已处理，请停止等待后重新确认。",
            ));
        }
        let cancel = Arc::new(Cancel::default());
        if pre_cancelled {
            cancel.cancel();
        }
        checks
            .records
            .insert(id.to_owned(), CredentialCheckRecord::Active(cancel.clone()));
        Ok(LocalCredentialCheck {
            store: self.clone(),
            id: id.to_owned(),
            fingerprint: fingerprint.to_owned(),
            generation: self
                .calls
                .credential_check_generation
                .load(Ordering::SeqCst),
            deadline,
            cancel,
            progress: Arc::new(CredentialProgress::default()),
        })
    }
    pub(crate) fn cancel_credential_check(&self, id: &str) -> Value {
        let mut checks = self
            .calls
            .credential_checks
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if let Some(CredentialCheckRecord::Active(cancel)) = checks.records.get(id) {
            cancel.cancel();
            return json!({"status":"stopping"});
        }
        if !checks.records.contains_key(id) {
            if checks.records.len() >= MAX_CREDENTIAL_CHECK_RECORDS {
                // Never evict a pre-cancelled ID and let its late check revive.
                checks.admission_closed = true;
            } else {
                checks
                    .records
                    .insert(id.to_owned(), CredentialCheckRecord::PreCancelled);
            }
        }
        json!({"status":"not_active"})
    }
    #[cfg(test)]
    pub(crate) fn api_credential_read_pending(&self) -> bool {
        self.calls.api_credential_in_flight.load(Ordering::SeqCst)
    }
    pub fn cancel_call(&self, id: &str) {
        if !self::id(id) {
            return;
        }
        let mut cancelled = self
            .calls
            .cancelled
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if !cancelled.iter().any(|s| s == id) {
            if cancelled.len() >= 1024 {
                cancelled.pop_front();
            }
            cancelled.push_back(id.to_owned());
        }
        drop(cancelled);
        self.calls.freeze_api(Some(id));
        if let Some(c) = self
            .calls
            .active
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
        {
            c.cancel()
        }
    }
    /// A loss of agent/connection eligibility cancels production inference,
    /// not an explicitly approved credential-only read with its own purpose.
    pub(crate) fn cancel_production(&self) {
        #[cfg(test)]
        self.codex.cancel_production();
        self.calls.generation.fetch_add(1, Ordering::SeqCst);
        self.calls.freeze_api(None);
        for c in self
            .calls
            .active
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
        {
            c.cancel()
        }
    }
    pub fn cancel_all(&self) {
        self.login.cancel_waiting();
        #[cfg(test)]
        self.codex.cancel();
        self.calls
            .credential_check_generation
            .fetch_add(1, Ordering::SeqCst);
        self.cancel_production();
        for record in self
            .calls
            .credential_checks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .records
            .values()
        {
            if let CredentialCheckRecord::Active(cancel) = record {
                cancel.cancel();
            }
        }
    }
    pub fn inference_generation(&self) -> u64 {
        self.calls.generation.load(Ordering::SeqCst)
    }
    pub(crate) fn api_local_diagnostic(&self, id: &str) -> Option<ApiLocalDiagnostic> {
        self.calls
            .api_diagnostics
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .records
            .get(id)
            .and_then(|progress| progress.frozen())
    }
    #[cfg(test)]
    pub async fn infer(
        self: &Arc<Self>,
        r: ModelRequest,
        current: impl Fn() -> bool,
    ) -> NativeResult<Value> {
        self.infer_for(r, ModelPurpose::Default, current).await
    }
    pub(crate) async fn infer_for(
        self: &Arc<Self>,
        r: ModelRequest,
        purpose: ModelPurpose,
        current: impl Fn() -> bool,
    ) -> NativeResult<Value> {
        r.validate()?;
        self.infer_registered(r, purpose, current).await
    }
    // Only the fixed native smoke test can have an empty tool list.
    pub(crate) async fn infer_fixed_test(self: &Arc<Self>, r: ModelRequest) -> NativeResult<Value> {
        if r.task_id != "model-test"
            || !r.tools.is_empty()
            || r.messages.len() != 1
            || r.messages[0].content.as_deref() != Some("Reply OK.")
        {
            return Err(invalid());
        }
        self.infer_registered(r, ModelPurpose::Default, || true)
            .await
    }
    async fn infer_registered(
        self: &Arc<Self>,
        r: ModelRequest,
        purpose: ModelPurpose,
        current: impl Fn() -> bool,
    ) -> NativeResult<Value> {
        let deadline = Instant::now() + Duration::from_millis(r.timeout_ms);
        if !current()
            || self
                .calls
                .cancelled
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .iter()
                .any(|s| s == &r.call_id)
        {
            return Err(cancelled());
        }
        let cancel = Arc::new(Cancel::default());
        {
            let mut calls = self.calls.active.lock().unwrap_or_else(|e| e.into_inner());
            if calls.len() >= 2 || calls.contains_key(&r.call_id) {
                return Err(NativeError::new(
                    "conflict",
                    "已有模型请求正在执行，请等待当前结果。",
                ));
            }
            calls.insert(r.call_id.clone(), cancel.clone());
        }
        let _registration = ActiveCall {
            calls: &self.calls,
            id: r.call_id.clone(),
            cancel: cancel.clone(),
        };
        self.calls.clear_api_record(&r.call_id);
        // A cancellation can arrive while this call is waiting to register.
        if self
            .calls
            .cancelled
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .any(|s| s == &r.call_id)
        {
            cancel.cancel();
        }
        let mut api_registration;
        let mut deadline_reached = false;
        let result = if self.active_protocol()? == "codex-app-server" {
            #[cfg(not(test))]
            return Err(NativeError::new("auth", "请重新连接模型。"));
            #[cfg(test)]
            {
                api_registration = None;
                self.infer_oauth(&r, &current, &cancel.cancelled, purpose)
                    .await
            }
        } else {
            let waiting_credentials = AtomicBool::new(true);
            let registration = self.calls.register_api(&r.call_id);
            let progress = registration.progress.clone();
            api_registration = Some(registration);
            let credential_progress = progress.credential.clone();
            let received_http_status = AtomicU16::new(0);
            tokio::select! {
                biased;
                _ = cancel.notify.notified()=>Err(cancelled()),
                v = tokio::time::timeout_at(
                    tokio::time::Instant::from_std(deadline),
                    self.infer_inner(&r, &current, &cancel, purpose, deadline, &waiting_credentials, &credential_progress, &received_http_status, &progress)
                )=>match v {
                    Ok(result) => result,
                    Err(_) => {
                        deadline_reached = true;
                        Err(if let Ok(status) = reqwest::StatusCode::from_u16(received_http_status.load(Ordering::SeqCst)) {
                            http_status_error(status)
                        } else if waiting_credentials.load(Ordering::SeqCst) {
                            credential_progress.timeout()
                        } else {
                            api_timeout()
                        })
                    }
                }
            }
        };
        self.calls
            .active
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&r.call_id);
        let mut stopped = false;
        let result = if cancel.cancelled.load(Ordering::SeqCst) || !current() {
            stopped = true;
            Err(cancelled())
        } else {
            match self.fingerprint() {
                Ok(fingerprint) if fingerprint.as_deref() == Some(r.model_fingerprint.as_str()) => {
                    result
                }
                Ok(_) => {
                    stopped = true;
                    Err(cancelled())
                }
                Err(error) => Err(error),
            }
        };
        match (api_registration.as_mut(), result) {
            (Some(registration), Err(error)) => {
                let termination = if stopped
                    || (error.kind == "process" && error.message == cancelled().message)
                {
                    ApiTermination::Stopped
                } else if deadline_reached
                    || registration
                        .progress
                        .deadline_observed
                        .load(Ordering::SeqCst)
                    || registration
                        .progress
                        .credential
                        .deadline_observed
                        .load(Ordering::SeqCst)
                {
                    ApiTermination::Deadline
                } else {
                    ApiTermination::ReturnedError
                };
                Err(error.with_api_local_diagnostic(registration.progress.freeze(termination)))
            }
            (Some(registration), Ok(value)) => {
                registration.succeeded = true;
                Ok(value)
            }
            (None, result) => result,
        }
    }
    #[cfg(test)]
    pub(crate) async fn infer_codex(
        &self,
        r: &ModelRequest,
        current: &impl Fn() -> bool,
        cancelled: &AtomicBool,
    ) -> NativeResult<Value> {
        self.infer_oauth(r, current, cancelled, ModelPurpose::Default)
            .await
    }
    #[cfg(test)]
    async fn infer_oauth(
        &self,
        r: &ModelRequest,
        current: &impl Fn() -> bool,
        cancelled: &AtomicBool,
        purpose: ModelPurpose,
    ) -> NativeResult<Value> {
        self.codex.ensure_healthy()?;
        if self.internal_metadata()?["ready"] != true
            || self.fingerprint()?.as_deref() != Some(r.model_fingerprint.as_str())
        {
            return Err(NativeError::new(
                "auth",
                "本机 Codex 尚未完成本次启动的核对，请先在设置中重新核对并保存。",
            ));
        }
        let mut saved = self.saved_codex()?.ok_or_else(invalid)?;
        if let Some(model) = self.routes()?.select(purpose) {
            saved.model = model;
        }
        let result = self
            .execute_cli(
                r,
                current,
                cancelled,
                self.codex.clone(),
                move |runtime, request, stop| runtime.run(&saved, request, stop),
            )
            .await;
        if result
            .as_ref()
            .is_err_and(|e| ["conflict", "auth", "unsupported"].contains(&e.kind))
        {
            self.invalidate_codex_configuration()?;
        }
        result
    }

    #[cfg(test)]
    async fn execute_cli(
        &self,
        r: &ModelRequest,
        current: &impl Fn() -> bool,
        cancelled: &AtomicBool,
        runtime: Arc<crate::codex::CodexRuntime>,
        execute: impl FnOnce(
            &crate::codex::CodexRuntime,
            &ModelRequest,
            Arc<AtomicBool>,
        ) -> NativeResult<Value>
        + Send
        + 'static,
    ) -> NativeResult<Value> {
        if !current()
            || cancelled.load(Ordering::SeqCst)
            || self.fingerprint()?.as_deref() != Some(&r.model_fingerprint)
        {
            return Err(self::cancelled());
        }
        let runner = runtime.clone();
        let stop = runtime.job();
        struct StopOnDrop(Arc<AtomicBool>);
        impl Drop for StopOnDrop {
            fn drop(&mut self) {
                self.0.store(true, Ordering::SeqCst);
            }
        }
        let guard = StopOnDrop(stop.clone());
        let owned = r.clone();
        let process_stop = stop.clone();
        let mut handle =
            tokio::task::spawn_blocking(move || execute(&runner, &owned, process_stop));
        let mut aborted = false;
        let result = loop {
            tokio::select! {
                result=&mut handle=>break result.unwrap_or_else(|_|Err(NativeError::new("process","本机 Codex 操作中断，计划未执行。"))),
                _=tokio::time::sleep(Duration::from_millis(20))=>{
                    if cancelled.load(Ordering::SeqCst) || !current() || self.fingerprint()?.as_deref()!=Some(r.model_fingerprint.as_str()) {aborted=true;stop.store(true,Ordering::SeqCst);}
                }
            }
        };
        drop(guard);
        if aborted {
            return Err(self::cancelled());
        }
        // This is the native result-acceptance point after the blocking job.
        // Runtime.run may have returned before a different job was quarantined.
        runtime.accept(|| result)
    }
    async fn api_credential(
        self: &Arc<Self>,
        fingerprint: &str,
        cancel: &Arc<Cancel>,
        deadline: Instant,
        progress: &Arc<CredentialProgress>,
    ) -> NativeResult<(crate::model::Saved, zeroize::Zeroizing<Vec<u8>>)> {
        if cancel.cancelled.load(Ordering::SeqCst) {
            return Err(cancelled());
        }
        if Instant::now() >= deadline {
            return Err(progress.timeout());
        }
        if self
            .calls
            .api_credential_in_flight
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return Err(NativeError::new(
                "conflict",
                "已有模型凭据读取尚未结束，请等待当前操作完成。",
            ));
        }
        let lease = CredentialLease(self.calls.api_credential_in_flight.clone());
        let store = self.clone();
        let fingerprint = fingerprint.to_owned();
        let cancel = cancel.clone();
        let job_progress = progress.clone();
        let (sender, receiver) = tokio::sync::oneshot::channel();
        // A Security call cannot be forcibly cancelled. Keep exactly one
        // tracked lease until the real read exits, without a Tokio blocking
        // task whose runtime Drop could delay the model reply.
        std::thread::Builder::new()
            .name("vesivo-api-credential".into())
            .spawn(move || {
                let _lease = lease;
                let result = store.inference_secret(&fingerprint, &job_progress, || {
                    if cancel.cancelled.load(Ordering::SeqCst) || sender.is_closed() {
                        Err(cancelled())
                    } else if Instant::now() >= deadline {
                        Err(job_progress.timeout())
                    } else {
                        Ok(())
                    }
                });
                if let Err(late) = sender.send(result) {
                    // The returned payload owns Zeroizing key bytes, including
                    // the receiver-closed race after the last fence check.
                    drop(late);
                }
            })
            .map_err(|_| progress.job_failure())?;
        receiver
            .await
            .unwrap_or_else(|_| Err(progress.job_failure()))
    }
    async fn infer_inner(
        self: &Arc<Self>,
        r: &ModelRequest,
        current: &impl Fn() -> bool,
        cancel: &Arc<Cancel>,
        purpose: ModelPurpose,
        deadline: Instant,
        waiting_credentials: &AtomicBool,
        progress: &Arc<CredentialProgress>,
        received_http_status: &AtomicU16,
        api_progress: &ApiProgress,
    ) -> NativeResult<Value> {
        let protocol = self.active_protocol()?;
        let plan = protocol == "chatgpt";
        let responses = matches!(protocol.as_str(), "openai-responses" | "chatgpt");
        if !responses && protocol != "openai-chat-completions" {
            return Err(NativeError::new("auth", "请重新连接模型。"));
        }
        let lock = if plan {
            Some(self.refresh_gate.lock().await)
        } else {
            None
        };
        let (mut saved, key) = self
            .api_credential(&r.model_fingerprint, cancel, deadline, progress)
            .await?;
        if cancel.cancelled.load(Ordering::SeqCst) || !current() {
            return Err(cancelled());
        }
        if Instant::now() >= deadline {
            return Err(progress.timeout());
        }
        if let Some(model) = self.routes()?.select(purpose) {
            saved.model = model;
        }
        waiting_credentials.store(false, Ordering::SeqCst);
        let key = if plan {
            if saved.endpoint != crate::model_login::RESOURCE
                || !saved.account.starts_with("chatgpt-")
            {
                return Err(cancelled());
            }
            self.plan_token(&r.model_fingerprint, &saved.account, &key)
                .await?
        } else {
            if saved.account.starts_with("chatgpt-") {
                return Err(cancelled());
            }
            key
        };
        drop(lock);
        let key =
            std::str::from_utf8(&key).map_err(|_| NativeError::new("auth", "请重新连接模型。"))?;
        api_progress.advance_http(1);
        let url = resource(
            &saved.endpoint,
            if responses {
                "responses"
            } else {
                "chat/completions"
            },
        )?;
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            api_progress.deadline_observed.store(true, Ordering::SeqCst);
            return Err(api_timeout());
        }
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(5).min(remaining))
            .timeout(remaining)
            .build()
            .map_err(|_| NativeError::new("network", "无法准备模型连接。"))?;
        if cancel.cancelled.load(Ordering::SeqCst)
            || !current()
            || self.fingerprint()?.as_deref() != Some(r.model_fingerprint.as_str())
        {
            return Err(cancelled());
        }
        if Instant::now() >= deadline {
            api_progress.deadline_observed.store(true, Ordering::SeqCst);
            return Err(api_timeout());
        }
        let body = if responses {
            crate::responses::wire(r, &saved.model, plan)
        } else {
            r.wire(&saved.model)
        };
        let request = client.post(url).bearer_auth(key).json(&body);
        // A Rust await-entry marker is not proof that the OS sent bytes.
        api_progress.advance_http(2);
        let mut response = request.send().await.map_err(|error| {
            if error.is_timeout() {
                api_progress.deadline_observed.store(true, Ordering::SeqCst);
            }
            NativeError::new("network", "模型连接中断，任务已保留。")
        })?;
        api_progress.advance_http(3);
        let status = response.status();
        if !status.is_success() {
            received_http_status.store(status.as_u16(), Ordering::SeqCst);
            if cancel.cancelled.load(Ordering::SeqCst) || !current() {
                return Err(cancelled());
            }
            let diagnostic = crate::http_rejection::read(&mut response, deadline).await;
            return Err(http_status_error(status).with_http_diagnostic(diagnostic));
        }
        if responses {
            return crate::responses::read(r, response, plan).await;
        }
        if response
            .content_length()
            .is_some_and(|n| n > MAX_RESPONSE as u64)
            || !response
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|h| h.to_str().ok())
                .is_some_and(|s| {
                    s.split(';')
                        .next()
                        .is_some_and(|t| t.trim().eq_ignore_ascii_case("application/json"))
                })
        {
            return Err(invalid());
        }
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|error| {
            if error.is_timeout() {
                api_progress.deadline_observed.store(true, Ordering::SeqCst);
            }
            NativeError::new("network", "读取模型结果时连接中断。")
        })? {
            if body.len() + chunk.len() > MAX_RESPONSE {
                return Err(invalid());
            }
            body.extend_from_slice(&chunk)
        }
        let payload: Value = serde_json::from_slice(&body).map_err(|_| invalid())?;
        normalize_response(r, &payload)
    }
}
pub fn normalize_response(r: &ModelRequest, payload: &Value) -> NativeResult<Value> {
    let choices = payload["choices"].as_array().ok_or_else(invalid)?;
    if choices.len() != 1 {
        return Err(invalid());
    }
    let choice = &choices[0];
    let m = &choice["message"];
    if m["role"] != "assistant" {
        return Err(NativeError::new(
            "unsupported",
            "模型响应角色不符合当前协议。",
        ));
    }
    if m["refusal"].is_string() {
        return Err(NativeError::new(
            "unsupported",
            "模型响应包含拒绝标记，计划未执行。",
        ));
    }
    let content = match m.get("content") {
        Some(Value::String(s)) if s.len() <= 16384 => Some(s.clone()),
        Some(Value::Null) => None,
        _ => return Err(invalid()),
    };
    let calls = match m.get("tool_calls") {
        None | Some(Value::Null) => vec![],
        Some(Value::Array(c)) if !c.is_empty() && c.len() <= 8 => c.clone(),
        _ => return Err(invalid()),
    };
    let allowed: HashSet<_> = r.tools.iter().map(|t| t.name.as_str()).collect();
    let mut ids = HashSet::new();
    let mut normalized = Vec::new();
    for c in calls {
        let name = c["function"]["name"].as_str().ok_or_else(invalid)?;
        let call_id = c["id"].as_str().ok_or_else(invalid)?;
        let args = c["function"]["arguments"]
            .as_str()
            .filter(|a| a.len() <= 8192)
            .ok_or_else(invalid)?;
        let args: Value = serde_json::from_str(args).map_err(|_| invalid())?;
        if c["type"] != "function"
            || !allowed.contains(name)
            || !id(call_id)
            || !ids.insert(call_id.to_owned())
            || !object(&args, 8192)
        {
            return Err(invalid());
        }
        normalized.push(ToolCall {
            id: call_id.to_owned(),
            name: name.to_owned(),
            arguments: args,
        });
    }
    if normalized.is_empty() {
        if choice["finish_reason"] != "stop" || content.as_ref().is_none_or(|s| s.trim().is_empty())
        {
            return Err(invalid());
        }
    } else if choice["finish_reason"] != "tool_calls" {
        return Err(invalid());
    }
    let mut usage = json!({});
    if let Some(u) = payload.get("usage").filter(|v| !v.is_null()) {
        if !u.is_object() {
            return Err(invalid());
        }
        for (wire, name) in [
            ("prompt_tokens", "promptTokens"),
            ("completion_tokens", "completionTokens"),
            ("total_tokens", "totalTokens"),
        ] {
            if let Some(v) = u.get(wire) {
                let n = v
                    .as_u64()
                    .filter(|n| *n <= 1_000_000_000)
                    .ok_or_else(invalid)?;
                usage[name] = json!(n)
            }
        }
    }
    validate_usage(&usage)?;
    Ok(
        json!({"callId":r.call_id,"ok":true,"modelFingerprint":r.model_fingerprint,"message":Message{role:"assistant".into(),content,tool_calls:normalized,tool_call_id:None},"usage":usage}),
    )
}
pub(crate) fn validate_usage(usage: &Value) -> NativeResult<()> {
    if let Some(total) = usage["totalTokens"].as_u64() {
        let prompt = usage["promptTokens"].as_u64();
        let completion = usage["completionTokens"].as_u64();
        if prompt.is_some_and(|n| n > total)
            || completion.is_some_and(|n| n > total)
            || prompt
                .zip(completion)
                .is_some_and(|(p, c)| p.saturating_add(c) > total)
        {
            return Err(invalid());
        }
    }
    Ok(())
}

#[cfg(test)]
mod local_credential_check_tests {
    use super::*;
    use crate::model::Vault;
    use crate::protocol::ModelSave;
    use std::sync::{atomic::AtomicUsize, mpsc};

    enum Answer {
        Key(Vec<u8>),
        Error(i32),
        Canary,
    }
    struct FixtureVault {
        answer: Answer,
        reads: AtomicUsize,
        writes: AtomicUsize,
    }
    impl Vault for FixtureVault {
        fn set(&self, _: &str, _: &[u8]) -> NativeResult<()> {
            self.writes.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
        fn delete(&self, _: &str) -> NativeResult<()> {
            panic!("credential check must not delete")
        }
        fn get(&self, _: &str) -> NativeResult<Vec<u8>> {
            self.reads.fetch_add(1, Ordering::SeqCst);
            match &self.answer {
                Answer::Key(key) => Ok(key.clone()),
                Answer::Error(status) => Err(credential_security_error(*status)),
                Answer::Canary => Err(NativeError::new(
                    "auth",
                    "CANARY-secret-account-service-/private/SYNTHETIC",
                )),
            }
        }
    }
    fn fixture(vault: Arc<dyn Vault>) -> (std::path::PathBuf, Arc<ModelStore>) {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../.local/local-credential-check-fixtures")
            .join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir_all(&dir).unwrap();
        let store =
            Arc::new(ModelStore::open_with_vault(&dir.join("native.sqlite"), vault).unwrap());
        store
            .save(ModelSave {
                models: Default::default(),
                protocol: "openai-chat-completions".into(),
                endpoint: "https://synthetic.invalid/credential-only".into(),
                model: "synthetic-model".into(),
                api_key: Some("synthetic-saved-key".into()),
            })
            .unwrap();
        (dir, store)
    }
    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
    }
    fn settled(store: &ModelStore) {
        let until = Instant::now() + Duration::from_secs(2);
        while store.api_credential_read_pending() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(!store.api_credential_read_pending());
    }
    #[test]
    fn local_credential_check_returns_only_fixed_results_and_preserves_configuration() {
        use CredentialCheckReason::*;
        for (answer, expected) in [
            (
                Answer::Key(b"synthetic-valid-key".to_vec()),
                CredentialCheckReply::Readable,
            ),
            (Answer::Key(vec![0xff]), Unavailable.reply()),
            (Answer::Error(-25300), ItemNotFound.reply()),
            (Answer::Error(-128), UserCancelled.reply()),
            (Answer::Error(-25308), InteractionNotAllowed.reply()),
            (Answer::Error(-25293), AuthFailed.reply()),
            (Answer::Error(i32::MIN), Unavailable.reply()),
            (Answer::Canary, Unavailable.reply()),
        ] {
            let vault = Arc::new(FixtureVault {
                answer,
                reads: AtomicUsize::new(0),
                writes: AtomicUsize::new(0),
            });
            let (dir, store) = fixture(vault.clone());
            let before = store.metadata().unwrap();
            let check = store
                .begin_credential_check("synthetic-check", before["fingerprint"].as_str().unwrap())
                .unwrap();
            let reply = runtime().block_on(check.read(|| true));
            assert_eq!(reply, expected);
            let wire = serde_json::to_string(&reply).unwrap();
            assert!(
                !wire.contains("CANARY")
                    && !wire.contains("synthetic")
                    && !wire.contains("fingerprint")
                    && !wire.contains("account")
                    && !wire.contains("service")
            );
            assert_eq!(vault.reads.load(Ordering::SeqCst), 1);
            assert_eq!(vault.writes.load(Ordering::SeqCst), 1);
            assert_eq!(store.metadata().unwrap(), before);
            drop(check);
            settled(&store);
            drop(store);
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
    #[test]
    fn local_credential_check_precancel_duplicate_saturation_and_model_namespace_are_closed() {
        let vault = Arc::new(FixtureVault {
            answer: Answer::Key(b"synthetic-key".to_vec()),
            reads: AtomicUsize::new(0),
            writes: AtomicUsize::new(0),
        });
        let (dir, store) = fixture(vault.clone());
        let fp = store.fingerprint().unwrap().unwrap();
        let production = Arc::new(Cancel::default());
        store
            .calls
            .active
            .lock()
            .unwrap()
            .insert("same-id".into(), production.clone());
        store.claim("same-id", "model.credential.check").unwrap();
        assert_eq!(
            store.cancel_credential_check("same-id"),
            json!({"status":"not_active"})
        );
        assert!(!production.cancelled.load(Ordering::SeqCst));
        let check = store.begin_credential_check("same-id", &fp).unwrap();
        assert_eq!(
            runtime().block_on(check.read(|| true)),
            CredentialCheckReason::Stopped.reply()
        );
        assert_eq!(
            store.cancel_credential_check("same-id"),
            json!({"status":"stopping"})
        );
        assert!(!production.cancelled.load(Ordering::SeqCst));
        drop(check);
        assert!(store.begin_credential_check("same-id", &fp).is_err());
        let check = store.begin_credential_check("maintenance", &fp).unwrap();
        store.cancel_all();
        assert_eq!(
            runtime().block_on(check.read(|| true)),
            CredentialCheckReason::Stopped.reply()
        );
        drop(check);
        for n in 0..MAX_CREDENTIAL_CHECK_RECORDS + 2 {
            store.cancel_credential_check(&format!("pre-{n}"));
        }
        let records = store.calls.credential_checks.lock().unwrap();
        assert_eq!(records.records.len(), MAX_CREDENTIAL_CHECK_RECORDS);
        assert!(records.admission_closed);
        assert!(records.records.contains_key("pre-0"));
        drop(records);
        assert!(store.begin_credential_check("new-check", &fp).is_err());
        assert!(store.begin_credential_check("pre-0", &fp).is_err());
        assert_eq!(vault.reads.load(Ordering::SeqCst), 0);
        drop(store);
        let reopened =
            ModelStore::open_with_vault(&dir.join("native.sqlite"), vault.clone()).unwrap();
        assert!(reopened.claim("same-id", "model.credential.check").is_err());
        drop(reopened);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn local_credential_check_timeout_keeps_actual_read_lease_and_drops_late_key() {
        struct Block {
            entered: Mutex<Option<mpsc::Sender<()>>>,
            release: Mutex<mpsc::Receiver<()>>,
            reads: AtomicUsize,
        }
        impl Vault for Block {
            fn set(&self, _: &str, _: &[u8]) -> NativeResult<()> {
                Ok(())
            }
            fn delete(&self, _: &str) -> NativeResult<()> {
                panic!("no deletion")
            }
            fn get(&self, _: &str) -> NativeResult<Vec<u8>> {
                self.reads.fetch_add(1, Ordering::SeqCst);
                if let Some(tx) = self.entered.lock().unwrap().take() {
                    tx.send(()).unwrap();
                }
                self.release.lock().unwrap().recv().unwrap();
                Ok(b"synthetic-valid-late-key".to_vec())
            }
        }
        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let vault = Arc::new(Block {
            entered: Mutex::new(Some(entered_tx)),
            release: Mutex::new(release_rx),
            reads: AtomicUsize::new(0),
        });
        let (dir, store) = fixture(vault.clone());
        let fp = store.fingerprint().unwrap().unwrap();
        let check = store
            .credential_check_fixture("short", &fp, Duration::from_millis(120))
            .unwrap();
        let (done_tx, done_rx) = mpsc::channel();
        let job = std::thread::spawn(move || {
            let r = runtime();
            let result = r.block_on(check.read(|| true));
            drop(check);
            drop(r);
            done_tx.send(result).unwrap();
        });
        entered_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(
            done_rx.recv_timeout(Duration::from_secs(1)).unwrap(),
            CredentialCheckReason::Timeout.reply()
        );
        assert!(store.api_credential_read_pending());
        let check = store.begin_credential_check("next", &fp).unwrap();
        assert_eq!(
            runtime().block_on(check.read(|| true)),
            CredentialCheckReason::Unavailable.reply()
        );
        drop(check);
        assert_eq!(vault.reads.load(Ordering::SeqCst), 1);
        release_tx.send(()).unwrap();
        job.join().unwrap();
        settled(&store);
        assert_eq!(vault.reads.load(Ordering::SeqCst), 1);
        drop(store);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn local_credential_check_rejects_changed_fingerprint_before_vault() {
        let vault = Arc::new(FixtureVault {
            answer: Answer::Key(b"synthetic-key".to_vec()),
            reads: AtomicUsize::new(0),
            writes: AtomicUsize::new(0),
        });
        let (dir, store) = fixture(vault.clone());
        let check = store
            .begin_credential_check("mismatch", &"f".repeat(64))
            .unwrap();
        assert_eq!(
            runtime().block_on(check.read(|| true)),
            CredentialCheckReason::ConfigurationChanged.reply()
        );
        assert_eq!(vault.reads.load(Ordering::SeqCst), 0);
        drop(check);
        settled(&store);
        drop(store);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn local_credential_check_cancelled_secret_gate_waiter_never_reads_after_release() {
        struct GateVault {
            sets: AtomicUsize,
            reads: AtomicUsize,
            entered: Mutex<Option<mpsc::Sender<()>>>,
            release: Mutex<mpsc::Receiver<()>>,
        }
        impl Vault for GateVault {
            fn set(&self, _: &str, _: &[u8]) -> NativeResult<()> {
                if self.sets.fetch_add(1, Ordering::SeqCst) > 0 {
                    if let Some(tx) = self.entered.lock().unwrap().take() {
                        tx.send(()).unwrap();
                    }
                    self.release.lock().unwrap().recv().unwrap();
                }
                Ok(())
            }
            fn get(&self, _: &str) -> NativeResult<Vec<u8>> {
                self.reads.fetch_add(1, Ordering::SeqCst);
                Ok(b"synthetic-valid-key".to_vec())
            }
            fn delete(&self, _: &str) -> NativeResult<()> {
                Ok(())
            }
        }
        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let vault = Arc::new(GateVault {
            sets: AtomicUsize::new(0),
            reads: AtomicUsize::new(0),
            entered: Mutex::new(Some(entered_tx)),
            release: Mutex::new(release_rx),
        });
        let (dir, store) = fixture(vault.clone());
        let fp = store.fingerprint().unwrap().unwrap();
        let holder = store.clone();
        let held = std::thread::spawn(move || {
            holder.credential(
                crate::model::CredentialRequest {
                    event: "credential".into(),
                    request_id: uuid::Uuid::new_v4().to_string(),
                    operation: "set".into(),
                    attempt_id: uuid::Uuid::new_v4().to_string(),
                    value: Some("synthetic-registration-key".into()),
                },
                || true,
            )
        });
        entered_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        let check = store.begin_credential_check("gate-waiter", &fp).unwrap();
        let (done_tx, done_rx) = mpsc::channel();
        let reader = std::thread::spawn(move || {
            let result = runtime().block_on(check.read(|| true));
            drop(check);
            done_tx.send(result).unwrap();
        });
        let until = Instant::now() + Duration::from_secs(2);
        while !store.api_credential_read_pending() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(store.api_credential_read_pending());
        store.cancel_credential_check("gate-waiter");
        assert_eq!(
            done_rx.recv_timeout(Duration::from_secs(1)).unwrap(),
            CredentialCheckReason::Stopped.reply()
        );
        assert_eq!(vault.reads.load(Ordering::SeqCst), 0);
        release_tx.send(()).unwrap();
        held.join().unwrap().unwrap();
        reader.join().unwrap();
        settled(&store);
        assert_eq!(vault.reads.load(Ordering::SeqCst), 0);
        drop(store);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn contradictory_usage_never_releases_a_plan_and_conservative_totals_are_valid() {
        let (dir, store) = store("https://fixture.example/v1");
        let request = request(&store);
        let mut response: Value = serde_json::from_str(TOOL).unwrap();
        for usage in [
            json!({"prompt_tokens":10000,"completion_tokens":5000,"total_tokens":0}),
            json!({"prompt_tokens":10,"total_tokens":9}),
            json!({"completion_tokens":10,"total_tokens":9}),
        ] {
            response["usage"] = usage;
            assert_eq!(
                normalize_response(&request, &response).unwrap_err().kind,
                "protocol"
            );
        }
        response["usage"] = json!({"prompt_tokens":10,"completion_tokens":4,"total_tokens":20});
        assert!(normalize_response(&request, &response).is_ok());
        response["usage"] = json!({});
        assert!(normalize_response(&request, &response).is_ok());
        drop(store);
        std::fs::remove_dir_all(dir).unwrap();
    }
    use crate::{model::Vault, protocol::ModelSave};
    use std::{
        io::{Read, Write},
        net::TcpListener,
        path::PathBuf,
        sync::mpsc,
    };
    #[derive(Default)]
    struct MemoryVault(Mutex<HashMap<String, Vec<u8>>>);
    impl Vault for MemoryVault {
        fn set(&self, a: &str, k: &[u8]) -> NativeResult<()> {
            self.0.lock().unwrap().insert(a.into(), k.to_vec());
            Ok(())
        }
        fn get(&self, a: &str) -> NativeResult<Vec<u8>> {
            self.0.lock().unwrap().get(a).cloned().ok_or_else(invalid)
        }
        fn delete(&self, a: &str) -> NativeResult<()> {
            self.0.lock().unwrap().remove(a);
            Ok(())
        }
    }
    fn store(endpoint: &str) -> (PathBuf, Arc<ModelStore>) {
        let dir = std::env::current_dir()
            .unwrap()
            .join("../.local/native-agent-unit")
            .join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir_all(&dir).unwrap();
        let s = Arc::new(
            ModelStore::open_with_vault(
                &dir.join("native.sqlite"),
                Arc::new(MemoryVault::default()),
            )
            .unwrap(),
        );
        s.save(ModelSave {
            models: Default::default(),
            protocol: "openai-chat-completions".into(),
            endpoint: endpoint.into(),
            model: "fixture-model".into(),
            api_key: Some("fixture-private-key".into()),
        })
        .unwrap();
        (dir, s)
    }
    fn request(s: &ModelStore) -> ModelRequest {
        ModelRequest {
            call_id: uuid::Uuid::new_v4().to_string(),
            task_id: "task-1".into(),
            account_key: "a".repeat(64),
            chat_id: "oc_fixture".into(),
            policy_id: "policy-1".into(),
            policy_version: 1,
            model_fingerprint: s.fingerprint().unwrap().unwrap(),
            messages: vec![Message {
                role: "user".into(),
                content: Some("Find the owner-selected document.".into()),
                tool_calls: vec![],
                tool_call_id: None,
            }],
            tools: vec![Tool {
                name: "documents_search".into(),
                description: "Search selected documents".into(),
                parameters: json!({"type":"object","properties":{"query":{"type":"string"}},"required":["query"],"additionalProperties":false}),
            }],
            max_output_tokens: 128,
            timeout_ms: 5000,
        }
    }
    #[test]
    fn api_local_diagnostic_vocabulary_retention_and_frozen_snapshot_are_bounded() {
        let stages = [
            ApiLocalStage::CredentialNotStarted,
            ApiLocalStage::GateWait,
            ApiLocalStage::MetadataCheck,
            ApiLocalStage::VaultCall,
            ApiLocalStage::ResultFence,
            ApiLocalStage::HttpPrepare,
            ApiLocalStage::HttpWaitEntered,
            ApiLocalStage::ResponseHeadersReceived,
        ];
        let stage_names = [
            "credential_not_started",
            "gate_wait",
            "metadata_check",
            "vault_call",
            "result_fence",
            "http_prepare",
            "http_wait_entered",
            "response_headers_received",
        ];
        for (stage, name) in stages.into_iter().zip(stage_names) {
            for (termination, term) in [
                (ApiTermination::Stopped, "stopped"),
                (ApiTermination::Deadline, "deadline"),
                (ApiTermination::ReturnedError, "returned_error"),
            ] {
                let diagnostic = ApiLocalDiagnostic { stage, termination };
                assert_eq!(json!(diagnostic), json!({"stage":name,"termination":term}));
                let error = NativeError::new("process", "fixed failure")
                    .with_api_local_diagnostic(diagnostic);
                assert_eq!(
                    error.private_model_error(),
                    json!({"kind":"process","message":"fixed failure"})
                );
                assert_eq!(
                    crate::protocol::error_reply("synthetic", 1, error)["error"],
                    json!({"kind":"process","message":"fixed failure"})
                );
            }
        }
        let progress = ApiProgress::default();
        for (marker, expected) in [
            (
                CredentialStage::NotStarted,
                ApiLocalStage::CredentialNotStarted,
            ),
            (CredentialStage::GateWait, ApiLocalStage::GateWait),
            (CredentialStage::MetadataCheck, ApiLocalStage::MetadataCheck),
            (CredentialStage::VaultCall, ApiLocalStage::VaultCall),
            (CredentialStage::ResultFence, ApiLocalStage::ResultFence),
        ] {
            progress.credential.set(marker);
            assert_eq!(progress.stage(), expected);
        }
        progress.credential.set(CredentialStage::VaultCall);
        let frozen = progress.freeze(ApiTermination::Stopped);
        progress.credential.set(CredentialStage::ResultFence);
        progress.advance_http(3);
        assert_eq!(progress.freeze(ApiTermination::ReturnedError), frozen);
        assert_eq!(progress.frozen(), Some(frozen));

        let calls = ModelCalls::default();
        for index in 0..20 {
            let registration =
                calls.register_api(&format!("CANARY-local-account-service-path-{index}"));
            registration.progress.freeze(ApiTermination::Deadline);
        }
        assert_eq!(
            calls.api_diagnostics.lock().unwrap().records.len(),
            MAX_RETAINED_API_DIAGNOSTICS
        );
        let stale = calls.register_api("reused");
        stale.progress.freeze(ApiTermination::Stopped);
        let mut replacement = calls.register_api("reused");
        drop(stale);
        assert!(Arc::ptr_eq(
            &calls.api_diagnostics.lock().unwrap().records["reused"],
            &replacement.progress
        ));
        replacement.succeeded = true;
        drop(replacement);
        assert!(
            !calls
                .api_diagnostics
                .lock()
                .unwrap()
                .records
                .contains_key("reused")
        );
        let unfinished = calls.register_api("unfinished");
        drop(unfinished);
        assert!(
            !calls
                .api_diagnostics
                .lock()
                .unwrap()
                .records
                .contains_key("unfinished")
        );
        for progress in calls.api_diagnostics.lock().unwrap().records.values() {
            let value = json!(progress.frozen().unwrap());
            assert_eq!(value.as_object().unwrap().len(), 2);
            assert!(!value.to_string().contains("CANARY"));
        }
        println!(
            "synthetic_api_local_diagnostic vocabulary=24 frozen=true retained_cap=16 public_error_unchanged=true sensitive_values=0"
        );
    }
    #[test]
    fn api_local_diagnostic_observes_credential_and_http_stops_without_late_dispatch() {
        struct ControlledVault {
            block: bool,
            fail: bool,
            entered: Mutex<Option<mpsc::Sender<()>>>,
            release: Mutex<mpsc::Receiver<()>>,
        }
        impl Vault for ControlledVault {
            fn set(&self, _: &str, _: &[u8]) -> NativeResult<()> {
                Ok(())
            }
            fn delete(&self, _: &str) -> NativeResult<()> {
                Ok(())
            }
            fn get(&self, _: &str) -> NativeResult<Vec<u8>> {
                if let Some(tx) = self.entered.lock().unwrap().take() {
                    tx.send(()).unwrap();
                }
                if self.block {
                    self.release
                        .lock()
                        .unwrap()
                        .recv_timeout(Duration::from_secs(4))
                        .map_err(|_| invalid())?;
                }
                if self.fail {
                    Err(credential_security_error(-25300))
                } else {
                    Ok(b"CANARY-valid-synthetic-key".to_vec())
                }
            }
        }
        for scenario in [
            "credential_cancel",
            "credential_deadline",
            "credential_error",
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            listener.set_nonblocking(true).unwrap();
            let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../.local/api-local-diagnostic-unit")
                .join(uuid::Uuid::new_v4().to_string());
            std::fs::create_dir_all(&dir).unwrap();
            let (entered_tx, entered_rx) = mpsc::channel();
            let (release_tx, release_rx) = mpsc::channel();
            let store = Arc::new(
                ModelStore::open_with_vault(
                    &dir.join("native.sqlite"),
                    Arc::new(ControlledVault {
                        block: scenario != "credential_error",
                        fail: scenario == "credential_error",
                        entered: Mutex::new(Some(entered_tx)),
                        release: Mutex::new(release_rx),
                    }),
                )
                .unwrap(),
            );
            store
                .save(ModelSave {
                    models: Default::default(),
                    protocol: "openai-chat-completions".into(),
                    endpoint: format!("http://{}/v1", listener.local_addr().unwrap()),
                    model: "fixture-model".into(),
                    api_key: Some("fixture-key".into()),
                })
                .unwrap();
            let mut r = request(&store);
            r.timeout_ms = if scenario == "credential_deadline" {
                1000
            } else {
                5000
            };
            let id = r.call_id.clone();
            let inference_store = store.clone();
            let (done_tx, done_rx) = mpsc::channel();
            let inference = std::thread::spawn(move || {
                let result = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .unwrap()
                    .block_on(inference_store.infer(r, || true));
                done_tx.send(result).unwrap();
            });
            let entered = entered_rx.recv_timeout(Duration::from_secs(2)).is_ok();
            if scenario == "credential_cancel" {
                store.cancel_call(&id);
            }
            let observed = done_rx.recv_timeout(Duration::from_millis(1500));
            let returned_before_release = observed.is_ok();
            let snapshot_before_release = store.api_local_diagnostic(&id);
            let _ = release_tx.send(());
            let result =
                observed.unwrap_or_else(|_| done_rx.recv_timeout(Duration::from_secs(3)).unwrap());
            inference.join().unwrap();
            let until = Instant::now() + Duration::from_secs(2);
            while store.api_credential_read_pending() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(1));
            }
            assert!(!store.api_credential_read_pending());
            assert!(entered && returned_before_release);
            let error = result.unwrap_err();
            let expected = ApiLocalDiagnostic {
                stage: ApiLocalStage::VaultCall,
                termination: match scenario {
                    "credential_cancel" => ApiTermination::Stopped,
                    "credential_deadline" => ApiTermination::Deadline,
                    _ => ApiTermination::ReturnedError,
                },
            };
            assert_eq!(error.api_local_diagnostic, Some(expected));
            assert_eq!(snapshot_before_release, Some(expected));
            assert_eq!(store.api_local_diagnostic(&id), Some(expected));
            assert_eq!(
                error.kind,
                if scenario == "credential_cancel" {
                    "process"
                } else {
                    "auth"
                }
            );
            assert!(
                matches!(listener.accept(), Err(e) if e.kind()==std::io::ErrorKind::WouldBlock)
            );
            assert!(
                !json!(error.api_local_diagnostic)
                    .to_string()
                    .contains("CANARY")
            );
            println!(
                "synthetic_api_local_stage scenario={scenario} before_release=true frozen=true late_key_http=0"
            );
            drop(store);
            std::fs::remove_dir_all(dir).unwrap();
        }
        for scenario in [
            "wait_cancel",
            "headers_cancel",
            "headers_deadline",
            "headers_error",
            "success",
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let endpoint = format!("http://{}/v1", listener.local_addr().unwrap());
            let (ready_tx, ready_rx) = mpsc::channel();
            let (release_tx, release_rx) = mpsc::channel();
            let server = std::thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut data = Vec::new();
                let mut chunk = [0; 8192];
                loop {
                    let n = stream.read(&mut chunk).unwrap();
                    assert!(n > 0);
                    data.extend_from_slice(&chunk[..n]);
                    if let Some(i) = data.windows(4).position(|b| b == b"\r\n\r\n") {
                        let len = String::from_utf8_lossy(&data[..i])
                            .lines()
                            .find_map(|line| {
                                line.to_ascii_lowercase()
                                    .strip_prefix("content-length:")
                                    .and_then(|s| s.trim().parse::<usize>().ok())
                            })
                            .unwrap_or(0);
                        if data.len() >= i + 4 + len {
                            break;
                        }
                    }
                }
                if scenario == "wait_cancel" {
                    ready_tx.send(()).unwrap();
                    let _ = release_rx.recv_timeout(Duration::from_secs(3));
                } else {
                    let (status, body) = if scenario == "headers_error" {
                        (
                            "422 Unprocessable Entity",
                            r#"{"error":{"code":"invalid_request","param":"tools","message":"CANARY-provider-body"}}"#,
                        )
                    } else {
                        ("200 OK", TEXT)
                    };
                    write!(stream,"HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",body.len()).unwrap();
                    stream.flush().unwrap();
                    ready_tx.send(()).unwrap();
                    if scenario == "headers_cancel" || scenario == "headers_deadline" {
                        let _ = release_rx.recv_timeout(Duration::from_secs(3));
                    }
                    let _ = stream.write_all(body.as_bytes());
                }
            });
            let (dir, store) = store(&endpoint);
            let mut r = request(&store);
            r.timeout_ms = if scenario == "headers_deadline" {
                1000
            } else {
                5000
            };
            let id = r.call_id.clone();
            let inference_store = store.clone();
            let (done_tx, done_rx) = mpsc::channel();
            let inference = std::thread::spawn(move || {
                let result = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .unwrap()
                    .block_on(inference_store.infer(r, || true));
                done_tx.send(result).unwrap();
            });
            ready_rx.recv_timeout(Duration::from_secs(2)).unwrap();
            if scenario == "wait_cancel"
                || scenario == "headers_cancel"
                || scenario == "headers_deadline"
            {
                let expected = if scenario == "wait_cancel" {
                    ApiLocalStage::HttpWaitEntered
                } else {
                    ApiLocalStage::ResponseHeadersReceived
                };
                let until = Instant::now() + Duration::from_secs(1);
                while Instant::now() < until {
                    let stage = store
                        .calls
                        .api_diagnostics
                        .lock()
                        .unwrap()
                        .records
                        .get(&id)
                        .map(|p| p.stage());
                    if stage == Some(expected) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(1));
                }
                if scenario != "headers_deadline" {
                    store.cancel_call(&id);
                }
            }
            let observed = done_rx.recv_timeout(Duration::from_millis(1600));
            let returned_before_release = observed.is_ok();
            let _ = release_tx.send(());
            let result =
                observed.unwrap_or_else(|_| done_rx.recv_timeout(Duration::from_secs(3)).unwrap());
            inference.join().unwrap();
            server.join().unwrap();
            assert!(returned_before_release);
            if scenario == "success" {
                assert!(result.is_ok());
                assert!(store.api_local_diagnostic(&id).is_none());
            } else {
                let error = result.unwrap_err();
                assert_eq!(
                    error.api_local_diagnostic,
                    Some(ApiLocalDiagnostic {
                        stage: if scenario == "wait_cancel" {
                            ApiLocalStage::HttpWaitEntered
                        } else {
                            ApiLocalStage::ResponseHeadersReceived
                        },
                        termination: if scenario == "headers_deadline" {
                            ApiTermination::Deadline
                        } else if scenario == "headers_error" {
                            ApiTermination::ReturnedError
                        } else {
                            ApiTermination::Stopped
                        },
                    })
                );
                if scenario == "headers_error" {
                    assert_eq!(error.message, "模型服务返回 HTTP 422，本轮请求未完成。");
                    assert!(error.http_diagnostic.is_some());
                }
                assert!(!error.private_model_error().to_string().contains("CANARY"));
            }
            println!(
                "synthetic_api_local_stage scenario={scenario} fixed_marker=true sdk_keychain=0"
            );
            drop(store);
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
    #[test]
    fn credential_purpose_production_cancel_keeps_manual_handle_but_all_cancels_both() {
        let (dir, store) = store("https://synthetic.invalid/credential-only");
        let production = Arc::new(Cancel::default());
        store
            .calls
            .active
            .lock()
            .unwrap()
            .insert("synthetic-production".into(), production.clone());
        let generation = store.inference_generation();
        let fingerprint = store.fingerprint().unwrap().unwrap();
        let check = store
            .begin_credential_check("synthetic-manual", &fingerprint)
            .unwrap();
        store.cancel_production();
        assert!(production.cancelled.load(Ordering::SeqCst));
        assert!(store.inference_generation() > generation);
        assert!(check.status().is_ok());
        store.cancel_all();
        assert_eq!(check.status(), Err(CredentialCheckReason::Stopped));
        assert!(production.cancelled.load(Ordering::SeqCst));
        drop(check);
        drop(store);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn credential_diagnostics_are_a_closed_vocabulary_without_private_values() {
        let mut messages = HashSet::new();
        for (stage, label) in [
            (CredentialStage::NotStarted, "not_started"),
            (CredentialStage::GateWait, "gate_wait"),
            (CredentialStage::MetadataCheck, "metadata_check"),
            (CredentialStage::VaultCall, "vault_call"),
            (CredentialStage::ResultFence, "result_fence"),
        ] {
            let progress = CredentialProgress::default();
            progress.set(stage);
            for (error, termination) in [
                (progress.timeout(), "timeout"),
                (progress.job_failure(), "job_failure"),
            ] {
                assert_eq!(error.kind, "auth");
                assert_eq!(
                    error.message,
                    format!("模型凭据读取未完成（{label}/{termination}），模型请求未发送。")
                );
                messages.insert(error.message);
            }
        }
        for (status, termination) in [
            (-25300, "returned_item_not_found"),
            (-128, "returned_user_cancelled"),
            (-25308, "returned_interaction_not_allowed"),
            (-25293, "returned_auth_failed"),
            (i32::MIN, "returned_other"),
            (i32::MAX, "returned_other"),
            (0, "returned_other"),
        ] {
            let error = credential_security_error(status);
            assert_eq!(error.kind, "auth");
            assert_eq!(
                error.message,
                format!("模型凭据读取未完成（vault_call/{termination}），模型请求未发送。")
            );
            messages.insert(error.message);
        }
        let canary = "CANARY-secret-account-service-/private/SYNTHETIC-https://synthetic.invalid/?token=CANARY";
        let error = credential_vault_error(NativeError::new("auth", canary));
        let wire = crate::protocol::error_reply("synthetic-request", 0, error).to_string();
        assert!(!wire.contains(canary) && !wire.contains("CANARY"));
        assert_eq!(messages.len(), 15);
        let progress = CredentialProgress::default();
        progress.marker.store(u8::MAX, Ordering::SeqCst);
        assert_eq!(
            progress.timeout().message,
            credential_message!("not_started", "timeout")
        );
    }

    #[test]
    fn credential_result_classification_preserves_success_and_metadata_errors() {
        struct ResultVault {
            returned_error: bool,
            reads: std::sync::atomic::AtomicUsize,
        }
        impl Vault for ResultVault {
            fn set(&self, _: &str, _: &[u8]) -> NativeResult<()> {
                Ok(())
            }
            fn delete(&self, _: &str) -> NativeResult<()> {
                Ok(())
            }
            fn get(&self, _: &str) -> NativeResult<Vec<u8>> {
                self.reads.fetch_add(1, Ordering::SeqCst);
                if self.returned_error {
                    Err(credential_security_error(-25300))
                } else {
                    Ok(b"synthetic-valid-api-key".to_vec())
                }
            }
        }
        for (returned_error, metadata_mismatch) in [(true, false), (false, false), (false, true)] {
            let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../.local/native-credential-result")
                .join(uuid::Uuid::new_v4().to_string());
            std::fs::create_dir_all(&dir).unwrap();
            let vault = Arc::new(ResultVault {
                returned_error,
                reads: std::sync::atomic::AtomicUsize::new(0),
            });
            let store = Arc::new(
                ModelStore::open_with_vault(&dir.join("native.sqlite"), vault.clone()).unwrap(),
            );
            store
                .save(ModelSave {
                    models: Default::default(),
                    protocol: "openai-chat-completions".into(),
                    endpoint: "https://synthetic.invalid/v1".into(),
                    model: "fixture-model".into(),
                    api_key: Some("synthetic-private-api-key".into()),
                })
                .unwrap();
            let fingerprint = if metadata_mismatch {
                "synthetic-mismatched-fingerprint".into()
            } else {
                store.fingerprint().unwrap().unwrap()
            };
            let progress = Arc::new(CredentialProgress::default());
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            let result = runtime.block_on(store.api_credential(
                &fingerprint,
                &Arc::new(Cancel::default()),
                Instant::now() + Duration::from_secs(2),
                &progress,
            ));
            if metadata_mismatch {
                let Err(error) = result else {
                    panic!("metadata mismatch accepted")
                };
                assert_eq!(error.kind, "conflict");
                assert!(matches!(progress.stage(), CredentialStage::MetadataCheck));
            } else if returned_error {
                let Err(error) = result else {
                    panic!("Vault failure accepted")
                };
                assert_eq!(
                    error.message,
                    credential_message!("vault_call", "returned_item_not_found")
                );
                assert!(matches!(progress.stage(), CredentialStage::VaultCall));
            } else {
                let Ok((_, key)) = result else {
                    panic!("synthetic credential success failed")
                };
                assert_eq!(&*key, b"synthetic-valid-api-key");
                assert!(matches!(progress.stage(), CredentialStage::ResultFence));
            }
            assert_eq!(
                vault.reads.load(Ordering::SeqCst),
                if metadata_mismatch { 0 } else { 1 }
            );
            let until = Instant::now() + Duration::from_secs(2);
            while store.api_credential_read_pending() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(1));
            }
            assert!(!store.api_credential_read_pending());
            drop(runtime);
            drop(store);
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn api_credential_wait_returns_on_deadline_and_cancel_before_vault_release() {
        struct BlockingVault {
            entered: Mutex<Option<mpsc::Sender<()>>>,
            release: Mutex<mpsc::Receiver<()>>,
        }
        impl Vault for BlockingVault {
            fn set(&self, _: &str, _: &[u8]) -> NativeResult<()> {
                Ok(())
            }
            fn get(&self, _: &str) -> NativeResult<Vec<u8>> {
                if let Some(tx) = self.entered.lock().unwrap().take() {
                    tx.send(()).unwrap();
                }
                self.release
                    .lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(5))
                    .map_err(|_| invalid())?;
                // No HTTP is possible even if a future regression misses the
                // current/cancel guard: this synthetic key is not UTF-8.
                Ok(vec![0xff])
            }
            fn delete(&self, _: &str) -> NativeResult<()> {
                Ok(())
            }
        }
        let mut observations = Vec::new();
        for cancel_early in [false, true] {
            let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../.local/native-api-credential-deadline")
                .join(uuid::Uuid::new_v4().to_string());
            std::fs::create_dir_all(&dir).unwrap();
            let (entered_tx, entered_rx) = mpsc::channel();
            let (release_tx, release_rx) = mpsc::channel();
            let store = Arc::new(
                ModelStore::open_with_vault(
                    &dir.join("native.sqlite"),
                    Arc::new(BlockingVault {
                        entered: Mutex::new(Some(entered_tx)),
                        release: Mutex::new(release_rx),
                    }),
                )
                .unwrap(),
            );
            store
                .save(ModelSave {
                    models: Default::default(),
                    protocol: "openai-chat-completions".into(),
                    endpoint: "https://synthetic.invalid/v1".into(),
                    model: "fixture-model".into(),
                    api_key: Some("fixture-private-key".into()),
                })
                .unwrap();
            let mut owned = request(&store);
            owned.timeout_ms = 1000;
            let call_id = owned.call_id.clone();
            let current = Arc::new(AtomicBool::new(true));
            let check_current = current.clone();
            let inference_store = store.clone();
            let (done_tx, done_rx) = mpsc::channel();
            let inference = std::thread::spawn(move || {
                // Match Worker.begin_model: the runtime arm is dropped before
                // completion is published, so detached Tokio blocking jobs
                // cannot make this observation falsely look timely.
                let result = match tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    Ok(runtime) => runtime.block_on(
                        inference_store.infer(owned, || check_current.load(Ordering::SeqCst)),
                    ),
                    Err(_) => Err(invalid()),
                };
                done_tx.send(result).unwrap();
            });
            let entered = entered_rx.recv_timeout(Duration::from_secs(2)).is_ok();
            if cancel_early {
                store.cancel_call(&call_id);
            }
            let started = std::time::Instant::now();
            let observed = done_rx.recv_timeout(if cancel_early {
                Duration::from_millis(300)
            } else {
                Duration::from_millis(1500)
            });
            let returned_before_release = observed.is_ok();
            let elapsed = started.elapsed();
            // Always release and reap the fixture before the expected red
            // assertion. Current=false and cancellation precede release.
            current.store(false, Ordering::SeqCst);
            store.cancel_call(&call_id);
            let _ = release_tx.send(());
            let result = match observed {
                Ok(result) => result,
                Err(_) => done_rx.recv_timeout(Duration::from_secs(3)).unwrap(),
            };
            inference.join().unwrap();
            let until = Instant::now() + Duration::from_secs(2);
            while store.api_credential_read_pending() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(1));
            }
            assert!(
                !store.api_credential_read_pending(),
                "credential lease outlived fixture cleanup"
            );
            assert!(entered, "fixture never entered the synthetic Vault");
            assert!(result.is_err(), "fixture accepted a late model result");
            assert_eq!(
                result.unwrap_err().message,
                if cancel_early {
                    cancelled().message
                } else {
                    credential_message!("vault_call", "timeout")
                }
            );
            let scenario = if cancel_early { "cancel" } else { "deadline" };
            println!(
                "synthetic_credential_wait scenario={scenario} returned_before_release={returned_before_release} outer_elapsed_ms={} current_and_cancel_set_before_release=true sdk_keychain_http=0",
                elapsed.as_millis()
            );
            observations.push((scenario, returned_before_release));
            drop(store);
            std::fs::remove_dir_all(dir).unwrap();
        }
        assert!(
            observations.iter().all(|(_, returned)| *returned),
            "API deadline/cancel must complete while credential access is still pending"
        );
    }
    #[test]
    fn api_credential_lease_bounds_late_work_and_rechecks_after_secret_gate() {
        struct LeaseVault {
            block_pending: bool,
            api_reads: std::sync::atomic::AtomicUsize,
            entered: Mutex<Option<mpsc::Sender<()>>>,
            release: Mutex<mpsc::Receiver<()>>,
        }
        impl Vault for LeaseVault {
            fn set(&self, _: &str, _: &[u8]) -> NativeResult<()> {
                Ok(())
            }
            fn delete(&self, _: &str) -> NativeResult<()> {
                Ok(())
            }
            fn get(&self, account: &str) -> NativeResult<Vec<u8>> {
                let pending = account.starts_with("feishu-pending-");
                if !pending {
                    self.api_reads.fetch_add(1, Ordering::SeqCst);
                }
                if pending == self.block_pending {
                    if let Some(tx) = self.entered.lock().unwrap().take() {
                        tx.send(()).unwrap();
                    }
                    self.release
                        .lock()
                        .unwrap()
                        .recv_timeout(Duration::from_secs(5))
                        .map_err(|_| invalid())?;
                }
                Ok(if pending {
                    b"synthetic-pending".to_vec()
                } else {
                    b"synthetic-valid-api-key".to_vec()
                })
            }
        }
        for (block_pending, cancel_early) in [(false, false), (true, true), (true, false)] {
            let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../.local/native-api-credential-lease")
                .join(uuid::Uuid::new_v4().to_string());
            std::fs::create_dir_all(&dir).unwrap();
            let (entered_tx, entered_rx) = mpsc::channel();
            let (release_tx, release_rx) = mpsc::channel();
            let vault = Arc::new(LeaseVault {
                block_pending,
                api_reads: std::sync::atomic::AtomicUsize::new(0),
                entered: Mutex::new(Some(entered_tx)),
                release: Mutex::new(release_rx),
            });
            let store = Arc::new(
                ModelStore::open_with_vault(&dir.join("native.sqlite"), vault.clone()).unwrap(),
            );
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            listener.set_nonblocking(true).unwrap();
            store
                .save(ModelSave {
                    models: Default::default(),
                    protocol: "openai-chat-completions".into(),
                    endpoint: format!("http://{}/v1", listener.local_addr().unwrap()),
                    model: "fixture-model".into(),
                    api_key: Some("fixture-private-key".into()),
                })
                .unwrap();
            let mut gate_holder = None;
            if block_pending {
                let attempt = uuid::Uuid::new_v4().to_string();
                store
                    .credential(
                        crate::model::CredentialRequest {
                            event: "credential".into(),
                            request_id: uuid::Uuid::new_v4().to_string(),
                            operation: "set".into(),
                            attempt_id: attempt.clone(),
                            value: Some("synthetic-pending".into()),
                        },
                        || true,
                    )
                    .unwrap();
                let holder = store.clone();
                gate_holder = Some(std::thread::spawn(move || {
                    holder.credential(
                        crate::model::CredentialRequest {
                            event: "credential".into(),
                            request_id: uuid::Uuid::new_v4().to_string(),
                            operation: "get".into(),
                            attempt_id: attempt,
                            value: None,
                        },
                        || true,
                    )
                }));
                entered_rx.recv_timeout(Duration::from_secs(2)).unwrap();
            }
            let mut owned = request(&store);
            owned.timeout_ms = 1000;
            let call_id = owned.call_id.clone();
            let current = Arc::new(AtomicBool::new(true));
            let check_current = current.clone();
            let infer_store = store.clone();
            let (done_tx, done_rx) = mpsc::channel();
            let inference = std::thread::spawn(move || {
                let result = match tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    Ok(runtime) => runtime.block_on(
                        infer_store.infer(owned, || check_current.load(Ordering::SeqCst)),
                    ),
                    Err(_) => Err(invalid()),
                };
                done_tx.send(result).unwrap();
            });
            if block_pending {
                let until = Instant::now() + Duration::from_secs(2);
                while !store.api_credential_read_pending() && Instant::now() < until {
                    std::thread::sleep(Duration::from_millis(1));
                }
                if cancel_early {
                    store.cancel_call(&call_id);
                }
            } else {
                entered_rx.recv_timeout(Duration::from_secs(2)).unwrap();
            }
            let result = done_rx.recv_timeout(Duration::from_millis(1500));
            let returned_before_release = result.is_ok();
            let lease_held = store.api_credential_read_pending();
            let mut duplicate_rejected = true;
            if !block_pending && returned_before_release {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .unwrap();
                duplicate_rejected = runtime
                    .block_on(store.infer(request(&store), || true))
                    .is_err_and(|e| e.kind == "conflict");
            }
            // Keep current valid while releasing a valid late key. Only the
            // completed operation's own fence may prevent transport startup.
            let _ = release_tx.send(());
            let result =
                result.unwrap_or_else(|_| done_rx.recv_timeout(Duration::from_secs(3)).unwrap());
            inference.join().unwrap();
            if let Some(holder) = gate_holder {
                holder.join().unwrap().unwrap();
            }
            let until = Instant::now() + Duration::from_secs(2);
            while store.api_credential_read_pending() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(1));
            }
            let reads = vault.api_reads.load(Ordering::SeqCst);
            let mut connections = 0;
            let until = Instant::now() + Duration::from_millis(100);
            while Instant::now() < until {
                match listener.accept() {
                    Ok((stream, _)) => {
                        connections += 1;
                        drop(stream);
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(1))
                    }
                    Err(_) => panic!("synthetic listener failed"),
                }
            }
            current.store(false, Ordering::SeqCst);
            store.cancel_all();
            assert!(returned_before_release && lease_held && duplicate_rejected);
            let error = result.unwrap_err();
            assert_eq!(error.kind, if cancel_early { "process" } else { "auth" });
            assert_eq!(
                error.message,
                if cancel_early {
                    cancelled().message
                } else if block_pending {
                    credential_message!("gate_wait", "timeout")
                } else {
                    credential_message!("vault_call", "timeout")
                }
            );
            assert_eq!(
                reads,
                if block_pending { 0 } else { 1 },
                "cancelled gate waiter read credentials or duplicate work escaped the cap"
            );
            assert!(!store.api_credential_read_pending());
            assert_eq!(connections, 0, "valid late key started an HTTP connection");
            println!(
                "synthetic_credential_lease block_pending={block_pending} cancel_early={cancel_early} timely=true cap_or_gate_fence=true lease_released_after_read=true valid_late_key_http_connections={connections} sdk_keychain=0"
            );
            drop(store);
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
    fn server(
        responses: Vec<(String, String)>,
        delay: Duration,
    ) -> (String, mpsc::Receiver<String>, std::thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}/v1", listener.local_addr().unwrap());
        let (tx, rx) = mpsc::channel();
        let thread = std::thread::spawn(move || {
            for (status, body) in responses {
                let (mut c, _) = listener.accept().unwrap();
                c.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
                let mut data = vec![];
                let mut chunk = [0; 8192];
                loop {
                    let n = c.read(&mut chunk).unwrap();
                    if n == 0 {
                        break;
                    }
                    data.extend_from_slice(&chunk[..n]);
                    if let Some(i) = data.windows(4).position(|s| s == b"\r\n\r\n") {
                        let h = String::from_utf8_lossy(&data[..i]);
                        let len = h
                            .lines()
                            .find_map(|l| {
                                l.to_ascii_lowercase()
                                    .strip_prefix("content-length:")
                                    .and_then(|s| s.trim().parse::<usize>().ok())
                            })
                            .unwrap_or(0);
                        if data.len() >= i + 4 + len {
                            break;
                        }
                    }
                }
                tx.send(String::from_utf8(data).unwrap()).unwrap();
                std::thread::sleep(delay);
                let extra = if status.starts_with("302") {
                    "Location: http://127.0.0.1:1/not-followed\r\n"
                } else {
                    ""
                };
                let _ = write!(
                    c,
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{extra}Connection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        (endpoint, rx, thread)
    }
    const TOOL: &str = r#"{"choices":[{"finish_reason":"tool_calls","message":{"role":"assistant","content":null,"tool_calls":[{"id":"call_fixture","type":"function","function":{"name":"documents_search","arguments":"{\"query\":\"release\"}"}}]}}],"usage":{"prompt_tokens":10,"completion_tokens":4,"total_tokens":14}}"#;
    const TEXT: &str = r#"{"choices":[{"finish_reason":"stop","message":{"role":"assistant","content":"The selected document was found."}}],"usage":{"total_tokens":9}}"#;
    #[tokio::test]
    async fn http_rejection_detail_keeps_received_status_at_deadline_and_honors_cancel_fences() {
        for variant in ["deadline", "cancel", "configuration"] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let endpoint = format!("http://{}/v1", listener.local_addr().unwrap());
            let header_sent = Arc::new(AtomicBool::new(false));
            let sent = header_sent.clone();
            let (release_tx, release_rx) = mpsc::channel();
            let server = std::thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let mut request = Vec::new();
                let mut chunk = [0; 8192];
                loop {
                    let n = stream.read(&mut chunk).unwrap();
                    if n == 0 {
                        break;
                    }
                    request.extend_from_slice(&chunk[..n]);
                    if let Some(i) = request.windows(4).position(|s| s == b"\r\n\r\n") {
                        let headers = String::from_utf8_lossy(&request[..i]);
                        let len = headers
                            .lines()
                            .find_map(|s| {
                                s.to_ascii_lowercase()
                                    .strip_prefix("content-length:")
                                    .and_then(|s| s.trim().parse::<usize>().ok())
                            })
                            .unwrap_or(0);
                        if request.len() >= i + 4 + len {
                            break;
                        }
                    }
                }
                let body = br#"{"error":{"code":"invalid_request","param":"tools","message":"CANARY-private-provider-body"}}"#;
                sent.store(true, Ordering::SeqCst);
                write!(stream,"HTTP/1.1 422 Unprocessable Entity\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",body.len()).unwrap();
                stream.flush().unwrap();
                let _ = release_rx.recv_timeout(Duration::from_secs(3));
                let _ = stream.write_all(body);
                1usize
            });
            let (dir, store) = store(&endpoint);
            let mut r = request(&store);
            r.timeout_ms = if variant == "deadline" { 1000 } else { 60000 };
            let id = r.call_id.clone();
            let (notice_tx, notice_rx) = tokio::sync::oneshot::channel();
            let notice = Arc::new(Mutex::new(Some(notice_tx)));
            let infer_store = store.clone();
            let started = Instant::now();
            let inference = tokio::spawn(async move {
                infer_store
                    .infer(r, || {
                        if header_sent.load(Ordering::SeqCst) {
                            if let Some(sender) = notice.lock().unwrap().take() {
                                let _ = sender.send(());
                            }
                        }
                        true
                    })
                    .await
            });
            tokio::time::timeout(Duration::from_secs(2), notice_rx)
                .await
                .unwrap()
                .unwrap();
            if variant == "cancel" {
                store.cancel_call(&id);
            }
            if variant == "configuration" {
                store
                    .save(crate::protocol::ModelSave {
                        models: Default::default(),
                        protocol: "openai-chat-completions".into(),
                        endpoint: endpoint.clone(),
                        model: "changed-synthetic-model".into(),
                        api_key: None,
                    })
                    .unwrap();
            }
            let result = tokio::time::timeout(Duration::from_millis(1400), inference).await;
            let _ = release_tx.send(());
            assert_eq!(server.join().unwrap(), 1);
            let error = result.unwrap().unwrap().unwrap_err();
            if variant == "deadline" {
                assert_eq!(error.kind, "unsupported");
                assert_eq!(error.message, "模型服务返回 HTTP 422，本轮请求未完成。");
                assert_eq!(
                    error.http_diagnostic,
                    Some(crate::http_rejection::HttpDiagnostic::unknown(422))
                );
                assert!(started.elapsed() < Duration::from_millis(1600));
            } else {
                assert_eq!(error.kind, "process");
                assert!(error.http_diagnostic.is_none());
            }
            assert!(!error.private_model_error().to_string().contains("CANARY"));
            drop(store);
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
    #[test]
    fn http_status_diagnostics_use_only_the_actual_code_and_original_groups() {
        for code in 100..=999 {
            let status = reqwest::StatusCode::from_u16(code).unwrap();
            if status.is_success() {
                continue;
            }
            let error = http_status_error(status);
            let expected_kind = match code {
                401 | 403 => "auth",
                429 => "rate_limit",
                500..=599 => "network",
                _ => "unsupported",
            };
            assert_eq!(error.kind, expected_kind);
            assert_eq!(
                error.message,
                format!("模型服务返回 HTTP {code}，本轮请求未完成。")
            );
        }
    }
    #[test]
    fn response_role_and_refusal_have_fixed_diagnostics_without_changing_protocol_guards() {
        let (dir, store) = store("http://127.0.0.1:1/v1");
        let request = request(&store);
        for role in [None, Some(json!(null)), Some(json!("user")), Some(json!(1))] {
            let mut payload: Value = serde_json::from_str(TEXT).unwrap();
            let message = payload["choices"][0]["message"].as_object_mut().unwrap();
            message.remove("role");
            if let Some(role) = role {
                message.insert("role".into(), role);
            }
            message.insert("refusal".into(), json!("CANARY-provider-private-text"));
            let error = normalize_response(&request, &payload).unwrap_err();
            assert_eq!(error.kind, "unsupported");
            assert_eq!(error.message, "模型响应角色不符合当前协议。");
            assert!(!format!("{error:?}").contains("CANARY"));
        }
        for refusal in ["", "CANARY-provider-private-text"] {
            let mut payload: Value = serde_json::from_str(TEXT).unwrap();
            payload["choices"][0]["message"]["refusal"] = json!(refusal);
            let error = normalize_response(&request, &payload).unwrap_err();
            assert_eq!(error.kind, "unsupported");
            assert_eq!(error.message, "模型响应包含拒绝标记，计划未执行。");
            assert!(!format!("{error:?}").contains("CANARY"));
        }
        for refusal in [None, Some(Value::Null)] {
            let mut payload: Value = serde_json::from_str(TEXT).unwrap();
            if let Some(refusal) = refusal {
                payload["choices"][0]["message"]["refusal"] = refusal;
            }
            let result = normalize_response(&request, &payload).unwrap();
            assert_eq!(result["message"]["role"], "assistant");
            assert_eq!(result["usage"]["totalTokens"], 9);
        }
        for body in [
            r#"{"choices":[]}"#,
            r#"{"choices":[{"finish_reason":"length","message":{"role":"assistant","content":"CANARY-provider-private-text"}}]}"#,
            r#"{"choices":[{"finish_reason":"tool_calls","message":{"role":"assistant","content":null}}]}"#,
            r#"{"choices":[{"finish_reason":"stop","message":{"role":"assistant","content":[]}}]}"#,
            r#"{"choices":[{"finish_reason":"stop","message":{"role":"assistant","content":"text"}}],"usage":{"prompt_tokens":3,"total_tokens":2}}"#,
        ] {
            let error =
                normalize_response(&request, &serde_json::from_str(body).unwrap()).unwrap_err();
            assert_eq!(error.kind, "protocol");
            assert!(!format!("{error:?}").contains("CANARY"));
        }
        drop(store);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn rejects_arbitrary_tools_payload_overrides_and_unpaired_tool_results() {
        let (dir, s) = store("http://127.0.0.1:1/v1");
        let r = request(&s);
        assert!(r.validate().is_ok());
        let mut raw = serde_json::to_value(&r).unwrap();
        raw["endpoint"] = json!("https://evil.example");
        assert!(serde_json::from_value::<ModelRequest>(raw).is_err());
        let mut bad = r.clone();
        bad.tools[0].name = "shell".into();
        assert!(bad.validate().is_err());
        bad = r.clone();
        bad.messages[0].content = Some("x".repeat(24001));
        assert!(bad.validate().is_err());
        bad = r.clone();
        bad.messages[0] = Message {
            role: "tool".into(),
            content: Some("fake result".into()),
            tool_calls: vec![],
            tool_call_id: Some("unpaired".into()),
        };
        assert!(bad.validate().is_err());
        for body in [
            r#"{"choices":[{"finish_reason":"length","message":{"role":"assistant","content":"truncated"}}]}"#,
            r#"{"choices":[{"finish_reason":"tool_calls","message":{"role":"assistant","content":null}}]}"#,
            r#"{"choices":[{"finish_reason":"tool_calls","message":{"role":"assistant","content":null,"tool_calls":[{"id":"c","type":"function","function":{"name":"shell","arguments":"{}"}}]}}]}"#,
        ] {
            assert!(normalize_response(&r, &serde_json::from_str(body).unwrap()).is_err());
        }
        drop(s);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[tokio::test]
    async fn actual_http_tool_result_returns_to_native_model_with_usage_and_no_secret_return() {
        let (endpoint, rx, thread) = server(
            vec![
                ("200 OK".into(), TOOL.into()),
                ("200 OK".into(), TEXT.into()),
            ],
            Duration::ZERO,
        );
        let (dir, s) = store(&endpoint);
        let mut r = request(&s);
        let first = s.infer(r.clone(), || true).await.unwrap();
        assert_eq!(
            first["message"]["toolCalls"][0]["arguments"]["query"],
            "release"
        );
        assert_eq!(first["usage"]["totalTokens"], 14);
        r.call_id = uuid::Uuid::new_v4().to_string();
        r.messages
            .push(serde_json::from_value(first["message"].clone()).unwrap());
        r.messages.push(Message {
            role: "tool".into(),
            content: Some("{\"documentId\":\"selected\",\"excerpt\":\"release facts\"}".into()),
            tool_calls: vec![],
            tool_call_id: Some("call_fixture".into()),
        });
        let second = s.infer(r, || true).await.unwrap();
        let a = rx.recv().unwrap();
        let b = rx.recv().unwrap();
        assert!(a.starts_with("POST /v1/chat/completions "));
        assert!(a.contains("Bearer fixture-private-key"));
        assert!(a.contains("\"model\":\"fixture-model\""));
        assert!(b.contains("\"tool_call_id\":\"call_fixture\""));
        assert!(b.contains("release facts"));
        assert!(!first.to_string().contains("fixture-private-key"));
        assert!(!second.to_string().contains("fixture-private-key"));
        thread.join().unwrap();
        drop(s);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[tokio::test]
    async fn redirects_auth_rate_limit_and_raw_errors_never_escape() {
        for (status, kind) in [
            ("302 Found", "unsupported"),
            ("400 Bad Request", "unsupported"),
            ("401 Unauthorized", "auth"),
            ("403 Forbidden", "auth"),
            ("422 Unprocessable Entity", "unsupported"),
            ("429 Too Many Requests", "rate_limit"),
            ("500 Failure", "network"),
            ("503 Service Unavailable", "network"),
        ] {
            let (endpoint, _rx, thread) = server(
                vec![(
                    status.into(),
                    "{\"error\":\"private-response-and-key\"}".into(),
                )],
                Duration::ZERO,
            );
            let (dir, s) = store(&endpoint);
            let e = s.infer(request(&s), || true).await.unwrap_err();
            assert_eq!(e.kind, kind);
            assert_eq!(
                e.message,
                format!("模型服务返回 HTTP {}，本轮请求未完成。", &status[..3])
            );
            assert!(!e.message.contains("private-response"));
            thread.join().unwrap();
            drop(s);
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
    #[tokio::test]
    async fn cancellation_before_registration_and_while_waiting_never_returns_a_late_plan() {
        let (endpoint, rx, thread) = server(
            vec![("200 OK".into(), TEXT.into())],
            Duration::from_millis(400),
        );
        let (dir, s) = store(&endpoint);
        let r = request(&s);
        s.cancel_call(&r.call_id);
        assert_eq!(s.infer(r, || true).await.unwrap_err().kind, "process");
        let r = request(&s);
        let id = r.call_id.clone();
        let task = {
            let s = s.clone();
            tokio::spawn(async move { s.infer(r, || true).await })
        };
        tokio::task::spawn_blocking(move || rx.recv_timeout(Duration::from_secs(3)).unwrap())
            .await
            .unwrap();
        let start = std::time::Instant::now();
        s.cancel_call(&id);
        assert_eq!(task.await.unwrap().unwrap_err().kind, "process");
        assert!(start.elapsed() < Duration::from_millis(250));
        thread.join().unwrap();
        drop(s);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[tokio::test]
    async fn configuration_fingerprint_survives_restart_and_change_cancels_pending_plan() {
        let (endpoint, rx, thread) = server(
            vec![("200 OK".into(), TEXT.into())],
            Duration::from_millis(300),
        );
        let (dir, s) = store(&endpoint);
        let before = s.fingerprint().unwrap();
        let r = request(&s);
        let task = {
            let s = s.clone();
            tokio::spawn(async move { s.infer(r, || true).await })
        };
        tokio::task::spawn_blocking(move || rx.recv_timeout(Duration::from_secs(3)).unwrap())
            .await
            .unwrap();
        s.save(ModelSave {
            models: Default::default(),
            protocol: "openai-chat-completions".into(),
            endpoint,
            model: "different-model".into(),
            api_key: None,
        })
        .unwrap();
        assert_ne!(s.fingerprint().unwrap(), before);
        assert_eq!(task.await.unwrap().unwrap_err().kind, "process");
        let after = s.fingerprint().unwrap();
        drop(s);
        let reopened = ModelStore::open_with_vault(
            &dir.join("native.sqlite"),
            Arc::new(MemoryVault::default()),
        )
        .unwrap();
        assert_eq!(reopened.fingerprint().unwrap(), after);
        assert!(after.unwrap().len() == 64);
        drop(reopened);
        thread.join().unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[tokio::test]
    async fn absent_current_authorization_stops_before_network_or_vault() {
        let (dir, s) = store("http://127.0.0.1:1/v1");
        assert_eq!(
            s.infer(request(&s), || false).await.unwrap_err().kind,
            "process"
        );
        drop(s);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
