//! Version-pinned Codex stdio provider. This module owns every process and consumes all
//! account/configuration/raw-response data privately. It never executes a proposed tool.
//! The alpha.13.2 protocol is reviewed against openai/codex commit
//! ad9d659a8491fc5169a00dcf7b7e6ca8a87adf69; the runtime version remains exact.
use crate::protocol::{NativeError, NativeResult};
use crate::{
    agent_model::{Message, ModelRequest, ToolCall},
    codex_process::{Process, RuntimeFence, is_deadline},
};
#[path = "codex_login.rs"]
mod login;
use login::LoginAttempt;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
#[cfg(unix)]
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::time::{Duration, Instant};
use std::{
    collections::{BTreeSet, HashMap},
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

pub const VERSION: &str = "0.171.0-alpha.13.2";
#[cfg(test)]
pub(crate) mod readonly_inspection_trace {
    use super::*;
    use std::cell::RefCell;
    #[derive(Clone,Copy,PartialEq,Serialize)]
    #[serde(rename_all="snake_case")]
    pub(crate) enum Stage { Entry, InitialCodePin, MachinePolicy, OwnedBootstrap, BootstrapCodePin, CodeBinding, StartupOutput, Initialize, ConfigRead, RequirementsRead, LocalAuthRead, ExternalAuthLogin, AccountRead, ModelList, SourceRecheck, Teardown }
    #[derive(Clone,Copy,Serialize)]
    #[serde(rename_all="snake_case")]
    pub(crate) enum AuthRejection { LoginCompletionRepeated, LoginCompletionNotSuccessful, LoginCompletionHasId, LoginCompletionHasError, AccountUpdateRepeated, AccountUpdateMode, AccountIdentityBinding }
    #[derive(Clone,Copy,Serialize)]
    #[serde(rename_all="snake_case")]
    enum ReportedRoutingError { NotReported, DiscoveryFailed, DiscoveryUnauthorized, DiscoveryTimeout, MissingWorkspace, DuplicateWorkspace, AccountChanged, Unknown }
    #[derive(Clone,Copy,Serialize)]
    #[serde(rename_all="snake_case")]
    pub(crate) enum HttpClientBuildDiagnostic { SystemRootClientBuildFailed, CustomCaClientBuildFailed, NativeRootLoadErrors }
    pub(crate) fn tls_diagnostics(mask:u8)->Vec<HttpClientBuildDiagnostic> {
        [(1,HttpClientBuildDiagnostic::SystemRootClientBuildFailed),(2,HttpClientBuildDiagnostic::CustomCaClientBuildFailed),(4,HttpClientBuildDiagnostic::NativeRootLoadErrors)].into_iter().filter_map(|(bit,label)|(mask&bit!=0).then_some(label)).collect()
    }
    struct Trace { started:Instant, events:Vec<Value>, active:Vec<Stage>, completedNotifications:u32, updatedNotifications:u32, refreshRequests:u32, authRejection:Option<AuthRejection>, loginCompletion:Option<Value>, accountBinding:Option<Value>, sdkStderrEnabled:bool, tlsFlags:Arc<std::sync::atomic::AtomicU8> }
    thread_local! {static TRACE:RefCell<Option<Trace>>=const {RefCell::new(None)};}
    pub(crate) fn start() {
        TRACE.with(|slot|*slot.borrow_mut()=Some(Trace {started:Instant::now(),events:Vec::new(),active:Vec::new(),completedNotifications:0,updatedNotifications:0,refreshRequests:0,authRejection:None,loginCompletion:None,accountBinding:None,sdkStderrEnabled:false,tlsFlags:Arc::new(std::sync::atomic::AtomicU8::new(0))}));
        event(Stage::Entry,false);
    }
    // Only the explicit, ignored real-inspection entry enables SDK logging.
    pub(crate) fn enable_sdk_stderr() {TRACE.with(|s|{if let Some(t)=s.borrow_mut().as_mut(){t.sdkStderrEnabled=true;}});}
    pub(crate) fn sdk_stderr_flags()->Option<Arc<std::sync::atomic::AtomicU8>> {TRACE.with(|s|s.borrow().as_ref().filter(|t|t.sdkStderrEnabled).map(|t|Arc::clone(&t.tlsFlags)))}
    pub(crate) fn event(stage:Stage,completed:bool) {
        TRACE.with(|slot|{if let Some(trace)=slot.borrow_mut().as_mut() {
            if trace.events.len()<128 {trace.events.push(json!({"stage":stage,"event":if completed{"completed"}else{"entered"},"elapsedMs":trace.started.elapsed().as_millis()}));}
            if completed {if let Some(i)=trace.active.iter().rposition(|s|*s==stage){trace.active.remove(i);}}
            else if trace.active.len()<32 {trace.active.push(stage);}
        }});
    }
    pub(crate) fn rpc(method:&str,completed:bool) {
        let stage=match method {"initialize"=>Stage::Initialize,"config/read"=>Stage::ConfigRead,"configRequirements/read"=>Stage::RequirementsRead,"account/login/start"=>Stage::ExternalAuthLogin,"account/read"=>Stage::AccountRead,"model/list"=>Stage::ModelList,_=>return};
        event(stage,completed);
    }
    pub(crate) fn notification(method:&str) {
        TRACE.with(|slot|{if let Some(t)=slot.borrow_mut().as_mut() {match method {"account/login/completed"=>t.completedNotifications=t.completedNotifications.saturating_add(1),"account/updated"=>t.updatedNotifications=t.updatedNotifications.saturating_add(1),"account/chatgptAuthTokens/refresh"=>t.refreshRequests=t.refreshRequests.saturating_add(1),_=>{}}}});
    }
    pub(crate) fn reject(reason:AuthRejection) {
        TRACE.with(|slot|{if let Some(t)=slot.borrow_mut().as_mut(){if t.authRejection.is_none(){t.authRejection=Some(reason);}}});
    }
    pub(crate) fn completion(params:&Value,repeated:bool) {
        let error=&params["error"];
        // Exact cached ad9 WorkspaceRoutingError strings only. This class is an
        // SDK declaration, never an independently observed upstream status.
        let class=if error.is_null(){ReportedRoutingError::NotReported}else{match error.as_str() {
            Some("workspace routing discovery failed")=>ReportedRoutingError::DiscoveryFailed,
            Some("workspace routing discovery unauthorized (401)")=>ReportedRoutingError::DiscoveryUnauthorized,
            Some("workspace routing discovery timed out")=>ReportedRoutingError::DiscoveryTimeout,
            Some("selected workspace missing from routing discovery")=>ReportedRoutingError::MissingWorkspace,
            Some("duplicate workspace in routing discovery")=>ReportedRoutingError::DuplicateWorkspace,
            Some("account changed during workspace routing discovery")=>ReportedRoutingError::AccountChanged,
            _=>ReportedRoutingError::Unknown
        }};
        TRACE.with(|slot|{if let Some(t)=slot.borrow_mut().as_mut(){t.loginCompletion=Some(json!({"successIsBoolean":params["success"].is_boolean(),"successTrue":params["success"]==true,"loginIdPresent":!params["loginId"].is_null(),"errorPresent":!error.is_null(),"repeated":repeated,"sdkReportedRoutingError":class}));}});
    }
    pub(crate) fn binding(chatgpt:bool,person_present:bool,person_matches:bool,workspace_present:bool,workspace_matches:bool) {
        TRACE.with(|slot|{if let Some(t)=slot.borrow_mut().as_mut(){t.accountBinding=Some(json!({"chatgptAccountType":chatgpt,"personPresent":person_present,"personMatches":person_matches,"workspacePresent":workspace_present,"workspaceMatches":workspace_matches}));}});
    }
    pub(crate) fn take()->Value {
        TRACE.with(|slot|slot.borrow_mut().take().map(|t|json!({"events":t.events,"pendingStages":t.active,"externalLoginCompletionsObserved":t.completedNotifications,"accountUpdatesObserved":t.updatedNotifications,"refreshRequestsObserved":t.refreshRequests,"authRejection":t.authRejection,"loginCompletion":t.loginCompletion,"accountBinding":t.accountBinding,"httpClientBuildDiagnosticsEnabled":t.sdkStderrEnabled,"httpClientBuildDiagnostics":tls_diagnostics(t.tlsFlags.load(Ordering::SeqCst))})).unwrap_or(Value::Null))
    }
}
const INSTALLATION: &str = "chatgpt-bundled-codex";
const EXECUTABLE: &str =
    "/Applications/ChatGPT.app/Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex";
pub(crate) const MAX_LINE: usize = 262144;
pub(crate) const MAX_BYTES: usize = 1048576;
pub(crate) const MAX_EVENTS: usize = 1024;
const PROOF_MS: u64 = 300000;
const PLANNER_EFFORT: &str = "low";
pub(crate) const INSTRUCTION_ID: &str = "builtin:vesivo-codex-instructions:v1";
const OWNED_STARTUP_INSTRUCTIONS: &str = include_str!("../instructions/vesivo-codex-v1.md");
pub(crate) fn instruction_fingerprint() -> String {
    digest(OWNED_STARTUP_INSTRUCTIONS.as_bytes())
}
fn instruction_sources() -> Vec<InstructionSource> {
    vec![InstructionSource {
        path: INSTRUCTION_ID.into(),
        sha256: instruction_fingerprint(),
    }]
}
pub(crate) fn has_current_profile(saved: &SavedCodex) -> bool {
    saved.profile == crate::codex_owned::PROFILE
        && saved.instruction_sources == instruction_sources()
}

fn unsupported() -> NativeError {
    NativeError::new(
        "unsupported",
        "此本机 Codex 的版本或配置无法满足受限接入要求，请继续使用 API 或核对本机设置。",
    )
}
fn unsupported_planner_effort() -> NativeError {
    NativeError::new(
        "unsupported",
        "所选模型未明确支持 Vesivo 固定的低思考档位，请重新核对并保存当前模型。",
    )
}
fn unsupported_configuration() -> NativeError {
    NativeError::new(
        "unsupported",
        "本机 Codex 本地配置未通过受限模式检查：存在未支持字段、字段类型错误、强制登录限制或模型路由覆盖。请核对配置或使用 API。",
    )
}
fn unsupported_stage(message: &'static str) -> NativeError {
    NativeError::new("unsupported", message)
}
fn setup_process_stage<T>(result: NativeResult<T>, message: &'static str) -> NativeResult<T> {
    result.map_err(|error| {
        if error.kind == "process" && !is_deadline(&error) {
            NativeError::new("process", message)
        } else {
            error
        }
    })
}
#[derive(Clone, Copy)]
pub(crate) enum ProtocolReason {
    DynamicSecondCall,
    Shape,
    Usage,
    CompletionMissing,
    CompletionRepeated,
    Terminal,
    EventLimit,
    ByteLimit,
}
const PROTOCOL_REASONS: [ProtocolReason; 8] = [
    ProtocolReason::DynamicSecondCall,
    ProtocolReason::Shape,
    ProtocolReason::Usage,
    ProtocolReason::CompletionMissing,
    ProtocolReason::CompletionRepeated,
    ProtocolReason::Terminal,
    ProtocolReason::EventLimit,
    ProtocolReason::ByteLimit,
];
const PROTOCOL_MESSAGES: [&str; 8] = [
    "本机 Codex 收到第二个动态工具调用，计划未执行。",
    "本机 Codex 收到不符合约定的请求或事件，计划未执行。",
    "本机 Codex 未收到完整且相容的用量，计划未执行。",
    "本机 Codex 缺少完成事件，计划未执行。",
    "本机 Codex 收到重复完成事件，计划未执行。",
    "本机 Codex 工具调用结束状态不符合约定，计划未执行。",
    "本机 Codex 超过事件数量上限，计划未执行。",
    "本机 Codex 超过消息字节上限，计划未执行。",
];
// This is the exact private bridge allowlist. concat! combines only literals;
// no SDK text, tool name, identifier, path or payload can enter these messages.
macro_rules! protocol_phase_messages {
    ($phase:literal) => {
        [
            concat!(
                "本机 Codex 在",
                $phase,
                "阶段收到第二个动态工具调用，计划未执行。"
            ),
            concat!(
                "本机 Codex 在",
                $phase,
                "阶段收到不符合约定的请求或事件，计划未执行。"
            ),
            concat!(
                "本机 Codex 在",
                $phase,
                "阶段未收到完整且相容的用量，计划未执行。"
            ),
            concat!("本机 Codex 在", $phase, "阶段缺少完成事件，计划未执行。"),
            concat!(
                "本机 Codex 在",
                $phase,
                "阶段收到重复完成事件，计划未执行。"
            ),
            concat!(
                "本机 Codex 在",
                $phase,
                "阶段工具调用结束状态不符合约定，计划未执行。"
            ),
            concat!(
                "本机 Codex 在",
                $phase,
                "阶段超过事件数量上限，计划未执行。"
            ),
            concat!(
                "本机 Codex 在",
                $phase,
                "阶段超过消息字节上限，计划未执行。"
            ),
        ]
    };
}
const PHASE_PROTOCOL_MESSAGES: [[&str; 8]; 5] = [
    protocol_phase_messages!("准备上下文"),
    protocol_phase_messages!("创建会话"),
    protocol_phase_messages!("启动本轮"),
    protocol_phase_messages!("等待事件"),
    protocol_phase_messages!("结束核对"),
];
pub(crate) fn protocol_error(reason: ProtocolReason) -> NativeError {
    NativeError::new("protocol", PROTOCOL_MESSAGES[reason as usize])
}
pub(crate) fn invalid() -> NativeError {
    protocol_error(ProtocolReason::Shape)
}
pub(crate) fn stopped() -> NativeError {
    NativeError::new(
        "process",
        "本机 Codex 推理已停止，未自动重试，已用额度保留。",
    )
}
#[derive(Clone, Copy)]
enum RunPhase {
    PreContext,
    ThreadStart,
    TurnStart,
    Stream,
    FinalCheck,
}
impl RunPhase {
    fn annotate(self, error: NativeError) -> NativeError {
        if error.kind == "protocol" {
            // Classify only our private static factories, never SDK error text.
            if let Some(reason) = PROTOCOL_REASONS
                .iter()
                .find(|reason| error.message == PROTOCOL_MESSAGES[**reason as usize])
            {
                return NativeError::new(
                    "protocol",
                    PHASE_PROTOCOL_MESSAGES[self as usize][*reason as usize],
                );
            }
            return error;
        }
        if error.kind != "process" {
            return error;
        }
        let message = match (self, is_deadline(&error)) {
            (Self::PreContext, true) => {
                "本机 Codex 在准备上下文阶段达到本轮时限，未自动重试，已用额度保留。"
            }
            (Self::ThreadStart, true) => {
                "本机 Codex 在创建会话阶段达到本轮时限，未自动重试，已用额度保留。"
            }
            (Self::TurnStart, true) => {
                "本机 Codex 在启动本轮阶段达到本轮时限，未自动重试，已用额度保留。"
            }
            (Self::Stream, true) => {
                "本机 Codex 已确认本轮启动，在等待事件阶段达到本轮时限，未自动重试，已用额度保留。"
            }
            (Self::FinalCheck, true) => {
                "本机 Codex 在结束核对阶段达到本轮时限，未自动重试，已用额度保留。"
            }
            (Self::PreContext, false) => {
                "本机 Codex 在准备上下文阶段停止，原因未确认，未自动重试，已用额度保留。"
            }
            (Self::ThreadStart, false) => {
                "本机 Codex 在创建会话阶段停止，原因未确认，未自动重试，已用额度保留。"
            }
            (Self::TurnStart, false) => {
                "本机 Codex 在启动本轮阶段停止，原因未确认，未自动重试，已用额度保留。"
            }
            (Self::Stream, false) => {
                "本机 Codex 已确认本轮启动，在等待事件阶段停止，原因未确认，未自动重试，已用额度保留。"
            }
            (Self::FinalCheck, false) => {
                "本机 Codex 在结束核对阶段停止，原因未确认，未自动重试，已用额度保留。"
            }
        };
        NativeError::new("process", message)
    }
}
fn storage() -> NativeError {
    NativeError::new("storage", "无法准备或清理本应用的 Codex 临时数据。")
}
pub(crate) fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
pub fn known_installation(id: &str) -> bool {
    id == INSTALLATION
}
pub fn valid_model(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 160
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}
fn safe_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 160
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-:".contains(&b))
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InstructionSource {
    pub path: String,
    pub sha256: String,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SavedCodex {
    #[serde(default)]
    pub profile: String,
    pub installation_id: String,
    pub executable_path: String,
    pub version: String,
    pub model: String,
    // Older configurations remain readable, but cannot reuse readiness/proofs.
    #[serde(default)]
    pub planner_effort: String,
    pub binary_digest: String,
    pub config_digest: String,
    pub subject_digest: String,
    pub instruction_sources: Vec<InstructionSource>,
}
#[derive(Clone)]
pub struct Inspection {
    pub saved: SavedCodex,
    pub models: BTreeSet<String>,
    pub low_effort_models: BTreeSet<String>,
    pub expires_at_ms: u64,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum JobPurpose {
    Production,
    Setup,
}
struct RuntimeJob {
    purpose: JobPurpose,
    stop: std::sync::Weak<AtomicBool>,
}
pub struct CodexRuntime {
    root: PathBuf,
    policy: crate::codex_owned::PolicyGuard,
    pub proofs: Mutex<HashMap<String, Inspection>>,
    pub ready: Mutex<Option<String>>,
    // A separate atomic is polled by every blocking stdio operation. Dropping an
    // async future must also cancel its process, rather than detach spawn_blocking.
    jobs: Mutex<Vec<RuntimeJob>>,
    pub(crate) fence: Arc<RuntimeFence>,
    login: Mutex<Option<LoginAttempt>>,
    local_auth: Arc<dyn crate::codex_auth::TokenSource>,
    #[cfg(test)]
    pub(crate) fixture: Option<(PathBuf, PathBuf)>,
}
impl CodexRuntime {
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            policy: crate::codex_owned::PolicyGuard::native(),
            proofs: Mutex::new(HashMap::new()),
            ready: Mutex::new(None),
            jobs: Mutex::new(Vec::new()),
            fence: Arc::new(RuntimeFence::default()),
            login: Mutex::new(None),
            local_auth: Arc::new(crate::codex_auth::LocalSource),
            #[cfg(test)]
            fixture: None,
        }
    }
    pub(crate) fn healthy(&self) -> bool {
        self.fence.healthy()
    }
    pub(crate) fn ensure_healthy(&self) -> NativeResult<()> {
        self.fence.check()
    }
    pub(crate) fn accept<T>(&self, operation: impl FnOnce() -> NativeResult<T>) -> NativeResult<T> {
        self.fence.commit(operation)
    }
    pub fn cancel(&self) {
        self.cancel_jobs(None);
    }
    pub(crate) fn cancel_production(&self) {
        self.cancel_jobs(Some(JobPurpose::Production));
    }
    fn cancel_jobs(&self, purpose: Option<JobPurpose>) {
        let mut jobs = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
        jobs.retain(|entry| {
            if let Some(job) = entry.stop.upgrade() {
                if purpose.is_none_or(|purpose| purpose == entry.purpose) {
                    job.store(true, Ordering::SeqCst);
                }
                true
            } else {
                false
            }
        });
    }
    pub fn invalidate(&self) {
        self.cancel();
        self.proofs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        *self.ready.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
    fn executable(&self, id: &str) -> NativeResult<PathBuf> {
        if !known_installation(id) {
            return Err(unsupported());
        }
        #[cfg(test)]
        if let Some((exe, _)) = &self.fixture {
            return Ok(exe.clone());
        }
        Ok(PathBuf::from(EXECUTABLE))
    }
    fn codex_home(&self) -> NativeResult<PathBuf> {
        #[cfg(test)]
        if let Some((_, home)) = &self.fixture {
            return Ok(home.clone());
        }
        let root = crate::external_runtime::owned_root(
            &self.root,
            crate::external_runtime::RuntimeKind::Codex,
        )?;
        Ok(root.join("codex-home"))
    }
    fn check_machine_policy(&self) -> NativeResult<()> {
        #[cfg(test)] readonly_inspection_trace::event(readonly_inspection_trace::Stage::MachinePolicy,false);
        let result=self.policy.check().inspect_err(|_| self.invalidate());
        #[cfg(test)] if result.is_ok() {readonly_inspection_trace::event(readonly_inspection_trace::Stage::MachinePolicy,true);}
        result
    }
    fn prepare_home(&self) -> NativeResult<PathBuf> {
        // This also gates the first normal SDK bootstrap, before an installation
        // ID or any owned directories exist. Never infer policy absence inside
        // the child sandbox that intentionally hides host configuration.
        self.check_machine_policy()?;
        let home = self.codex_home()?;
        crate::codex_owned::prepare(&home)?;
        Ok(home)
    }

    fn scratch(&self) -> NativeResult<Scratch> {
        let home = self.codex_home()?;
        Scratch::new(home.parent().ok_or_else(storage)?)
    }
    /// File detection deliberately does not run --version or touch Codex home.
    pub fn detect(&self) -> Value {
        let found = self.executable(INSTALLATION).ok().filter(|p| {
            fs::symlink_metadata(p).is_ok_and(|m| m.is_file() && !m.file_type().is_symlink())
        });
        json!({"installations":found.map(|p|vec![json!({"installationId":INSTALLATION,"displayName":"ChatGPT 内置 Codex","executablePath":p})]).unwrap_or_default()})
    }
    pub(crate) fn job(&self) -> Arc<AtomicBool> {
        self.job_for(JobPurpose::Production)
    }
    pub(crate) fn setup_job(&self) -> Arc<AtomicBool> {
        self.job_for(JobPurpose::Setup)
    }
    fn job_for(&self, purpose: JobPurpose) -> Arc<AtomicBool> {
        let flag = Arc::new(AtomicBool::new(false));
        let mut jobs = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
        jobs.retain(|entry| entry.stop.strong_count() > 0);
        jobs.push(RuntimeJob { purpose, stop: Arc::downgrade(&flag) });
        flag
    }
    fn job_purpose(&self, stop: &Arc<AtomicBool>) -> Option<JobPurpose> {
        self.jobs.lock().unwrap_or_else(|e| e.into_inner()).iter()
            .find(|entry| entry.stop.ptr_eq(&Arc::downgrade(stop)))
            .map(|entry| entry.purpose)
    }
    pub fn preflight(&self, id: &str) -> NativeResult<Preflight> {
        #[cfg(test)] readonly_inspection_trace::event(readonly_inspection_trace::Stage::CodeBinding,false);
        let executable = self.executable(id)?;
        let binary_digest = hash_binary(&executable)?;
        let home = self.prepare_home()?;
        if fs::symlink_metadata(&home).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(unsupported());
        }
        let installation = crate::codex_installation::InstallationGuard::acquire(&home)?;
        crate::codex_sandbox::validate_history_roots(&home)?;
        crate::codex_sandbox::validate_environment_file(&home)?;
        // arg0 loads this file before processing any CLI overrides; env_clear is
        // insufficient. No content is read, and no file is renamed or removed.
        if exists(&home.join(".env"))? {
            return Err(NativeError::new(
                "unsupported",
                "本机 Codex 存在 .env 启动配置，当前受限模式无法隔离该环境，请使用 API。",
            ));
        }
        // Only file metadata is inspected here. Following an auth symlink could
        // authorize atomic writes to an unrelated location; never read tokens.
        for name in ["auth.json", "auth.lock", "auth.json.lock"] {
            match fs::symlink_metadata(home.join(name)) {
                Ok(m) => {
                    if !m.is_file() || m.file_type().is_symlink() {
                        return Err(unsupported());
                    }
                    #[cfg(unix)]
                    if m.nlink() != 1
                        || m.uid() != unsafe { libc::geteuid() }
                        || m.len() > MAX_BYTES as u64
                        || (name == "auth.json" && m.permissions().mode() & 0o077 != 0)
                    {
                        return Err(unsupported());
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => return Err(unsupported()),
            }
        }
        // Only independent profile contents are examined. Never derive or open
        // host HOME/CODEX_HOME, project config, preference values or rules.
        let mut paths = BTreeSet::new();
        paths.insert(home.join("config.toml"));
        let config_paths = paths
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        let mut stamps = vec![
            ("public_tls_roots".to_owned(),Some(crate::codex_tls::SHA256.to_owned())),
            (
                "profile".to_owned(),
                Some(crate::codex_owned::PROFILE.to_owned()),
            ),
            (
                "installation".to_owned(),
                Some(installation.fingerprint().to_owned()),
            ),
            (
                INSTRUCTION_ID.to_owned(),
                Some(digest(OWNED_STARTUP_INSTRUCTIONS.as_bytes())),
            ),
        ];
        let mut mcps = BTreeSet::new();
        if exists(&home.join("managed_config.toml"))? {
            return Err(unsupported());
        }
        for p in paths {
            let content = read_optional(&p, 262144)?;
            if let Some(bytes) = &content {
                read_configuration(bytes, &mut mcps)?;
            }
            stamps.push((
                p.to_string_lossy().into_owned(),
                content.as_ref().map(|b| digest(b)),
            ));
        }
        let sources = instruction_sources();
        #[cfg(test)] readonly_inspection_trace::event(readonly_inspection_trace::Stage::CodeBinding,true);
        Ok(Preflight {
            executable,
            binary_digest,
            config_digest: digest(&serde_json::to_vec(&stamps).map_err(|_| invalid())?),
            instruction_sources: sources,
            mcp_names: mcps,
            config_paths,
            codex_home: home,
            installation,
        })
    }
    fn sandbox(&self, before: &Preflight, scratch: &Scratch) -> NativeResult<Option<String>> {
        let profile = crate::codex_sandbox::profile(
            &before.executable,
            &scratch.path,
            &before.codex_home,
            &before.installation,
        )?;
        #[cfg(test)]
        if self.fixture.is_some() {
            let _ = profile;
            return Ok(None);
        }
        Ok(Some(profile))
    }
    pub fn inspect(&self, id: &str) -> NativeResult<Value> {
        self.ensure_healthy()?;
        self.check_machine_policy()?;
        let stop = self.setup_job();
        let home = self.codex_home()?;
        if fs::symlink_metadata(home.join(crate::codex_installation::FILE_NAME))
            .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        {
            // Installation bootstrap is unauthenticated. Host auth is not read
            // until the separate, fully checked stdio process below is ready.
            self.bootstrap_owned_with_stop(id, stop.clone())?;
        }
        let deadline = Instant::now() + Duration::from_secs(30);
        let before = self.preflight(id)?;
        let scratch = self.scratch()?;
        let (args, overrides) = profile(&before, &scratch, None)?;
        let sandbox = self.sandbox(&before, &scratch)?;
        startup_check(
            &before,
            &scratch,
            &args,
            stop.clone(),
            deadline,
            sandbox.as_deref(),
            Arc::clone(&self.fence),
        )?;
        if !same_preflight(&before, &self.preflight(id)?) {
            return Err(changed());
        }
        let mut process = setup_process_stage(
            Process::spawn(
                &before.executable,
                &args,
                &scratch.path.join("cwd"),
                stop.clone(),
                deadline,
                sandbox.as_deref(),
                Arc::clone(&before.installation),
                Arc::clone(&self.fence),
            ),
            "本机 Codex 会话进程未能启动，请核对运行环境。",
        )?;
        initialize(&mut process)?;
        self.authenticate_local(&mut process, &before, &scratch, &overrides)?;
        let account = setup_process_stage(
            process.request(3, "account/read", json!({"refreshToken":false})),
            "本机 Codex 账号核对连接中断或超时。",
        )?;
        let auth_state = match account["account"]["type"].as_str() {
            Some("chatgpt") => "chatgpt",
            Some("apiKey") => "api_key",
            _ => "signed_out",
        };
        if auth_state != "chatgpt" {
            process.finish()?;
            scratch.close()?;
            return self.accept(|| Ok(
                json!({"installationId":id,"executablePath":before.executable,"version":VERSION,"authState":auth_state,"compatible":false,"profile":crate::codex_owned::PROFILE,"authenticationSource":crate::codex_auth::marker(),"models":[],"inspectionId":null,"expiresAtMs":0,"reason":"请在本机原应用核对 ChatGPT 鉴权后重新检查。","instructionSources":before.instruction_sources}),
            ));
        }
        let subject = process.local_subject(&account, false)?;
        reject_setup_requests(&mut process)?;
        // account/read may finish routing discovery and reload policy. Validate
        // effective configuration only after that await, before any thread.
        let configuration = setup_process_stage(
            process.request(
                2,
                "config/read",
                json!({"includeLayers":true,"cwd":scratch.path.join("cwd")}),
            ),
            "本机 Codex 有效配置读取连接中断或超时。",
        )?;
        validate_configuration(&configuration, &overrides, &before)?;
        validate_live_requirements(&setup_process_stage(
            process.request(8, "configRequirements/read", json!({})),
            "本机 Codex 要求核对连接中断或超时。",
        )?)?;
        reject_setup_requests(&mut process)?;
        let response = setup_process_stage(
            process.request(
                4,
                "model/list",
                json!({"limit":100,"includeHidden":false,"modelProvider":"openai"}),
            ),
            "本机 Codex 模型列表读取连接中断或超时。",
        )?;
        let raw_models = response["data"]
            .as_array()
            .filter(|v| !v.is_empty() && v.len() <= 100)
            .ok_or_else(unsupported)?;
        if response["nextCursor"].as_str().is_some() {
            return Err(unsupported());
        }
        let mut models = Vec::new();
        let mut ids = BTreeSet::new();
        let mut low_effort_models = BTreeSet::new();
        for m in raw_models {
            if m["hidden"] == true {
                continue;
            }
            let id = m["model"]
                .as_str()
                .filter(|s| valid_model(s))
                .ok_or_else(unsupported)?;
            if !ids.insert(id.to_owned()) {
                return Err(invalid());
            }
            if model_supports_planner_effort(m)? {
                low_effort_models.insert(id.to_owned());
            }
            let name = m["displayName"]
                .as_str()
                .filter(|s| !s.is_empty() && s.len() <= 256 && !s.chars().any(char::is_control))
                .unwrap_or(id);
            models.push(json!({"id":id,"name":name,"isDefault":m["isDefault"]==true}));
        }
        if models.is_empty() {
            return Err(unsupported());
        }
        reject_setup_requests(&mut process)?;
        process.local_subject(&account, true)?;
        process.close_local_login_window();
        process.finish()?;
        scratch.close()?;
        let after = self.preflight(id)?;
        if !same_preflight(&before, &after) {
            return Err(changed());
        }
        if stop.load(Ordering::SeqCst) {
            return Err(stopped());
        }
        let proof = uuid::Uuid::new_v4().to_string();
        let expires = now_ms() + PROOF_MS;
        let saved = SavedCodex {
            profile: crate::codex_owned::PROFILE.into(),
            installation_id: id.into(),
            executable_path: before.executable.to_string_lossy().into_owned(),
            version: VERSION.into(),
            model: String::new(),
            planner_effort: PLANNER_EFFORT.into(),
            binary_digest: before.binary_digest,
            config_digest: before.config_digest,
            subject_digest: subject,
            instruction_sources: before.instruction_sources,
        };
        let public = json!({"installationId":id,"executablePath":saved.executable_path,"version":VERSION,"authState":"chatgpt","compatible":true,"profile":crate::codex_owned::PROFILE,"authenticationSource":crate::codex_auth::marker(),"models":models,"inspectionId":proof,"expiresAtMs":expires,"reason":null,"instructionSources":saved.instruction_sources});
        self.accept(|| {
            let mut proofs = self.proofs.lock().unwrap_or_else(|e| e.into_inner());
            proofs.retain(|_, p| p.expires_at_ms > now_ms());
            if proofs.len() >= 4 {
                proofs.clear();
            }
            proofs.insert(
                proof,
                Inspection {
                    saved,
                    models: ids,
                    low_effort_models,
                    expires_at_ms: expires,
                },
            );
            Ok(public)
        })
    }
    pub fn take_proof(&self, id: &str, model: &str) -> NativeResult<SavedCodex> {
        let proof = self.accept(|| {
            self.proofs
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(id)
                .ok_or_else(changed)
        })?;
        if proof.expires_at_ms <= now_ms() || !proof.models.contains(model) {
            return Err(changed());
        }
        if !has_current_profile(&proof.saved)
            || proof.saved.planner_effort != PLANNER_EFFORT
            || !proof.low_effort_models.contains(model)
        {
            return Err(unsupported_planner_effort());
        }
        let current = self.preflight(&proof.saved.installation_id)?;
        if current.binary_digest != proof.saved.binary_digest
            || current.config_digest != proof.saved.config_digest
        {
            return Err(changed());
        }
        let mut saved = proof.saved;
        saved.model = model.into();
        self.accept(|| Ok(saved))
    }
    pub fn verify(&self, saved: &SavedCodex) -> NativeResult<()> {
        self.verify_with_stop(saved, self.job())
    }
    pub(crate) fn verify_setup(&self, saved: &SavedCodex) -> NativeResult<()> {
        self.verify_with_stop(saved, self.setup_job())
    }
    fn verify_with_stop(&self, saved: &SavedCodex, stop: Arc<AtomicBool>) -> NativeResult<()> {
        self.ensure_healthy()?;
        let before = self.checked_preflight(saved)?;
        let scratch = self.scratch()?;
        let (args, overrides) = profile(&before, &scratch, Some(&saved.model))?;
        let deadline = Instant::now() + Duration::from_secs(30);
        let sandbox = self.sandbox(&before, &scratch)?;
        startup_check(
            &before,
            &scratch,
            &args,
            stop.clone(),
            deadline,
            sandbox.as_deref(),
            Arc::clone(&self.fence),
        )?;
        self.checked_preflight(saved)?;
        let mut process = Process::spawn(
            &before.executable,
            &args,
            &scratch.path.join("cwd"),
            stop.clone(),
            deadline,
            sandbox.as_deref(),
            Arc::clone(&before.installation),
            Arc::clone(&self.fence),
        )?;
        initialize(&mut process)?;
        self.authenticate_local(&mut process, &before, &scratch, &overrides)?;
        if process.read_local_subject(3, false)?
            != saved.subject_digest
        {
            return Err(changed());
        }
        reject_setup_requests(&mut process)?;
        validate_configuration(
            &process.request(
                2,
                "config/read",
                json!({"includeLayers":true,"cwd":scratch.path.join("cwd")}),
            )?,
            &overrides,
            &before,
        )?;
        validate_live_requirements(&process.request(8, "configRequirements/read", json!({}))?)?;
        reject_setup_requests(&mut process)?;
        process.recheck_local_auth()?;
        process.close_local_login_window();
        process.finish()?;
        scratch.close()?;
        self.checked_preflight(saved)?;
        self.accept(|| {
            if stop.load(Ordering::SeqCst) {
                Err(stopped())
            } else {
                Ok(())
            }
        })
    }
    fn checked_preflight(&self, saved: &SavedCodex) -> NativeResult<Preflight> {
        self.ensure_healthy()?;
        // Preserve the fixed unsupported diagnostic before other fingerprint
        // failures are converted to conflict. Both verify and run enter here.
        self.check_machine_policy()?;
        if !has_current_profile(saved)
            || saved.version != VERSION
            || !known_installation(&saved.installation_id)
            || !valid_model(&saved.model)
        {
            return Err(unsupported());
        }
        if saved.planner_effort != PLANNER_EFFORT {
            return Err(unsupported_planner_effort());
        }
        let current = self
            .preflight(&saved.installation_id)
            .map_err(|_| changed())?;
        if current.executable.to_string_lossy() != saved.executable_path
            || current.binary_digest != saved.binary_digest
            || current.config_digest != saved.config_digest
        {
            return Err(changed());
        }
        Ok(current)
    }
    fn authenticate_local(&self, process: &mut Process, before: &Preflight, scratch: &Scratch, overrides: &Value) -> NativeResult<()> {
        // Never inject into a process whose version, effective config, live
        // requirements, installation or code identity have not been checked.
        validate_configuration(&process.request(30,"config/read",json!({"includeLayers":true,"cwd":scratch.path.join("cwd")}))?,overrides,before)?;
        validate_live_requirements(&process.request(31,"configRequirements/read",json!({}))?)?;
        reject_setup_requests(process)?;
        if !same_preflight(before,&self.preflight(INSTALLATION)?) {return Err(changed());}
        process.start_local_auth(Arc::clone(&self.local_auth))
    }
    pub fn run(
        &self,
        saved: &SavedCodex,
        r: &ModelRequest,
        stop: Arc<AtomicBool>,
    ) -> NativeResult<Value> {
        self.ensure_healthy()?;
        // Setup can verify metadata or log in, but its cancellation exemption
        // must never be usable to dispatch a production thread or turn.
        if self.job_purpose(&stop) == Some(JobPurpose::Setup) {
            return Err(unsupported());
        }
        let mut phase = RunPhase::PreContext;
        (|| {
        let deadline = Instant::now() + Duration::from_millis(r.timeout_ms.min(60000));
        let before = self.checked_preflight(saved)?;
        let scratch = self.scratch()?;
        let (args, overrides) = profile(&before, &scratch, Some(&saved.model))?;
        let sandbox = self.sandbox(&before, &scratch)?;
        startup_check(
            &before,
            &scratch,
            &args,
            stop.clone(),
            deadline,
            sandbox.as_deref(),
            Arc::clone(&self.fence),
        )?;
        self.checked_preflight(saved)?;
        let mut process = Process::spawn(
            &before.executable,
            &args,
            &scratch.path.join("cwd"),
            stop.clone(),
            deadline,
            sandbox.as_deref(),
            Arc::clone(&before.installation),
            Arc::clone(&self.fence),
        )?;
        initialize(&mut process)?;
        self.authenticate_local(&mut process, &before, &scratch, &overrides)?;
        if process.read_local_subject(3, false)?
            != saved.subject_digest
        {
            return Err(changed());
        }
        reject_setup_requests(&mut process)?;
        validate_configuration(
            &process.request(
                2,
                "config/read",
                json!({"includeLayers":true,"cwd":scratch.path.join("cwd")}),
            )?,
            &overrides,
            &before,
        )?;
        validate_live_requirements(&process.request(8, "configRequirements/read", json!({}))?)?;
        reject_setup_requests(&mut process)?;
        process.recheck_local_auth()?;
        process.close_local_login_window();
        let system = r
            .messages
            .iter()
            .filter(|m| m.role == "system")
            .filter_map(|m| m.content.as_deref())
            .collect::<Vec<_>>()
            .join("\n\n");
        let base = format!(
            "{OWNED_STARTUP_INSTRUCTIONS}\n\n{system}"
        );
        let tools = r
            .tools
            .iter()
            .map(|t| json!({"name":t.name,"description":t.description,"inputSchema":t.parameters}))
            .collect::<Vec<_>>();
        phase = RunPhase::ThreadStart;
        // ad9 ThreadStartParams: false opts this root out of propagation without
        // overriding managed requirements. daybreakEnabled is not valid for an
        // ephemeral thread and must remain absent.
        let start=process.request(4,"thread/start",json!({"model":saved.model,"modelProvider":"openai","cwd":scratch.path.join("cwd"),"runtimeWorkspaceRoots":[],"approvalPolicy":"never","sandbox":"read-only","ephemeral":true,"daybreakProgramPropagationEnrolled":false,"environments":[],"selectedCapabilityRoots":[],"baseInstructions":base,"developerInstructions":OWNED_STARTUP_INSTRUCTIONS,"dynamicTools":tools,"experimentalRawEvents":true}))?;
        let thread_id = start["thread"]["id"]
            .as_str()
            .filter(|s| safe_id(s))
            .ok_or_else(invalid)?
            .to_owned();
        reject_setup_requests(&mut process)?;
        let transcript = r
            .messages
            .iter()
            .filter(|m| m.role != "system")
            .collect::<Vec<_>>();
        let text = format!(
            "Current authorized Vesivo transcript JSON:\n{}",
            encode_transcript(&transcript)?
        );
        phase = RunPhase::TurnStart;
        let turn=process.request(5,"turn/start",json!({"threadId":thread_id,"input":[{"type":"text","text":text,"text_elements":[]}],"environments":[],"approvalPolicy":"never","sandboxPolicy":{"type":"readOnly"},"model":saved.model,"effort":PLANNER_EFFORT}))?;
        let turn_id = turn["turn"]["id"]
            .as_str()
            .filter(|s| safe_id(s))
            .ok_or_else(invalid)?
            .to_owned();
        // This phase begins only after the existing turn-id acknowledgement
        // validation. It says nothing about an upstream HTTP submission.
        phase = RunPhase::Stream;
        let mut response = TurnResult::new(&thread_id, &turn_id, r);
        loop {
            let value = match process.next(Duration::from_millis(20))? {
                Some(v) => v,
                None => continue,
            };
            response.consume(&value)?;
            if response.tool.is_some()
                && response.completion_seen
                && !response.interrupt_enqueued
            {
                // rawResponse/completed carries provider-reported accounting before
                // core waits for pending dynamic tools (pinned core/session/turn.rs
                // and app-server/bespoke_event_handling.rs). Never answer the
                // item/tool/call request: interrupt and reap before returning a plan.
                process.send(
                    Some(6),
                    "turn/interrupt",
                    json!({"threadId":thread_id,"turnId":turn_id}),
                )?;
                // send() confirms admission to our bounded writer queue, not
                // the OS write/flush time. Only this local success sets the
                // state; SDK payload fields cannot authorize cancellation data.
                response.interrupt_enqueued = true;
            }
            if response.ended {
                if response.tool.is_some() && !response.interrupt_enqueued {
                    return Err(protocol_error(ProtocolReason::CompletionMissing));
                }
                break;
            }
        }
        phase = RunPhase::FinalCheck;
        if process.read_local_subject(7, true)?
            != saved.subject_digest
        {
            return Err(changed());
        }
        // Reject already queued duplicate or mismatched terminal data before kill.
        for value in process.queue.drain(..) {
            response.consume(&value)?;
        }
        process.finish()?;
        scratch.close()?;
        self.checked_preflight(saved)?;
        self.accept(|| {
            if stop.load(Ordering::SeqCst) {
                return Err(stopped());
            }
            response.finish()
        })
        })().map_err(|error| phase.annotate(error))
    }
    pub(crate) fn clear_owned_profile(&self) -> NativeResult<()> {
        self.clear_contexts()?;
        let home = self.codex_home()?;
        #[cfg(test)]
        if self.fixture.is_some() {
            if fs::symlink_metadata(&home).is_ok() {
                fs::remove_dir_all(home).map_err(|_| storage())?;
            }
            return Ok(());
        }
        let root = home.parent().ok_or_else(storage)?;
        // owned_root has just rechecked the canonical, private, non-aliased root.
        fs::remove_dir_all(root).map_err(|_| storage())?;
        *self.login.lock().unwrap_or_else(|e| e.into_inner()) = None;
        Ok(())
    }
    pub fn clear_contexts(&self) -> NativeResult<()> {
        self.cancel();
        let until = Instant::now() + Duration::from_secs(3);
        loop {
            let live = self
                .jobs
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .iter()
                .any(|entry| entry.stop.strong_count() > 0);
            if !live {
                break;
            }
            if Instant::now() >= until {
                return Err(storage());
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let home = self.codex_home()?;
        let root = home.parent().ok_or_else(storage)?.join("codex-calls");
        if exists(&root)? {
            if fs::symlink_metadata(&root)
                .map_err(|_| storage())?
                .file_type()
                .is_symlink()
            {
                return Err(storage());
            }
            fs::remove_dir_all(root).map_err(|_| storage())?;
        }
        Ok(())
    }
}

fn write_private(path: &Path, bytes: &[u8]) -> NativeResult<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    options
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC);
    let mut file = options.open(path).map_err(|_| storage())?;
    file.write_all(bytes).map_err(|_| storage())
}
struct Scratch {
    path: PathBuf,
}
impl Scratch {
    fn new(root: &Path) -> NativeResult<Self> {
        let parent = root.join("codex-calls");
        if fs::symlink_metadata(&parent).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(storage());
        }
        fs::create_dir_all(&parent).map_err(|_| storage())?;
        if exists(&parent.join(".codex"))? {
            return Err(storage());
        }
        #[cfg(unix)]
        fs::set_permissions(&parent, fs::Permissions::from_mode(0o700)).map_err(|_| storage())?;
        let path = parent.join(uuid::Uuid::new_v4().to_string());
        fs::create_dir(&path).map_err(|_| storage())?;
        #[cfg(unix)]
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).map_err(|_| storage())?;
        crate::codex_owned::private_directory(&path.join("cwd"))?;
        // Pinned Config::try_read_non_empty_file rejects empty model/compact
        // instruction files even when thread/start later supplies baseInstructions.
        write_private(
            &path.join("instructions.md"),
            OWNED_STARTUP_INSTRUCTIONS.as_bytes(),
        )?;
        write_private(&path.join("openssl.cnf"), b"")?;
        Ok(Self { path })
    }
    fn close(&self) -> NativeResult<()> {
        if self.path.exists() {
            fs::remove_dir_all(&self.path).map_err(|_| storage())?
        }
        Ok(())
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

// Pinned to rust-v0.171.0-alpha.13. spec_plan.rs registers utilities separately
// from model metadata: catalog sanitization alone cannot disable those tools.
const DISABLED_FEATURES: &[&str] = &[
    "plugins",
    "apps",
    "enable_mcp_apps",
    "connectors",
    "remote_plugin",
    "recommended_plugins",
    "plugin_discovery_prefetch",
    "plugin_hooks",
    "hooks",
    "codex_hooks",
    "shell_tool",
    "unified_exec",
    "js_repl",
    "js_repl_tools_only",
    "code_mode",
    "code_mode_only",
    "code_mode_host",
    "code_mode_host_grpc",
    "code_mode_prewarm",
    "code_mode_tool_search",
    "multi_agent",
    "multi_agent_v2",
    "multi_agent_v2_dynamic_tools",
    "collab",
    "collaboration_modes",
    "multi_env_copy_file",
    "deferred_executor",
    "executor_capability_discovery",
    "executor_capability_discovery_v2",
    "enable_fanout",
    "agent_message_board",
    "agent_message_board_mcp",
    "browser_use",
    "browser_use_external",
    "computer_use",
    "in_app_browser",
    "web_search",
    "web_search_cached",
    "web_search_request",
    "standalone_web_search",
    "image_generation",
    "imagegenext",
    "view_image",
    "memories",
    "memory_tool",
    "external_agent_memory_import",
    "skill_search",
    "skill_catalog_deltas",
    "skill_mcp_dependency_install",
    "skill_env_var_dependency_prompt",
    "current_time_reminder",
    "sleep_tool",
    "token_budget",
    "request_permissions",
    "request_permissions_tool",
    "request_rule",
    "tool_search",
    "search_tool",
    "tool_suggest",
    "send_message_to_user_async",
    "send_async_message",
    "goals",
    "remote_control",
    "daemon_auto_start",
    "workspace_dependencies",
    "undo",
    "shell_snapshot",
    "shell_snapshot_v2",
    "context_management",
    "async_compaction",
    "model_catalog_in_context",
    "restored_history_prewarm",
    "remote_models",
    "guardian_approval",
    "guardianv2",
    "guardianv3",
    "guardian_conversation_history_tools",
    "psp",
    "telepathy",
    "runtime_agent_instances",
    "codex_git_commit",
    "unbounded_connection_retries",
    "respect_system_proxy",
    "system_proxy_fallback",
];
fn profile(
    preflight: &Preflight,
    scratch: &Scratch,
    model: Option<&str>,
) -> NativeResult<(Vec<String>, Value)> {
    profile_settings(&preflight.mcp_names, scratch, model)
}
fn profile_settings(
    mcp_names: &BTreeSet<String>,
    scratch: &Scratch,
    model: Option<&str>,
) -> NativeResult<(Vec<String>, Value)> {
    let mut overrides = serde_json::Map::<String, Value>::new();
    for name in DISABLED_FEATURES {
        overrides.insert(format!("features.{name}"), json!(false));
    }
    for (key, value) in [
        ("features.skip_host_skill_discovery", json!(true)),
        ("features.omit_skill_descriptions", json!(true)),
        ("skills.include_instructions", json!(false)),
        ("skills.bundled.enabled", json!(false)),
        ("tools.update_plan.enabled", json!(false)),
        (
            "tools.experimental_request_user_input.enabled",
            json!(false),
        ),
        ("web_search", json!("disabled")),
        ("approval_policy", json!("never")),
        ("approvals_reviewer", json!("user")),
        ("sandbox_mode", json!("read-only")),
        ("allow_login_shell", json!(false)),
        ("notify", json!([])),
        ("instructions", json!("")),
        ("developer_instructions", json!("")),
        ("project_doc_max_bytes", json!(0)),
        ("project_doc_fallback_filenames", json!([])),
        ("project_root_markers", json!([])),
        ("include_environment_context", json!(false)),
        ("include_environment_context_time", json!(false)),
        ("include_permissions_instructions", json!(false)),
        ("include_apps_instructions", json!(false)),
        ("include_collaboration_mode_instructions", json!(false)),
        ("cli_auth_credentials_store", json!("ephemeral")),
        ("model_provider", json!("openai")),
        ("model_reasoning_effort", json!(PLANNER_EFFORT)),
        ("history.persistence", json!("none")),
        ("analytics.enabled", json!(false)),
        ("feedback.enabled", json!(false)),
        ("otel.exporter", json!("none")),
        ("otel.trace_exporter", json!("none")),
        ("otel.metrics_exporter", json!("none")),
        ("otel.log_user_prompt", json!(false)),
        ("otel.log_agent_responses", json!(false)),
        ("otel.log_guardian_assessments", json!(false)),
        ("otel.log_sse_deltas", json!(false)),
        ("rollout_trace.max_bytes", json!(0)),
        ("rollout_trace.max_payload_bytes", json!(0)),
        ("model_post_turn_compact_threshold_percent", json!(0)),
        ("model_auto_compact_token_limit", json!(1000000000)),
        ("model_context_window", json!(1048576)),
        (
            "experimental_compact_prompt_file",
            json!(scratch.path.join("instructions.md")),
        ),
        (
            "model_instructions_file",
            json!(scratch.path.join("instructions.md")),
        ),
        ("log_dir", json!(scratch.path.join("logs"))),
        ("sqlite_home", json!(scratch.path.join("state"))),
    ] {
        overrides.insert(key.into(), value);
    }
    for name in mcp_names {
        overrides.insert(format!("mcp_servers.{name}.enabled"), json!(false));
    }
    if let Some(model) = model {
        if !valid_model(model) {
            return Err(invalid());
        }
        let catalog = sanitized_catalog(model);
        let path = scratch.path.join("models.json");
        write_private(&path, &serde_json::to_vec(&catalog).map_err(|_| invalid())?)?;
        overrides.insert("model_catalog_json".into(), json!(path));
        overrides.insert("model".into(), json!(model));
    }
    let mut args = Vec::new();
    for (key, value) in &overrides {
        let value = toml::Value::try_from(value.clone()).map_err(|_| invalid())?;
        args.push("-c".into());
        args.push(format!("{key}={value}"));
    }
    args.extend([
        "app-server".into(),
        "--strict-config".into(),
        "--stdio".into(),
    ]);
    Ok((args, Value::Object(overrides)))
}
fn sanitized_catalog(model: &str) -> Value {
    // Pinned ModelsResponse requires Some instruction source, even empty text.
    // The owned instruction file and explicit thread base retain precedence.
    json!({"models":[{"slug":model,"display_name":model,"description":null,"supported_reasoning_levels":[],"shell_type":"disabled","visibility":"list","supported_in_api":true,"priority":0,"availability_nux":null,"upgrade":null,"model_messages":null,"base_instructions":"","include_skills_usage_instructions":false,"include_plugin_usage_instructions":false,"include_apps_usage_instructions":false,"support_verbosity":false,"default_verbosity":null,"apply_patch_tool_type":null,"truncation_policy":{"mode":"bytes","limit":24000},"context_window":null,"max_context_window":null,"auto_compact_token_limit":1000000000i64,"experimental_supported_tools":[],"supports_search_tool":false,"supports_experimental_context":false,"node_repl_disabled":true}]})
}
fn model_supports_planner_effort(model: &Value) -> NativeResult<bool> {
    let levels = model["supportedReasoningEfforts"]
        .as_array()
        .ok_or_else(unsupported_planner_effort)?;
    let mut efforts = BTreeSet::new();
    for level in levels {
        let effort = level["reasoningEffort"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(unsupported_planner_effort)?;
        if !level.is_object() || !level["description"].is_string() || !efforts.insert(effort) {
            return Err(unsupported_planner_effort());
        }
    }
    Ok(efforts.contains(PLANNER_EFFORT))
}
#[derive(Clone)]
pub struct Preflight {
    executable: PathBuf,
    binary_digest: String,
    config_digest: String,
    instruction_sources: Vec<InstructionSource>,
    mcp_names: BTreeSet<String>,
    config_paths: BTreeSet<String>,
    codex_home: PathBuf,
    installation: Arc<crate::codex_installation::InstallationGuard>,
}

struct TurnResult<'a> {
    thread: &'a str,
    turn: &'a str,
    request: &'a ModelRequest,
    tool: Option<ToolCall>,
    final_text: Option<String>,
    usage: Option<Value>,
    completion_seen: bool,
    ended: bool,
    interrupted: bool,
    interrupt_enqueued: bool,
    cancel_output_seen: bool,
    events: usize,
    text_bytes: usize,
}
impl<'a> TurnResult<'a> {
    fn new(thread: &'a str, turn: &'a str, request: &'a ModelRequest) -> Self {
        Self {
            thread,
            turn,
            request,
            tool: None,
            final_text: None,
            usage: None,
            completion_seen: false,
            ended: false,
            interrupted: false,
            interrupt_enqueued: false,
            cancel_output_seen: false,
            events: 0,
            text_bytes: 0,
        }
    }
    fn bound(&self, p: &Value) -> NativeResult<()> {
        if p.get("threadId")
            .is_some_and(|v| v.as_str() != Some(self.thread))
            || p.get("turnId")
                .is_some_and(|v| v.as_str() != Some(self.turn))
        {
            return Err(invalid());
        }
        Ok(())
    }
    fn consume(&mut self, v: &Value) -> NativeResult<()> {
        self.events += 1;
        if self.events > MAX_EVENTS {
            return Err(protocol_error(ProtocolReason::EventLimit));
        }
        let Some(method) = v["method"].as_str() else {
            // The only asynchronous client response is our fixed interrupt.
            if v["id"] == 6 && v.get("result").is_some() && v.get("error").is_none() {
                return Ok(());
            }
            return Err(invalid());
        };
        let p = &v["params"];
        self.bound(p)?;
        if v.get("id").is_some() {
            if method != "item/tool/call" {
                return Err(invalid());
            }
            if self.tool.is_some() {
                return Err(protocol_error(ProtocolReason::DynamicSecondCall));
            }
            if self.ended {
                return Err(protocol_error(ProtocolReason::Terminal));
            }
            if !v["id"].as_str().is_some_and(safe_id)
                && !v["id"].as_u64().is_some_and(|n| n <= 9007199254740991)
            {
                return Err(invalid());
            }
            if p["threadId"] != self.thread
                || p["turnId"] != self.turn
                || p.get("namespace")
                    .is_some_and(|v| !v.is_null() && v.as_str() != Some(""))
            {
                return Err(invalid());
            }
            let name = p["tool"]
                .as_str()
                .filter(|s| self.request.tools.iter().any(|t| t.name == *s))
                .ok_or_else(invalid)?;
            let id = p["callId"]
                .as_str()
                .filter(|s| safe_id(s))
                .ok_or_else(invalid)?;
            let arguments = p["arguments"].clone();
            if !arguments.is_object() {
                return Err(invalid());
            }
            if arguments.to_string().len() > 8192 {
                return Err(protocol_error(ProtocolReason::ByteLimit));
            }
            self.tool = Some(ToolCall {
                id: id.into(),
                name: name.into(),
                arguments,
            });
            return Ok(());
        }
        match method {
            "rawResponse/completed" => {
                if p["threadId"] != self.thread
                    || p["turnId"] != self.turn
                    || !p["responseId"].as_str().is_some_and(safe_id)
                {
                    return Err(invalid());
                }
                if self.completion_seen {
                    return Err(protocol_error(ProtocolReason::CompletionRepeated));
                }
                self.completion_seen = true;
                self.usage = Some(raw_usage(&p["usage"])?);
            }
            "rawResponseItem/completed" => match p["item"]["type"].as_str() {
                Some("message" | "reasoning") => {}
                Some("function_call") => {
                    let name = p["item"]["name"].as_str().ok_or_else(invalid)?;
                    if !self.request.tools.iter().any(|t| t.name == name) {
                        return Err(invalid());
                    }
                }
                Some("function_call_output") => {
                    // Pinned SDK cancellation drains its pending dynamic call
                    // into a raw FunctionCallOutput before TurnAborted. This is
                    // private SDK housekeeping, never a Vesivo tool result or
                    // success/usage evidence. Correlate only the single owned
                    // call after our interrupt has entered the writer queue.
                    if !self.interrupt_enqueued
                        || !self.completion_seen
                        || self.usage.is_none()
                        || self.ended
                        || self.cancel_output_seen
                        || p["threadId"] != self.thread
                        || p["turnId"] != self.turn
                        || self.tool.as_ref().is_none_or(|tool| {
                            p["item"]["call_id"].as_str() != Some(tool.id.as_str())
                        })
                        || !p["item"]["output"].is_string()
                    {
                        return Err(invalid());
                    }
                    // Do not retain, interpret or forward the output body or
                    // optional metadata (including self-reported success).
                    self.cancel_output_seen = true;
                }
                _ => return Err(invalid()),
            },
            "item/started" | "item/completed" => {
                let item = &p["item"];
                match item["type"].as_str() {
                    Some("reasoning" | "dynamicToolCall") => {}
                    Some("agentMessage") => {
                        if method == "item/completed" {
                            let text = item["text"].as_str().ok_or_else(invalid)?;
                            self.text_bytes = self.text_bytes.saturating_add(text.len());
                            if self.text_bytes > 16384 {
                                return Err(protocol_error(ProtocolReason::ByteLimit));
                            }
                            if item["phase"].as_str().is_none_or(|s| s == "final_answer") {
                                if self.final_text.is_some() {
                                    return Err(invalid());
                                }
                                self.final_text = Some(text.into());
                            }
                        }
                    }
                    Some("userMessage") => {}
                    _ => return Err(invalid()),
                }
            }
            "item/agentMessage/delta" => {
                let n = p["delta"].as_str().ok_or_else(invalid)?.len();
                if n > 16384 {
                    return Err(protocol_error(ProtocolReason::ByteLimit));
                }
            }
            "turn/completed" => {
                if p["threadId"] != self.thread || p["turn"]["id"] != self.turn {
                    return Err(invalid());
                }
                if self.ended {
                    return Err(protocol_error(ProtocolReason::CompletionRepeated));
                }
                self.interrupted = p["turn"]["status"] == "interrupted";
                if p["turn"]["status"] != "completed" && !self.interrupted {
                    return Err(stopped());
                }
                self.ended = true;
            }
            "account/updated" => {
                if !same_owner_routing_ready(p) {
                    return Err(changed());
                }
            }
            "error" => return Err(stopped()),
            _ => {}
        }
        Ok(())
    }
    fn finish(self) -> NativeResult<Value> {
        let usage = self
            .usage
            .ok_or_else(|| protocol_error(ProtocolReason::CompletionMissing))?;
        if !self.completion_seen || !self.ended {
            return Err(protocol_error(ProtocolReason::CompletionMissing));
        }
        let message = if let Some(tool) = self.tool {
            if !self.interrupted {
                return Err(protocol_error(ProtocolReason::Terminal));
            }
            Message {
                role: "assistant".into(),
                content: None,
                tool_calls: vec![tool],
                tool_call_id: None,
            }
        } else {
            if self.interrupted {
                return Err(stopped());
            }
            let text = self
                .final_text
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(invalid)?;
            Message {
                role: "assistant".into(),
                content: Some(text),
                tool_calls: vec![],
                tool_call_id: None,
            }
        };
        Ok(
            json!({"callId":self.request.call_id,"ok":true,"modelFingerprint":self.request.model_fingerprint,"message":message,"usage":usage}),
        )
    }
}
fn raw_usage(raw: &Value) -> NativeResult<Value> {
    if !raw.is_object() {
        return Err(protocol_error(ProtocolReason::Usage));
    }
    let mut usage = json!({});
    for (wire, name) in [
        ("inputTokens", "promptTokens"),
        ("outputTokens", "completionTokens"),
        ("totalTokens", "totalTokens"),
    ] {
        let n = raw[wire]
            .as_u64()
            .filter(|n| *n <= 1000000000)
            .ok_or_else(|| protocol_error(ProtocolReason::Usage))?;
        usage[name] = json!(n);
    }
    crate::agent_model::validate_usage(&usage)
        .map_err(|_| protocol_error(ProtocolReason::Usage))?;
    Ok(usage)
}
fn encode_transcript(messages: &[&Message]) -> NativeResult<String> {
    let json = serde_json::to_string(messages).map_err(|_| invalid())?;
    let mut escaped = String::with_capacity(json.len());
    for ch in json.chars() {
        match ch {
            // These characters never form JSON structure. Escaping their raw UTF-8
            // representation keeps JSON decoding identical while preventing pinned
            // Codex legacy skill/plugin mention scanners from selecting local inputs.
            '$' => escaped.push_str("\\u0024"),
            '@' => escaped.push_str("\\u0040"),
            '/' => escaped.push_str("\\u002f"),
            '(' => escaped.push_str("\\u0028"),
            ')' => escaped.push_str("\\u0029"),
            _ => escaped.push(ch),
        }
    }
    Ok(escaped)
}
fn changed() -> NativeError {
    NativeError::new(
        "conflict",
        "本机 Codex 程序、登录或已核对配置已改变，请重新核对并审阅策略。",
    )
}
fn same_preflight(a: &Preflight, b: &Preflight) -> bool {
    a.installation.verify().is_ok()
        && b.installation.verify().is_ok()
        && a.binary_digest == b.binary_digest
        && a.config_digest == b.config_digest
}
fn initialize(process: &mut Process) -> NativeResult<()> {
    let result=setup_process_stage(process.request(1,"initialize",json!({"clientInfo":{"name":"vesivo","title":"Vesivo","version":env!("CARGO_PKG_VERSION")},"capabilities":{"experimentalApi":true}})), "本机 Codex 初始化连接中断或超时。")?;
    let agent = result["userAgent"]
        .as_str()
        .ok_or_else(|| unsupported_stage("本机 Codex 初始化未提供兼容的代理信息。"))?;
    if !agent
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '.' || c == '-'))
        .any(|s| s == VERSION)
    {
        return Err(unsupported_stage(
            "本机 Codex 初始化的代理版本与受限接入支持版本不一致。",
        ));
    }
    setup_process_stage(
        process.send(None, "initialized", json!({})),
        "本机 Codex 初始化连接中断或超时。",
    )
}
fn startup_arguments(args: &[String]) -> NativeResult<Vec<String>> {
    let mut startup = Vec::new();
    let mut i = 0;
    while i < args.len() {
        if args[i] == "-c" {
            let value = args.get(i + 1).ok_or_else(invalid)?;
            startup.extend([args[i].clone(), value.clone()]);
            i += 2;
            continue;
        }
        if args[i] != "--stdio" {
            startup.push(args[i].clone());
        }
        i += 1;
    }
    startup.extend([
        "--print-startup-config".into(),
        "--startup-client-info".into(),
        json!({"name":"vesivo","version":env!("CARGO_PKG_VERSION")}).to_string(),
    ]);
    Ok(startup)
}
fn startup_check(
    preflight: &Preflight,
    scratch: &Scratch,
    args: &[String],
    stop: Arc<AtomicBool>,
    deadline: Instant,
    sandbox: Option<&str>,
    runtime: Arc<RuntimeFence>,
) -> NativeResult<()> {
    let startup = startup_arguments(args)?;
    // This official one-shot entry point never initializes environment, thread,
    // hooks or plugin runtimes. Reject managed requirements before starting stdio.
    let mut process = setup_process_stage(
        Process::spawn(
            &preflight.executable,
            &startup,
            &scratch.path.join("cwd"),
            stop,
            deadline,
            sandbox,
            Arc::clone(&preflight.installation),
            runtime,
        ),
        "本机 Codex 启动探测进程未能启动，请核对运行环境。",
    )?;
    validate_startup_process(&mut process)?;
    process.finish()?;
    Ok(())
}
fn validate_startup_process(process: &mut Process) -> NativeResult<()> {
    #[cfg(test)] readonly_inspection_trace::event(readonly_inspection_trace::Stage::StartupOutput,false);
    let output = loop {
        if let Some(v) = setup_process_stage(
            process.next(Duration::from_millis(20)),
            "本机 Codex 启动探测连接中断或超时，未启动会话。",
        )? {
            break v;
        }
    };
    let result=validate_startup_output(&output);
    #[cfg(test)] if result.is_ok() {readonly_inspection_trace::event(readonly_inspection_trace::Stage::StartupOutput,true);}
    result
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StartupFailureClass {
    ConfigFileRead,
    ConfigLoad,
    CloudConfig,
    Other,
    ManagedPreferencesSync,
    AuthPolicy,
    OwnedHome,
    InstructionFile,
}
impl StartupFailureClass {
    fn error(self) -> NativeError {
        unsupported_stage(match self {
            Self::ConfigFileRead => "本机 Codex 无法读取启动配置文件，未启动会话。",
            Self::ConfigLoad => "本机 Codex 启动配置检查未通过，未启动会话。",
            Self::CloudConfig => "本机 Codex 云端启动配置检查未通过，未启动会话。",
            Self::Other => "本机 Codex 启动探测报告错误，未启动会话。",
            Self::ManagedPreferencesSync => "本机 Codex 受管偏好同步未通过，未启动会话。",
            Self::AuthPolicy => "本机 Codex 认证策略检查未通过，未启动会话。",
            Self::OwnedHome => "本机 Codex 独立数据目录检查未通过，未启动会话。",
            Self::InstructionFile => "本机 Codex 启动指令文件检查未通过，未启动会话。",
        })
    }
}
/// Pinned startup_config/config_errors use JSONRPCErrorError (integer code,
/// string message, arbitrary data). Inspect only fixed markers; never return,
/// retain or hash the message, detail, location, or any other provider value.
fn classify_startup_failure(error: &Value) -> StartupFailureClass {
    let Some(error) = error.as_object() else {
        return StartupFailureClass::Other;
    };
    if error.get("code").and_then(Value::as_i64).is_none()
        || !error
            .get("message")
            .and_then(Value::as_str)
            .is_some_and(|message| message.starts_with("failed to load configuration: "))
    {
        return StartupFailureClass::Other;
    }
    let Some(data) = error.get("data").and_then(Value::as_object) else {
        return StartupFailureClass::Other;
    };
    match data.get("reason").and_then(Value::as_str) {
        Some("configLoad") => {
            let detail = data.get("detail").and_then(Value::as_str).unwrap_or("");
            if detail.starts_with("Failed to read config file ") {
                StartupFailureClass::ConfigFileRead
            } else if detail == "Failed to synchronize managed preferences" {
                StartupFailureClass::ManagedPreferencesSync
            } else if detail == "authentication requirements do not permit any usable login method"
            {
                StartupFailureClass::AuthPolicy
            } else if detail.starts_with("failed to read CODEX_HOME ")
                || detail.starts_with("failed to canonicalize CODEX_HOME ")
                || detail == "Could not find home directory"
                || (detail.starts_with("CODEX_HOME points to ")
                    && (detail.ends_with(", but that path does not exist")
                        || detail.ends_with(", but that path is not a directory")))
            {
                StartupFailureClass::OwnedHome
            } else if [
                "failed to read model instructions file ",
                "failed to read experimental compact prompt file ",
                "model instructions file is empty: ",
                "experimental compact prompt file is empty: ",
            ]
            .iter()
            .any(|prefix| detail.starts_with(prefix))
            {
                StartupFailureClass::InstructionFile
            } else {
                StartupFailureClass::ConfigLoad
            }
        }
        Some("cloudConfigBundle") => StartupFailureClass::CloudConfig,
        _ => StartupFailureClass::Other,
    }
}

fn validate_startup_output(output: &Value) -> NativeResult<()> {
    if let Some(error) = output.get("error") {
        // Every top-level error remains fatal, including null and malformed
        // errors. Classification changes only the existing static UI reason.
        return Err(classify_startup_failure(error).error());
    }
    if output["appServerVersion"] != VERSION {
        return Err(unsupported_stage(
            "本机 Codex 启动探测的版本与受限接入支持版本不一致。",
        ));
    }
    let requirements = output
        .get("configRequirements")
        .and_then(|v| v.get("requirements"))
        .ok_or_else(|| unsupported_stage("本机 Codex 启动探测的要求信息不兼容，未启动会话。"))?;
    if !requirements.is_null() {
        let requirements = requirements.as_object().ok_or_else(|| {
            unsupported_stage("本机 Codex 启动探测的要求信息不兼容，未启动会话。")
        })?;
        if !requirements.is_empty() {
            return Err(unsupported_stage(
                "本机 Codex 检测到受管启动限制，当前受限接入不支持。",
            ));
        }
    }
    Ok(())
}

fn validate_live_requirements(response: &Value) -> NativeResult<()> {
    let incompatible = || unsupported_stage("本机 Codex 实时要求信息不兼容，未发送任务上下文。");
    let requirements = response.get("requirements").ok_or_else(incompatible)?;
    if requirements.is_null() {
        return Ok(());
    }
    for (_, value) in requirements.as_object().ok_or_else(incompatible)? {
        // Any live requirement (including false/empty feature maps) requires
        // unsupported status and no thread creation. No forced login override.
        if value.is_null() {
            continue;
        }
        return Err(unsupported_stage(
            "本机 Codex 检测到实时受管限制，当前受限接入不支持。",
        ));
    }
    Ok(())
}
fn get_dotted<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    let mut value = value;
    for k in key.split('.') {
        value = value.get(k)?
    }
    Some(value)
}
fn validate_configuration(
    response: &Value,
    overrides: &Value,
    preflight: &Preflight,
) -> NativeResult<()> {
    let incompatible =
        || unsupported_stage("本机 Codex 有效配置与受限接入隔离要求不一致，未发送任务上下文。");
    let config = &response["config"];
    if !config.is_object() {
        return Err(incompatible());
    }
    let layers = response["layers"]
        .as_array()
        .filter(|v| v.len() <= 64)
        .ok_or_else(incompatible)?;
    let session = layers.first().ok_or_else(incompatible)?;
    if session["name"]["type"] != "sessionFlags"
        || layers
            .iter()
            .filter(|layer| layer["name"]["type"] == "sessionFlags")
            .count()
            != 1
        || session
            .get("disabledReason")
            .is_some_and(|reason| !reason.is_null())
        || !session["config"].is_object()
        || !session["version"].as_str().is_some_and(|v| !v.is_empty())
    {
        return Err(incompatible());
    }
    for layer in layers {
        let source = &layer["name"];
        match source["type"].as_str() {
            Some("sessionFlags") => {}
            Some("system") => {
                if !matches!(
                    source["file"].as_str(),
                    Some("/etc/codex/config.toml" | "/private/etc/codex/config.toml")
                ) || !layer["config"].as_object().is_some_and(|c| c.is_empty())
                {
                    return Err(incompatible());
                }
            }
            Some("user") => {
                if !source["file"]
                    .as_str()
                    .is_some_and(|p| preflight.config_paths.contains(p))
                    || source["profile"].is_string()
                {
                    return Err(incompatible());
                }
            }
            Some("project") => {
                let path = source["dotCodexFolder"]
                    .as_str()
                    .map(|p| Path::new(p).join("config.toml"));
                if !path.is_some_and(|p| {
                    preflight
                        .config_paths
                        .contains(p.to_string_lossy().as_ref())
                }) {
                    return Err(incompatible());
                }
            }
            _ => return Err(incompatible()),
        }
    }
    for (key, expected) in overrides.as_object().ok_or_else(invalid)? {
        let actual = get_dotted(config, key);
        // Pinned ToolsV2 omits these two ConfigToml subitems. Accept only an
        // entirely absent child, backed by the highest active raw session layer
        // and the full leaf's exact origin. A malformed/present child never falls
        // back, and no other missing override is accepted from raw layers.
        let omitted_child = match key.as_str() {
            "tools.update_plan.enabled" => Some("update_plan"),
            "tools.experimental_request_user_input.enabled" => {
                Some("experimental_request_user_input")
            }
            _ => None,
        };
        if actual.is_none()
            && expected.as_bool() == Some(false)
            && omitted_child.is_some_and(|child| {
                config["tools"]
                    .as_object()
                    .is_some_and(|tools| !tools.contains_key(child))
            })
        {
            let origin = response["origins"].get(key);
            if get_dotted(&session["config"], key) == Some(expected)
                && origin.is_some_and(|origin| {
                    origin.get("name") == Some(&session["name"])
                        && origin.get("version") == Some(&session["version"])
                })
            {
                continue;
            }
        }
        let actual = actual.ok_or_else(incompatible)?;
        // Structured feature tables can retain disabled settings from lower layers.
        if key.starts_with("features.")
            && expected == false
            && actual.get("enabled") == Some(&json!(false))
        {
            continue;
        }
        if actual != expected {
            return Err(incompatible());
        }
    }
    if let Some(servers) = config.get("mcp_servers") {
        for (name, server) in servers.as_object().ok_or_else(incompatible)? {
            if !preflight.mcp_names.contains(name) || server["enabled"] != false {
                return Err(incompatible());
            }
        }
    }
    Ok(())
}
pub(crate) fn subject(account: &Value) -> NativeResult<String> {
    if account["account"]["type"] != "chatgpt" {
        return Err(NativeError::new(
            "auth",
            "请在本机原应用核对 ChatGPT 鉴权后重新检查。",
        ));
    }
    let incompatible =
        || unsupported_stage("本机 Codex 账号主体或工作区路由字段不兼容，请继续使用 API。");
    let user = account["userId"]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 256)
        .ok_or_else(incompatible)?;
    let routing = &account["workspaceRouting"];
    let workspace = routing["chatgptAccountId"]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 256)
        .ok_or_else(incompatible)?;
    let backend = routing["backendOrigin"]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 2048)
        .ok_or_else(incompatible)?;
    Ok(digest(
        &serde_json::to_vec(&(user, workspace, backend, &routing["accountRoutingOverride"]))
            .map_err(|_| invalid())?,
    ))
}
fn reject_setup_requests(process: &mut Process) -> NativeResult<()> {
    for value in process.queue.drain(..) {
        if value["method"] == "account/updated" && !same_owner_routing_ready(&value["params"]) {
            return Err(changed());
        }
        if value.get("id").is_some() && value.get("method").is_some() {
            return Err(unsupported());
        }
    }
    Ok(())
}
fn same_owner_routing_ready(params: &Value) -> bool {
    // Pinned account.rs624 explicitly defines this reason as initial discovery
    // for the same authenticated owner. All untagged/unknown changes abort.
    params["reason"] == "workspaceRoutingReady"
        && matches!(params["authMode"].as_str(),Some("chatgpt"|"chatgptAuthTokens"))
}
fn exists(p: &Path) -> NativeResult<bool> {
    match fs::symlink_metadata(p) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(_) => Err(unsupported()),
    }
}
fn read_optional(p: &Path, max: usize) -> NativeResult<Option<Vec<u8>>> {
    let meta = match fs::symlink_metadata(p) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(unsupported()),
    };
    if !meta.is_file() || meta.file_type().is_symlink() || meta.len() > max as u64 {
        return Err(unsupported());
    }
    #[cfg(unix)]
    if meta.permissions().mode() & 0o022 != 0
        || meta.nlink() != 1
        || meta.uid() != unsafe { libc::geteuid() }
    {
        return Err(unsupported());
    }
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    options.custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK);
    let mut f = options.open(p).map_err(|_| unsupported())?;
    let opened = f.metadata().map_err(|_| unsupported())?;
    if !opened.is_file() || opened.len() > max as u64 {
        return Err(unsupported());
    }
    #[cfg(unix)]
    if opened.dev() != meta.dev()
        || opened.ino() != meta.ino()
        || opened.nlink() != 1
        || opened.uid() != meta.uid()
    {
        return Err(unsupported());
    }
    let mut v = Vec::new();
    Read::by_ref(&mut f)
        .take(max as u64 + 1)
        .read_to_end(&mut v)
        .map_err(|_| unsupported())?;
    if v.len() > max || v.len() as u64 != opened.len() || std::str::from_utf8(&v).is_err() {
        return Err(unsupported());
    }
    Ok(Some(v))
}
fn hash_binary(p: &Path) -> NativeResult<String> {
    let m = fs::symlink_metadata(p).map_err(|_| unsupported())?;
    if !m.is_file() || m.file_type().is_symlink() || m.len() > 536870912 {
        return Err(unsupported());
    }
    #[cfg(unix)]
    if m.permissions().mode() & 0o111 == 0 || m.permissions().mode() & 0o022 != 0 {
        return Err(unsupported());
    }
    let mut f = File::open(p).map_err(|_| unsupported())?;
    let mut sha = Sha256::new();
    let mut buffer = [0u8; 65536];
    let mut total = 0u64;
    loop {
        let n = f.read(&mut buffer).map_err(|_| unsupported())?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > 536870912 {
            return Err(unsupported());
        }
        sha.update(&buffer[..n]);
    }
    Ok(format!("{:x}", sha.finalize()))
}
fn read_configuration(bytes: &[u8], mcps: &mut BTreeSet<String>) -> NativeResult<()> {
    let config: toml::Value =
        toml::from_str(std::str::from_utf8(bytes).map_err(|_| unsupported_configuration())?)
            .map_err(|_| unsupported_configuration())?;
    let table = config.as_table().ok_or_else(unsupported_configuration)?;
    // Conservative compatibility: unknown authorities and custom provider routes
    // are refused, rather than interpreted by an incomplete home-grown parser.
    const ALLOWED: &[&str] = &[
        "model",
        "cli_auth_credentials_store",
        "model_provider",
        "model_providers",
        "model_reasoning_effort",
        "model_reasoning_summary",
        "model_verbosity",
        "service_tier",
        "personality",
        "approval_policy",
        "approvals_reviewer",
        "sandbox_mode",
        "sandbox_workspace_write",
        "features",
        "mcp_servers",
        "plugins",
        "marketplaces",
        "desktop",
        "skills",
        "hooks",
        "notify",
        "history",
        "log_dir",
        "sqlite_home",
        "model_instructions_file",
        "instructions",
        "developer_instructions",
        "project_doc_max_bytes",
        "project_doc_fallback_filenames",
        "project_root_markers",
        "projects",
        "tools",
        "web_search",
        "shell_environment_policy",
        "allow_login_shell",
        "analytics",
        "feedback",
        "tui",
        "notice",
        "check_for_update_on_startup",
        "hide_agent_reasoning",
        "show_raw_agent_reasoning",
        "suppress_unstable_features_warning",
        "model_auto_compact_token_limit",
        "model_post_turn_compact_threshold_percent",
        "forced_login_method",
        "forced_chatgpt_workspace_id",
    ];
    if table.keys().any(|k| !ALLOWED.contains(&k.as_str()))
        || table
            .get("cli_auth_credentials_store")
            .is_some_and(|v| v.as_str() != Some("ephemeral"))
        || table
            .get("model_provider")
            .is_some_and(|v| v.as_str() != Some("openai"))
        || table
            .get("service_tier")
            .is_some_and(|v| v.as_str().is_none())
    {
        return Err(unsupported_configuration());
    }
    for key in ["model_providers", "marketplaces", "desktop"] {
        if table.get(key).is_some_and(|v| !v.is_table()) {
            return Err(unsupported_configuration());
        }
    }
    if table
        .get("model_providers")
        .and_then(toml::Value::as_table)
        .is_some_and(|providers| providers.contains_key("openai"))
    {
        return Err(unsupported_configuration());
    }
    if table.contains_key("forced_login_method")
        || table.contains_key("forced_chatgpt_workspace_id")
    {
        return Err(unsupported_configuration());
    }
    if let Some(servers) = table.get("mcp_servers") {
        let servers = servers.as_table().ok_or_else(unsupported_configuration)?;
        for (name, server) in servers {
            if name.is_empty()
                || name.len() > 80
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
                || !server.is_table()
            {
                return Err(unsupported_configuration());
            }
            mcps.insert(name.clone());
        }
    }
    if mcps.len() > 64 {
        return Err(unsupported_configuration());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn startup_failure_fixture(reason: &str, detail: &str) -> Value {
        json!({"code":-32600,"message":format!("failed to load configuration: {detail}"),"data":{"reason":reason,"detail":detail}})
    }
    #[test]
    fn startup_failure_classes_require_pinned_structure_and_exact_markers() {
        for (error, expected) in [
            (
                startup_failure_fixture(
                    "configLoad",
                    "Failed to read config file /SYNTHETIC_PRIVATE: denied",
                ),
                StartupFailureClass::ConfigFileRead,
            ),
            (
                startup_failure_fixture("configLoad", "TOML parse error in SYNTHETIC_PRIVATE"),
                StartupFailureClass::ConfigLoad,
            ),
            (
                startup_failure_fixture("cloudConfigBundle", "SYNTHETIC_PRIVATE"),
                StartupFailureClass::CloudConfig,
            ),
            (
                startup_failure_fixture("unknownReason", "SYNTHETIC_PRIVATE"),
                StartupFailureClass::Other,
            ),
            (json!(null), StartupFailureClass::Other),
            (json!(false), StartupFailureClass::Other),
            (json!([]), StartupFailureClass::Other),
            (
                json!({"message":"failed to load configuration: fixture","data":{"reason":"configLoad"}}),
                StartupFailureClass::Other,
            ),
            (
                json!({"code":"-32600","message":"failed to load configuration: fixture","data":{"reason":"configLoad"}}),
                StartupFailureClass::Other,
            ),
            (
                json!({"code":-32600,"message":{},"data":{"reason":"configLoad"}}),
                StartupFailureClass::Other,
            ),
            (
                json!({"code":-32600,"message":"unrecognized prefix","data":{"reason":"configLoad"}}),
                StartupFailureClass::Other,
            ),
            (
                json!({"code":-32600,"message":"failed to load configuration: fixture","data":null}),
                StartupFailureClass::Other,
            ),
            (
                json!({"code":-32600,"message":"failed to load configuration: fixture","data":{"reason":["configLoad"]}}),
                StartupFailureClass::Other,
            ),
        ] {
            assert_eq!(classify_startup_failure(&error), expected);
        }
        // A different case or location within free-form text is not the pinned
        // file-read wrapper; it must not imply a file-access diagnosis.
        for detail in [
            "failed to read config file fixture",
            "prefix Failed to read config file fixture",
            "Failed to read config files fixture",
        ] {
            assert_eq!(
                classify_startup_failure(&startup_failure_fixture("configLoad", detail)),
                StartupFailureClass::ConfigLoad
            );
        }
    }
    #[test]
    fn startup_failure_canaries_never_escape_the_native_error_reply() {
        let secret = "CANARY_SECRET_VALUE_7b12";
        let path = "/SYNTHETIC_PRIVATE/CANARY_ACCOUNT_ID/config.toml";
        let url = "https://synthetic.invalid/private?user_code=CANARY_CODE#CANARY_FRAGMENT";
        for reason in ["configLoad", "cloudConfigBundle", "CANARY_UNKNOWN_REASON"] {
            for detail in [
                format!("Failed to read config file {path}: {secret} {url}"),
                format!("{secret} {path} {url}"),
            ] {
                let mut error = startup_failure_fixture(reason, &detail);
                error["data"]["filePath"] = json!(path);
                error["data"]["arbitrary"] =
                    json!({"tokens":[secret],"url":url,"id":"CANARY_ACCOUNT_ID"});
                let native = classify_startup_failure(&error).error();
                assert_eq!(native.kind, "unsupported");
                let serialized =
                    crate::protocol::error_reply("startup-fixture", 0, native).to_string();
                for canary in [
                    secret,
                    path,
                    url,
                    "CANARY_",
                    "SYNTHETIC_PRIVATE",
                    "filePath",
                    "user_code",
                    "configLoad",
                    "cloudConfigBundle",
                    "failed to load configuration",
                ] {
                    assert!(
                        !serialized.contains(canary),
                        "startup error reply leaked a canary or provider field"
                    );
                }
            }
        }
    }
    #[test]
    fn startup_config_load_subclasses_preserve_gates_and_private_canaries() {
        let path = "/SYNTHETIC_PRIVATE/CANARY_ACCOUNT_ID";
        let token = "CANARY_TOKEN_492a";
        let url = "https://CANARY_USER:CANARY_PASSWORD@synthetic.invalid/private?code=CANARY_CODE#CANARY_FRAGMENT";
        let digest = "deadbeef0123456789abcdef0123456789abcdef0123456789abcdef0123456789";
        let private = format!("{path}: {token} {url}");
        for (detail, expected) in [
            (
                "Failed to synchronize managed preferences".to_string(),
                StartupFailureClass::ManagedPreferencesSync,
            ),
            (
                "authentication requirements do not permit any usable login method".to_string(),
                StartupFailureClass::AuthPolicy,
            ),
            (
                format!("failed to read CODEX_HOME {private}"),
                StartupFailureClass::OwnedHome,
            ),
            (
                format!("failed to canonicalize CODEX_HOME {private}"),
                StartupFailureClass::OwnedHome,
            ),
            (
                format!("CODEX_HOME points to {path:?}, but that path does not exist"),
                StartupFailureClass::OwnedHome,
            ),
            (
                format!("CODEX_HOME points to {path:?}, but that path is not a directory"),
                StartupFailureClass::OwnedHome,
            ),
            (
                "Could not find home directory".to_string(),
                StartupFailureClass::OwnedHome,
            ),
            (
                format!("failed to read model instructions file {private}"),
                StartupFailureClass::InstructionFile,
            ),
            (
                format!("failed to read experimental compact prompt file {private}"),
                StartupFailureClass::InstructionFile,
            ),
            (
                format!("model instructions file is empty: {path}"),
                StartupFailureClass::InstructionFile,
            ),
            (
                format!("experimental compact prompt file is empty: {path}"),
                StartupFailureClass::InstructionFile,
            ),
        ] {
            let mut error = startup_failure_fixture("configLoad", &detail);
            error["data"]["filePath"] = json!(path);
            error["data"]["arbitrary"] = json!({"token":token,"url":url,"sha256":digest});
            assert_eq!(classify_startup_failure(&error), expected);
            let output = json!({"appServerVersion":VERSION,"configRequirements":{"requirements":null},"error":error});
            let native = validate_startup_output(&output).unwrap_err();
            assert_eq!(native.kind, "unsupported");
            assert_eq!(
                native.message,
                match expected {
                    StartupFailureClass::ManagedPreferencesSync =>
                        "本机 Codex 受管偏好同步未通过，未启动会话。",
                    StartupFailureClass::AuthPolicy =>
                        "本机 Codex 认证策略检查未通过，未启动会话。",
                    StartupFailureClass::OwnedHome =>
                        "本机 Codex 独立数据目录检查未通过，未启动会话。",
                    StartupFailureClass::InstructionFile =>
                        "本机 Codex 启动指令文件检查未通过，未启动会话。",
                    _ => panic!("fixture must select a new static class"),
                }
            );
            let serialized = crate::protocol::error_reply("startup-fixture", 0, native).to_string();
            for canary in [
                path,
                token,
                url,
                digest,
                "CANARY_",
                "filePath",
                "sha256",
                "configLoad",
            ] {
                assert!(
                    !serialized.contains(canary),
                    "startup subclass leaked provider data"
                );
            }
            for (field, value) in [
                ("code", json!(null)),
                ("code", json!("-32600")),
                ("message", json!("CANARY_UNRECOGNIZED_PREFIX")),
                ("data", json!(null)),
            ] {
                let mut malformed = error.clone();
                malformed[field] = value;
                assert_eq!(
                    classify_startup_failure(&malformed),
                    StartupFailureClass::Other
                );
            }
            assert_eq!(
                classify_startup_failure(&startup_failure_fixture("cloudConfigBundle", &detail)),
                StartupFailureClass::CloudConfig
            );
            assert_eq!(
                classify_startup_failure(&startup_failure_fixture(
                    "CANARY_UNKNOWN_REASON",
                    &detail
                )),
                StartupFailureClass::Other
            );
        }
        // Similar text, arbitrary I/O, parsing, and runtime initialization do not
        // identify one of the pinned startup error wrappers.
        for detail in [
            "Failed to synchronize managed preferences: CANARY_EXTRA",
            "prefix Failed to synchronize managed preferences",
            "authentication requirements do not permit any usable login methods",
            "failed to read CODEX_HOME_SUFFIX CANARY_PRIVATE",
            "CODEX_HOME points to CANARY_PRIVATE, but an unknown problem occurred",
            "Could not find home directory: CANARY_EXTRA",
            "Failed to read model instructions file CANARY_PRIVATE",
            "prefix model instructions file is empty: CANARY_PRIVATE",
            "Permission denied (os error 13)",
            "TOML parse error: CANARY_PRIVATE",
            "Failed to load managed requirements",
            "failed to initialize installation_id: CANARY_PRIVATE",
        ] {
            assert_eq!(
                classify_startup_failure(&startup_failure_fixture("configLoad", detail)),
                StartupFailureClass::ConfigLoad
            );
        }
    }
    #[test]
    fn startup_output_preserves_error_shape_version_and_managed_requirement_guards() {
        let valid = json!({"appServerVersion":VERSION,"configRequirements":{"supportsIndependentSpeedModes":true,"requirements":null}});
        assert!(validate_startup_output(&valid).is_ok());
        let mut empty = valid.clone();
        empty["configRequirements"]["requirements"] = json!({});
        assert!(validate_startup_output(&empty).is_ok());
        for error in [
            json!(null),
            json!(false),
            json!(123),
            json!("SYNTHETIC_ERROR_VALUE"),
            json!([]),
            json!({}),
            startup_failure_fixture("configLoad", "synthetic"),
            startup_failure_fixture("cloudConfigBundle", "synthetic"),
        ] {
            let mut output = valid.clone();
            output["error"] = error;
            assert!(
                validate_startup_output(&output).is_err(),
                "every top-level error remains fatal"
            );
        }
        for requirements in [
            json!(false),
            json!([]),
            json!({"network":{}}),
            json!({"allowedLoginMethods":null}),
        ] {
            let mut output = valid.clone();
            output["configRequirements"]["requirements"] = requirements;
            assert!(validate_startup_output(&output).is_err());
        }
        for malformed in [
            json!(null),
            json!([]),
            json!({}),
            json!({"appServerVersion":"unsupported","configRequirements":{"requirements":null}}),
            json!({"appServerVersion":VERSION}),
            json!({"appServerVersion":VERSION,"configRequirements":{}}),
        ] {
            assert!(validate_startup_output(&malformed).is_err());
        }
    }
    fn fixture() -> (PathBuf, CodexRuntime) {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../.local/codex-unit")
            .join(uuid::Uuid::new_v4().to_string());
        let home = root.join("home");
        fs::create_dir_all(&home).unwrap();
        #[cfg(unix)]
        fs::set_permissions(&home, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(
            home.join("installation_id"),
            b"00000000-0000-4000-8000-000000000000",
        )
        .unwrap();
        #[cfg(unix)]
        fs::set_permissions(
            home.join("installation_id"),
            fs::Permissions::from_mode(0o644),
        )
        .unwrap();
        let exe = root.join("codex");
        fs::write(&exe, b"mock executable; must never run during detect").unwrap();
        #[cfg(unix)]
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).unwrap();
        let mut runtime = CodexRuntime::new(root.clone());
        runtime.policy = crate::codex_owned::PolicyGuard::unmanaged_fixture();
        runtime.fixture = Some((exe, home));
        (root, runtime)
    }
    #[test]
    fn setup_cannot_run_inference_and_verify_defaults_to_production() {
        let (root, runtime) = fixture();
        let mut saved = SavedCodex {
            profile: crate::codex_owned::PROFILE.into(),
            installation_id: INSTALLATION.into(),
            executable_path: runtime.executable(INSTALLATION).unwrap().display().to_string(),
            version: "unsupported-synthetic-version".into(),
            model: "gpt-fixture".into(),
            planner_effort: PLANNER_EFFORT.into(),
            binary_digest: "a".repeat(64),
            config_digest: "b".repeat(64),
            subject_digest: "c".repeat(64),
            instruction_sources: instruction_sources(),
        };
        assert!(runtime.verify(&saved).is_err());
        assert!(runtime.jobs.lock().unwrap().last().unwrap().purpose == JobPurpose::Production);
        assert!(runtime.verify_setup(&saved).is_err());
        assert!(runtime.jobs.lock().unwrap().last().unwrap().purpose == JobPurpose::Setup);
        saved.version = VERSION.into();
        let request: ModelRequest = serde_json::from_value(json!({
            "callId":"synthetic-call", "taskId":"synthetic-task",
            "accountKey":"synthetic-account", "chatId":"synthetic-chat",
            "policyId":"synthetic-policy", "policyVersion":1,
            "modelFingerprint":"synthetic-fingerprint", "messages":[],
            "tools":[], "maxOutputTokens":1, "timeoutMs":1
        })).unwrap();
        let error = runtime.run(&saved, &request, runtime.setup_job()).unwrap_err();
        assert_eq!(error.kind, unsupported().kind);
        assert_eq!(error.message, unsupported().message);
        assert_eq!(runtime.fence.spawn_count(), 0);
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn mandatory_policy_guard_blocks_bootstrap_inspect_verify_and_run_without_sdk() {
        let (root, mut runtime) = fixture();
        runtime.policy = crate::codex_owned::PolicyGuard::managed_fixture();
        *runtime.ready.lock().unwrap() = Some("synthetic-prior-ready".into());
        let saved = SavedCodex {
            profile: crate::codex_owned::PROFILE.into(),
            installation_id: INSTALLATION.into(),
            executable_path: runtime
                .executable(INSTALLATION)
                .unwrap()
                .display()
                .to_string(),
            version: VERSION.into(),
            model: "gpt-fixture".into(),
            planner_effort: PLANNER_EFFORT.into(),
            binary_digest: "a".repeat(64),
            config_digest: "b".repeat(64),
            subject_digest: "c".repeat(64),
            instruction_sources: instruction_sources(),
        };
        let request: ModelRequest = serde_json::from_value(json!({
            "callId":"synthetic-call", "taskId":"synthetic-task",
            "accountKey":"synthetic-account", "chatId":"synthetic-chat",
            "policyId":"synthetic-policy", "policyVersion":1,
            "modelFingerprint":"synthetic-fingerprint", "messages":[],
            "tools":[], "maxOutputTokens":1, "timeoutMs":1
        }))
        .unwrap();
        let expected = runtime.prepare_home().unwrap_err();
        for error in [
            runtime.inspect(INSTALLATION).unwrap_err(),
            runtime.verify(&saved).unwrap_err(),
            runtime
                .run(&saved, &request, Arc::new(AtomicBool::new(false)))
                .unwrap_err(),
        ] {
            assert_eq!(error.kind, "unsupported");
            assert_eq!(error.message, expected.message);
        }
        let runtime = Arc::new(runtime);
        let error = runtime.login_start(INSTALLATION, true).unwrap_err();
        assert_eq!(error.kind, "unsupported");
        assert_eq!(error.message, expected.message);
        assert_eq!(runtime.fence.spawn_count(), 0);
        assert!(runtime.ready.lock().unwrap().is_none());
        assert!(runtime.proofs.lock().unwrap().is_empty());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn mandatory_policy_guard_precedes_creation_of_an_uninitialized_owned_profile() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../.local/codex-policy-unit")
            .join(uuid::Uuid::new_v4().to_string());
        let mut runtime = CodexRuntime::new(root.clone());
        runtime.policy = crate::codex_owned::PolicyGuard::managed_fixture();
        assert_eq!(runtime.prepare_home().unwrap_err().kind, "unsupported");
        assert_eq!(
            runtime.inspect(INSTALLATION).unwrap_err().kind,
            "unsupported"
        );
        assert!(!root.exists());
        assert_eq!(runtime.fence.spawn_count(), 0);
    }
    #[test]
    fn detect_only_reads_known_executable_metadata() {
        let (root, r) = fixture();
        let (_, home) = r.fixture.as_ref().unwrap();
        fs::write(home.join(".env"), b"must not be read by detection").unwrap();
        fs::write(home.join("config.toml"), b"invalid and private").unwrap();
        assert_eq!(r.detect()["installations"].as_array().unwrap().len(), 1);
        assert!(!root.join("executed").exists());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn preflight_uses_only_builtin_instructions_and_owned_configuration() {
        let (root, r) = fixture();
        let (_, home) = r.fixture.as_ref().unwrap();
        let a = r.preflight(INSTALLATION).unwrap();
        fs::write(home.join("AGENTS.md"), b"Approved style.").unwrap();
        let b = r.preflight(INSTALLATION).unwrap();
        assert_eq!(a.config_digest, b.config_digest);
        assert_eq!(b.instruction_sources.len(), 1);
        fs::write(home.join("AGENTS.override.md"), b"Approved override.").unwrap();
        let c = r.preflight(INSTALLATION).unwrap();
        assert_eq!(b.config_digest, c.config_digest);
        assert_eq!(c.instruction_sources, instruction_sources());
        fs::remove_file(home.join("AGENTS.override.md")).unwrap();
        assert_eq!(
            r.preflight(INSTALLATION).unwrap().config_digest,
            b.config_digest
        );
        fs::write(
            home.join("config.toml"),
            b"[mcp_servers.private_server]\ncommand='do-not-run'\n",
        )
        .unwrap();
        let d = r.preflight(INSTALLATION).unwrap();
        assert_ne!(b.config_digest, d.config_digest);
        assert!(d.mcp_names.contains("private_server"));
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn owned_startup_instruction_files_are_nonempty_and_override_host_paths() {
        let (root, r) = fixture();
        let (_, home) = r.fixture.as_ref().unwrap();
        let unapproved = home.join("unapproved-instructions.md");
        fs::write(&unapproved, b"UNAPPROVED_SYNTHETIC_CONTEXT").unwrap();
        let body = format!(
            "model_instructions_file={}\ninstructions='UNAPPROVED_SYNTHETIC_CONTEXT'\n",
            toml::Value::String(unapproved.to_string_lossy().into_owned())
        );
        fs::write(home.join("config.toml"), body).unwrap();
        let before = r.preflight(INSTALLATION).unwrap();
        let scratch = Scratch::new(&root).unwrap();
        let (_, settings) = profile(&before, &scratch, Some("gpt-fixture")).unwrap();
        assert_eq!(settings["instructions"], "");
        assert_eq!(settings["developer_instructions"], "");
        for key in [
            "model_instructions_file",
            "experimental_compact_prompt_file",
        ] {
            let path = PathBuf::from(settings[key].as_str().unwrap());
            assert_eq!(path, scratch.path.join("instructions.md"));
            assert_ne!(path, unapproved);
            let contents = fs::read_to_string(path).unwrap();
            assert!(
                !contents.trim().is_empty(),
                "{key} must satisfy the pinned loader"
            );
            assert!(contents.contains("Vesivo"));
            assert!(!contents.contains("UNAPPROVED_SYNTHETIC_CONTEXT"));
        }
        scratch.close().unwrap();
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn environment_configuration_presence_and_aliases_are_refused_without_reading() {
        let (root, r) = fixture();
        let (_, home) = r.fixture.as_ref().unwrap();
        let path = home.join("environments.toml");
        fs::write(&path, b"UNREADABLE_SYNTHETIC_ENVIRONMENT_CONFIGURATION").unwrap();
        let error = r.preflight(INSTALLATION).err().unwrap();
        assert_eq!(error.kind, "unsupported");
        assert!(error.message.contains("环境连接配置"));
        fs::remove_file(&path).unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root.join("missing-synthetic-target"), &path).unwrap();
            assert!(r.preflight(INSTALLATION).is_err());
            fs::remove_file(&path).unwrap();
        }
        fs::create_dir(&path).unwrap();
        assert!(r.preflight(INSTALLATION).is_err());
        fs::remove_dir(&path).unwrap();
        assert!(r.preflight(INSTALLATION).is_ok());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn refuses_dotenv_managed_config_unknown_routes_and_unsafe_server_names() {
        let (root, r) = fixture();
        let (_, home) = r.fixture.as_ref().unwrap();
        for (file, body) in [
            (".env", "anything"),
            ("managed_config.toml", ""),
            (
                "config.toml",
                "chatgpt_base_url='https://untrusted.example'",
            ),
            ("config.toml", "[mcp_servers.'a.b']\ncommand='unused'"),
            ("config.toml", "unknown_configuration=true"),
        ] {
            fs::write(home.join(file), body).unwrap();
            assert!(r.preflight(INSTALLATION).is_err(), "accepted {file}");
            fs::remove_file(home.join(file)).unwrap();
        }
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn service_tier_is_accepted_without_override_and_bound_to_configuration() {
        let (root, r) = fixture();
        let (_, home) = r.fixture.as_ref().unwrap();
        let config_path = home.join("config.toml");
        let body = b"service_tier='priority'\n";
        fs::write(&config_path, body).unwrap();
        let a = r.preflight(INSTALLATION).unwrap();
        let scratch = Scratch::new(&root).unwrap();
        let (_, overrides) = profile(&a, &scratch, None).unwrap();
        assert!(overrides.get("service_tier").is_none());
        assert_eq!(fs::read(&config_path).unwrap(), body);
        fs::write(&config_path, b"service_tier='flex'\n").unwrap();
        let b = r.preflight(INSTALLATION).unwrap();
        assert_ne!(a.config_digest, b.config_digest);
        scratch.close().unwrap();
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn service_tier_keeps_type_unknown_and_forced_login_restrictions() {
        for body in [
            "service_tier=1",
            "service_tier={command='do-not-run'}",
            "service_tier=['priority']",
            "service_tier='priority'\nunknown_configuration=true",
            "service_tier='priority'\nforced_login_method='api'",
            "service_tier='priority'\nforced_chatgpt_workspace_id='fixture'",
        ] {
            assert!(read_configuration(body.as_bytes(), &mut BTreeSet::new()).is_err());
        }
        // The pinned schema accepts a string; the SDK owns tier interpretation.
        assert!(
            read_configuration(b"service_tier='future-service-tier'", &mut BTreeSet::new()).is_ok()
        );
    }
    #[test]
    fn known_configuration_tables_stay_inactive_and_bound_to_digest() {
        let (root, r) = fixture();
        let (_, home) = r.fixture.as_ref().unwrap();
        let config_path = home.join("config.toml");
        let baseline = r.preflight(INSTALLATION).unwrap();
        let scratch = Scratch::new(&root).unwrap();
        for body in [
            "[model_providers.unused_fixture]\nname='Unused fixture'\nbase_url='https://unused.invalid/v1'\nwire_api='responses'\n",
            "[marketplaces.unused_fixture]\nsource_type='git'\nsource='https://unused.invalid/repo'\nauto_update=true\n",
            "[desktop]\nappearance='fixture'\n",
        ] {
            fs::write(&config_path, body).unwrap();
            let preflight = r.preflight(INSTALLATION).unwrap();
            assert_ne!(baseline.config_digest, preflight.config_digest);
            let (_, overrides) = profile(&preflight, &scratch, None).unwrap();
            assert_eq!(overrides["model_provider"], "openai");
            for feature in ["plugins", "plugin_discovery_prefetch", "remote_plugin"] {
                assert_eq!(overrides[format!("features.{feature}")], false);
            }
            assert_eq!(fs::read_to_string(&config_path).unwrap(), body);
        }
        scratch.close().unwrap();
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn known_configuration_tables_preserve_rejections_and_static_diagnostics() {
        for body in [
            "model_providers=1",
            "marketplaces='fixture-private-value'",
            "desktop=[]",
            "[unknown_fixture_table]\nprivate='fixture-private-value'",
            "[model_providers.openai]\nbase_url='https://unused.invalid'",
            "[model_providers.openai]",
            "model_provider='unused_fixture'\n[model_providers.unused_fixture]\nname='Unused'",
            "forced_login_method='api'\n[desktop]",
            "forced_chatgpt_workspace_id='fixture-private-value'\n[desktop]",
            "[[[invalid fixture-private-value",
        ] {
            let error = read_configuration(body.as_bytes(), &mut BTreeSet::new()).unwrap_err();
            assert_eq!(error.kind, "unsupported");
            assert_eq!(error.message, unsupported_configuration().message);
            assert!(!error.message.contains("fixture-private-value"));
        }
    }
    #[test]
    fn fixture_parent_configuration_is_never_discovered_or_read() {
        let (root, mut r) = fixture();
        let child = root.join("isolated-root");
        let home = child.join("home");
        fs::create_dir_all(&home).unwrap();
        #[cfg(unix)]
        fs::set_permissions(&home, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(
            home.join("installation_id"),
            b"00000000-0000-4000-8000-000000000000",
        )
        .unwrap();
        #[cfg(unix)]
        fs::set_permissions(
            home.join("installation_id"),
            fs::Permissions::from_mode(0o644),
        )
        .unwrap();
        let exe = r.fixture.as_ref().unwrap().0.clone();
        fs::create_dir(root.join(".codex")).unwrap();
        fs::write(
            root.join(".codex/config.toml"),
            b"[[[invalid synthetic parent trap",
        )
        .unwrap();
        r.root = child;
        r.fixture = Some((exe, home));
        assert!(r.preflight(INSTALLATION).is_ok());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn independent_profile_paths_and_clear_preserve_neighbor_configuration() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../.local/codex-owned-path-unit")
            .join(uuid::Uuid::new_v4().to_string());
        let data = root.join("data");
        fs::create_dir_all(&data).unwrap();
        let neighbor = root.join("synthetic-host-config");
        fs::write(&neighbor, b"SYNTHETIC_NEIGHBOR_CONFIGURATION").unwrap();
        let mut runtime = CodexRuntime::new(fs::canonicalize(&data).unwrap());
        runtime.policy = crate::codex_owned::PolicyGuard::unmanaged_fixture();
        let home = runtime.prepare_home().unwrap();
        assert_eq!(
            home,
            fs::canonicalize(&data)
                .unwrap()
                .join("external/v1/codex/codex-home")
        );
        fs::write(home.join("auth.json"), b"SYNTHETIC_INDEPENDENT_AUTH").unwrap();
        runtime.clear_owned_profile().unwrap();
        assert!(!data.join("external/v1/codex").exists());
        assert_eq!(
            fs::read(neighbor).unwrap(),
            b"SYNTHETIC_NEIGHBOR_CONFIGURATION"
        );
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn independent_credential_storage_refuses_keyring_or_auto_fallback() {
        assert!(
            read_configuration(b"cli_auth_credentials_store='ephemeral'", &mut BTreeSet::new()).is_ok()
        );
        for value in ["auto", "keyring", "file"] {
            assert!(
                read_configuration(
                    format!("cli_auth_credentials_store='{value}'").as_bytes(),
                    &mut BTreeSet::new()
                )
                .is_err()
            );
        }
    }
    #[test]
    fn independent_preflight_refuses_aliased_config_and_oversized_auth_without_body_reads() {
        let (root, runtime) = fixture();
        let home = runtime.fixture.as_ref().unwrap().1.clone();
        let outside = root.join("synthetic-host-config");
        fs::write(&outside, b"service_tier='synthetic'\n").unwrap();
        fs::hard_link(&outside, home.join("config.toml")).unwrap();
        assert!(runtime.preflight(INSTALLATION).is_err());
        fs::remove_file(home.join("config.toml")).unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&outside, home.join("config.toml")).unwrap();
            assert!(runtime.preflight(INSTALLATION).is_err());
            fs::remove_file(home.join("config.toml")).unwrap();
        }
        let auth = home.join("auth.json");
        let file = fs::File::create(&auth).unwrap();
        file.set_len((MAX_BYTES + 1) as u64).unwrap();
        #[cfg(unix)]
        fs::set_permissions(&auth, fs::Permissions::from_mode(0o600)).unwrap();
        assert!(runtime.preflight(INSTALLATION).is_err());
        fs::remove_file(&auth).unwrap();
        assert!(runtime.preflight(INSTALLATION).is_ok());
        fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(test)]
#[path = "codex_tests.rs"]
mod process_tests;
