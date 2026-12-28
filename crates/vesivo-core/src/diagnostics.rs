//! Local, bounded diagnostics. Only enum values, generated IDs, validated
//! request IDs and numeric metadata cross this boundary. No raw CLI output.
use crate::*;
use chrono::{Local, TimeZone};
use serde::{Deserialize, Serialize};
use std::{sync::LazyLock, time::Instant};
use uuid::Uuid;

mod report;
mod store;
pub use store::valid_diagnostic_request;
#[cfg(test)]
mod tests;

/// Private model-call metadata. These values never become a task reason or
/// a field in the user-facing diagnostic report.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModelProtocolDiagnostic {
    #[serde(rename = "model_response_incomplete")]
    ResponseIncomplete,
    #[serde(rename = "model_tool_call_id_missing")]
    ToolCallIdMissing,
    #[serde(rename = "model_tool_arguments_invalid")]
    ToolArgumentsInvalid,
    #[serde(rename = "model_usage_inconsistent")]
    UsageInconsistent,
}

// Private decoding metadata. A failed image never produces a model call.
// Do not retain file names, identifiers, source bytes or decoder messages.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum ImageFailure {
    #[serde(rename = "image_key")]
    Key,
    #[serde(rename = "image_format")]
    Format,
    #[serde(rename = "image_frames")]
    Frames,
    #[serde(rename = "image_dimensions")]
    Dimensions,
    #[serde(rename = "image_encode_size")]
    EncodeSize,
    #[serde(rename = "image_decode")]
    Decode,
    #[serde(rename = "image_receipt")]
    Receipt,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Operation {
    Authorize,
    Restore,
    Extend,
    Check,
    SaveMemory,
    DeleteMemory,
    ManageMemory,
    OrganizeMemory,
    ResolveMemory,
    Learn,
    Scheduled,
    Conversation,
    Extract,
    Focus,
    FocusRetry,
    MessageImage,
}
#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Stage {
    Preparation,
    Config,
    Browser,
    Wait,
    Exchange,
    Readback,
    Reread,
    Identity,
    Refresh,
    Protection,
    MemoryGlobal,
    MemoryChat,
    MemoryEnable,
    MemoryDisable,
    MemoryConfirm,
    MemoryDismiss,
    Revision,
    Retry,
    Save,
    Scope,
    FocusRead,
    FocusRecovery,
    ReadImage,
    Model,
    Validate,
    Commit,
}
#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Code {
    Ok,
    Prepared,
    Recovered,
    NoChange,
    Cancelled,
    Expired,
    Declined,
    ChallengeRequired,
    MissingScope,
    BearerIssued,
    DpopRequired,
    DpopUnbound,
    DpopReadback,
    DpopKeyUnavailable,
    DpopKeyMissing,
    DpopTokenRejected,
    DpopProofFailed,
    DpopClockSyncFailed,
    DpopConfig,
    DpopMode,
    DpopProvider,
    DpopMetadata,
    DpopBindingMismatch,
    IdentityMismatch,
    StaleRevision,
    MemoryChanged,
    InvalidSummary,
    InvalidTasks,
    InvalidFocus,
    ModelService,
    ModelUsage,
    Unsupported,
    ScopeChanged,
    Network,
    Permission,
    RateLimit,
    Protocol,
    Storage,
    Auth,
    Process,
    Conflict,
    Validation,
    Unknown,
}
impl Code {
    pub(crate) fn error(kind: &str) -> Self {
        match kind {
            "network" => Self::Network,
            "permission" => Self::Permission,
            "expired" => Self::Expired,
            "rate_limit" => Self::RateLimit,
            "protocol" => Self::Protocol,
            "storage" => Self::Storage,
            "auth" => Self::Auth,
            "process" => Self::Process,
            "conflict" => Self::Conflict,
            "validation" => Self::Validation,
            _ => Self::Unknown,
        }
    }
    pub(crate) fn login(r: &V) -> Self {
        match (s(&r["subtype"]), s(&r["reason"])) {
            (_, "owner_declined") => Self::Declined,
            ("dpop_issuance", "bearer_issued") => Self::BearerIssued,
            ("dpop_issuance" | "dpop_required", _) => Self::DpopRequired,
            ("dpop_readback", _) => Self::DpopReadback,
            ("dpop_unbound", _) => Self::DpopUnbound,
            ("dpop_clock_sync_failed", _) => Self::DpopClockSyncFailed,
            ("dpop_key_unavailable", _) => Self::DpopKeyUnavailable,
            ("dpop_key_missing", _) => Self::DpopKeyMissing,
            ("dpop_token_rejected", _) => Self::DpopTokenRejected,
            ("dpop_proof_failed", _) => Self::DpopProofFailed,
            ("dpop_binding_mismatch", _) => Self::DpopBindingMismatch,
            ("dpop_config", _) => Self::DpopConfig,
            ("dpop_mode", _) => Self::DpopMode,
            ("dpop_provider", _) => Self::DpopProvider,
            ("dpop_metadata", _) => Self::DpopMetadata,
            ("token_expired", _) => Self::Expired,
            ("challenge_required", _) => Self::ChallengeRequired,
            ("missing_scope" | "token_scope_insufficient" | "app_scope_not_applied", _) => {
                Self::MissingScope
            }
            _ => Self::error(s(&r["kind"])),
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Environment {
    version: [u32; 3],
    build: u32,
    mac: Option<[u32; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    windows_build: Option<u32>,
    arm: bool,
    cli: [u32; 3],
}
#[cfg(target_os = "macos")]
fn os_version() -> Option<[u32; 2]> {
    let mut bytes = [0u8; 64];
    let mut len = bytes.len();
    // The OS product version only. No command execution, host name or device ID.
    if unsafe {
        libc::sysctlbyname(
            c"kern.osproductversion".as_ptr(),
            bytes.as_mut_ptr().cast(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    } != 0
    {
        return None;
    }
    let mut parts = std::str::from_utf8(bytes.get(..len)?)
        .ok()?
        .trim_end_matches('\0')
        .split('.');
    Some([parts.next()?.parse().ok()?, parts.next()?.parse().ok()?])
}
#[cfg(not(target_os = "macos"))]
fn os_version() -> Option<[u32; 2]> {
    None
}
#[cfg(windows)]
fn windows_build() -> Option<u32> {
    use windows_sys::{
        Wdk::System::SystemServices::RtlGetVersion,
        Win32::System::SystemInformation::OSVERSIONINFOW,
    };
    let mut info = OSVERSIONINFOW {
        dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32,
        ..Default::default()
    };
    // Store only the public Windows build number. Product keys, machine and
    // service account identifiers are never part of exported diagnostics.
    (unsafe { RtlGetVersion(&mut info) } == 0 && info.dwBuildNumber > 0)
        .then_some(info.dwBuildNumber)
}
static ENVIRONMENT: LazyLock<Environment> = LazyLock::new(|| {
    let package: V =
        serde_json::from_str(include_str!("../../../config/release.json")).unwrap_or_default();
    let cli: V =
        serde_json::from_str(include_str!("../../../config/cli-lock.json")).unwrap_or_default();
    let mut parts = s(&cli["version"]).split('.');
    Environment {
        version: [
            env!("CARGO_PKG_VERSION_MAJOR"),
            env!("CARGO_PKG_VERSION_MINOR"),
            env!("CARGO_PKG_VERSION_PATCH"),
        ]
        .map(|s| s.parse().unwrap_or(0)),
        build: s(&package["buildNumber"]).parse().unwrap_or_default(),
        mac: os_version(),
        #[cfg(windows)]
        windows_build: windows_build(),
        #[cfg(not(windows))]
        windows_build: None,
        arm: cfg!(target_arch = "aarch64"),
        cli: std::array::from_fn(|_| parts.next().and_then(|v| v.parse().ok()).unwrap_or(0)),
    }
});

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
enum TokenType {
    Dpop,
    Bearer,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    id: Uuid,
    operation: Operation,
    environment: Environment,
    start_ms: i64,
    offset: i32,
    elapsed_ms: u64,
    steps: Vec<(Stage, i64)>,
    code: Code,
    initial: Option<Code>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    model_status: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    image_failure: Option<ImageFailure>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    app_tag: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    feishu_log_id: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    preferred: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    token_type: Option<TokenType>,
}
#[derive(Clone)]
pub(crate) struct Trace {
    record: Record,
    replaces: Option<Uuid>,
    clock: Instant,
}
impl Trace {
    pub(crate) fn focus(retry: bool, first: Stage, at: i64) -> Self {
        Self::new(
            if retry {
                Operation::FocusRetry
            } else {
                Operation::Focus
            },
            first,
            at,
        )
    }

    pub(crate) fn new(operation: Operation, first: Stage, at: i64) -> Self {
        let offset = Local
            .timestamp_millis_opt(at)
            .single()
            .map_or(0, |d| d.offset().local_minus_utc());
        Self {
            record: Record {
                id: Uuid::new_v4(),
                operation,
                environment: ENVIRONMENT.clone(),
                start_ms: at,
                offset,
                elapsed_ms: 0,
                steps: vec![(first, at)],
                code: Code::Unknown,
                initial: None,
                model_status: None,
                image_failure: None,
                app_tag: None,
                feishu_log_id: None,
                preferred: false,
                token_type: None,
            },
            replaces: None,
            clock: Instant::now(),
        }
    }
    pub(crate) fn memory(method: &str, action: &str, at: i64) -> Option<Self> {
        let op = match method {
            "memory.save" => Operation::SaveMemory,
            "memory.delete" => Operation::DeleteMemory,
            "memory.manage" => Operation::ManageMemory,
            "memory.organize" => Operation::OrganizeMemory,
            "memory.resolve" => Operation::ResolveMemory,
            _ => return None,
        };
        let first = match (op, action) {
            (Operation::ManageMemory, "global") => Stage::MemoryGlobal,
            (Operation::ManageMemory, "chat") => Stage::MemoryChat,
            (Operation::ManageMemory, "enable") => Stage::MemoryEnable,
            (Operation::ManageMemory, "disable") => Stage::MemoryDisable,
            (Operation::ManageMemory, "confirm") => Stage::MemoryConfirm,
            (Operation::ManageMemory, "dismiss") => Stage::MemoryDismiss,
            _ => Stage::Revision,
        };
        let mut t = Self::new(op, first, at);
        t.step(Stage::Revision, at);
        Some(t)
    }
    pub(crate) fn step(&mut self, phase: Stage, at: i64) {
        // Keep one bounded trace for all batches, with the original start
        // and the final batch's validation or failure, even on a large scan.
        if phase == Stage::Model
            && matches!(
                self.record.operation,
                Operation::OrganizeMemory
                    | Operation::Learn
                    | Operation::Conversation
                    | Operation::Scheduled
            )
        {
            self.record.steps.truncate(1);
        }
        // Reopening the web window and repeated polls are one stage.
        if self.record.steps.last().map(|s| s.0) != Some(phase) && self.record.steps.len() < 16 {
            self.record.steps.push((phase, at));
        }
    }
    fn finish(mut self, code: Code, at: i64) -> Record {
        self.record.code = code;
        self.record.elapsed_ms = self.clock.elapsed().as_millis() as u64;
        // Show completion time for the final observation (including failed exchange).
        if let Some((_, last)) = self.record.steps.last_mut() {
            *last = at;
        }
        self.record
    }
}

#[derive(Default)]
pub(crate) struct Diagnostics {
    auth: RefCell<Option<Trace>>,
    check_stage: Cell<Option<Stage>>,
    // A closed/replaced attempt must never pick a different failure by recency.
    current: RefCell<Option<(String, Record, bool)>>,
    learning: RefCell<Option<Trace>>,
    retry: RefCell<Option<(String, Trace)>>,
    next_cleanup: Cell<i64>,
    generation: Cell<Option<Uuid>>,
}
impl Service {
    pub(crate) fn report_image_failure(&self, mut trace: Trace, failure: ImageFailure, code: Code) {
        trace.record.image_failure = Some(failure);
        self.diagnostic_end(trace, code);
    }
    // Routine login checks happen on every poll. Only create a trace on
    // failure and keep the stage, never the CLI's response or account data.
    pub(crate) fn report_binding_failure(&self, r: &V) {
        if self.diagnostics.auth.borrow().is_none() {
            let stage = self
                .diagnostics
                .check_stage
                .take()
                .unwrap_or(Stage::Readback);
            let trace = Trace::new(Operation::Check, stage, self.now());
            self.diagnostics.auth.replace(Some(trace));
        }
        self.auth_end(Code::login(r), None);
    }
    pub(crate) fn forget_diagnostic_context(&self) {
        self.diagnostics.retry.take();
        self.diagnostics.current.take();
    }
    pub(crate) fn auth_problem(&self, r: &V) {
        if self.diagnostics.auth.borrow().is_none() && s(&r["subtype"]).starts_with("dpop_") {
            self.auth_begin(Operation::Check);
        }
        self.auth_end(Code::login(r), None);
    }
    pub(crate) fn auth_begin(&self, op: Operation) {
        self.forget_diagnostic_context();
        let stage = if op == Operation::Check {
            Stage::Protection
        } else {
            Stage::Preparation
        };
        let mut trace = Trace::new(op, stage, self.now());
        trace.record.preferred = self.connection["dpopMode"] == "preferred";
        self.diagnostics.auth.replace(Some(trace));
    }
    pub(crate) fn auth_token_type(&self, data: &V) {
        if let Some(t) = self.diagnostics.auth.borrow_mut().as_mut() {
            t.record.token_type = match s(&data["tokenType"]) {
                v if v.eq_ignore_ascii_case("DPoP") => Some(TokenType::Dpop),
                v if v.eq_ignore_ascii_case("Bearer") => Some(TokenType::Bearer),
                _ => None,
            };
        }
    }
    pub(crate) fn auth_step(&self, step: Stage) {
        if let Some(t) = self.diagnostics.auth.borrow_mut().as_mut() {
            t.step(step, self.now());
        } else {
            self.diagnostics.check_stage.set(Some(step));
        }
    }
    pub(crate) fn auth_app(&self, app: &str) {
        if let Some(t) = self.diagnostics.auth.borrow_mut().as_mut() {
            // Stable only inside this local profile. Never export App ID,
            // tenant, account, session or the salt.
            let hash = digest(&json!(["diagnostic-app-v1", self.profile_instance, app]));
            t.record.app_tag = u64::from_str_radix(&hash[..12], 16).ok();
        }
    }
    pub(crate) fn auth_exchange_id(&self, value: &V) {
        if let Some(t) = self.diagnostics.auth.borrow_mut().as_mut() {
            t.record.feishu_log_id = value
                .as_str()
                .filter(|s| valid_feishu_log_id(s))
                .map(str::to_owned);
        }
    }
    pub(crate) fn current_bearer_failure(&self) -> bool {
        self.current_diagnostic_id().is_some()
            && self
                .diagnostics
                .current
                .borrow()
                .as_ref()
                .is_some_and(|(_, r, _)| r.code == Code::BearerIssued)
    }
    pub(crate) fn auth_end(&self, code: Code, verified_key: Option<&str>) {
        let Some(t) = self.diagnostics.auth.take() else {
            return;
        };
        if verified_key.is_some() {
            self.forget_diagnostic_context();
        }
        let record = t.finish(code, self.now());
        let saved = self.save_diagnostic(&record, verified_key.unwrap_or(""), None);
        if !matches!(code, Code::Ok | Code::Prepared | Code::Cancelled)
            && self.connection["sessionId"].is_string()
        {
            let session = s(&self.connection["sessionId"]);
            if saved {
                let _ = self.set("diagnostics.failure", &json!([sha256(session), record.id]));
            }
            self.diagnostics
                .current
                .replace(Some((session.to_owned(), record, saved)));
        }
    }
    pub(crate) fn current_diagnostic_id(&self) -> Option<Uuid> {
        self.diagnostics
            .current
            .borrow()
            .as_ref()
            .filter(|(session, r, _)| {
                self.connection["sessionId"] == *session
                    && self.now().saturating_sub(r.start_ms) < store::MAX_AGE
            })
            .map(|(_, r, _)| r.id)
    }
    pub(crate) fn learning_begin(&self, op: Operation) {
        self.diagnostics
            .learning
            .replace(Some(Trace::new(op, Stage::Scope, self.now())));
    }
    pub(crate) fn learning_step(&self, stage: Stage) {
        if let Some(t) = self.diagnostics.learning.borrow_mut().as_mut() {
            t.step(stage, self.now());
        }
    }
    pub(crate) fn learning_error(&self, error: &Error) {
        let validating = self
            .diagnostics
            .learning
            .borrow()
            .as_ref()
            .and_then(|t| t.record.steps.last())
            .is_some_and(|s| s.0 == Stage::Validate);
        self.learning_end(if validating && error.kind == "protocol" {
            Code::InvalidSummary
        } else if self.cancelled() {
            Code::Cancelled
        } else {
            Code::error(&error.kind)
        });
    }
    pub(crate) fn learning_end(&self, code: Code) {
        if let Some(t) = self.diagnostics.learning.take() {
            self.diagnostic_end(t, code);
        }
    }
    pub(crate) fn diagnostic_end(&self, t: Trace, code: Code) {
        // Local memory edits can still finish while a login is disconnected.
        // Never expose them in the anonymous, pre-authorization diagnostics.
        if let Ok(owner) = self.active_key()
            && !owner.is_empty()
        {
            let replaces = t.replaces;
            self.save_diagnostic(&t.finish(code, self.now()), &owner, replaces);
        }
    }
    pub(crate) fn memory_diagnostic(
        &self,
        trace: Trace,
        id: &str,
        refusal: Option<&str>,
        error: Option<&Error>,
    ) {
        // A suffixed request still has its own receipt. This link is only used
        // for display after the worker has independently admitted both calls.
        let retry = id.strip_suffix(".retry").and_then(|base| {
            self.diagnostics.retry.take().filter(|(previous, t)| {
                previous == base
                    && t.record.operation == trace.record.operation
                    && t.record.steps[0].0 == trace.record.steps[0].0
            })
        });
        let mut t = if let Some((_, mut t)) = retry {
            // Keep one row for this click. A stale preview of the rejection
            // must not authorize saving the updated summary to a file.
            t.replaces = Some(t.record.id);
            t.record.id = trace.record.id;
            t.step(Stage::Retry, trace.record.start_ms);
            t
        } else {
            trace
        };
        let code = if let Some(refusal) = refusal {
            let code = if refusal == "memory_changed" {
                Code::MemoryChanged
            } else {
                Code::StaleRevision
            };
            if t.record.initial.is_none() {
                t.record.initial = Some(code);
                self.diagnostics
                    .retry
                    .replace(Some((id.to_owned(), t.clone())));
            }
            code
        } else {
            t.step(Stage::Save, self.now());
            error
                .map(|e| Code::error(&e.kind))
                .unwrap_or(if t.record.initial.is_some() {
                    Code::Recovered
                } else {
                    Code::Ok
                })
        };
        self.diagnostic_end(t, code);
    }
}
