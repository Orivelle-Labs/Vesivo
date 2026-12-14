use crate::model::{CredentialRequest, ModelStore};
use crate::protocol::{NativeError, NativeResult, ProductRequest};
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
        atomic::{AtomicBool, AtomicU64, Ordering},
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
    if m.schema_version != 1
        || m.node_version != "v24.18.0"
        || m.cli_version != "1.0.100"
        || m.files.is_empty()
    {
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
        if snapshot["schemaVersion"] == 1 && snapshot["phase"] == 2 {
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
