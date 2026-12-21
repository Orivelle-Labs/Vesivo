mod agent_model;
mod auth_navigation;
mod data_directory;
mod model_login;
mod responses;
// The old CLI implementation is kept solely for offline regression fixtures.
#[cfg(test)]
mod codex;
#[cfg(test)]
mod codex_installation;
#[cfg(test)]
mod codex_owned;
#[cfg(test)]
mod codex_process;
#[cfg(test)]
mod codex_sandbox;
#[cfg(test)]
mod codex_tls;
mod external_runtime;
mod focus_notification;
mod http_rejection;
mod lifecycle;
mod local_cleanup;
mod menubar;
mod model;
mod protocol;
mod takeover;
mod updates;
mod worker;

use protocol::{NativeError, NativeResult, ProductRequest, error_reply, validate_request};
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU8, Ordering},
    },
    time::Duration,
};
use tauri::{Emitter, Manager};

#[derive(Clone)]
pub(crate) struct Services {
    pub data_dir: PathBuf,
    pub worker: Arc<worker::Worker>,
    pub model: Arc<model::ModelStore>,
    pub gate: Arc<tokio::sync::Mutex<()>>,
    pub feishu_window: Arc<std::sync::Mutex<Option<lifecycle::FeishuPage>>>,
    pub paused: Arc<AtomicBool>,
    pub quit_on_close: Arc<AtomicBool>,
    pub sleeping: Arc<AtomicBool>,
}
pub(crate) struct HostState {
    pub services: Option<Services>,
    pub boot_error: Option<NativeError>,
    quit: QuitGate,
    updater: updates::Updates,
    activity: tokio::sync::RwLock<()>,
}
/// The shutdown gate never reopens after a failed reap. A retry only repeats
/// owned cleanup; it cannot launch another SDK job or resume the stopped worker.
#[derive(Default)]
struct QuitGate(AtomicU8);
impl QuitGate {
    fn begin(&self) -> bool {
        self.0
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |state| match state {
                0 | 2 => Some(1),
                _ => None,
            })
            .is_ok()
    }
    fn exiting(&self) -> bool {
        self.0.load(Ordering::SeqCst) != 0
    }
    fn confirmed(&self) -> bool {
        self.0.load(Ordering::SeqCst) == 3
    }
    fn finish(&self, confirmed: bool) {
        let _ = self.0.compare_exchange(
            1,
            if confirmed { 3 } else { 2 },
            Ordering::SeqCst,
            Ordering::SeqCst,
        );
    }
}
const QUIT_UNCONFIRMED_EVENT: &str = "vesivo://quit-unconfirmed";

#[cfg(test)]
mod shutdown_tests {
    use super::QuitGate;
    use std::sync::{Arc, Barrier};

    #[test]
    fn competing_quits_serialize_and_failed_cleanup_never_reopens_activity() {
        let gate = Arc::new(QuitGate::default());
        let barrier = Arc::new(Barrier::new(9));
        let jobs: Vec<_> = (0..8)
            .map(|_| {
                let gate = gate.clone();
                let barrier = barrier.clone();
                std::thread::spawn(move || {
                    barrier.wait();
                    gate.begin()
                })
            })
            .collect();
        barrier.wait();
        assert_eq!(
            jobs.into_iter()
                .map(|job| job.join().unwrap())
                .filter(|entered| *entered)
                .count(),
            1
        );
        assert!(gate.exiting());
        assert!(!gate.confirmed());
        gate.finish(false);
        assert!(gate.exiting());
        assert!(!gate.confirmed());
        assert!(
            gate.begin(),
            "the owner can retry only cleanup after failure"
        );
        gate.finish(true);
        assert!(gate.confirmed());
        assert!(gate.exiting());
        assert!(
            !gate.begin(),
            "a confirmed exit cannot launch cleanup again"
        );
    }
}

pub(crate) fn merge_snapshot(value: &mut Value, model: &model::ModelStore) -> NativeResult<()> {
    if value.get("schemaVersion") == Some(&json!(1)) && value.get("phase") == Some(&json!(2)) {
        value["model"] = model.metadata()?;
        // Native also hard-closes writes; never trust a stale worker flag to advertise sending.
        value["writesEnabled"] = json!(false);
        value["autonomousEnabled"] = json!(false);
        value["connection"]["sendAvailable"] = json!(false);
    }
    if value["schemaVersion"] == 2 && value["phase"] == 3 {
        value["model"] = model.metadata()?;
    }
    Ok(())
}
fn merge_reply(reply: &mut Value, model: &model::ModelStore) -> NativeResult<()> {
    if let Some(data) = reply.get_mut("data") {
        merge_snapshot(data, model)?;
        if let Some(snapshot) = data.get_mut("snapshot") {
            merge_snapshot(snapshot, model)?;
        }
    }
    Ok(())
}
pub(crate) fn emit_snapshot(app: &tauri::AppHandle, services: &Services) {
    if let Ok(mut r) = services.worker.internal("snapshot", json!({}), None) {
        if r["ok"] == true {
            if let Some(snapshot) = r.get_mut("data") {
                if merge_snapshot(snapshot, &services.model).is_ok() {
                    let _ = app.emit_to("main", "vesivo://state", snapshot.clone());
                }
            }
        }
    }
}

fn trusted_product_origin(label: &str, url: &reqwest::Url) -> bool {
    label == "main" && local_origin(url)
}
fn local_origin(url: &reqwest::Url) -> bool {
    url.username().is_empty()
        && url.password().is_none()
        && ((url.scheme() == "tauri"
            && url.host_str() == Some("localhost")
            && url.port().is_none())
            || (cfg!(debug_assertions)
                && url.scheme() == "http"
                && url.host_str() == Some("localhost")
                && url.port() == Some(1428)))
}
async fn run_local_credential_check(
    check: &agent_model::LocalCredentialCheck,
    gate: &tokio::sync::Mutex<()>,
    current: impl Fn() -> bool,
    audit: impl FnOnce() -> NativeResult<Value> + Send + 'static,
) -> agent_model::CredentialCheckReply {
    use agent_model::CredentialCheckReason as Reason;
    let _guard = match check.wait(gate.lock()).await {
        Ok(guard) => guard,
        Err(reason) => return reason.reply(),
    };
    if !current() {
        return Reason::Stopped.reply();
    }
    let audited = match check.audit(audit).await {
        Ok(Ok(reply)) => reply,
        Ok(Err(_)) => return Reason::JobFailed.reply(),
        Err(reason) => return reason.reply(),
    };
    if audited["ok"] != true {
        return if audited["error"]["kind"] == "conflict" {
            Reason::ConfigurationChanged.reply()
        } else {
            Reason::Unavailable.reply()
        };
    }
    if !current() {
        return Reason::Stopped.reply();
    }
    check.read(current).await
}
#[cfg(test)]
mod local_credential_check_tests {
    use super::*;
    use crate::agent_model::{CredentialCheckReason as Reason, CredentialCheckReply};
    use std::sync::{atomic::AtomicUsize, mpsc};
    struct MockVault(AtomicUsize);
    impl model::Vault for MockVault {
        fn set(&self, _: &str, _: &[u8]) -> NativeResult<()> {
            Ok(())
        }
        fn get(&self, _: &str) -> NativeResult<Vec<u8>> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(b"synthetic-valid-key".to_vec())
        }
        fn delete(&self, _: &str) -> NativeResult<()> {
            panic!("local check must not delete")
        }
    }
    fn fixture() -> (PathBuf, Arc<model::ModelStore>, Arc<MockVault>) {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../.local/local-credential-ipc-fixtures")
            .join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir_all(&dir).unwrap();
        let vault = Arc::new(MockVault(AtomicUsize::new(0)));
        let store = Arc::new(
            model::ModelStore::open_with_vault(&dir.join("native.sqlite"), vault.clone()).unwrap(),
        );
        store
            .save(protocol::ModelSave {
                models: Default::default(),
                protocol: "openai-responses".into(),
                endpoint: "https://synthetic.invalid/credential-only".into(),
                model: "synthetic-model".into(),
                api_key: Some("synthetic-key".into()),
            })
            .unwrap();
        (dir, store, vault)
    }
    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
    }
    fn settled(s: &model::ModelStore) {
        let until = std::time::Instant::now() + Duration::from_secs(2);
        while (s.credential_audit_pending() || s.api_credential_read_pending())
            && std::time::Instant::now() < until
        {
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(!s.credential_audit_pending() && !s.api_credential_read_pending());
    }
    #[test]
    fn local_credential_check_global_gate_wait_is_cancellable_and_deadlined() {
        for cancel in [true, false] {
            let (dir, store, vault) = fixture();
            let fp = store.fingerprint().unwrap().unwrap();
            let rt = runtime();
            let gate = tokio::sync::Mutex::new(());
            let held = rt.block_on(gate.lock());
            let check = if cancel {
                store.begin_credential_check("queued", &fp)
            } else {
                store.credential_check_fixture("queued", &fp, Duration::from_millis(120))
            }
            .unwrap();
            let audits = Arc::new(AtomicUsize::new(0));
            let called = audits.clone();
            let waiting = run_local_credential_check(
                &check,
                &gate,
                || true,
                move || {
                    called.fetch_add(1, Ordering::SeqCst);
                    Ok(json!({"ok":true}))
                },
            );
            let result = rt.block_on(async {
                if !cancel {
                    return waiting.await;
                }
                // Poll the check against the held gate before cancelling it on
                // the same task. A sleeping thread can lose the race to timeout.
                let (reply, cancellation) = tokio::join!(
                    biased;
                    waiting,
                    async { store.cancel_credential_check("queued") }
                );
                assert_eq!(cancellation["status"], "stopping");
                reply
            });
            assert_eq!(
                result,
                if cancel {
                    Reason::Stopped.reply()
                } else {
                    Reason::Timeout.reply()
                }
            );
            drop(held);
            assert_eq!(audits.load(Ordering::SeqCst), 0);
            assert_eq!(vault.0.load(Ordering::SeqCst), 0);
            drop(check);
            drop(rt);
            drop(store);
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
    #[test]
    fn local_credential_check_late_audit_is_bounded_and_cannot_start_vault() {
        let (dir, store, vault) = fixture();
        let fp = store.fingerprint().unwrap().unwrap();
        let check = store
            .credential_check_fixture("audit-timeout", &fp, Duration::from_millis(120))
            .unwrap();
        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let (done_tx, done_rx) = mpsc::channel();
        let job = std::thread::spawn(move || {
            let rt = runtime();
            let result = rt.block_on(run_local_credential_check(
                &check,
                &tokio::sync::Mutex::new(()),
                || true,
                move || {
                    entered_tx.send(()).unwrap();
                    release_rx.recv().unwrap();
                    Ok(json!({"ok":true}))
                },
            ));
            drop(check);
            drop(rt);
            done_tx.send(result).unwrap();
        });
        entered_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(
            done_rx.recv_timeout(Duration::from_secs(1)).unwrap(),
            Reason::Timeout.reply()
        );
        assert!(store.credential_audit_pending());
        let next = store.begin_credential_check("new-audit", &fp).unwrap();
        let audits = Arc::new(AtomicUsize::new(0));
        let counted = audits.clone();
        assert_eq!(
            runtime().block_on(run_local_credential_check(
                &next,
                &tokio::sync::Mutex::new(()),
                || true,
                move || {
                    counted.fetch_add(1, Ordering::SeqCst);
                    Ok(json!({"ok":true}))
                }
            )),
            Reason::Unavailable.reply()
        );
        drop(next);
        assert_eq!(audits.load(Ordering::SeqCst), 0);
        assert_eq!(vault.0.load(Ordering::SeqCst), 0);
        release_tx.send(()).unwrap();
        job.join().unwrap();
        settled(&store);
        assert_eq!(vault.0.load(Ordering::SeqCst), 0);
        drop(store);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn local_credential_check_pipeline_fences_lifecycle_cas_and_returns_no_secret() {
        for scenario in 0..5 {
            let (dir, store, vault) = fixture();
            let before = store.metadata().unwrap();
            let check = store
                .begin_credential_check("pipeline", before["fingerprint"].as_str().unwrap())
                .unwrap();
            let current = Arc::new(AtomicBool::new(true));
            let changed = current.clone();
            let audit_store = store.clone();
            let result = runtime().block_on(run_local_credential_check(
                &check,
                &tokio::sync::Mutex::new(()),
                || current.load(Ordering::SeqCst),
                move || {
                    if scenario == 0 {
                        return Ok(json!({"ok":false,"error":{"kind":"conflict"}}));
                    }
                    if scenario == 1 {
                        changed.store(false, Ordering::SeqCst);
                    }
                    if scenario == 2 {
                        audit_store.cancel_all();
                    }
                    if scenario == 3 {
                        return Err(NativeError::new(
                            "process",
                            "CANARY-private-path-account-secret",
                        ));
                    }
                    Ok(json!({"ok":true}))
                },
            ));
            assert_eq!(
                result,
                match scenario {
                    0 => Reason::ConfigurationChanged.reply(),
                    1 | 2 => Reason::Stopped.reply(),
                    3 => Reason::JobFailed.reply(),
                    _ => CredentialCheckReply::Readable,
                }
            );
            assert_eq!(vault.0.load(Ordering::SeqCst), usize::from(scenario == 4));
            assert!(!serde_json::to_string(&result).unwrap().contains("CANARY"));
            assert_eq!(store.metadata().unwrap(), before);
            drop(check);
            settled(&store);
            drop(store);
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}
#[tauri::command]
async fn vesivo_call(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    request: ProductRequest,
) -> Value {
    if !window
        .url()
        .is_ok_and(|url| trusted_product_origin(window.label(), &url))
    {
        return error_reply(
            &request.request_id,
            0,
            NativeError::new("permission", "此窗口不能访问 Vesivo 本地数据或控制接口。"),
        );
    }
    let id = request.request_id.clone();
    let state = app.state::<HostState>();
    let Some(s) = state.services.clone() else {
        return error_reply(
            &id,
            0,
            state
                .boot_error
                .clone()
                .unwrap_or_else(|| NativeError::new("process", "本机运行组件不可用。")),
        );
    };
    let revision = s.worker.revision.load(Ordering::SeqCst);
    if let Err(e) = validate_request(&request) {
        return error_reply(&id, revision, e);
    }
    if state.quit.exiting() {
        return error_reply(
            &id,
            revision,
            NativeError::new("process", "Vesivo 正在退出，新活动已关闭。"),
        );
    }
    if request.method.starts_with("update.") {
        return match state.updater.call(&app, &s, &request).await {
            Ok(data) => json!({"requestId":id,"revision":revision,"ok":true,"data":data}),
            Err(e) => error_reply(&id, revision, e),
        };
    }
    let Ok(_activity) = state.activity.try_read() else {
        return error_reply(
            &id,
            revision,
            NativeError::new("process", "正在安装更新，请稍候。"),
        );
    };
    if state.quit.exiting() {
        return error_reply(&id, revision, NativeError::new("process", "正在退出。"));
    }
    if request.method == "model.credential.cancel" {
        // A cancellation may precede registration of its check RPC. Keep it in
        // the bounded check-only registry, without claiming a global UUID or
        // waiting on the gate, worker, metadata, or any credential operation.
        let p: protocol::ModelCredentialCancel = match serde_json::from_value(request.params) {
            Ok(p) => p,
            Err(_) => {
                return error_reply(
                    &id,
                    revision,
                    NativeError::new("validation", "本机凭据核对取消字段无效。"),
                );
            }
        };
        let result = s.model.cancel_credential_check(&p.check_request_id);
        return json!({"requestId":id,"revision":s.worker.revision.load(Ordering::SeqCst),"ok":true,"data":result});
    }
    if [
        "model.save",
        "model.saveChatGPT",
        "model.delete",
        "agent.policy.save",
        "agent.drafts",
        "agent.policy.inherit",
        "reading.inbox",
        "reading.grant",
        "chats.update",
        "connection.disconnect",
        "connection.cancel",
        "connection.confirmIdentity",
        "connection.authorizeTools",
        "data.deleteBodies",
        "data.clearConfiguration",
        "data.eraseAll",
    ]
    .contains(&request.method.as_str())
    {
        s.model.cancel_all();
    }
    if s.sleeping.load(Ordering::SeqCst)
        && [
            "reading.inbox",
            "agent.drafts",
            "reading.run",
            "model.test",
            "model.credential.check",
            "model.list",
            "model.login.start",
            "model.login.open",
            "connection.start",
            "connection.authorizeTools",
            "connection.complete",
            "chats.discover",
            "documents.resolveWiki",
        ]
        .contains(&request.method.as_str())
    {
        return error_reply(
            &id,
            revision,
            NativeError::new(
                "permission",
                "Mac 休眠期间暂停活动，唤醒后仍须满足原许可与额度。",
            ),
        );
    }
    // Catalog reads and polling are scoped to the draft. They must not bump the
    // worker revision, block inbox processing or carry a credential to the worker.
    if request.method == "model.list" || request.method.starts_with("model.login.") {
        let result = s
            .model
            .connection_action(&request.method, request.params)
            .await;
        let revision = s.worker.revision.load(Ordering::SeqCst);
        return match result {
            Ok(data) => json!({"requestId":id,"revision":revision,"ok":true,"data":data}),
            Err(e) => error_reply(&id, revision, e),
        };
    }
    if request.method == "model.credential.check" {
        let p: protocol::ModelCredentialCheck =
            match serde_json::from_value::<protocol::ModelCredentialCheck>(request.params) {
                Ok(p) if p.confirm_local_access => p,
                _ => {
                    return error_reply(
                        &id,
                        revision,
                        NativeError::new("validation", "请明确同意本次本机凭据核对。"),
                    );
                }
            };
        // Registration and the one absolute deadline precede all gate/worker
        // waiting. Native receipts provide persistent request deduplication;
        // queued cancellation cannot subsequently start a credential read.
        let check = match s.model.begin_credential_check(&id, &p.model_fingerprint) {
            Ok(check) => check,
            Err(error) => return error_reply(&id, revision, error),
        };
        if let Err(error) = s.model.claim(&id, &request.method) {
            return error_reply(&id, revision, error);
        }
        let worker = s.worker.clone();
        let bump_id = id.clone();
        let expected_revision = request.expected_revision;
        let result = run_local_credential_check(
            &check,
            &s.gate,
            || !state.quit.exiting() && !s.sleeping.load(Ordering::SeqCst),
            move || {
                worker.call(ProductRequest {
                    request_id: bump_id,
                    method: "native.bump".into(),
                    params: json!({}),
                    expected_revision,
                })
            },
        )
        .await;
        let result = check.fence_reply(result, || {
            !state.quit.exiting() && !s.sleeping.load(Ordering::SeqCst)
        });
        let success = matches!(result, agent_model::CredentialCheckReply::Readable);
        if let Err(error) = s.model.finish(&id, success) {
            return error_reply(&id, s.worker.revision.load(Ordering::SeqCst), error);
        }
        let result = check.fence_reply(result, || {
            !state.quit.exiting() && !s.sleeping.load(Ordering::SeqCst)
        });
        // Never enter the generic model metadata/snapshot path or hand secret
        // bytes to the worker. Only the finite check result crosses IPC.
        return json!({"requestId":id,"revision":s.worker.revision.load(Ordering::SeqCst),"ok":true,"data":result});
    }
    if request.method.starts_with("model.") {
        let _guard = s.gate.lock().await;
        if state.quit.exiting() {
            return error_reply(
                &id,
                revision,
                NativeError::new("process", "Vesivo 正在退出，新活动已关闭。"),
            );
        }
        let claimed = s.model.claim(&id, &request.method);
        if let Err(e) = claimed {
            return error_reply(&id, revision, e);
        }
        let worker = s.worker.clone();
        let expected = request.expected_revision;
        let bump_id = id.clone();
        let bump = tauri::async_runtime::spawn_blocking(move || {
            // Reserve the original product ID in the worker's global receipt namespace.
            // A model operation cannot reuse an ID already used for permissions or reading.
            worker.call(ProductRequest {
                request_id: bump_id,
                method: "native.bump".into(),
                params: json!({}),
                expected_revision: expected,
            })
        })
        .await;
        let bumped = match bump {
            Ok(Ok(r)) => r,
            _ => {
                let _ = s.model.finish(&id, false);
                return error_reply(
                    &id,
                    s.worker.revision.load(Ordering::SeqCst),
                    NativeError::new("process", "无法确认当前本机状态，模型配置尚未更改。"),
                );
            }
        };
        if bumped["ok"] != true {
            let _ = s.model.finish(&id, false);
            let mut r = bumped;
            r["requestId"] = json!(id);
            return r;
        }
        if state.quit.exiting() {
            let _ = s.model.finish(&id, false);
            return error_reply(
                &id,
                revision,
                NativeError::new("process", "Vesivo 正在退出，新活动已关闭。"),
            );
        }
        let before_metadata = match s.model.internal_metadata() {
            Ok(m) => m,
            Err(e) => {
                let _ = s.worker.sync_model_metadata();
                let _ = s.model.finish(&id, false);
                return error_reply(&id, s.worker.revision.load(Ordering::SeqCst), e);
            }
        };
        let result = match request.method.as_str() {
            "model.saveChatGPT" => {
                let m = s.model.clone();
                tauri::async_runtime::spawn_blocking(move || {
                    let params = serde_json::from_value(request.params)
                        .map_err(|_| NativeError::new("validation", "请重新选择模型。"))?;
                    m.save_chatgpt(params).map(|_| Value::Null)
                })
                .await
                .unwrap_or_else(|_| Err(NativeError::new("storage", "模型保存未完成。")))
            }
            "model.save" => {
                let p = serde_json::from_value::<protocol::ModelSave>(request.params);
                match p {
                    Ok(p) => {
                        let m = s.model.clone();
                        match tauri::async_runtime::spawn_blocking(move || m.save(p)).await {
                            Ok(r) => r.map(|_| Value::Null),
                            Err(_) => Err(NativeError::new(
                                "storage",
                                "模型保存尚未确认，请刷新状态。",
                            )),
                        }
                    }
                    Err(_) => Err(NativeError::new("validation", "模型配置格式无效。")),
                }
            }
            "model.delete" => {
                let m = s.model.clone();
                match tauri::async_runtime::spawn_blocking(move || m.delete()).await {
                    Ok(r) => r.map(|retained| json!({"legacyKeyRetained":retained})),
                    Err(_) => Err(NativeError::new(
                        "storage",
                        "模型删除尚未确认，请刷新状态。",
                    )),
                }
            }
            "model.test" => s.model.test().await,
            _ => Err(NativeError::new("unsupported", "当前模型能力不可用。")),
        };
        let success = result.is_ok();
        let after_metadata = match s.model.internal_metadata() {
            Ok(metadata) => metadata,
            Err(error) => {
                let _ = s.worker.sync_model_metadata();
                let _ = s.model.finish(&id, false);
                return error_reply(&id, s.worker.revision.load(Ordering::SeqCst), error);
            }
        };
        if model_metadata_changed(&before_metadata, &after_metadata) {
            if let Err(e) = publish_model_metadata(&s.worker, &s.model) {
                let _ = s.model.finish(&id, false);
                return error_reply(&id, s.worker.revision.load(Ordering::SeqCst), e);
            }
        }
        let receipt = s.model.finish(&id, success);
        emit_snapshot(&app, &s);
        let revision = s.worker.revision.load(Ordering::SeqCst);
        if let Err(e) = receipt {
            return error_reply(&id, revision, e);
        }
        return match result {
            Err(e) => error_reply(&id, revision, e),
            Ok(data) if request.method == "model.test" => {
                json!({"requestId":id,"revision":revision,"ok":true,"data":data})
            }
            Ok(outcome) => {
                let w = s.worker.clone();
                match tauri::async_runtime::spawn_blocking(move || {
                    w.internal("snapshot", json!({}), None)
                })
                .await
                {
                    Ok(Ok(mut r)) => {
                        r["requestId"] = json!(id);
                        if let Err(e) = merge_reply(&mut r, &s.model) {
                            return error_reply(&id, revision, e);
                        }
                        if r["ok"] == true && outcome["legacyKeyRetained"] == true {
                            let snapshot = r["data"].take();
                            r["data"] = json!({"snapshot":snapshot, "legacyKeyRetained":true});
                        }
                        r
                    }
                    _ => error_reply(
                        &id,
                        revision,
                        NativeError::new("process", "模型配置已处理，状态刷新暂时失败。"),
                    ),
                }
            }
        };
    }
    let method = request.method.clone();
    let destructive = ["data.eraseAll", "data.clearConfiguration"].contains(&method.as_str());
    let _connection_guard = if method.starts_with("connection.") {
        Some(s.gate.lock().await)
    } else {
        None
    };
    let _clear_guard = if destructive {
        Some(s.gate.lock().await)
    } else {
        None
    };
    if state.quit.exiting() {
        return error_reply(
            &id,
            revision,
            NativeError::new("process", "Vesivo 正在退出，新活动已关闭。"),
        );
    }
    if destructive {
        if let Err(e) = s.model.claim(&id, &method) {
            return error_reply(&id, s.worker.revision.load(Ordering::SeqCst), e);
        }
    }
    let w = s.worker.clone();
    let result = tauri::async_runtime::spawn_blocking(move || w.call(request)).await;
    let mut reply = match result {
        Ok(Ok(r)) => r,
        Ok(Err(e)) => return error_reply(&id, s.worker.revision.load(Ordering::SeqCst), e),
        Err(_) => {
            return error_reply(
                &id,
                s.worker.revision.load(Ordering::SeqCst),
                NativeError::new("process", "本机操作中断，请核对当前状态。"),
            );
        }
    };
    if reply["ok"] == true {
        if method == "data.deleteBodies" {
            let model = s.model.clone();
            if let Err(e) = tauri::async_runtime::spawn_blocking(move || model.clear_contexts())
                .await
                .unwrap_or_else(|_| {
                    Err(NativeError::new(
                        "storage",
                        "本机推理临时数据清理尚未确认。",
                    ))
                })
            {
                return error_reply(&id, s.worker.revision.load(Ordering::SeqCst), e);
            }
        }
        if destructive {
            let m = s.model.clone();
            if let Err(e) =
                match tauri::async_runtime::spawn_blocking(move || m.delete_all_local_secrets())
                    .await
                {
                    Ok(r) => r,
                    Err(_) => Err(NativeError::new(
                        "storage",
                        "本地范围已停止，但模型和连接恢复凭据清理尚未确认。",
                    )),
                }
            {
                let _ = s.model.finish(&id, false);
                return error_reply(&id, s.worker.revision.load(Ordering::SeqCst), e);
            }
            if method == "data.eraseAll" {
                let data_dir = s.data_dir.clone();
                let erased = tauri::async_runtime::spawn_blocking(move || {
                    local_cleanup::erase_legacy_configuration(&data_dir)
                })
                .await
                .unwrap_or_else(|_| {
                    Err(NativeError::new(
                        "storage",
                        "本应用的旧配置清理尚未完成，未确认彻底清除。",
                    ))
                });
                if let Err(error) = erased {
                    let _ = s.model.finish(&id, false);
                    return error_reply(&id, s.worker.revision.load(Ordering::SeqCst), error);
                }
            }
            if let Err(e) = s.model.finish(&id, true) {
                return error_reply(&id, s.worker.revision.load(Ordering::SeqCst), e);
            }
            if let Err(e) = publish_model_metadata(&s.worker, &s.model) {
                return error_reply(&id, s.worker.revision.load(Ordering::SeqCst), e);
            }
        }
        if let Some(effect) = reply
            .get_mut("data")
            .and_then(Value::as_object_mut)
            .and_then(|r| r.remove("effect"))
        {
            if method != "connection.openBrowser" {
                return error_reply(
                    &id,
                    s.worker.revision.load(Ordering::SeqCst),
                    NativeError::new("protocol", "组件返回了当前操作不允许的浏览器动作。"),
                );
            }
            if let Some(url) = effect["openOfficialUrl"].as_str() {
                if let Err(e) =
                    lifecycle::open_feishu_page(&app, &s, url, &reply["data"]["snapshot"])
                {
                    return error_reply(&id, s.worker.revision.load(Ordering::SeqCst), e);
                }
            }
            if let Some(snapshot) = reply["data"].get("snapshot").cloned() {
                reply["data"] = snapshot;
            }
        }
    } else {
        if destructive {
            let _ = s.model.finish(&id, false);
        }
        if let Some(object) = reply.get_mut("data").and_then(Value::as_object_mut) {
            object.remove("effect");
        }
    }
    if reply["ok"] == true
        && [
            "connection.cancel",
            "connection.archivePreparation",
            "connection.disconnect",
            "connection.confirmIdentity",
            "data.eraseAll",
            "data.clearConfiguration",
        ]
        .contains(&method.as_str())
    {
        if let Err(error) =
            lifecycle::close_isolated_auth(&app, lifecycle::OfficialAuthPurpose::Feishu)
        {
            return error_reply(&id, s.worker.revision.load(Ordering::SeqCst), error);
        }
        if destructive {
            let _ = lifecycle::close_isolated_auth(&app, lifecycle::OfficialAuthPurpose::Codex);
        }
    }
    if let Some(object) = reply.as_object_mut() {
        object.remove("effect");
    }
    if let Err(e) = merge_reply(&mut reply, &s.model) {
        return error_reply(&id, s.worker.revision.load(Ordering::SeqCst), e);
    }
    if reply["ok"] == true
        && ["data.eraseAll", "data.clearConfiguration"].contains(&method.as_str())
    {
        emit_snapshot(&app, &s);
    }
    reply
}

fn stop_services_for_exit(services: &Services) -> NativeResult<()> {
    services.model.cancel_all();
    // A request already waiting on this gate must observe the closed quit gate
    // before it can start work. A request already inside it must finish first.
    let until = std::time::Instant::now() + Duration::from_secs(3);
    loop {
        if let Ok(_guard) = services.gate.try_lock() {
            return services.worker.stop();
        }
        if std::time::Instant::now() >= until {
            let _ = services.worker.stop();
            return Err(NativeError::new(
                "process",
                "原有操作结束尚未确认，退出未完成。",
            ));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}
pub(crate) fn graceful_quit(app: tauri::AppHandle) {
    let state = app.state::<HostState>();
    if !state.quit.begin() {
        return;
    }
    let services = state.services.clone();
    std::thread::spawn(move || {
        let processes = if let Some(s) = services {
            stop_services_for_exit(&s)
        } else {
            Ok(())
        };
        // Do this after current native operations, so an older in-flight open
        // cannot create an authorization window after the final close check.
        // The main event loop remains free to acknowledge destruction.
        let windows = lifecycle::close_all_isolated_auth(&app);
        let confirmed = windows.is_ok() && processes.is_ok();
        app.state::<HostState>().quit.finish(confirmed);
        if confirmed {
            app.exit(0);
        } else {
            let _ = app.emit_to(
                "main",
                QUIT_UNCONFIRMED_EVENT,
                json!({"message":"退出尚未确认。新活动已关闭，请稍后再次退出。"}),
            );
            lifecycle::show_window(&app);
        }
    });
}
fn data_directory(app: &tauri::AppHandle) -> NativeResult<PathBuf> {
    let home = app
        .path()
        .home_dir()
        .map_err(|_| NativeError::new("storage", "无法定位本机用户目录。"))?;
    let config: Value = serde_json::from_str(include_str!("../../config/release.json"))
        .map_err(|_| NativeError::new("validation", "无法核对当前构建类型。"))?;
    data_directory::open(
        &home,
        std::env::var_os("VESIVO_DATA_DIR").map(PathBuf::from),
        env!("CARGO_PKG_VERSION"),
        config["distribution"] == "engineering-only",
    )
}
fn setup_services(app: &tauri::AppHandle, data_dir: PathBuf) -> NativeResult<Services> {
    let resources = app
        .path()
        .resource_dir()
        .map_err(|_| NativeError::new("storage", "无法定位随包运行资产。"))?
        .join("resources");
    let (assets, helper) = worker::verify_assets(&resources)?;
    let model = Arc::new(model::ModelStore::open(&data_dir)?);
    let app_event = app.clone();
    let model_event = model.clone();
    let paused = Arc::new(AtomicBool::new(true));
    let paused_event = paused.clone();
    let quit_on_close = Arc::new(AtomicBool::new(false));
    let close_event = quit_on_close.clone();
    let w = worker::Worker::start(
        assets,
        helper,
        &data_dir,
        model.clone(),
        Arc::new(move |mut snapshot| {
            let paused = snapshot["runtime"]["paused"].as_bool().unwrap_or(true);
            paused_event.store(paused, Ordering::SeqCst);
            close_event.store(lifecycle::quit_on_close(&snapshot), Ordering::SeqCst);
            // Before commit this snapshot is private to the boot checks.
            // Neither a notification nor an IPC event may precede admission.
            if app_event.try_state::<HostState>().is_none() {
                return;
            }
            lifecycle::set_tray_paused(&app_event, paused);
            lifecycle::observe_feishu_page(&app_event, &snapshot);
            focus_notification::observe(&snapshot);
            if merge_snapshot(&mut snapshot, &model_event).is_ok() {
                let _ = app_event.emit_to("main", "vesivo://state", snapshot);
            }
        }),
    )?;
    let s = Services {
        data_dir,
        worker: w,
        model,
        gate: Arc::new(tokio::sync::Mutex::new(())),
        feishu_window: Default::default(),
        paused,
        quit_on_close,
        sleeping: Arc::new(AtomicBool::new(false)),
    };
    publish_model_metadata(&s.worker, &s.model)?;
    // Read persisted local status before creating the tray. This does not authorize
    // any CLI/account operation and prevents the first tray click using a stale default.
    let initial = s.worker.internal("snapshot", json!({}), None)?;
    if initial["ok"] != true {
        return Err(NativeError::new(
            "storage",
            "无法恢复本机运行状态，已有数据已保留。",
        ));
    }
    s.paused.store(
        initial["data"]["runtime"]["paused"]
            .as_bool()
            .unwrap_or(true),
        Ordering::SeqCst,
    );
    s.quit_on_close
        .store(lifecycle::quit_on_close(&initial["data"]), Ordering::SeqCst);
    Ok(s)
}
fn publish_model_metadata(worker: &worker::Worker, _model: &model::ModelStore) -> NativeResult<()> {
    worker.sync_model_metadata()
}
fn model_metadata_changed(before: &Value, after: &Value) -> bool {
    before != after
}

#[cfg(test)]
mod codex_publication_tests {
    use super::*;
    #[test]
    fn codex_auth_windows_and_remote_main_origins_cannot_use_product_ipc() {
        let local = reqwest::Url::parse("tauri://localhost/index.html").unwrap();
        assert!(trusted_product_origin("main", &local));
        assert!(!trusted_product_origin("official-auth-codex", &local));
        for url in [
            "https://auth.openai.com/",
            "https://localhost/",
            "tauri://untrusted/",
            "http://localhost:1429/",
            "tauri://user@localhost/",
        ] {
            assert!(!trusted_product_origin(
                "main",
                &reqwest::Url::parse(url).unwrap()
            ));
        }
    }
    #[test]
    fn file_detection_and_inactive_inspection_do_not_revoke_an_api_model() {
        let api = json!({"fingerprint":"f".repeat(64),"ready":true,"protocol":"openai-responses","hardOutputTokenLimit":true,"requiresReportedUsage":false});
        assert!(!model_metadata_changed(&api, &api));
        let mut unavailable = api.clone();
        unavailable["ready"] = json!(false);
        assert!(model_metadata_changed(&api, &unavailable));
        assert!(model_metadata_changed(&api, &Value::Null));
    }
}

pub fn run() {
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            lifecycle::show_window(app);
        }))
        .invoke_handler(tauri::generate_handler![
            vesivo_call,
            updates::vesivo_transition,
            menubar::menubar_action,
            menubar::menubar_publish
        ])
        .setup(|app| {
            let mut restart = false;
            let result = data_directory(app.handle()).and_then(|data| {
                // Hold the directory lock across the handoff from legacy
                // file locks to the worker's lifetime client.owner.
                let lock = std::fs::File::open(&data)
                    .map_err(|_| NativeError::new("storage", "无法打开本机数据目录。"))?;
                lock.try_lock()
                    .map_err(|_| NativeError::new("conflict", "另一实例正在接管本机数据。"))?;
                let activation = updates::Activation::begin(&data)?;
                let version = env!("CARGO_PKG_VERSION");
                let tx = activation.as_ref().map(updates::Activation::id);
                let result = (|| {
                    if let Some(a) = &activation {
                        a.validate()?;
                    }
                    let takeover = takeover::Takeover::begin(&data, version, tx)?;
                    let services = setup_services(app.handle(), data.clone())?;
                    let check = (|| {
                        takeover.checked()?;
                        if let Some(a) = &activation {
                            a.confirm()?;
                        }
                        takeover.commit()
                    })();
                    if let Err(e) = check {
                        stop_services_for_exit(&services)?;
                        return Err(e);
                    }
                    Ok((services, takeover))
                })();
                match result {
                    Ok((services, takeover)) => {
                        if let Some(a) = activation {
                            a.finish()?;
                        }
                        takeover.cleanup()?;
                        Ok(services)
                    }
                    Err(e) => {
                        match activation {
                            Some(a) if !a.confirmed()? => {
                                takeover::rollback(&data, version, tx)?;
                                a.rollback()?;
                                restart = true;
                            }
                            None => takeover::rollback_manual(&data, version)?,
                            Some(_) => {} // A confirmed exchange can only roll forward.
                        }
                        Err(e)
                    }
                }
            });
            let (services, boot_error) = match result {
                Ok(s) => (Some(s), None),
                Err(e) => (None, Some(e)),
            };
            app.manage(HostState {
                services,
                boot_error,
                quit: QuitGate::default(),
                updater: Default::default(),
                activity: Default::default(),
            });
            if restart {
                let state = app.state::<HostState>();
                state.quit.begin();
                state.quit.finish(true);
                app.handle().request_restart();
                return Ok(());
            }
            // A missing status item must leave the app reachable from the Dock.
            if lifecycle::setup_tray(app.handle()).is_ok() {
                let _ = menubar::setup(app.handle());
            }
            // Only a completed launch may use a saved Feishu login. In particular,
            // model publication and update activation must both finish first.
            if let Some(s) = &app.state::<HostState>().services {
                lifecycle::register_power_notifications(s);
                // State events update the tray on the main thread before the reply.
                let worker = s.worker.clone();
                tauri::async_runtime::spawn_blocking(move || {
                    let _ = worker.internal("runtime.startup", json!({}), None);
                });
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "main"
                && let tauri::WindowEvent::CloseRequested { api, .. } = event
            {
                if !window.app_handle().state::<HostState>().quit.confirmed() {
                    api.prevent_close();
                    lifecycle::close_main(window);
                }
            }
        });
    let app = builder
        .build(tauri::generate_context!())
        .expect("Vesivo native initialization failed");
    app.run(|app, event| match event {
        tauri::RunEvent::Reopen { .. } => lifecycle::show_window(app),
        tauri::RunEvent::ExitRequested { api, .. } => {
            if !app.state::<HostState>().quit.confirmed() {
                api.prevent_exit();
                graceful_quit(app.clone());
            }
        }
        tauri::RunEvent::Exit => {
            if let Some(s) = &app.state::<HostState>().services {
                let _ = s.worker.stop();
            }
        }
        _ => {}
    });
}
