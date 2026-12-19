mod agent_model;
mod codex;
mod codex_installation;
mod codex_process;
mod codex_sandbox;
mod lifecycle;
mod model;
mod protocol;
mod worker;

use protocol::{NativeError, NativeResult, ProductRequest, error_reply, validate_request};
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tauri::{Emitter, Manager};

#[derive(Clone)]
pub(crate) struct Services {
    pub worker: Arc<worker::Worker>,
    pub model: Arc<model::ModelStore>,
    pub gate: Arc<tokio::sync::Mutex<()>>,
    pub paused: Arc<AtomicBool>,
    pub sleeping: Arc<AtomicBool>,
}
pub(crate) struct HostState {
    pub services: Option<Services>,
    pub boot_error: Option<NativeError>,
    pub exiting: AtomicBool,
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
                    let _ = app.emit("vesivo://state", snapshot.clone());
                }
            }
        }
    }
}

#[tauri::command]
async fn vesivo_call(app: tauri::AppHandle, request: ProductRequest) -> Value {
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
    if state.exiting.load(Ordering::SeqCst) {
        return error_reply(
            &id,
            revision,
            NativeError::new("process", "Vesivo 正在退出，活动已停止。"),
        );
    }
    if request.method == "app.quit" {
        graceful_quit(app.clone());
        return json!({"requestId":id,"revision":revision,"ok":true,"data":{"status":"quitting"}});
    }
    if [
        "model.save",
        "model.saveCodex",
        "model.delete",
        "agent.policy.save",
        "agent.policy.revoke",
        "agent.takeover",
        "tasks.control",
        "connection.disconnect",
        "connection.cancel",
        "connection.confirmIdentity",
        "connection.authorizeTools",
        "data.deleteBodies",
        "data.clearConfiguration",
        "data.eraseAll",
    ]
    .contains(&request.method.as_str())
        || request.method == "runtime.pause" && request.params["paused"] == true
        || request.method == "agent.configure" && request.params["enabled"] == false
    {
        s.model.cancel_all();
    }
    if s.sleeping.load(Ordering::SeqCst)
        && [
            "reading.run",
            "model.test",
            "model.codex.inspect",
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
    if request.method.starts_with("model.") {
        let _guard = s.gate.lock().await;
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
        let before_metadata = match s.model.internal_metadata() {
            Ok(m) => m,
            Err(e) => {
                let _ = s.worker.sync_model_metadata();
                let _ = s.model.finish(&id, false);
                return error_reply(&id, s.worker.revision.load(Ordering::SeqCst), e);
            }
        };
        let result = match request.method.as_str() {
            "model.codex.detect" => Ok(s.model.codex.detect()),
            "model.codex.inspect" => {
                let model = s.model.clone();
                let params = serde_json::from_value::<protocol::CodexInspect>(request.params);
                match params {
                    Ok(p) => tauri::async_runtime::spawn_blocking(move || model.inspect_codex(p))
                        .await
                        .unwrap_or_else(|_| {
                            Err(NativeError::new("process", "本机 Codex 核对已中断。"))
                        }),
                    Err(_) => Err(NativeError::new("validation", "本机 Codex 核对字段无效。")),
                }
            }
            "model.saveCodex" => {
                let model = s.model.clone();
                let params = serde_json::from_value::<protocol::CodexSave>(request.params);
                match params {
                    Ok(p) => tauri::async_runtime::spawn_blocking(move || model.save_codex(p))
                        .await
                        .unwrap_or_else(|_| {
                            Err(NativeError::new("storage", "本机 Codex 保存尚未确认。"))
                        })
                        .map(|_| Value::Null),
                    Err(_) => Err(NativeError::new("validation", "本机 Codex 保存字段无效。")),
                }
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
                    Ok(r) => r.map(|_| Value::Null),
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
            Ok(data)
                if ["model.test", "model.codex.detect", "model.codex.inspect"]
                    .contains(&request.method.as_str()) =>
            {
                json!({"requestId":id,"revision":revision,"ok":true,"data":data})
            }
            Ok(_) => {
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
    let _clear_guard = if destructive {
        Some(s.gate.lock().await)
    } else {
        None
    };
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
            if let Err(e) =
                tauri::async_runtime::spawn_blocking(move || model.codex.clear_contexts())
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
                if let Err(e) = lifecycle::open_official_url(url) {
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

pub(crate) fn graceful_quit(app: tauri::AppHandle) {
    let state = app.state::<HostState>();
    if state.exiting.swap(true, Ordering::SeqCst) {
        return;
    }
    let services = state.services.clone();
    std::thread::spawn(move || {
        if let Some(s) = services {
            s.model.cancel_all();
            s.worker.stop();
        }
        std::thread::sleep(Duration::from_millis(50));
        app.exit(0);
    });
}
fn data_directory(app: &tauri::AppHandle) -> NativeResult<PathBuf> {
    let dir = if let Some(v) = std::env::var_os("VESIVO_DATA_DIR") {
        let p = PathBuf::from(v);
        if !p.is_absolute() {
            return Err(NativeError::new(
                "validation",
                "本机数据目录必须是绝对路径。",
            ));
        }
        p
    } else {
        app.path()
            .home_dir()
            .map_err(|_| NativeError::new("storage", "无法定位本机用户目录。"))?
            .join("Library/Application Support/Vesivo")
    };
    if std::fs::symlink_metadata(&dir).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(NativeError::new(
            "storage",
            "本机数据目录不能使用符号链接。",
        ));
    }
    std::fs::create_dir_all(&dir)
        .map_err(|_| NativeError::new("storage", "无法创建 Vesivo 本机数据目录。"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))
            .map_err(|_| NativeError::new("storage", "无法保护本机数据目录。"))?;
    }
    std::fs::canonicalize(dir)
        .map_err(|_| NativeError::new("storage", "无法定位 Vesivo 本机数据目录。"))
}
fn setup_services(app: &tauri::AppHandle) -> NativeResult<Services> {
    let data_dir = data_directory(app)?;
    let model = Arc::new(model::ModelStore::open(&data_dir)?);
    let resources = app
        .path()
        .resource_dir()
        .map_err(|_| NativeError::new("storage", "无法定位随包运行资产。"))?
        .join("resources");
    let assets = worker::verify_assets(&resources)?;
    let app_event = app.clone();
    let model_event = model.clone();
    let paused = Arc::new(AtomicBool::new(true));
    let paused_event = paused.clone();
    let w = worker::Worker::start(
        assets,
        &data_dir,
        model.clone(),
        Arc::new(move |mut snapshot| {
            let paused = snapshot["runtime"]["paused"].as_bool().unwrap_or(true);
            paused_event.store(paused, Ordering::SeqCst);
            lifecycle::set_tray_paused(&app_event, paused);
            if merge_snapshot(&mut snapshot, &model_event).is_ok() {
                let _ = app_event.emit("vesivo://state", snapshot);
            }
        }),
    )?;
    let s = Services {
        worker: w,
        model,
        gate: Arc::new(tokio::sync::Mutex::new(())),
        paused,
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
    lifecycle::register_power_notifications(&s);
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
    fn file_detection_and_inactive_inspection_do_not_revoke_an_api_model() {
        let api = json!({"fingerprint":"f".repeat(64),"ready":true,"protocol":"openai-chat-completions","hardOutputTokenLimit":true,"requiresReportedUsage":false});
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
        .invoke_handler(tauri::generate_handler![vesivo_call])
        .setup(|app| {
            let result = setup_services(app.handle());
            let (services, boot_error) = match result {
                Ok(s) => (Some(s), None),
                Err(e) => (None, Some(e)),
            };
            app.manage(HostState {
                services,
                boot_error,
                exiting: AtomicBool::new(false),
            });
            lifecycle::setup_tray(app.handle())?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if !window
                    .app_handle()
                    .state::<HostState>()
                    .exiting
                    .load(Ordering::SeqCst)
                {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        });
    let app = builder
        .build(tauri::generate_context!())
        .expect("Vesivo native initialization failed");
    app.run(|app, event| match event {
        tauri::RunEvent::Reopen { .. } => lifecycle::show_window(app),
        tauri::RunEvent::ExitRequested { api, .. } => {
            if !app.state::<HostState>().exiting.load(Ordering::SeqCst) {
                api.prevent_exit();
                graceful_quit(app.clone());
            }
        }
        tauri::RunEvent::Exit => {
            if let Some(s) = &app.state::<HostState>().services {
                s.worker.stop();
            }
        }
        _ => {}
    });
}
