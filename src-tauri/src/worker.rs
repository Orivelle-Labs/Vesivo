use crate::protocol::{NativeError, NativeResult, ProductRequest};
use crate::{
    agent_model::ModelRequest,
    model::{CredentialRequest, ModelStore},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
#[cfg(unix)]
use std::os::unix::{fs::PermissionsExt, process::CommandExt};
use std::{
    collections::HashMap,
    fs,
    io::{BufRead, BufReader, Read, Write},
    path::{Component, Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

const MAX_LINE: usize = 8 * 1024 * 1024;
const MANIFEST: &str = include_str!("../resources/manifest.json");
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Manifest {
    schema_version: u32,
    #[serde(default)]
    phase: Option<u32>,
    node_version: String,
    cli_version: String,
    files: Vec<Asset>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Asset {
    path: String,
    sha256: String,
    #[serde(default)]
    executable: bool,
}
pub struct Assets {
    pub node: PathBuf,
    pub cli: PathBuf,
    pub worker: PathBuf,
}

fn resource_failure() -> NativeError {
    NativeError::new(
        "storage",
        "连接组件校验未通过，已停止运行。请重新构建或恢复 Vesivo 安装包。",
    )
}
fn manifest_phase(version: u32, phase: Option<u32>) -> NativeResult<bool> {
    match (version, phase) {
        (1, None) => Ok(false),
        (2, Some(3)) => Ok(true),
        _ => Err(resource_failure()),
    }
}
fn inventory(
    root: &Path,
    relative: &Path,
    files: &mut std::collections::HashSet<String>,
) -> NativeResult<()> {
    for entry in fs::read_dir(root.join(relative)).map_err(|_| resource_failure())? {
        let entry = entry.map_err(|_| resource_failure())?;
        let path = relative.join(entry.file_name());
        let kind = entry.file_type().map_err(|_| resource_failure())?;
        if kind.is_dir() {
            inventory(root, &path, files)?;
        } else if kind.is_file() {
            let key = path
                .to_str()
                .ok_or_else(resource_failure)?
                .replace('\\', "/");
            if !files.insert(key) {
                return Err(resource_failure());
            }
        } else {
            return Err(resource_failure());
        }
    }
    Ok(())
}
fn verify_inventory(root: &Path, expected: &std::collections::HashSet<String>) -> NativeResult<()> {
    let mut actual = std::collections::HashSet::new();
    inventory(root, Path::new(""), &mut actual)?;
    actual.remove("manifest.json");
    if &actual != expected {
        return Err(resource_failure());
    }
    Ok(())
}
pub fn verify_assets(root: &Path) -> NativeResult<Assets> {
    verify_assets_with_manifest(root, MANIFEST)
}
fn verify_assets_with_manifest(root: &Path, manifest: &str) -> NativeResult<Assets> {
    if fs::symlink_metadata(root)
        .map_err(|_| resource_failure())?
        .file_type()
        .is_symlink()
    {
        return Err(resource_failure());
    }
    let m: Manifest = serde_json::from_str(manifest).map_err(|_| resource_failure())?;
    let phase_three = manifest_phase(m.schema_version, m.phase)?;
    if m.node_version != "v24.18.0" || m.cli_version != "1.0.100" || m.files.is_empty() {
        return Err(resource_failure());
    }
    let mut seen = std::collections::HashSet::new();
    for a in m.files {
        let relative = Path::new(&a.path);
        if relative.is_absolute()
            || relative
                .components()
                .any(|p| !matches!(p, Component::Normal(_)))
            || a.sha256.len() != 64
            || !a.sha256.bytes().all(|b| b.is_ascii_hexdigit())
            || !seen.insert(a.path.clone())
        {
            return Err(resource_failure());
        }
        let mut file_path = root.to_path_buf();
        for part in relative.components() {
            file_path.push(part.as_os_str());
            if fs::symlink_metadata(&file_path)
                .map_err(|_| resource_failure())?
                .file_type()
                .is_symlink()
            {
                return Err(resource_failure());
            }
        }
        let metadata = fs::metadata(&file_path).map_err(|_| resource_failure())?;
        if !metadata.is_file() {
            return Err(resource_failure());
        }
        #[cfg(unix)]
        if a.executable && metadata.permissions().mode() & 0o111 == 0 {
            return Err(resource_failure());
        }
        let mut f = fs::File::open(&file_path).map_err(|_| resource_failure())?;
        let mut hash = Sha256::new();
        let mut chunk = [0u8; 65536];
        loop {
            let n = f.read(&mut chunk).map_err(|_| resource_failure())?;
            if n == 0 {
                break;
            }
            hash.update(&chunk[..n]);
        }
        if format!("{:x}", hash.finalize()) != a.sha256 {
            return Err(resource_failure());
        }
        if a.path == "cli/lark-cli" || a.path == "runtime/node" {
            let lock_text = if a.path == "cli/lark-cli" {
                include_str!("../../config/cli-lock.json")
            } else {
                include_str!("../resources/worker/config/runtime-lock.json")
            };
            let lock: Value = serde_json::from_str(lock_text).map_err(|_| resource_failure())?;
            if lock["binary"]["sha256"].as_str() != Some(a.sha256.as_str()) {
                return Err(resource_failure());
            }
        }
    }
    for required in [
        "runtime/node",
        "cli/lark-cli",
        "worker/src/client/worker.mjs",
        "worker/package.json",
    ] {
        if !seen.contains(required) {
            return Err(resource_failure());
        }
    }
    if phase_three {
        for required in [
            "worker/src/messages/send-service.js",
            "worker/src/agent/runtime.mjs",
            "worker/src/agent/database.mjs",
            "worker/src/agent/schema.mjs",
            "worker/src/client/native-model.mjs",
            "worker/src/client/agent-tools.mjs",
            "worker/src/cli/agent-adapter.mjs",
            "worker/config/phase3-assets.json",
        ] {
            if !seen.contains(required) {
                return Err(resource_failure());
            }
        }
    }
    verify_inventory(root, &seen)?;
    Ok(Assets {
        node: root.join("runtime/node"),
        cli: root.join("cli/lark-cli"),
        worker: root.join("worker/src/client/worker.mjs"),
    })
}

pub struct Worker {
    child: Mutex<Option<Child>>,
    stdin: Mutex<Option<ChildStdin>>,
    pending: Mutex<HashMap<String, mpsc::Sender<Value>>>,
    pub revision: AtomicU64,
    stopped: AtomicBool,
    credential_context: Mutex<(Option<String>, bool, u64)>,
    model_context: Mutex<Value>,
    model_metadata: Mutex<Value>,
    model_jobs: AtomicUsize,
    model: Arc<ModelStore>,
}
impl Worker {
    pub fn start(
        assets: Assets,
        data_dir: &Path,
        credential_store: Arc<ModelStore>,
        on_snapshot: Arc<dyn Fn(Value) + Send + Sync>,
    ) -> NativeResult<Arc<Self>> {
        let mut cmd = Command::new(&assets.node);
        cmd.args(["--no-warnings"])
            .arg(&assets.worker)
            .current_dir(data_dir)
            .env_clear();
        for k in [
            "HOME",
            "TMPDIR",
            "LANG",
            "LC_ALL",
            "HTTPS_PROXY",
            "HTTP_PROXY",
            "ALL_PROXY",
            "NO_PROXY",
            "https_proxy",
            "http_proxy",
            "all_proxy",
            "no_proxy",
        ] {
            if let Some(v) = std::env::var_os(k) {
                cmd.env(k, v);
            }
        }
        cmd.env("PATH", "/usr/bin:/bin")
            .env("VESIVO_DATA_DIR", data_dir)
            .env("VESIVO_CLI_PATH", &assets.cli)
            .env("NO_COLOR", "1");
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(unix)]
        unsafe {
            cmd.pre_exec(|| {
                if libc::setpgid(0, 0) == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let mut child = cmd
            .spawn()
            .map_err(|_| NativeError::new("process", "无法启动随包运行组件。"))?;
        let input = child
            .stdin
            .take()
            .ok_or_else(|| NativeError::new("process", "运行组件通道不可用。"))?;
        let output = child
            .stdout
            .take()
            .ok_or_else(|| NativeError::new("process", "运行组件通道不可用。"))?;
        let errors = child.stderr.take();
        let worker = Arc::new(Self {
            child: Mutex::new(Some(child)),
            stdin: Mutex::new(Some(input)),
            pending: Mutex::new(HashMap::new()),
            revision: AtomicU64::new(0),
            stopped: AtomicBool::new(false),
            credential_context: Mutex::new((None, false, 0)),
            model_context: Mutex::new(Value::Null),
            model_metadata: Mutex::new(Value::Null),
            model_jobs: AtomicUsize::new(0),
            model: credential_store.clone(),
        });
        let (credentials_tx, credentials_rx) = mpsc::sync_channel::<Value>(8);
        let credential_worker = Arc::downgrade(&worker);
        thread::spawn(move || {
            while let Ok(value) = credentials_rx.recv() {
                let Some(worker) = credential_worker.upgrade() else {
                    break;
                };
                let id = value["requestId"].as_str().unwrap_or("invalid").to_owned();
                let request = serde_json::from_value::<CredentialRequest>(value);
                let result = match request {
                    Ok(p) => {
                        let attempt = p.attempt_id.clone();
                        credential_store.credential(p, || {
                            let c = worker
                                .credential_context
                                .lock()
                                .unwrap_or_else(|e| e.into_inner());
                            c.1 && c.0.as_deref() == Some(attempt.as_str())
                                && !worker.stopped.load(Ordering::SeqCst)
                        })
                    }
                    Err(_) => Err(NativeError::new("validation", "内部凭据请求格式无效。")),
                };
                let response = match result {
                    Ok(Some(v)) => {
                        json!({"nativeCredentialReply":{"requestId":id,"ok":true,"value":v}})
                    }
                    Ok(None) => json!({"nativeCredentialReply":{"requestId":id,"ok":true}}),
                    Err(e) => {
                        json!({"nativeCredentialReply":{"requestId":id,"ok":false,"error":{"kind":e.kind,"message":e.message}}})
                    }
                };
                let mut bytes =
                    zeroize::Zeroizing::new(serde_json::to_vec(&response).unwrap_or_default());
                bytes.push(b'\n');
                if let Some(stdin) = worker
                    .stdin
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .as_mut()
                {
                    let _ = stdin.write_all(&bytes);
                }
            }
        });
        if let Some(mut errors) = errors {
            thread::spawn(move || {
                let mut chunk = [0u8; 8192];
                while let Ok(n) = errors.read(&mut chunk) {
                    if n == 0 {
                        break;
                    }
                }
            });
        }
        let weak = Arc::downgrade(&worker);
        thread::spawn(move || {
            let mut reader = BufReader::new(output);
            loop {
                let mut line = Vec::new();
                let read = reader
                    .by_ref()
                    .take((MAX_LINE + 1) as u64)
                    .read_until(b'\n', &mut line);
                if !matches!(read,Ok(n)if n>0) || line.len() > MAX_LINE {
                    break;
                }
                let Ok(value) = serde_json::from_slice::<Value>(&line) else {
                    break;
                };
                let Some(worker) = weak.upgrade() else {
                    break;
                };
                if value.get("event").and_then(Value::as_str) == Some("state") {
                    if let Some(snapshot) = value.get("snapshot") {
                        worker.update_credential_context(snapshot);
                        if let Some(revision) = snapshot["revision"].as_u64() {
                            worker.revision.fetch_max(revision, Ordering::SeqCst);
                        }
                        on_snapshot(snapshot.clone());
                    }
                } else if value.get("event").and_then(Value::as_str) == Some("model") {
                    worker.begin_model(value);
                } else if value.get("event").and_then(Value::as_str) == Some("model_cancel") {
                    if let Some(id) = value["callId"].as_str() {
                        worker.model.cancel_call(id);
                    }
                } else if value.get("event").and_then(Value::as_str) == Some("credential") {
                    if credentials_tx.try_send(value).is_err() {
                        break;
                    }
                } else if let Some(id) = value["requestId"].as_str() {
                    if let Some(data) = value.get("data") {
                        worker.update_credential_context(data);
                        if let Some(snapshot) = data.get("snapshot") {
                            worker.update_credential_context(snapshot);
                        }
                    }
                    if let Some(revision) = value["revision"].as_u64() {
                        worker.revision.fetch_max(revision, Ordering::SeqCst);
                    }
                    if let Some(tx) = worker
                        .pending
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .remove(id)
                    {
                        let _ = tx.send(value);
                    }
                }
            }
            if let Some(worker) = weak.upgrade() {
                worker.stopped.store(true, Ordering::SeqCst);
                worker.model.cancel_all();
                worker
                    .pending
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .clear();
            }
        });
        Ok(worker)
    }
    fn update_credential_context(&self, snapshot: &Value) {
        if snapshot["schemaVersion"] == 1 && snapshot["phase"] == 2
            || snapshot["schemaVersion"] == 2 && snapshot["phase"] == 3
        {
            let attempt = snapshot["connection"]["attemptId"]
                .as_str()
                .map(str::to_owned);
            let accepted = snapshot["connection"]["sharedStorageAccepted"]
                .as_bool()
                .unwrap_or(false);
            let revision = snapshot["revision"].as_u64().unwrap_or(0);
            let mut context = self
                .credential_context
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if revision >= context.2 {
                *context = (attempt, accepted, revision);
            }
        }
        if snapshot["schemaVersion"] == 2 && snapshot["phase"] == 3 {
            let mut context = self.model_context.lock().unwrap_or_else(|e| e.into_inner());
            if snapshot["revision"].as_u64().unwrap_or(0)
                >= context["revision"].as_u64().unwrap_or(0)
            {
                *context = snapshot.clone();
                if snapshot["runtime"]["paused"] != false
                    || snapshot["runtime"]["sleeping"] != false
                    || snapshot["agent"]["enabled"] != true
                    || snapshot["connection"]["identityState"] != "verified"
                {
                    self.model.cancel_all();
                }
            }
        }
    }
    fn model_allowed(&self, r: &ModelRequest) -> bool {
        if self.stopped.load(Ordering::SeqCst) {
            return false;
        }
        let s = self.model_context.lock().unwrap_or_else(|e| e.into_inner());
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        s["runtime"]["paused"] == false
            && s["runtime"]["sleeping"] == false
            && s["connection"]["identityState"] == "verified"
            && s["agent"]["enabled"] == true
            && s["agent"]["modelFingerprint"].as_str() == Some(r.model_fingerprint.as_str())
            && s["agent"]["policies"].as_array().is_some_and(|p| {
                p.iter().any(|p| {
                    p["policyId"] == r.policy_id
                        && p["version"] == r.policy_version
                        && p["accountKey"] == r.account_key
                        && p["chatId"] == r.chat_id
                        && p["enabled"] == true
                        && p["revoked"] == false
                        && p["takenOver"] == false
                        && p["modelConsent"] == true
                        && p["modelFingerprint"] == r.model_fingerprint
                        && p["expiresAtMs"].as_u64().is_some_and(|x| x > now)
                })
            })
            && s["agent"]["tasks"].as_array().is_some_and(|t| {
                t.iter().any(|t| {
                    t["taskId"] == r.task_id
                        && t["accountKey"] == r.account_key
                        && t["chatId"] == r.chat_id
                        && t["status"] == "running"
                })
            })
            && s["chats"].as_array().is_some_and(|c| {
                c.iter().any(|c| {
                    c["chatId"] == r.chat_id
                        && c["selected"] == true
                        && c["paused"] == false
                        && c["takenOver"] != true
                        && c["selectable"] == true
                        && c["decision"] == "allowed"
                        && (c["expiresAtMs"].is_null()
                            || c["expiresAtMs"].as_u64().is_some_and(|x| x > now))
                })
            })
    }
    fn model_reply(&self, call_id: &str, result: NativeResult<Value>) {
        let reply = match result {
            Ok(v) => v,
            Err(e) => {
                json!({"callId":call_id,"ok":false,"error":{"kind":e.kind,"message":e.message}})
            }
        };
        let mut bytes = zeroize::Zeroizing::new(
            serde_json::to_vec(&json!({"nativeModelReply":reply})).unwrap_or_default(),
        );
        bytes.push(b'\n');
        if let Some(stdin) = self
            .stdin
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_mut()
        {
            let _ = stdin.write_all(&bytes);
        }
    }
    fn begin_model(self: &Arc<Self>, value: Value) {
        let id = value["request"]["callId"]
            .as_str()
            .unwrap_or("invalid")
            .to_owned();
        let request =
            serde_json::from_value::<ModelRequest>(value["request"].clone()).and_then(|r| {
                if value.as_object().is_some_and(|v| v.len() == 2) {
                    Ok(r)
                } else {
                    Err(serde::de::Error::custom("invalid model event"))
                }
            });
        let request = match request {
            Ok(r) => r,
            Err(_) => {
                self.model_reply(
                    &id,
                    Err(NativeError::new("validation", "内部模型请求格式无效。")),
                );
                return;
            }
        };
        if self.model_jobs.fetch_add(1, Ordering::SeqCst) >= 2 {
            self.model_jobs.fetch_sub(1, Ordering::SeqCst);
            self.model_reply(
                &id,
                Err(NativeError::new("conflict", "已有模型请求正在执行。")),
            );
            return;
        }
        let generation = self.model.inference_generation();
        let worker = Arc::downgrade(self);
        thread::spawn(move || {
            let Some(worker) = worker.upgrade() else {
                return;
            };
            let mut result = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(runtime) => runtime.block_on(worker.model.infer(request.clone(), || {
                    worker.model.inference_generation() == generation
                        && worker.model_allowed(&request)
                })),
                Err(_) => Err(NativeError::new("process", "本机模型执行器不可用。")),
            };
            // This thread is independent of the JSONL reader. Publish readiness
            // loss before delivering any result, and compare with the last value
            // actually injected into Node so an old call cannot republish a newer
            // configuration and cancel its newly started work.
            if let Err(error) = worker.sync_model_metadata() {
                result = Err(error);
            }
            worker.model_jobs.fetch_sub(1, Ordering::SeqCst);
            worker.model_reply(&id, result);
        });
    }
    pub fn call(&self, request: ProductRequest) -> NativeResult<Value> {
        if self.stopped.load(Ordering::SeqCst) {
            return Err(NativeError::new(
                "process",
                "本机运行组件已停止，请退出后重新打开 Vesivo。",
            ));
        }
        let id = request.request_id.clone();
        let (tx, rx) = mpsc::channel();
        {
            let mut pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
            if pending.contains_key(&id) {
                return Err(NativeError::new(
                    "conflict",
                    "这项操作正在进行，请等待当前结果。",
                ));
            }
            pending.insert(id.clone(), tx);
        }
        let mut bytes = serde_json::to_vec(&request)
            .map_err(|_| NativeError::new("validation", "无法编码请求。"))?;
        bytes.push(b'\n');
        let write = self
            .stdin
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_mut()
            .ok_or_else(|| NativeError::new("process", "运行组件已关闭。"))?
            .write_all(&bytes);
        if write.is_err() {
            self.pending
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&id);
            return Err(NativeError::new("process", "无法向本机运行组件提交操作。"));
        }
        let result = rx.recv_timeout(Duration::from_secs(125)).map_err(|_| {
            NativeError::new(
                "unknown",
                "本机操作结果尚未确认。请刷新状态，不要重复提交。",
            )
        });
        if result.is_err() {
            self.pending
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&id);
        }
        result
    }
    pub fn internal(
        &self,
        method: &str,
        params: Value,
        expected_revision: Option<u64>,
    ) -> NativeResult<Value> {
        self.call(ProductRequest {
            request_id: format!("native-{}", uuid::Uuid::new_v4()),
            method: method.to_owned(),
            params,
            expected_revision,
        })
    }
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        self.model.cancel_all();
        let _ = self.model.codex.clear_contexts();
        if let Some(mut child) = self.child.lock().unwrap_or_else(|e| e.into_inner()).take() {
            self.stopped.store(true, Ordering::SeqCst);
            self.pending
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clear();
            // Do not wait for the stdin writer or a full pipe. The worker's SIGTERM
            // handler runs the same shutdown service; all owned CLI children receive
            // the signal even when the worker's event loop is unresponsive.
            #[cfg(unix)]
            unsafe {
                libc::kill(-(child.id() as i32), libc::SIGTERM);
            }
            let until = Instant::now() + Duration::from_millis(1200);
            while Instant::now() < until {
                if matches!(child.try_wait(), Ok(Some(_))) {
                    break;
                }
                thread::sleep(Duration::from_millis(25));
            }
            // Reap the whole process group even if the worker exited first with a CLI still alive.
            thread::sleep(Duration::from_millis(150));
            #[cfg(unix)]
            unsafe {
                libc::kill(-(child.id() as i32), libc::SIGKILL);
            }
            let _ = child.kill();
            let _ = child.wait();
            if let Ok(mut stdin) = self.stdin.try_lock() {
                stdin.take();
            }
            self.stopped.store(true, Ordering::SeqCst);
        }
    }
    pub fn sync_model_metadata(&self) -> NativeResult<()> {
        let mut injected = self
            .model_metadata
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let metadata = match self.model.internal_metadata() {
            Ok(metadata) => metadata,
            Err(error) => {
                if !injected.is_null() {
                    let reply =
                        self.internal("native.modelChanged", json!({"model":null}), None)?;
                    if reply["ok"] == true {
                        *injected = Value::Null;
                    }
                }
                return Err(error);
            }
        };
        if *injected == metadata {
            return Ok(());
        }
        let reply = self.internal("native.modelChanged", json!({"model":metadata}), None)?;
        if reply["ok"] != true {
            return Err(NativeError::new(
                "process",
                "原生模型状态同步尚未完成，代理活动已停止。",
            ));
        }
        *injected = metadata;
        Ok(())
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resource_manifest_rejects_traversal_and_unlocked_layout() {
        let root = Path::new(".");
        for manifest in [
            r#"{"schemaVersion":1,"nodeVersion":"v24.18.0","cliVersion":"1.0.100","files":[{"path":"../escape","sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}]}"#,
            r#"{"schemaVersion":1,"nodeVersion":"v25","cliVersion":"1.0.100","files":[]}"#,
        ] {
            assert!(verify_assets_with_manifest(root, manifest).is_err());
        }
    }
    #[test]
    fn phase_three_resource_manifest_requires_reviewed_agent_modules() {
        assert_eq!(manifest_phase(1, None).unwrap(), false);
        assert_eq!(manifest_phase(2, Some(3)).unwrap(), true);
        for (version, phase) in [(1, Some(3)), (2, None), (2, Some(2)), (3, Some(3))] {
            assert!(manifest_phase(version, phase).is_err());
        }
        let mut m: Value = serde_json::from_str(MANIFEST).unwrap();
        m["schemaVersion"] = json!(2);
        m["phase"] = json!(3);
        m["files"]
            .as_array_mut()
            .unwrap()
            .retain(|f| f["path"] != "worker/src/messages/send-service.js");
        assert!(
            verify_assets_with_manifest(
                &Path::new(env!("CARGO_MANIFEST_DIR")).join("resources"),
                &m.to_string()
            )
            .is_err()
        );
        m["unreviewed"] = json!(true);
        assert!(serde_json::from_value::<Manifest>(m).is_err());
    }
    #[test]
    fn resource_inventory_rejects_unlisted_files_and_symlinks() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../.local/native-assets-unit")
            .join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(dir.join("worker")).unwrap();
        fs::write(dir.join("manifest.json"), "{}").unwrap();
        fs::write(dir.join("worker/allowed.mjs"), "export{}").unwrap();
        let expected = std::collections::HashSet::from(["worker/allowed.mjs".to_owned()]);
        assert!(verify_inventory(&dir, &expected).is_ok());
        fs::write(dir.join("worker/extra.mjs"), "export{}").unwrap();
        assert!(verify_inventory(&dir, &expected).is_err());
        fs::remove_file(dir.join("worker/extra.mjs")).unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.join("worker/allowed.mjs"), dir.join("worker/link.mjs"))
                .unwrap();
            assert!(verify_inventory(&dir, &expected).is_err());
        }
        fs::remove_dir_all(dir).unwrap();
    }
    fn model_fixture_request() -> ModelRequest {
        serde_json::from_value(json!({"callId":"model-fixture","taskId":"task-1","accountKey":"a".repeat(64),"chatId":"oc_fixture","policyId":"policy-1","policyVersion":1,"modelFingerprint":"b".repeat(64),"messages":[{"role":"user","content":"Read selected document"}],"tools":[{"name":"documents_search","description":"Search selected documents","parameters":{"type":"object","properties":{}}}],"maxOutputTokens":64,"timeoutMs":5000})).unwrap()
    }
    fn model_fixture_snapshot(r: &ModelRequest) -> Value {
        json!({"schemaVersion":2,"phase":3,"revision":1,"runtime":{"paused":false,"sleeping":false},"connection":{"identityState":"verified","sharedStorageAccepted":true},"chats":[{"chatId":r.chat_id,"selected":true,"paused":false,"selectable":true,"decision":"allowed","expiresAtMs":null}],"agent":{"enabled":true,"modelFingerprint":r.model_fingerprint,"policies":[{"policyId":r.policy_id,"version":r.policy_version,"accountKey":r.account_key,"chatId":r.chat_id,"enabled":true,"revoked":false,"takenOver":false,"modelConsent":true,"modelFingerprint":r.model_fingerprint,"expiresAtMs":std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64+60000}],"tasks":[{"taskId":r.task_id,"accountKey":r.account_key,"chatId":r.chat_id,"status":"running"}]}})
    }
    #[test]
    fn native_model_context_rejects_stale_policy_account_task_and_conversation_state() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../.local/native-context-unit")
            .join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(&dir).unwrap();
        // Empty metadata only: this check never accesses SystemVault / Keychain.
        let model = Arc::new(ModelStore::open(&dir).unwrap());
        let r = model_fixture_request();
        let snapshot = model_fixture_snapshot(&r);
        let w = Worker {
            child: Mutex::new(None),
            stdin: Mutex::new(None),
            pending: Mutex::new(HashMap::new()),
            revision: AtomicU64::new(0),
            stopped: AtomicBool::new(false),
            credential_context: Mutex::new((None, false, 0)),
            model_context: Mutex::new(Value::Null),
            model_metadata: Mutex::new(Value::Null),
            model_jobs: AtomicUsize::new(0),
            model,
        };
        w.update_credential_context(&snapshot);
        assert!(w.model_allowed(&r));
        for (path, v) in [
            ("/runtime/paused", json!(true)),
            ("/runtime/sleeping", json!(true)),
            ("/connection/identityState", json!("unverified")),
            ("/agent/enabled", json!(false)),
            ("/agent/modelFingerprint", json!("c".repeat(64))),
            ("/agent/policies/0/version", json!(2)),
            ("/agent/policies/0/accountKey", json!("c".repeat(64))),
            ("/agent/policies/0/takenOver", json!(true)),
            ("/agent/policies/0/expiresAtMs", json!(1)),
            ("/agent/tasks/0/status", json!("cancelled")),
            ("/chats/0/selected", json!(false)),
            ("/chats/0/decision", json!("revoked")),
            ("/chats/0/expiresAtMs", json!(1)),
        ] {
            let mut s = snapshot.clone();
            *s.pointer_mut(path).unwrap() = v;
            *w.model_context.lock().unwrap() = s;
            assert!(!w.model_allowed(&r), "context accepted {path}");
        }
        *w.model_context.lock().unwrap() = snapshot.clone();
        let mut older = snapshot.clone();
        older["revision"] = json!(0);
        older["agent"]["enabled"] = json!(false);
        w.update_credential_context(&older);
        assert!(w.model_allowed(&r));
        drop(w);
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn actual_private_model_bridge_keeps_worker_requests_responsive() {
        use crate::{model::Vault, protocol::ModelSave};
        use std::net::TcpListener;
        #[derive(Default)]
        struct MemoryVault(Mutex<HashMap<String, Vec<u8>>>);
        impl Vault for MemoryVault {
            fn set(&self, a: &str, k: &[u8]) -> NativeResult<()> {
                self.0.lock().unwrap().insert(a.into(), k.to_vec());
                Ok(())
            }
            fn get(&self, a: &str) -> NativeResult<Vec<u8>> {
                Ok(self.0.lock().unwrap().get(a).unwrap().clone())
            }
            fn delete(&self, a: &str) -> NativeResult<()> {
                self.0.lock().unwrap().remove(a);
                Ok(())
            }
        }
        let assets =
            verify_assets(&Path::new(env!("CARGO_MANIFEST_DIR")).join("resources")).unwrap();
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../.local/native-bridge-unit")
            .join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(&dir).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}/v1", listener.local_addr().unwrap());
        let (seen_tx, seen_rx) = mpsc::channel();
        let server = thread::spawn(move || {
            let (mut c, _) = listener.accept().unwrap();
            c.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
            let mut data = Vec::new();
            let mut chunk = [0; 8192];
            loop {
                let n = c.read(&mut chunk).unwrap();
                assert!(n > 0);
                data.extend_from_slice(&chunk[..n]);
                if let Some(i) = data.windows(4).position(|b| b == b"\r\n\r\n") {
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
            seen_tx.send(()).unwrap();
            thread::sleep(Duration::from_millis(400));
            let body = r#"{"choices":[{"finish_reason":"stop","message":{"role":"assistant","content":"Selected document result."}}],"usage":{"total_tokens":5}}"#;
            write!(c,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
        });
        let store = Arc::new(
            ModelStore::open_with_vault(
                &dir.join("native.sqlite"),
                Arc::new(MemoryVault::default()),
            )
            .unwrap(),
        );
        store
            .save(ModelSave {
                protocol: "openai-chat-completions".into(),
                endpoint,
                model: "native-only-model".into(),
                api_key: Some("native-only-key".into()),
            })
            .unwrap();
        let mut request = model_fixture_request();
        request.model_fingerprint = store.fingerprint().unwrap().unwrap();
        let snapshot = model_fixture_snapshot(&request);
        let fixture = dir.join("worker-fixture.mjs");
        let script=r#"import{createInterface}from'node:readline';const snapshot=SNAPSHOT;const request=REQUEST;let reply=null;createInterface({input:process.stdin}).on('line',line=>{const r=JSON.parse(line);if(r.nativeModelReply){reply=r.nativeModelReply;return;}if(r.method==='start'){process.stdout.write(JSON.stringify({event:'state',snapshot})+'\n');process.stdout.write(JSON.stringify({event:'model',request})+'\n');}process.stdout.write(JSON.stringify({requestId:r.requestId,revision:1,ok:true,data:r.method==='probe'?{reply}:snapshot})+'\n');});"#.replace("SNAPSHOT",&snapshot.to_string()).replace("REQUEST",&serde_json::to_string(&request).unwrap());
        fs::write(&fixture, script).unwrap();
        let worker = Worker::start(
            Assets {
                node: assets.node,
                cli: assets.cli,
                worker: fixture,
            },
            &dir,
            store.clone(),
            Arc::new(|_| {}),
        )
        .unwrap();
        worker.internal("start", json!({}), None).unwrap();
        seen_rx.recv_timeout(Duration::from_secs(3)).unwrap();
        let start = Instant::now();
        assert!(worker.internal("snapshot", json!({}), None).unwrap()["ok"] == true);
        assert!(start.elapsed() < Duration::from_millis(250));
        let until = Instant::now() + Duration::from_secs(3);
        let mut result = Value::Null;
        while Instant::now() < until {
            result = worker.internal("probe", json!({}), None).unwrap()["data"]["reply"].clone();
            if !result.is_null() {
                break;
            }
            thread::sleep(Duration::from_millis(30));
        }
        assert_eq!(result["ok"], true);
        assert_eq!(result["usage"]["totalTokens"], 5);
        assert!(!result.to_string().contains("native-only-key"));
        worker.stop();
        drop(worker);
        drop(store);
        server.join().unwrap();
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn actual_owned_process_group_reaps_worker_and_term_resistant_child() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("resources");
        let assets =
            verify_assets(&root).expect("prepare pinned runtime assets before native tests");
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../.local/native-process-test")
            .join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(&dir).unwrap();
        let fixture = dir.join("worker-fixture.mjs");
        fs::write(&fixture,r#"
import {spawn} from 'node:child_process';
import {createInterface} from 'node:readline';
const child=spawn(process.execPath,['--input-type=module','-e',"process.on('SIGTERM',()=>{});console.log('ready');setInterval(()=>{},1000)"],{stdio:['ignore','pipe','ignore']});
const ready=new Promise(resolve=>child.stdout.once('data',resolve));
createInterface({input:process.stdin}).on('line',async line=>{const r=JSON.parse(line);await ready;process.stdout.write(JSON.stringify({requestId:r.requestId,revision:0,ok:true,data:{workerPid:process.pid,childPid:child.pid,path:process.env.PATH,nodeVersion:process.version}})+'\n');});
"#).unwrap();
        let store = Arc::new(ModelStore::open(&dir).unwrap());
        // The fixture never emits a credential event; opening metadata cannot access Keychain.
        let worker = Worker::start(
            Assets {
                node: assets.node,
                cli: assets.cli,
                worker: fixture,
            },
            &dir,
            store.clone(),
            Arc::new(|_| {}),
        )
        .unwrap();
        let reply = worker.internal("snapshot", json!({}), None).unwrap();
        let pid = reply["data"]["workerPid"].as_i64().unwrap() as i32;
        let child = reply["data"]["childPid"].as_i64().unwrap() as i32;
        assert_eq!(reply["data"]["nodeVersion"], "v24.18.0");
        assert_eq!(reply["data"]["path"], "/usr/bin:/bin");
        assert_eq!(unsafe { libc::getpgid(pid) }, pid);
        let start = Instant::now();
        worker.stop();
        assert!(start.elapsed() < Duration::from_secs(3));
        let until = Instant::now() + Duration::from_secs(3);
        while Instant::now() < until && unsafe { libc::kill(child, 0) } == 0 {
            thread::sleep(Duration::from_millis(20));
        }
        let child_alive = unsafe { libc::kill(child, 0) } == 0;
        if child_alive {
            unsafe {
                libc::kill(child, libc::SIGKILL);
            }
        }
        assert!(!child_alive, "native stop left an owned child alive");
        assert_eq!(unsafe { libc::kill(pid, 0) }, -1);
        drop(worker);
        drop(store);
        fs::remove_dir_all(dir).unwrap();
    }
}
