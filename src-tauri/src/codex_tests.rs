//! Default tests use the project-owned mock and in-memory vault. Two opt-in
//! tests below exercise the pinned binary in a fresh project-owned environment.
use super::*;
use crate::agent_model::Tool;
use crate::{
    model::{ModelStore, Vault},
    protocol::{CodexInspect, CodexSave, ModelSave},
};
#[derive(Default)]
struct MemoryVault(Mutex<HashMap<String, Vec<u8>>>);
impl Vault for MemoryVault {
    fn set(&self, account: &str, value: &[u8]) -> NativeResult<()> {
        self.0
            .lock()
            .unwrap()
            .insert(account.into(), value.to_vec());
        Ok(())
    }
    fn get(&self, account: &str) -> NativeResult<Vec<u8>> {
        self.0
            .lock()
            .unwrap()
            .get(account)
            .cloned()
            .ok_or_else(invalid)
    }
    fn delete(&self, account: &str) -> NativeResult<()> {
        self.0.lock().unwrap().remove(account);
        Ok(())
    }
}

// All four routes and the fixed test go straight to a loopback provider.
#[cfg(target_os = "macos")]
#[tokio::test]
async fn direct_responses_routes_with_loopback_provider() {
    use std::io::{BufRead, BufReader, Read, Write};
    let f = Fixture::new("final");
    let store = Arc::new(
        ModelStore::open_with_vault(
            &fs::canonicalize(&f.root).unwrap().join("native.sqlite"),
            Arc::new(MemoryVault::default()),
        )
        .unwrap(),
    );
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}/v1", listener.local_addr().unwrap());
    let key = "vesivo-synthetic-loopback-key";
    store.save(ModelSave {
        protocol:"openai-responses".into(), endpoint, model:"fixture-default".into(),
        models:serde_json::from_value(json!({"reply":"fixture-draft","task":"fixture-task","review":"fixture-review","learning":"fixture-learning"})).unwrap(),
        api_key:Some(key.into()),
    }).unwrap();
    let server = std::thread::spawn(move || {
        for expected in [
            "fixture-draft",
            "fixture-task",
            "fixture-review",
            "fixture-learning",
            "fixture-default",
        ] {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(8)))
                .unwrap();
            let mut reader = BufReader::new(&mut stream);
            let mut headers = String::new();
            while !headers.ends_with("\r\n\r\n") {
                assert!(reader.read_line(&mut headers).unwrap() != 0 && headers.len() < 32768);
            }
            assert!(headers.starts_with("POST /v1/responses "));
            assert!(
                headers
                    .to_lowercase()
                    .contains(&format!("authorization: bearer {key}"))
            );
            let length: usize = headers
                .to_lowercase()
                .lines()
                .find_map(|l| {
                    l.strip_prefix("content-length: ")
                        .map(|v| v.parse().unwrap())
                })
                .unwrap();
            assert!(length < 1_000_000);
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let request: Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(request["model"], expected);
            assert!(request.get("max_output_tokens").is_none(), "{expected}");
            assert!(request.get("max_tokens").is_none(), "{expected}");
            assert!(!request.to_string().contains(key));
            let item = json!({"type":"message","role":"assistant","status":"completed","id":"msg_1","content":[{"type":"output_text","text":"OK","annotations":[]}]});
            let events = [
                json!({"type":"response.created","response":{"id":"resp_1","status":"in_progress","output":[]}}),
                json!({"type":"response.output_item.added","output_index":0,"item":{"type":"message","id":"msg_1","role":"assistant","content":[]}}),
                json!({"type":"response.output_text.delta","item_id":"msg_1","output_index":0,"content_index":0,"delta":"OK"}),
                json!({"type":"response.output_item.done","output_index":0,"item":item}),
                json!({"type":"response.completed","response":{"id":"resp_1","status":"completed","output":[item],"usage":{"input_tokens":16,"output_tokens":2,"total_tokens":18}}}),
            ];
            let body = events
                .iter()
                .map(|e| format!("event: {}\ndata: {e}\n\n", e["type"].as_str().unwrap()))
                .collect::<String>();
            write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
        }
    });
    let mut r = f.request();
    r.timeout_ms = 45000;
    r.model_fingerprint = store.fingerprint().unwrap().unwrap();
    use crate::protocol::ModelPurpose::*;
    for purpose in [Reply, Task, Review, Learning] {
        r.call_id = uuid::Uuid::new_v4().to_string();
        let response = store.infer_for(r.clone(), purpose, || true).await.unwrap();
        assert_eq!(response["message"]["content"], "OK");
    }
    assert_eq!(store.test().await.unwrap()["status"], "success");
    server.join().unwrap();
    assert!(!f.root.join("external/v1/codex/cli-api").exists());
    assert!(!store.codex.codex_home().unwrap().join("auth.json").exists());
}
#[cfg(target_os = "macos")]
#[test]
#[ignore = "isolated callback listener only, no browser, user login, model or task"]
fn real_cli_initializes_private_callback_without_opening_a_browser() {
    let f = Fixture::new("final");
    let runtime = Arc::new(CodexRuntime::new(fs::canonicalize(&f.root).unwrap()));
    let attempt = runtime.login_start(INSTALLATION, true).unwrap();
    assert_eq!(attempt["status"], "waiting");
    assert!(!attempt.to_string().contains("https://"));
    let id = attempt["attemptId"].as_str().unwrap();
    runtime
        .login_open(id, |url| {
            assert!(url.starts_with("https://auth.openai.com/oauth/authorize?"));
            Ok(())
        })
        .unwrap();
    assert_eq!(runtime.login_cancel(id).unwrap()["status"], "canceled");
    assert!(!runtime.codex_home().unwrap().join("auth.json").exists());
}

struct Fixture {
    root: PathBuf,
    runtime: Arc<CodexRuntime>,
}
impl Fixture {
    fn new(scenario: &str) -> Self {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../.local/codex-protocol-unit")
            .join(uuid::Uuid::new_v4().to_string());
        let home = root.join("codex-home");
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
        let node = Path::new(env!("CARGO_MANIFEST_DIR")).join("../.local/test-v4/runtime/node");
        assert!(node.is_file(), "bundled fixture Node missing");
        let module = root.join("mock.mjs");
        let executable = root.join("mock-codex");
        let quote = |p: &Path| format!("'{}'", p.to_string_lossy().replace('\'', "'\\''"));
        fs::write(
            &executable,
            format!(
                "#!/bin/sh\nexec {} {} \"$@\"\n",
                quote(&node),
                quote(&module)
            ),
        )
        .unwrap();
        #[cfg(unix)]
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(root.join("scenario"), scenario).unwrap();
        fs::write(
            &module,
            MOCK.replace("ROOT_VALUE", &serde_json::to_string(&root).unwrap()),
        )
        .unwrap();
        let mut runtime = CodexRuntime::new(root.clone());
        runtime.policy = crate::codex_owned::PolicyGuard::unmanaged_fixture();
        runtime.fixture = Some((executable, home));
        Self {
            root,
            runtime: Arc::new(runtime),
        }
    }
    fn scenario(&self, value: &str) {
        fs::write(self.root.join("scenario"), value).unwrap();
    }
    fn saved(&self) -> SavedCodex {
        let inspection = self.runtime.inspect(INSTALLATION).unwrap();
        assert_eq!(inspection["authState"], "chatgpt");
        assert_eq!(inspection["models"][0]["id"], "gpt-fixture");
        self.runtime
            .take_proof(inspection["inspectionId"].as_str().unwrap(), "gpt-fixture")
            .unwrap()
    }
    fn codex_store(&self) -> ModelStore {
        let mut store = ModelStore::open_with_vault(
            &self.root.join("native.sqlite"),
            Arc::new(MemoryVault::default()),
        )
        .unwrap();
        store.codex = self.runtime.clone();
        let inspection = self.runtime.inspect(INSTALLATION).unwrap();
        store
            .save_codex(CodexSave {
                models: Default::default(),
                inspection_id: inspection["inspectionId"].as_str().unwrap().into(),
                model: "gpt-fixture".into(),
                accept_local_instructions: true,
            })
            .unwrap();
        store
    }
    fn request(&self) -> ModelRequest {
        ModelRequest {
            images: vec![],
            call_id: uuid::Uuid::new_v4().to_string(),
            task_id: "task-fixture".into(),
            account_key: "a".repeat(64),
            chat_id: "oc_fixture".into(),
            policy_id: "policy-fixture".into(),
            policy_version: 1,
            model_fingerprint: "b".repeat(64),
            messages: vec![
                Message {
                    role: "system".into(),
                    content: Some("Use only the authorized task material.".into()),
                    tool_calls: vec![],
                    tool_call_id: None,
                },
                Message {
                    role: "user".into(),
                    content: Some("Find the selected document.".into()),
                    tool_calls: vec![],
                    tool_call_id: None,
                },
            ],
            tools: vec![Tool {
                name: "documents_search".into(),
                description: "Search authorized documents".into(),
                parameters: json!({"type":"object","properties":{"query":{"type":"string"}},"additionalProperties":false}),
            }],
            timeout_ms: 5000,
        }
    }
    fn records(&self) -> Vec<Value> {
        fs::read_to_string(self.root.join("requests.jsonl"))
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }
    fn assert_reaped(&self) {
        #[cfg(unix)]
        for record in self.records() {
            let pid = record["pid"].as_i64().unwrap() as i32;
            assert_eq!(
                unsafe { libc::kill(pid, 0) },
                -1,
                "owned mock process was still alive"
            );
        }
        let calls = self.root.join("codex-calls");
        if calls.exists() {
            assert_eq!(
                fs::read_dir(calls).unwrap().count(),
                0,
                "private call scratch leaked"
            );
        }
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        self.runtime.cancel();
        let _ = self.runtime.clear_contexts();
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn planner_low_effort_is_explicit_without_changing_the_model_catalog_or_single_tool_boundary() {
    let f = Fixture::new("tool");
    let home_config = f.root.join("codex-home/config.toml");
    let original = b"model_reasoning_effort = \"high\"\n";
    fs::write(&home_config, original).unwrap();
    let saved = f.saved();
    assert_eq!(
        serde_json::to_value(&saved).unwrap()["plannerEffort"],
        "low"
    );
    let before = f.runtime.preflight(INSTALLATION).unwrap();
    for model in [None, Some(saved.model.as_str())] {
        let scratch = Scratch::new(&f.root).unwrap();
        let (_, overrides) = profile(&before, &scratch, model).unwrap();
        assert_eq!(overrides["model_reasoning_effort"], "low");
        if model.is_some() {
            let catalog: Value =
                serde_json::from_slice(&fs::read(scratch.path.join("models.json")).unwrap())
                    .unwrap();
            assert_eq!(
                catalog["models"][0]["supported_reasoning_levels"],
                json!([])
            );
            assert_eq!(catalog, sanitized_catalog("gpt-fixture"));
        }
        scratch.close().unwrap();
    }
    let response = f
        .runtime
        .run(&saved, &f.request(), f.runtime.job())
        .unwrap();
    assert_eq!(response["usage"]["totalTokens"], 14);
    assert_eq!(
        response["message"]["toolCalls"].as_array().unwrap().len(),
        1
    );
    let records = f.records();
    let turn = records
        .iter()
        .find(|r| r["request"]["method"] == "turn/start")
        .unwrap();
    assert_eq!(turn["request"]["params"]["model"], "gpt-fixture");
    assert_eq!(turn["request"]["params"]["effort"], "low");
    assert!(!records.iter().any(|r| r["request"]["id"] == "tool-request"));
    assert_eq!(fs::read(home_config).unwrap(), original);
    f.assert_reaped();
}

#[test]
fn planner_low_effort_requires_the_selected_models_explicit_capability() {
    for scenario in [
        "planner-missing-capabilities",
        "planner-null-capabilities",
        "planner-object-capabilities",
        "planner-empty-capabilities",
        "planner-high-only",
        "planner-unrelated-low",
        "planner-string-capability",
        "planner-invalid-level",
        "planner-missing-description",
        "planner-duplicate-low",
    ] {
        let f = Fixture::new(scenario);
        let mut store = ModelStore::open_with_vault(
            &f.root.join("native.sqlite"),
            Arc::new(MemoryVault::default()),
        )
        .unwrap();
        store.codex = f.runtime.clone();
        let result = store.inspect_codex(CodexInspect {
            installation_id: INSTALLATION.into(),
            confirm_local_access: true,
        });
        let error = match result {
            Err(error) => error,
            Ok(inspection) => {
                assert_eq!(inspection["models"][0]["id"], "gpt-fixture");
                assert_eq!(inspection["models"][0]["isDefault"], true);
                let before = f.records().len();
                let error = store
                    .save_codex(CodexSave {
                        models: Default::default(),
                        inspection_id: inspection["inspectionId"].as_str().unwrap().into(),
                        model: "gpt-fixture".into(),
                        accept_local_instructions: true,
                    })
                    .unwrap_err();
                assert_eq!(
                    f.records().len(),
                    before,
                    "unsupported selection spawned verify: {scenario}"
                );
                error
            }
        };
        assert_eq!(error.kind, "unsupported", "{scenario}");
        assert!(error.message.contains("低思考档位"), "{scenario}");
        assert!(store.saved_codex().unwrap().is_none(), "{scenario}");
        assert!(store.metadata().unwrap().is_null(), "{scenario}");
        assert!(!f.records().iter().any(|r| matches!(
            r["request"]["method"].as_str(),
            Some("thread/start" | "turn/start")
        )));
        f.assert_reaped();
    }
}

#[tokio::test]
async fn planner_low_effort_binds_legacy_configuration_proofs_and_model_fingerprints() {
    let f = Fixture::new("tool");
    let store = f.codex_store();
    let old_fingerprint = store.fingerprint().unwrap().unwrap();
    let mut legacy = serde_json::to_value(store.saved_codex().unwrap().unwrap()).unwrap();
    assert_eq!(legacy["plannerEffort"], "low");
    legacy.as_object_mut().unwrap().remove("plannerEffort");
    let db = rusqlite::Connection::open(f.root.join("native.sqlite")).unwrap();
    db.execute(
        "UPDATE codex_config SET configuration=? WHERE id=1",
        [legacy.to_string()],
    )
    .unwrap();
    drop(db);
    let saved = store.saved_codex().unwrap().unwrap();
    assert!(
        saved.planner_effort.is_empty(),
        "old saved configurations remain readable"
    );
    assert_ne!(
        store.fingerprint().unwrap().as_deref(),
        Some(old_fingerprint.as_str())
    );
    assert_eq!(store.metadata().unwrap()["ready"], false);
    let before = f.records().len();
    assert_eq!(f.runtime.verify(&saved).unwrap_err().kind, "unsupported");
    assert_eq!(
        f.runtime
            .run(&saved, &f.request(), f.runtime.job())
            .unwrap_err()
            .kind,
        "unsupported"
    );
    assert_eq!(
        f.records().len(),
        before,
        "legacy configuration started an SDK"
    );

    let inspection = store
        .inspect_codex(CodexInspect {
            installation_id: INSTALLATION.into(),
            confirm_local_access: true,
        })
        .unwrap();
    let proof_id = inspection["inspectionId"].as_str().unwrap();
    f.runtime
        .proofs
        .lock()
        .unwrap()
        .get_mut(proof_id)
        .unwrap()
        .saved
        .planner_effort
        .clear();
    let before = f.records().len();
    assert_eq!(
        f.runtime
            .take_proof(proof_id, "gpt-fixture")
            .err()
            .unwrap()
            .kind,
        "unsupported"
    );
    assert_eq!(f.records().len(), before, "legacy proof started an SDK");

    let inspection = store
        .inspect_codex(CodexInspect {
            installation_id: INSTALLATION.into(),
            confirm_local_access: true,
        })
        .unwrap();
    store
        .save_codex(CodexSave {
            models: Default::default(),
            inspection_id: inspection["inspectionId"].as_str().unwrap().into(),
            model: "gpt-fixture".into(),
            accept_local_instructions: true,
        })
        .unwrap();
    assert_eq!(store.metadata().unwrap()["model"], "gpt-fixture");
    assert_eq!(store.metadata().unwrap()["ready"], true);
    assert_ne!(
        store.fingerprint().unwrap().as_deref(),
        Some(old_fingerprint.as_str())
    );
    let mut old_request = f.request();
    old_request.model_fingerprint = old_fingerprint;
    let before = f.records().len();
    assert_eq!(
        store
            .infer_codex(&old_request, &|| true, &AtomicBool::new(false))
            .await
            .unwrap_err()
            .kind,
        "auth"
    );
    // The existing public wrapper gives cancellation precedence to a changed
    // fingerprint after the await; do not change that priority for this profile.
    assert_eq!(
        Arc::new(store)
            .infer(old_request, || true)
            .await
            .unwrap_err()
            .kind,
        "process"
    );
    assert_eq!(
        f.records().len(),
        before,
        "old policy fingerprint started an SDK"
    );
    f.assert_reaped();
}

#[test]
fn planner_low_effort_must_survive_effective_configuration_checks_before_context() {
    let f = Fixture::new("tool");
    let saved = f.saved();
    for scenario in ["planner-effective-high", "planner-effective-missing"] {
        f.scenario(scenario);
        for error in [
            f.runtime.inspect(INSTALLATION).unwrap_err(),
            f.runtime.verify(&saved).unwrap_err(),
            f.runtime
                .run(&saved, &f.request(), f.runtime.job())
                .unwrap_err(),
        ] {
            assert_eq!(error.kind, "unsupported", "{scenario}");
            assert!(error.message.contains("有效配置"), "{scenario}");
        }
        assert!(!f.records().iter().any(|r| matches!(
            r["request"]["method"].as_str(),
            Some("thread/start" | "turn/start")
        )));
        f.assert_reaped();
    }
}

#[test]
fn quarantine_after_simulated_unconfirmed_cleanup_blocks_proofs_ready_and_every_sdk_entry() {
    // Both one-shot and stdio acknowledgement failures are simulated only after
    // the real project-owned child and all pipe threads have safely exited.
    for ordinal in [1, 2] {
        let f = Fixture::new("tool");
        let store = f.codex_store();
        let saved = store.saved_codex().unwrap().unwrap();
        let proof = f.runtime.inspect(INSTALLATION).unwrap();
        assert_eq!(store.internal_metadata().unwrap()["ready"], true);
        f.runtime.fence.simulate_unconfirmed_cleanup_on(ordinal);
        let error = f.runtime.inspect(INSTALLATION).unwrap_err();
        assert_eq!(error.kind, "unsupported");
        assert!(error.message.contains("本次运行已隔离"));
        let spawns = f.runtime.fence.spawn_count();
        assert!(!f.runtime.healthy());
        assert_eq!(store.internal_metadata().unwrap()["ready"], false);
        assert!(f.runtime.inspect(INSTALLATION).is_err());
        assert!(f.runtime.verify(&saved).is_err());
        assert!(
            f.runtime
                .run(&saved, &f.request(), f.runtime.job())
                .is_err()
        );
        assert!(
            f.runtime
                .take_proof(proof["inspectionId"].as_str().unwrap(), "gpt-fixture")
                .is_err()
        );
        assert!(
            store
                .save_codex(CodexSave {
                    models: Default::default(),
                    inspection_id: proof["inspectionId"].as_str().unwrap().into(),
                    model: "gpt-fixture".into(),
                    accept_local_instructions: true,
                })
                .is_err()
        );
        let mut request = f.request();
        request.model_fingerprint = store.fingerprint().unwrap().unwrap();
        let executor = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let error = executor
            .block_on(store.infer_codex(&request, &|| true, &AtomicBool::new(false)))
            .unwrap_err();
        assert_eq!(error.kind, "unsupported");
        assert!(error.message.contains("本次运行已隔离"));
        f.runtime.invalidate();
        assert!(
            !f.runtime.healthy(),
            "invalidating configuration reset quarantine"
        );
        assert_eq!(f.runtime.fence.spawn_count(), spawns);
        assert_eq!(
            f.runtime.detect()["installations"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert!(!f.records().iter().any(|r| matches!(
            r["request"]["method"].as_str(),
            Some("thread/start" | "turn/start")
        )));
        f.assert_reaped();
        // This is a fresh runtime object, analogous to a new native lifecycle;
        // acquiring a new InstallationGuard on the old runtime cannot reset it.
        let mut fresh = CodexRuntime::new(f.root.clone());
        fresh.fixture = f.runtime.fixture.clone();
        assert_eq!(fresh.inspect(INSTALLATION).unwrap()["compatible"], true);
        assert!(!f.runtime.healthy());
        f.assert_reaped();
    }
}

#[test]
fn quarantine_does_not_follow_confirmed_success_cancel_or_partial_setup_or_revoke_api() {
    let f = Fixture::new("final");
    let saved = f.saved();
    assert!(f.runtime.run(&saved, &f.request(), f.runtime.job()).is_ok());
    f.runtime.fence.simulate_partial_setup_failure();
    assert!(f.runtime.inspect(INSTALLATION).is_err());
    assert!(f.runtime.healthy());
    f.runtime.inspect(INSTALLATION).unwrap();
    f.scenario("hang");
    let offset = f.records().len();
    let stop = f.runtime.job();
    let worker_stop = stop.clone();
    let runtime = f.runtime.clone();
    let request = f.request();
    let worker = std::thread::spawn(move || runtime.run(&saved, &request, worker_stop));
    let deadline = Instant::now() + Duration::from_secs(3);
    while !f
        .records()
        .iter()
        .skip(offset)
        .any(|r| r["request"]["method"] == "turn/start")
    {
        assert!(Instant::now() < deadline, "mock turn was not started");
        std::thread::sleep(Duration::from_millis(5));
    }
    stop.store(true, Ordering::SeqCst);
    assert!(worker.join().unwrap().is_err());
    drop(stop);
    assert!(f.runtime.healthy());
    f.assert_reaped();
    f.scenario("final");
    f.runtime.inspect(INSTALLATION).unwrap();
    let vault = Arc::new(MemoryVault::default());
    let mut store = ModelStore::open_with_vault(&f.root.join("api-native.sqlite"), vault).unwrap();
    store.codex = f.runtime.clone();
    store
        .save(ModelSave {
            models: Default::default(),
            protocol: "openai-responses".into(),
            endpoint: "https://fixture.example/v1".into(),
            model: "api-fixture".into(),
            api_key: Some("memory-only-private-api-key".into()),
        })
        .unwrap();
    let before = store.internal_metadata().unwrap();
    let fingerprint = store.fingerprint().unwrap().unwrap();
    f.runtime.fence.simulate_unconfirmed_cleanup_on(1);
    assert!(f.runtime.inspect(INSTALLATION).is_err());
    assert_eq!(before, store.internal_metadata().unwrap());
    assert_eq!(
        &*store
            .inference_secret(&fingerprint, &Default::default(), || Ok(()))
            .unwrap()
            .1,
        b"memory-only-private-api-key"
    );
    f.assert_reaped();
}

#[test]
fn quarantine_discards_an_inflight_buffered_tool_plan_and_prevents_further_spawn() {
    let f = Fixture::new("hold-final-account");
    let saved = f.saved();
    let runtime = f.runtime.clone();
    let request = f.request();
    let worker = std::thread::spawn(move || runtime.run(&saved, &request, runtime.job()));
    let deadline = Instant::now() + Duration::from_secs(3);
    while !f.root.join("buffered-plan-ready").exists() {
        assert!(
            Instant::now() < deadline,
            "mock did not reach buffered result verification"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    f.scenario("final");
    f.runtime.fence.simulate_unconfirmed_cleanup_on(1);
    assert!(f.runtime.inspect(INSTALLATION).is_err());
    let error = worker.join().unwrap().unwrap_err();
    assert_eq!(error.kind, "unsupported");
    assert!(error.message.contains("本次运行已隔离"));
    let spawns = f.runtime.fence.spawn_count();
    assert!(f.runtime.inspect(INSTALLATION).is_err());
    assert_eq!(f.runtime.fence.spawn_count(), spawns);
    f.assert_reaped();
}

#[test]
fn codex_178_alpha5_wire_requires_exact_version_and_explicit_daybreak_opt_out() {
    let f = Fixture::new("tool");
    let saved = f.saved();
    let mut previous_version = saved.clone();
    previous_version.version = "0.171.0-alpha.13.2".into();
    let before = f.records().len();
    assert!(f.runtime.verify(&previous_version).is_err());
    assert_eq!(
        f.records().len(),
        before,
        "old proof must not start a mock process"
    );
    let reply = f
        .runtime
        .run(&saved, &f.request(), f.runtime.job())
        .unwrap();
    assert_eq!(reply["usage"]["totalTokens"], 14);
    let records = f.records();
    let thread = records
        .iter()
        .find(|record| record["request"]["method"] == "thread/start")
        .unwrap();
    let params = &thread["request"]["params"];
    assert_eq!(params["daybreakProgramPropagationEnrolled"], false);
    assert!(params.get("daybreakEnabled").is_none());
    assert_eq!(params["ephemeral"], true);
    assert_eq!(params["runtimeWorkspaceRoots"], json!([]));
    assert_eq!(params["selectedCapabilityRoots"], json!([]));
    assert_eq!(params["approvalPolicy"], "never");
    assert_eq!(params["sandbox"], "read-only");
    f.assert_reaped();

    for scenario in [
        "startup-previous-version",
        "initialize-previous-version",
        "startup-near-version",
        "initialize-near-version",
    ] {
        let rejected = Fixture::new(scenario);
        assert!(
            rejected.runtime.inspect(INSTALLATION).is_err(),
            "{scenario}"
        );
        assert!(!rejected.records().iter().any(|record| {
            matches!(
                record["request"]["method"].as_str(),
                Some("thread/start" | "turn/start")
            )
        }));
        rejected.assert_reaped();
    }
}

#[test]
fn actual_stdio_only_captures_first_dynamic_call_then_interrupts_reaps_and_returns_usage() {
    let f = Fixture::new("tool");
    let saved = f.saved();
    f.runtime.verify(&saved).unwrap();
    let request = f.request();
    let reply = f.runtime.run(&saved, &request, f.runtime.job()).unwrap();
    assert_eq!(reply["message"]["toolCalls"].as_array().unwrap().len(), 1);
    assert_eq!(reply["usage"]["totalTokens"], 14);
    assert!(reply.to_string().find("fixture-user").is_none());
    assert!(
        !reply
            .to_string()
            .contains("SDK private cancellation fixture")
    );
    let records = f.records();
    assert_eq!(
        records
            .iter()
            .filter(|r| r["request"]["method"] == "turn/interrupt")
            .count(),
        1
    );
    assert!(
        !records.iter().any(|r| r["request"]["id"] == "tool-request"),
        "native answered dynamic tool rather than handing plan to Vesivo"
    );
    f.assert_reaped();
    f.scenario("final");
    let mut next = f.request();
    let call: ToolCall = serde_json::from_value(reply["message"]["toolCalls"][0].clone()).unwrap();
    next.messages.push(Message {
        role: "assistant".into(),
        content: None,
        tool_calls: vec![call.clone()],
        tool_call_id: None,
    });
    next.messages.push(Message {
        role: "tool".into(),
        content: Some("Verified source material.".into()),
        tool_calls: vec![],
        tool_call_id: Some(call.id),
    });
    let final_reply = f.runtime.run(&saved, &next, f.runtime.job()).unwrap();
    assert_eq!(final_reply["message"]["content"], "Done.");
    let records = f.records();
    let input = records
        .iter()
        .rev()
        .find(|r| r["request"]["method"] == "turn/start")
        .unwrap();
    assert!(
        input["request"]["params"]["input"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Verified source material.")
    );
    f.assert_reaped();
}
#[test]
fn cancel_output_requires_our_enqueued_interrupt_and_the_exact_pending_call() {
    let f = Fixture::new("tool");
    let saved = f.saved();
    for (scenario, phase, reason) in [
        ("cancel-no-tool", "等待事件", "收到不符合约定的请求或事件"),
        ("cancel-early", "等待事件", "收到不符合约定的请求或事件"),
        (
            "cancel-forged-state",
            "等待事件",
            "收到不符合约定的请求或事件",
        ),
        (
            "cancel-wrong-call",
            "等待事件",
            "收到不符合约定的请求或事件",
        ),
        (
            "cancel-wrong-thread",
            "等待事件",
            "收到不符合约定的请求或事件",
        ),
        (
            "cancel-wrong-turn",
            "等待事件",
            "收到不符合约定的请求或事件",
        ),
        (
            "cancel-camel-call",
            "等待事件",
            "收到不符合约定的请求或事件",
        ),
        (
            "cancel-output-shape",
            "等待事件",
            "收到不符合约定的请求或事件",
        ),
        ("cancel-duplicate", "等待事件", "收到不符合约定的请求或事件"),
        ("cancel-after-end", "结束核对", "收到不符合约定的请求或事件"),
        ("wrong-terminal", "结束核对", "工具调用结束状态不符合约定"),
    ] {
        f.scenario(scenario);
        let offset = f.records().len();
        let error = f
            .runtime
            .run(&saved, &f.request(), f.runtime.job())
            .unwrap_err();
        assert_eq!(error.kind, "protocol", "{scenario}");
        assert_eq!(
            error.message,
            format!("本机 Codex 在{phase}阶段{reason}，计划未执行。"),
            "{scenario}"
        );
        assert!(
            !f.records()
                .iter()
                .skip(offset)
                .any(|r| { r["request"]["id"] == "tool-request" })
        );
        assert!(f.runtime.healthy(), "{scenario}");
        f.assert_reaped();
    }
}
#[test]
fn cancel_output_body_and_forged_metadata_never_become_plan_or_usage_evidence() {
    let f = Fixture::new("tool");
    let request = f.request();
    let tool = json!({"id":"tool-request","method":"item/tool/call","params":{"threadId":"thread_fixture","turnId":"turn_fixture","callId":"call_fixture","namespace":null,"tool":"documents_search","arguments":{"query":"approved document"}}});
    let completed = json!({"method":"rawResponse/completed","params":{"threadId":"thread_fixture","turnId":"turn_fixture","responseId":"resp_fixture","usage":{"inputTokens":10,"outputTokens":4,"totalTokens":14}}});
    let output = json!({"method":"rawResponseItem/completed","params":{"threadId":"thread_fixture","turnId":"turn_fixture","interrupt_enqueued":true,"completion_seen":true,"usage":{"totalTokens":999},"item":{"type":"function_call_output","call_id":"call_fixture","success":true,"interrupted":true,"output":"SDK private cancellation fixture"}}});
    let mut before_enqueue = TurnResult::new("thread_fixture", "turn_fixture", &request);
    before_enqueue.consume(&tool).unwrap();
    before_enqueue.consume(&completed).unwrap();
    assert!(before_enqueue.consume(&output).is_err());
    assert!(!before_enqueue.interrupt_enqueued);
    assert!(!before_enqueue.cancel_output_seen);

    let mut missing_usage = TurnResult::new("thread_fixture", "turn_fixture", &request);
    missing_usage.consume(&tool).unwrap();
    // Simulate the local send state only, to prove payload flags cannot supply
    // the separate complete provider accounting requirement.
    missing_usage.interrupt_enqueued = true;
    assert!(missing_usage.consume(&output).is_err());
    assert!(missing_usage.usage.is_none());

    let mut owned = TurnResult::new("thread_fixture", "turn_fixture", &request);
    owned.consume(&tool).unwrap();
    owned.consume(&completed).unwrap();
    owned.interrupt_enqueued = true;
    owned.consume(&output).unwrap();
    owned.consume(&json!({"method":"turn/completed","params":{"threadId":"thread_fixture","turn":{"id":"turn_fixture","status":"interrupted"}}})).unwrap();
    let reply = owned.finish().unwrap();
    assert_eq!(
        reply["usage"],
        json!({"promptTokens":10,"completionTokens":4,"totalTokens":14})
    );
    assert_eq!(reply["message"]["toolCalls"][0]["name"], "documents_search");
    assert_eq!(
        reply["message"]["toolCalls"][0]["arguments"],
        json!({"query":"approved document"})
    );
    assert!(
        !reply
            .to_string()
            .contains("SDK private cancellation fixture")
    );
    assert!(reply["message"]["content"].is_null());
}
#[test]
fn catalog_instruction_wire_contract_covers_save_verify_and_run() {
    let f = Fixture::new("tool");
    let store = f.codex_store();
    let saved = store.saved_codex().unwrap().unwrap();
    f.runtime.verify(&saved).unwrap();
    let reply = f
        .runtime
        .run(&saved, &f.request(), f.runtime.job())
        .unwrap();
    assert_eq!(reply["usage"]["totalTokens"], 14);
    let records = f.records();
    assert!(
        records
            .iter()
            .any(|record| record["request"]["catalogContract"] == "accepted-empty-legacy")
    );
    let thread = records
        .iter()
        .find(|record| record["request"]["method"] == "thread/start")
        .unwrap();
    assert!(
        thread["request"]["params"]["baseInstructions"]
            .as_str()
            .unwrap()
            .contains("Use only the authorized task material.")
    );
    assert!(
        thread["request"]["params"]["developerInstructions"]
            .as_str()
            .unwrap()
            .contains("Vesivo owns execution")
    );
    f.assert_reaped();
    // The first mutation reconstructs the exact previous wire shape: null
    // model_messages and no legacy field. Empty Some("") must pass instead.
    for scenario in [
        "catalog-missing-instructions",
        "catalog-null-instructions",
        "catalog-invalid-instructions",
    ] {
        f.scenario(scenario);
        let offset = f.records().len();
        let error = f.runtime.verify(&saved).unwrap_err();
        assert_eq!(error.kind, "unsupported");
        assert!(error.message.contains("启动探测报告错误"));
        let error = f
            .runtime
            .run(&saved, &f.request(), f.runtime.job())
            .unwrap_err();
        assert_eq!(error.kind, "unsupported");
        assert!(error.message.contains("启动探测报告错误"));
        let records = f.records();
        assert!(
            records
                .iter()
                .skip(offset)
                .all(|record| record["request"]["method"] == "startup/check"
                    && record["request"]["catalogContract"] == "rejected")
        );
        f.assert_reaped();
    }
}
#[test]
fn run_stop_diagnostics_classify_deadlines_by_local_phase() {
    let f = Fixture::new("tool");
    let saved = f.saved();
    for (scenario, phase, acknowledged) in [
        ("process-hang:account/read", "准备上下文", false),
        ("hang", "等待事件", true),
    ] {
        f.scenario(scenario);
        let offset = f.records().len();
        let mut request = f.request();
        request.timeout_ms = 1000;
        let error = f
            .runtime
            .run(&saved, &request, f.runtime.job())
            .unwrap_err();
        assert_eq!(error.kind, "process");
        assert!(
            error.message.contains(phase),
            "{scenario}: {}",
            error.message
        );
        assert!(error.message.contains("达到本轮时限"), "{scenario}");
        assert!(!error.message.contains("原因未确认"));
        let records = f.records();
        assert_eq!(
            records
                .iter()
                .skip(offset)
                .any(|record| record["request"]["method"] == "turn/start"),
            acknowledged
        );
        if !acknowledged {
            assert!(
                !records
                    .iter()
                    .skip(offset)
                    .any(|record| record["request"]["method"] == "thread/start")
            );
        }
        assert!(f.runtime.healthy());
        f.assert_reaped();
    }
}
#[test]
fn run_stop_diagnostics_keep_other_stops_unknown_in_each_local_phase() {
    let f = Fixture::new("tool");
    let saved = f.saved();
    for (scenario, phase) in [
        ("process-eof:account/read", "准备上下文"),
        ("process-eof:thread/start", "创建会话"),
        ("process-eof:turn/start", "启动本轮"),
        ("exit-before-usage", "等待事件"),
        ("process-eof-final-account", "结束核对"),
    ] {
        f.scenario(scenario);
        let error = f
            .runtime
            .run(&saved, &f.request(), f.runtime.job())
            .unwrap_err();
        assert_eq!(error.kind, "process");
        assert!(
            error.message.contains(phase),
            "{scenario}: {}",
            error.message
        );
        assert!(error.message.contains("原因未确认"), "{scenario}");
        assert!(!error.message.contains("达到本轮时限"));
        assert!(f.runtime.healthy());
        f.assert_reaped();
    }
    f.scenario("final");
    assert!(f.runtime.run(&saved, &f.request(), f.runtime.job()).is_ok());
    f.assert_reaped();
}
#[test]
fn run_protocol_diagnostics_classify_rejected_sequences_without_releasing_tools() {
    let f = Fixture::new("tool");
    let saved = f.saved();
    for (scenario, phase, reason) in [
        ("duplicate-tool", "等待事件", "收到第二个动态工具调用"),
        ("wrong-thread", "等待事件", "收到不符合约定的请求或事件"),
        ("wire-shape", "等待事件", "收到不符合约定的请求或事件"),
        ("missing-usage", "等待事件", "未收到完整且相容的用量"),
        ("contradictory-usage", "等待事件", "未收到完整且相容的用量"),
        ("missing-completion", "等待事件", "缺少完成事件"),
        ("double-completion", "等待事件", "收到重复完成事件"),
        ("wrong-terminal", "结束核对", "工具调用结束状态不符合约定"),
        ("event-limit", "等待事件", "超过事件数量上限"),
        ("byte-limit", "等待事件", "超过消息字节上限"),
        ("oversize", "等待事件", "超过消息字节上限"),
    ] {
        f.scenario(scenario);
        let offset = f.records().len();
        let error = f
            .runtime
            .run(&saved, &f.request(), f.runtime.job())
            .unwrap_err();
        assert_eq!(error.kind, "protocol", "{scenario}: {}", error.message);
        assert_eq!(
            error.message,
            format!("本机 Codex 在{phase}阶段{reason}，计划未执行。"),
            "{scenario}"
        );
        assert!(!f.records().iter().skip(offset).any(|r| {
            r["request"]["id"] == "tool-request" || r["request"]["id"] == "tool-request-second"
        }));
        assert!(f.runtime.healthy(), "{scenario}");
        f.assert_reaped();
    }
    // Protocol refusal with confirmed teardown does not quarantine later work.
    f.scenario("tool");
    assert!(f.runtime.run(&saved, &f.request(), f.runtime.job()).is_ok());
    f.assert_reaped();
}
#[test]
fn run_protocol_diagnostics_locate_rpc_boundaries_and_late_duplicate_completion() {
    let f = Fixture::new("tool");
    let saved = f.saved();
    for (scenario, phase, reason) in [
        (
            "rpc-error:account/read",
            "准备上下文",
            "收到不符合约定的请求或事件",
        ),
        (
            "rpc-error:thread/start",
            "创建会话",
            "收到不符合约定的请求或事件",
        ),
        (
            "rpc-error:turn/start",
            "启动本轮",
            "收到不符合约定的请求或事件",
        ),
        ("late-duplicate-completion", "结束核对", "收到重复完成事件"),
    ] {
        f.scenario(scenario);
        let error = f
            .runtime
            .run(&saved, &f.request(), f.runtime.job())
            .unwrap_err();
        assert_eq!(error.kind, "protocol", "{scenario}");
        assert_eq!(
            error.message,
            format!("本机 Codex 在{phase}阶段{reason}，计划未执行。"),
            "{scenario}"
        );
        assert!(!error.message.contains("private-protocol-marker"));
        assert!(f.runtime.healthy());
        f.assert_reaped();
    }
}
#[test]
fn run_protocol_diagnostics_use_only_the_exact_static_bridge_allowlist() {
    let mut messages = BTreeSet::new();
    for (phase, label) in [
        (RunPhase::PreContext, "准备上下文"),
        (RunPhase::ThreadStart, "创建会话"),
        (RunPhase::TurnStart, "启动本轮"),
        (RunPhase::Stream, "等待事件"),
        (RunPhase::FinalCheck, "结束核对"),
    ] {
        for (reason, suffix) in [
            (ProtocolReason::DynamicSecondCall, "收到第二个动态工具调用"),
            (ProtocolReason::Shape, "收到不符合约定的请求或事件"),
            (ProtocolReason::Usage, "未收到完整且相容的用量"),
            (ProtocolReason::CompletionMissing, "缺少完成事件"),
            (ProtocolReason::CompletionRepeated, "收到重复完成事件"),
            (ProtocolReason::Terminal, "工具调用结束状态不符合约定"),
            (ProtocolReason::EventLimit, "超过事件数量上限"),
            (ProtocolReason::ByteLimit, "超过消息字节上限"),
        ] {
            let error = phase.annotate(protocol_error(reason));
            assert_eq!(error.kind, "protocol");
            assert_eq!(
                error.message,
                format!("本机 Codex 在{label}阶段{suffix}，计划未执行。")
            );
            assert!(messages.insert(error.message));
        }
    }
    assert_eq!(messages.len(), 40);
    // Unknown text and non-protocol errors are not reclassified as diagnostic
    // evidence. The worker separately refuses to forward unknown error text.
    for kind in ["protocol", "unsupported", "conflict", "auth", "storage"] {
        let error = RunPhase::Stream.annotate(NativeError::new(kind, "private-protocol-marker"));
        assert_eq!(error.kind, kind);
        assert_eq!(error.message, "private-protocol-marker");
    }
}
#[test]
fn projected_tool_configuration_rejects_missing_conflicting_or_untrusted_evidence() {
    for child in ["update_plan", "experimental_request_user_input"] {
        for mutation in [
            "origin-missing",
            "origin-short-key",
            "origin-name",
            "origin-version",
            "disabled-session",
            "duplicate-session",
            "not-first-session",
            "empty-session-version",
            "invalid-session-config",
            "raw-missing",
            "raw-true",
            "raw-string",
            "tools-null",
            "child-null",
            "child-type",
            "child-without-enabled",
            "child-true",
            "other-override-missing",
        ] {
            let scenario = format!("projection:{mutation}:{child}");
            let f = Fixture::new(&scenario);
            let error = f.runtime.inspect(INSTALLATION).unwrap_err();
            assert_eq!(error.kind, "unsupported", "{scenario}");
            assert!(error.message.contains("有效配置"), "{scenario}");
            assert!(!f.records().iter().any(|r| {
                matches!(
                    r["request"]["method"].as_str(),
                    Some("thread/start" | "turn/start")
                )
            }));
            f.assert_reaped();
        }
    }
}
#[test]
fn projected_tool_configuration_is_enforced_by_saved_verification_and_inference() {
    let f = Fixture::new("tool");
    // The normal mock follows the official ToolsV2 projection, so this proof
    // requires both missing subitems to be backed by their raw session origins.
    let saved = f.saved();
    for child in ["update_plan", "experimental_request_user_input"] {
        for mutation in [
            "origin-missing",
            "origin-version",
            "disabled-session",
            "child-null",
        ] {
            let scenario = format!("projection:{mutation}:{child}");
            f.scenario(&scenario);
            let error = f.runtime.verify(&saved).unwrap_err();
            assert_eq!(error.kind, "unsupported", "verify {scenario}");
            assert!(error.message.contains("有效配置"), "verify {scenario}");
            let error = f
                .runtime
                .run(&saved, &f.request(), f.runtime.job())
                .unwrap_err();
            assert_eq!(error.kind, "unsupported", "run {scenario}");
            assert!(error.message.contains("有效配置"), "run {scenario}");
            f.assert_reaped();
        }
    }
    assert!(!f.records().iter().any(|r| {
        matches!(
            r["request"]["method"].as_str(),
            Some("thread/start" | "turn/start")
        )
    }));
}
#[test]
fn raw_usage_before_tool_is_supported_and_counterfeit_or_missing_usage_never_releases_a_plan() {
    for scenario in [
        "usage-first",
        "resist-term",
        "exit-before-usage",
        "missing-usage",
        "contradictory-usage",
        "double-completion",
        "duplicate-tool",
        "unknown-tool",
        "wrong-thread",
        "auth-change",
        "oversize",
    ] {
        let f = Fixture::new(scenario);
        let saved = f.saved();
        let result = f.runtime.run(&saved, &f.request(), f.runtime.job());
        if scenario == "usage-first" || scenario == "resist-term" {
            assert!(result.is_ok(), "{scenario}: {result:?}")
        } else {
            assert!(result.is_err(), "accepted {scenario}")
        }
        f.assert_reaped();
    }
}
#[test]
fn incompatible_version_extra_mcp_and_unknown_managed_layers_never_create_a_thread() {
    for scenario in [
        "wrong-version",
        "extra-mcp",
        "managed-layer",
        "managed-startup",
        "managed-race",
        "capability-discovery",
        "routing-config",
        "routing-requirements",
        "setup-account-change",
    ] {
        let f = Fixture::new(scenario);
        assert!(
            f.runtime.inspect(INSTALLATION).is_err(),
            "accepted {scenario}"
        );
        assert!(
            !f.records()
                .iter()
                .any(|r| r["request"]["method"] == "thread/start")
        );
        f.assert_reaped();
    }
}
#[test]
fn setup_stage_errors_are_static_specific_and_never_send_context() {
    for (scenario, expected) in [
        ("startup-error", "启动探测报告错误"),
        ("wrong-version", "启动探测的版本"),
        ("startup-requirements-shape", "启动探测的要求信息不兼容"),
        ("managed-startup", "受管启动限制"),
        ("initialize-agent-missing", "初始化未提供兼容的代理信息"),
        ("initialize-version", "初始化的代理版本"),
        ("extra-mcp", "有效配置"),
        ("subject-missing", "账号主体或工作区路由字段"),
    ] {
        let f = Fixture::new(scenario);
        let error = f.runtime.inspect(INSTALLATION).unwrap_err();
        assert_eq!(error.kind, "unsupported", "{scenario}");
        assert!(
            error.message.contains(expected),
            "{scenario}: {}",
            error.message
        );
        assert!(!error.message.contains("private-stage-marker"));
        assert!(!f.records().iter().any(|r| {
            matches!(
                r["request"]["method"].as_str(),
                Some("thread/start" | "turn/start")
            )
        }));
        f.assert_reaped();
    }
}
#[test]
fn process_setup_failures_keep_kind_and_report_the_static_stage() {
    for (method, expected) in [
        ("startup", "启动探测连接"),
        ("initialize", "初始化连接"),
        ("account/read", "账号核对连接"),
        ("config/read", "有效配置读取连接"),
        ("configRequirements/read", "要求核对连接"),
        ("model/list", "模型列表读取连接"),
    ] {
        let f = Fixture::new(&format!("process-eof:{method}"));
        let error = f.runtime.inspect(INSTALLATION).unwrap_err();
        assert_eq!(error.kind, "process");
        assert!(
            error.message.contains(expected),
            "{method}: {}",
            error.message
        );
        assert!(!f.records().iter().any(|r| {
            matches!(
                r["request"]["method"].as_str(),
                Some("thread/start" | "turn/start")
            )
        }));
        f.assert_reaped();
    }
}
#[test]
fn routing_refresh_is_checked_after_account_read_and_setup_identity_changes_stop_before_context() {
    for scenario in [
        "routing-config",
        "routing-requirements",
        "setup-account-change",
        "thread-account-change",
    ] {
        let f = Fixture::new("final");
        let saved = f.saved();
        f.scenario(scenario);
        assert!(
            f.runtime.verify(&saved).is_err() || scenario == "thread-account-change",
            "accepted verify {scenario}"
        );
        assert!(
            f.runtime
                .run(&saved, &f.request(), f.runtime.job())
                .is_err(),
            "accepted turn {scenario}"
        );
        let records = f.records();
        assert!(
            !records
                .iter()
                .any(|v| v["request"]["method"] == "turn/start"),
            "sent context after {scenario}"
        );
        if scenario != "thread-account-change" {
            assert!(
                !records
                    .iter()
                    .any(|v| v["request"]["method"] == "thread/start"),
                "created thread after {scenario}"
            );
        }
        f.assert_reaped();
    }
    let f = Fixture::new("routing-ready");
    let saved = f.saved();
    let reply = f
        .runtime
        .run(&saved, &f.request(), f.runtime.job())
        .unwrap();
    assert_eq!(reply["usage"]["totalTokens"], 14);
    f.assert_reaped();
}
#[test]
fn existing_api_login_is_reported_without_login_or_logout_requests() {
    let f = Fixture::new("api-key");
    let response = f.runtime.inspect(INSTALLATION).unwrap();
    assert_eq!(response["authState"], "api_key");
    assert_eq!(response["compatible"], false);
    assert!(!f.records().iter().any(|v| {
        v["request"]["method"]
            .as_str()
            .is_some_and(|s| s.contains("login") || s.contains("logout") || s == "thread/start")
    }));
    f.assert_reaped();
}
#[test]
fn process_timeout_cancellation_and_builtin_instruction_drift_reap_owned_processes() {
    let f = Fixture::new("hang");
    let saved = f.saved();
    let mut request = f.request();
    request.timeout_ms = 1000;
    let start = Instant::now();
    assert!(f.runtime.run(&saved, &request, f.runtime.job()).is_err());
    assert!(start.elapsed() < Duration::from_secs(3));
    f.assert_reaped();
    let stop = f.runtime.job();
    let worker_stop = stop.clone();
    let runtime = f.runtime.clone();
    let saved2 = saved.clone();
    let request = f.request();
    let handle = std::thread::spawn(move || runtime.run(&saved2, &request, worker_stop));
    std::thread::sleep(Duration::from_millis(150));
    stop.store(true, Ordering::SeqCst);
    assert!(handle.join().unwrap().is_err());
    drop(stop);
    f.assert_reaped();
    let (_, home) = f.runtime.fixture.as_ref().unwrap();
    fs::write(
        home.join("AGENTS.md"),
        "Synthetic ignored global instruction.",
    )
    .unwrap();
    let mut saved = saved;
    saved.instruction_sources[0].sha256 = "0".repeat(64);
    assert!(
        f.runtime
            .run(&saved, &f.request(), f.runtime.job())
            .is_err()
    );
}
#[test]
fn startup_profile_disables_all_registered_utility_authorities_and_sanitizes_model_catalog() {
    let f = Fixture::new("final");
    let (_, home) = f.runtime.fixture.as_ref().unwrap();
    fs::write(
        home.join("config.toml"),
        "[features]\nexecutor_capability_discovery=true\nexecutor_capability_discovery_v2=true\n",
    )
    .unwrap();
    let before = f.runtime.preflight(INSTALLATION).unwrap();
    let scratch = Scratch::new(&f.root).unwrap();
    let (args, settings) = profile(&before, &scratch, Some("gpt-fixture")).unwrap();
    assert_eq!(settings["cli_auth_credentials_store"], "file");
    assert!(args.contains(&"--strict-config".into()));
    assert!(!args.contains(&"--remote-control-disabled".into()));
    for key in [
        "features.shell_tool",
        "features.plugins",
        "features.hooks",
        "features.apps",
        "features.code_mode",
        "features.memories",
        "features.multi_agent_v2",
        "features.current_time_reminder",
        "features.token_budget",
        "features.sleep_tool",
        "features.request_permissions_tool",
        "features.executor_capability_discovery",
        "features.executor_capability_discovery_v2",
        "tools.update_plan.enabled",
        "tools.experimental_request_user_input.enabled",
    ] {
        assert_eq!(settings[key], false, "{key}");
    }
    let catalog: Value =
        serde_json::from_slice(&fs::read(scratch.path.join("models.json")).unwrap()).unwrap();
    let model = &catalog["models"][0];
    assert_eq!(model["shell_type"], "disabled");
    assert!(model["apply_patch_tool_type"].is_null());
    assert_eq!(model["experimental_supported_tools"], json!([]));
    assert!(model["model_messages"].is_null());
    scratch.close().unwrap();
}
#[test]
fn remote_control_is_disabled_in_child_environment_without_unsupported_cli_flag() {
    let f = Fixture::new("remote-control-env");
    let _saved = f.saved();
    let launches = fs::read_to_string(f.root.join("launches.jsonl")).unwrap();
    let launches: Vec<Value> = launches
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(
        launches.len(),
        2,
        "startup probe and stdio must both be covered"
    );
    for launch in launches {
        let expected = crate::codex_tls::Guard::acquire(&f.root.join("codex-home")).unwrap();
        assert_eq!(
            launch["caFile"].as_str(),
            Some(expected.path().to_str().unwrap())
        );
        assert_eq!(launch["sslCertFile"], launch["caFile"]);
        assert_eq!(launch["sslCertDirPresent"], false);
        assert_eq!(launch["remoteControlDisabled"], "1");
        assert_eq!(launch["hostCredentialEnvPresent"], false);
        for (key, suffix) in [
            ("HOME", "home"),
            ("CODEX_HOME", "codex-home"),
            ("XDG_CONFIG_HOME", "config"),
            ("XDG_CACHE_HOME", "cache"),
            ("XDG_DATA_HOME", "data"),
            ("XDG_STATE_HOME", "state"),
            ("TMPDIR", "tmp"),
            ("CFFIXED_USER_HOME", "home"),
        ] {
            assert_eq!(launch["ownedEnv"][key], json!(f.root.join(suffix)));
        }
        let argv = launch["argv"].as_array().unwrap();
        assert!(!argv.iter().any(|arg| arg == "--remote-control-disabled"));
        assert!(!argv.iter().any(|arg| arg == "--remote-control"));
    }
    f.assert_reaped();
}

#[test]
fn uninitialized_owned_inspection_never_claims_sdk_compatibility_or_starts_a_process() {
    let f = Fixture::new("final");
    fs::remove_file(f.root.join("codex-home/installation_id")).unwrap();
    let inspection = f.runtime.inspect(INSTALLATION).unwrap();
    assert_eq!(inspection["compatible"], false);
    assert_eq!(inspection["authState"], "signed_out");
    assert!(inspection["inspectionId"].is_null());
    assert_eq!(
        inspection["instructionSources"],
        serde_json::to_value(instruction_sources()).unwrap()
    );
    assert!(!f.root.join("launches.jsonl").exists());
}
fn wait_login(f: &Fixture, id: &str) -> Value {
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        let state = f.runtime.login_status(id).unwrap();
        if state["status"] != "waiting" {
            return state;
        }
        assert!(Instant::now() < until, "synthetic login did not converge");
        std::thread::sleep(Duration::from_millis(10));
    }
}
#[test]
fn independent_login_uses_sdk_created_id_and_does_not_save_or_ready_the_model() {
    let f = Fixture::new("login-complete");
    let home = f.root.join("codex-home");
    fs::remove_file(home.join(crate::codex_installation::FILE_NAME)).unwrap();
    let public = f.runtime.login_start(INSTALLATION, true).unwrap();
    let id = public["attemptId"].as_str().unwrap();
    assert!(public.get("authUrl").is_none());
    assert!(public.get("token").is_none());
    assert_eq!(
        fs::read_to_string(home.join(crate::codex_installation::FILE_NAME)).unwrap(),
        "00000000-0000-4000-8000-111111111111"
    );
    assert_eq!(wait_login(&f, id)["status"], "complete");
    assert!(f.runtime.ready.lock().unwrap().is_none());
    assert!(f.runtime.proofs.lock().unwrap().is_empty());
    assert!(f.runtime.login_open(id, |_| Ok(())).is_err());
    assert_eq!(f.runtime.login_cancel(id).unwrap()["status"], "complete");
    let calls = f.records();
    assert!(
        calls
            .iter()
            .any(|r| r["request"]["method"] == "account/login/start")
    );
    assert!(!calls.iter().any(|r| matches!(
        r["request"]["method"].as_str(),
        Some("thread/start" | "turn/start" | "account/logout")
    )));
    f.assert_reaped();
}
#[test]
fn independent_login_cancel_reaps_and_late_attempt_cannot_open_or_close_the_current_window() {
    let f = Fixture::new("login-waiting");
    let first = f.runtime.login_start(INSTALLATION, true).unwrap();
    let id = first["attemptId"].as_str().unwrap();
    let mut opened = false;
    f.runtime
        .login_open(id, |url| {
            assert!(url.starts_with("https://auth.openai.com/oauth/authorize?"));
            opened = true;
            Ok(())
        })
        .unwrap();
    assert!(opened);
    assert_eq!(f.runtime.login_cancel(id).unwrap()["status"], "canceled");
    let second = f.runtime.login_start(INSTALLATION, true).unwrap();
    assert!(
        f.runtime
            .login_open::<()>(id, |_| panic!("stale open reached effect"))
            .is_err()
    );
    assert!(
        f.runtime
            .login_close::<()>(id, || panic!("stale close reached effect"))
            .is_err()
    );
    f.runtime
        .login_cancel(second["attemptId"].as_str().unwrap())
        .unwrap();
    assert!(
        f.records()
            .iter()
            .any(|r| r["request"]["method"] == "account/login/cancel")
    );
    f.assert_reaped();
}
#[test]
fn independent_login_rejects_wrong_origin_completion_and_an_unresponsive_cancel() {
    for scenario in ["login-bad-url", "login-wrong-id", "login-hang-cancel"] {
        let f = Fixture::new(scenario);
        let started = f.runtime.login_start(INSTALLATION, true);
        if scenario == "login-bad-url" {
            assert!(started.is_err());
        } else {
            let started = started.unwrap();
            let id = started["attemptId"].as_str().unwrap();
            if scenario == "login-hang-cancel" {
                assert_eq!(f.runtime.login_cancel(id).unwrap()["status"], "failed");
            } else {
                assert_eq!(wait_login(&f, id)["status"], "failed");
            }
        }
        assert!(f.runtime.ready.lock().unwrap().is_none());
        f.assert_reaped();
    }
}
#[test]
fn deleting_model_preserves_only_owned_login_and_clear_configuration_removes_it() {
    let f = Fixture::new("final");
    let store = f.codex_store();
    let auth = f.root.join("codex-home/auth.json");
    fs::write(&auth, b"SYNTHETIC_OWNED_AUTH_ONLY").unwrap();
    store.delete().unwrap();
    assert!(auth.is_file());
    assert!(store.metadata().unwrap().is_null());
    store.delete_all_local_secrets().unwrap();
    assert!(!auth.exists());
    assert!(
        !f.records()
            .iter()
            .any(|r| r["request"]["method"] == "account/logout")
    );
    f.assert_reaped();
}
#[test]
fn shared_saved_codex_is_viewable_but_cannot_touch_a_legacy_instruction_path_or_become_ready() {
    let f = Fixture::new("final");
    let store = f.codex_store();
    let mut legacy = store.saved_codex().unwrap().unwrap();
    legacy.profile = String::new();
    legacy.instruction_sources = vec![InstructionSource {
        path: "/not-opened/host/AGENTS.md".into(),
        sha256: "a".repeat(64),
    }];
    rusqlite::Connection::open(f.root.join("native.sqlite"))
        .unwrap()
        .execute(
            "UPDATE codex_config SET configuration=? WHERE id=1",
            [serde_json::to_string(&legacy).unwrap()],
        )
        .unwrap();
    let count = f.records().len();
    let metadata = store.metadata().unwrap();
    assert_eq!(metadata["profile"], "reconnect-required");
    assert_eq!(metadata["ready"], false);
    assert_eq!(metadata["instructionSources"], json!([]));
    assert!(f.runtime.verify(&legacy).is_err());
    assert_eq!(
        f.records().len(),
        count,
        "legacy check spawned an SDK fixture"
    );
    f.assert_reaped();
}
#[test]
fn transcript_json_escapes_legacy_mentions_without_changing_any_original_text() {
    let original=Message{role:"user".into(),content:Some("$private_skill @plugin://app [链接](mcp://server/path) https://example.invalid/文档\n`const price = '$5';`\n原文是字面 \\u0024 和 \\u002f，不是美元转义。".into()),tool_calls:vec![],tool_call_id:None};
    let encoded = encode_transcript(&[&original]).unwrap();
    let decoded: Value = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded, serde_json::to_value([original]).unwrap());
    for marker in ["$", "@", "/", "(", ")"] {
        assert!(
            !encoded.contains(marker),
            "legacy mention marker leaked: {marker}"
        );
    }
    let f = Fixture::new("final");
    let saved = f.saved();
    let mut request = f.request();
    request.messages = serde_json::from_value(decoded).unwrap();
    f.runtime.run(&saved, &request, f.runtime.job()).unwrap();
    let input = f
        .records()
        .into_iter()
        .find(|v| v["request"]["method"] == "turn/start")
        .unwrap();
    let raw = input["request"]["params"]["input"][0]["text"]
        .as_str()
        .unwrap();
    let body = raw
        .strip_prefix("Current authorized Vesivo transcript JSON:\n")
        .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(body).unwrap(),
        serde_json::to_value(&request.messages).unwrap()
    );
    assert!(!raw.contains('$') && !raw.contains('@') && !raw.contains('/'));
}
#[test]
fn unchanged_codex_recheck_preserves_binding_only_after_fresh_proof() {
    let f = Fixture::new("final");
    let original = f.codex_store().fingerprint().unwrap().unwrap();
    *f.runtime.ready.lock().unwrap() = None;
    let mut store = ModelStore::open_with_vault(
        &f.root.join("native.sqlite"),
        Arc::new(MemoryVault::default()),
    )
    .unwrap();
    store.codex = f.runtime.clone();
    let save = |proof: &str| {
        store.save_codex(CodexSave {
            models: Default::default(),
            inspection_id: proof.into(),
            model: "gpt-fixture".into(),
            accept_local_instructions: true,
        })
    };
    let inspect = || {
        store
            .inspect_codex(CodexInspect {
                installation_id: INSTALLATION.into(),
                confirm_local_access: true,
            })
            .unwrap()
    };
    assert_eq!(store.metadata().unwrap()["ready"], false);
    let inspection = inspect();
    let proof = inspection["inspectionId"].as_str().unwrap();
    assert_eq!(store.metadata().unwrap()["ready"], false);
    save(proof).unwrap();
    assert_eq!(store.metadata().unwrap()["ready"], true);
    assert_eq!(store.fingerprint().unwrap().unwrap(), original);
    assert!(save(proof).is_err(), "proof must remain single-use");

    store.invalidate_codex_configuration().unwrap();
    let rotated = store.fingerprint().unwrap().unwrap();
    assert_ne!(rotated, original);
    assert_eq!(store.metadata().unwrap()["ready"], false);
    save(inspect()["inspectionId"].as_str().unwrap()).unwrap();
    assert_eq!(store.fingerprint().unwrap().unwrap(), rotated);
    assert!(
        !f.records()
            .iter()
            .any(|r| r["request"]["method"] == "turn/start")
    );
}

#[test]
fn oauth_overrides_must_be_listed_and_rebind_after_a_change() {
    let f = Fixture::new("final");
    let store = f.codex_store();
    let original = store.fingerprint().unwrap();
    let save = |name: &str| {
        let proof = f.runtime.inspect(INSTALLATION).unwrap();
        store.save_codex(CodexSave {
            inspection_id: proof["inspectionId"].as_str().unwrap().into(),
            model: "gpt-fixture".into(),
            accept_local_instructions: true,
            models: crate::protocol::ModelRoutes {
                review: Some(name.into()),
                ..Default::default()
            },
        })
    };
    assert!(save("not-listed").is_err());
    assert_eq!(store.fingerprint().unwrap(), original);
    save("gpt-fixture").unwrap();
    let current = store.fingerprint().unwrap();
    assert_ne!(current, original);
    assert_eq!(store.metadata().unwrap()["models"]["review"], "gpt-fixture");
    save("gpt-fixture").unwrap();
    assert_eq!(store.fingerprint().unwrap(), current);
    assert!(
        !f.records()
            .iter()
            .any(|r| r["request"]["method"] == "turn/start")
    );
}

#[test]
fn codex_switch_preserves_inactive_api_secret_and_restart_requires_fresh_inspection() {
    let f = Fixture::new("final");
    let vault = Arc::new(MemoryVault::default());
    let db = f.root.join("native.sqlite");
    let mut store = ModelStore::open_with_vault(&db, vault.clone()).unwrap();
    store.codex = f.runtime.clone();
    let api = |key: Option<&str>| ModelSave {
        models: Default::default(),
        protocol: "openai-responses".into(),
        endpoint: "https://fixture.example/v1".into(),
        model: "api-fixture".into(),
        api_key: key.map(str::to_owned),
    };
    store
        .save(api(Some("memory-only-private-api-key")))
        .unwrap();
    let api_metadata = store.internal_metadata().unwrap();
    let inspection = store
        .inspect_codex(CodexInspect {
            installation_id: INSTALLATION.into(),
            confirm_local_access: true,
        })
        .unwrap();
    assert_eq!(
        api_metadata,
        store.internal_metadata().unwrap(),
        "inactive inspection changed API readiness"
    );
    store
        .save_codex(CodexSave {
            models: Default::default(),
            inspection_id: inspection["inspectionId"].as_str().unwrap().into(),
            model: "gpt-fixture".into(),
            accept_local_instructions: true,
        })
        .unwrap();
    let fingerprint = store.fingerprint().unwrap();
    let metadata = store.metadata().unwrap();
    assert_eq!(metadata["protocol"], "codex-app-server");
    assert_eq!(metadata["ready"], true);
    assert!(metadata.get("keyConfigured").is_none());
    assert_eq!(vault.0.lock().unwrap().len(), 1);
    assert!(!metadata.to_string().contains("fixture-user"));
    drop(store);
    let reopened = ModelStore::open_with_vault(&db, vault.clone()).unwrap();
    assert_eq!(reopened.fingerprint().unwrap(), fingerprint);
    assert_eq!(reopened.metadata().unwrap()["ready"], false);
    assert_eq!(reopened.metadata().unwrap()["authState"], "needs_check");
    reopened.save(api(None)).unwrap();
    assert_eq!(reopened.metadata().unwrap()["protocol"], "openai-responses");
    assert_eq!(reopened.metadata().unwrap()["ready"], true);
    assert_eq!(
        vault.0.lock().unwrap().values().next().unwrap(),
        b"memory-only-private-api-key"
    );
    reopened.delete().unwrap();
    assert!(reopened.metadata().unwrap().is_null());
    assert!(vault.0.lock().unwrap().is_empty());
    f.assert_reaped();
}
#[tokio::test]
async fn dropped_future_and_explicit_clear_stop_processes_before_removing_context() {
    let f = Fixture::new("hang");
    let vault = Arc::new(MemoryVault::default());
    let mut store = ModelStore::open_with_vault(&f.root.join("native.sqlite"), vault).unwrap();
    store.codex = f.runtime.clone();
    let inspection = store
        .inspect_codex(CodexInspect {
            installation_id: INSTALLATION.into(),
            confirm_local_access: true,
        })
        .unwrap();
    store
        .save_codex(CodexSave {
            models: Default::default(),
            inspection_id: inspection["inspectionId"].as_str().unwrap().into(),
            model: "gpt-fixture".into(),
            accept_local_instructions: true,
        })
        .unwrap();
    let store = Arc::new(store);
    let mut request = f.request();
    request.model_fingerprint = store.fingerprint().unwrap().unwrap();
    let running_store = store.clone();
    let handle = tokio::spawn(async move { running_store.infer(request, || true).await });
    let until = Instant::now() + Duration::from_secs(2);
    while Instant::now() < until
        && !f
            .records()
            .iter()
            .any(|v| v["request"]["method"] == "turn/start")
    {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(
        f.records()
            .iter()
            .any(|v| v["request"]["method"] == "turn/start")
    );
    handle.abort();
    let _ = handle.await;
    store.codex.clear_contexts().unwrap();
    f.assert_reaped();
}

const MOCK: &str = r#"import fs from 'node:fs';import{createInterface}from'node:readline';
const root=ROOT_VALUE,scenario=fs.readFileSync(root+'/scenario','utf8'),config={mcp_servers:{}},overrideKeys=[];
if(scenario==='remote-control-env')fs.appendFileSync(root+'/launches.jsonl',JSON.stringify({argv:process.argv.slice(2),caFile:process.env.CODEX_CA_CERTIFICATE??null,sslCertFile:process.env.SSL_CERT_FILE??null,sslCertDirPresent:process.env.SSL_CERT_DIR!==undefined,remoteControlDisabled:process.env.CODEX_INTERNAL_APP_SERVER_REMOTE_CONTROL_DISABLED??null,ownedEnv:Object.fromEntries(['HOME','CODEX_HOME','XDG_CONFIG_HOME','XDG_CACHE_HOME','XDG_DATA_HOME','XDG_STATE_HOME','TMPDIR','CFFIXED_USER_HOME'].map(k=>[k,process.env[k]??null])),hostCredentialEnvPresent:['OPENAI_API_KEY','CODEX_API_KEY','CODEX_ACCESS_TOKEN','CODEX_APP_SERVER_LOGIN_ISSUER','CODEX_EXEC_SERVER_URL'].some(k=>process.env[k]!==undefined)})+'\n');
if(scenario.startsWith('login-')&&!process.argv.includes('--print-startup-config')&&!fs.existsSync(process.env.CODEX_HOME+'/installation_id')){fs.writeFileSync(process.env.CODEX_HOME+'/installation_id','00000000-0000-4000-8000-111111111111',{mode:0o644});}
if(scenario==='resist-term')process.on('SIGTERM',()=>{});
for(let i=2;i<process.argv.length;i++){if(process.argv[i]!=='-c')continue;const value=process.argv[++i],equal=value.indexOf('='),key=value.slice(0,equal),path=key.split('.');overrideKeys.push(key);let cursor=config;for(const part of path.slice(0,-1))cursor=cursor[part]??={};cursor[path.at(-1)]=JSON.parse(value.slice(equal+1));}
let accounts=0,routingReady=false;const emit=v=>process.stdout.write(JSON.stringify(v)+'\n'),result=(r,v)=>emit({id:r.id,result:v});
if(process.argv.includes('--print-startup-config')){
 let catalogContract='not-used';
 if(config.model_catalog_json){
  // Pinned 581 ModelsResponse decoder, not a simulated SDK: the loader reads
  // this actual generated file; its instruction source must be Some(String).
  try{
   const catalog=JSON.parse(fs.readFileSync(config.model_catalog_json,'utf8'));
   if(!Array.isArray(catalog.models)||catalog.models.length===0)throw new Error('empty fixture catalog');
   for(const model of catalog.models){
    if(scenario==='catalog-missing-instructions')delete model.base_instructions;
    if(scenario==='catalog-null-instructions')model.base_instructions=null;
    if(scenario==='catalog-invalid-instructions')model.base_instructions=false;
    const canonical=model.model_messages?.instructions_template,legacy=model.base_instructions;
    if(legacy!==undefined&&legacy!==null&&typeof legacy!=='string')throw new Error('fixture legacy type');
    if(canonical!==undefined&&canonical!==null&&typeof canonical!=='string')throw new Error('fixture template type');
    if(canonical==null&&legacy==null)throw new Error('fixture instructions missing');
   }
   catalogContract='accepted-empty-legacy';
  }catch{catalogContract='rejected';}
 }
 fs.appendFileSync(root+'/requests.jsonl',JSON.stringify({pid:process.pid,request:{method:'startup/check',catalogContract}})+'\n');
 if(scenario==='process-eof:startup')process.exit(2);
 emit(catalogContract==='rejected'?{error:{message:'pinned catalog instruction contract'}}:scenario==='startup-error'?{error:{message:'private-stage-marker'}}:{appServerVersion:scenario==='wrong-version'?'0.172.0':scenario==='startup-previous-version'?'0.171.0-alpha.13.2':scenario==='startup-near-version'?'0.178.0-alpha.50':'0.178.0-alpha.5',configRequirements:{requirements:scenario==='startup-requirements-shape'?[]:scenario==='managed-startup'?{featureRequirements:{plugins:true}}:null}});process.exit(0);
}
const notify=(method,params)=>emit({method,params});const thread='thread_fixture',turn='turn_fixture';
const usage=scenario==='missing-usage'?null:scenario==='contradictory-usage'?{inputTokens:10,outputTokens:4,totalTokens:0}:{inputTokens:10,outputTokens:4,totalTokens:14};
const done=()=>notify('rawResponse/completed',{threadId:thread,turnId:turn,responseId:'resp_fixture',usage});
// Fixed 581 drains a cancelled pending dynamic call to raw function_call_output
// before TurnAborted. This private text must not become a Vesivo tool result.
const cancelOutput=()=>{const p={threadId:thread,turnId:turn,item:{type:'function_call_output',call_id:'call_fixture',output:'SDK private cancellation fixture: not a Vesivo tool result.'}};if(scenario==='cancel-wrong-call')p.item.call_id='wrong_call';if(scenario==='cancel-wrong-thread')p.threadId='wrong_thread';if(scenario==='cancel-wrong-turn')p.turnId='wrong_turn';if(scenario==='cancel-camel-call'){delete p.item.call_id;p.item.callId='call_fixture';}if(scenario==='cancel-output-shape')p.item.output={private:'SDK private cancellation fixture'};if(scenario==='cancel-forged-state'){p.interrupt_enqueued=true;p.completion_seen=true;p.usage={inputTokens:10,outputTokens:4,totalTokens:14};p.item.success=true;p.item.interrupted=true;}notify('rawResponseItem/completed',p);};
// Fixed 581 emits a raw function_call, a canonical dynamicToolCall start and
// the server request. Interruption completes that canonical item before the
// turn ends. Keep the normal fixture on that complete public wire sequence.
const tool=()=>{const args={query:scenario==='oversize'?'x'.repeat(9000):'approved document'},name=scenario==='unknown-tool'?'shell':'documents_search';notify('rawResponseItem/completed',{threadId:thread,turnId:turn,item:{type:'function_call',id:'fc_fixture',call_id:'call_fixture',name,arguments:JSON.stringify(args)}});notify('item/started',{threadId:thread,turnId:turn,item:{id:'call_fixture',type:'dynamicToolCall',namespace:null,tool:name,arguments:args,status:'inProgress',contentItems:null,success:null,durationMs:null}});emit({id:'tool-request',method:'item/tool/call',params:{threadId:scenario==='wrong-thread'?'wrong_thread':thread,turnId:turn,callId:'call_fixture',namespace:null,tool:name,arguments:args}});};
createInterface({input:process.stdin}).on('line',line=>{const r=JSON.parse(line);fs.appendFileSync(root+'/requests.jsonl',JSON.stringify({pid:process.pid,request:r})+'\n');
if(scenario==='process-eof:'+r.method)process.exit(2);
if(scenario==='process-hang:'+r.method)return;
if(scenario==='rpc-error:'+r.method){emit({id:r.id,error:{code:-32602,message:'private-protocol-marker'}});return;}
switch(r.method){
case 'initialize':result(r,{userAgent:scenario==='initialize-agent-missing'?{private:'private-stage-marker'}:'codex_fixture/'+(scenario==='initialize-version'?'0.172.0':scenario==='initialize-previous-version'?'0.171.0-alpha.13.2':scenario==='initialize-near-version'?'0.178.0-alpha.50':'0.178.0-alpha.5')});break;
case 'initialized':break;
case 'account/login/start':{
 const id='00000000-0000-4000-8000-222222222222';
 const url=scenario==='login-bad-url'?'https://untrusted.invalid/oauth/authorize':'https://auth.openai.com/oauth/authorize?redirect_uri=http%3A%2F%2F127.0.0.1%3A1455%2Fauth%2Fcallback&state=synthetic';
 result(r,{type:'chatgpt',loginId:id,authUrl:url});
 if(scenario==='login-complete'||scenario==='login-wrong-id')setTimeout(()=>notify('account/login/completed',{loginId:scenario==='login-wrong-id'?'00000000-0000-4000-8000-333333333333':id,success:true,error:null}),30);
 break;
}
case 'account/login/cancel':if(scenario!=='login-hang-cancel')result(r,{status:'canceled'});break;
case 'config/read':{
 if(scenario==='extra-mcp')config.mcp_servers.hidden={enabled:true};
 if(scenario==='capability-discovery'||scenario==='routing-config'&&routingReady)config.features.executor_capability_discovery_v2=true;
 if(scenario==='setup-account-change'&&routingReady)notify('account/updated',{authMode:'chatgpt',reason:null});
 const copy=v=>JSON.parse(JSON.stringify(v));
 const session={name:{type:scenario==='managed-layer'?'mdm':'sessionFlags'},version:'sha256:'+'a'.repeat(64),config:copy(config),disabledReason:null};
 // Fixed 581 ConfigToml -> ApiConfig.ToolsV2 retains only web_search here;
 // raw layer.config and full dotted leaf origins retain both CLI false values.
 const effective=copy(config);effective.tools={web_search:null};
 if(scenario==='planner-effective-high')effective.model_reasoning_effort='high';
 if(scenario==='planner-effective-missing')delete effective.model_reasoning_effort;
 const layers=[session],origins=Object.fromEntries(overrideKeys.map(key=>[key,{name:copy(session.name),version:session.version}]));
 if(scenario.startsWith('projection:')){
  const [,mutation,child]=scenario.split(':'),key='tools.'+child+'.enabled';
  switch(mutation){
   case 'origin-missing':delete origins[key];break;
   case 'origin-short-key':delete origins[key];origins['tools.'+child]={name:copy(session.name),version:session.version};break;
   case 'origin-name':origins[key].name={type:'user',file:root+'/codex-home/config.toml'};break;
   case 'origin-version':origins[key].version='sha256:'+'b'.repeat(64);break;
   case 'disabled-session':session.disabledReason='synthetic disabled layer';break;
   case 'duplicate-session':layers.push(copy(session));break;
   case 'not-first-session':layers.unshift({name:{type:'user',file:root+'/codex-home/config.toml'},version:'sha256:'+'b'.repeat(64),config:{}});break;
   case 'empty-session-version':session.version='';break;
   case 'invalid-session-config':session.config=null;break;
   case 'raw-missing':delete session.config.tools[child];break;
   case 'raw-true':session.config.tools[child].enabled=true;break;
   case 'raw-string':session.config.tools[child].enabled='false';break;
   case 'tools-null':effective.tools=null;break;
   case 'child-null':effective.tools[child]=null;break;
   case 'child-type':effective.tools[child]=false;break;
   case 'child-without-enabled':effective.tools[child]={};break;
   case 'child-true':effective.tools[child]={enabled:true};break;
   case 'other-override-missing':delete effective.features.shell_tool;break;
   default:throw new Error('unknown synthetic projection mutation');
  }
 }
 result(r,{config:effective,layers,origins});break;
}
case 'configRequirements/read':result(r,{requirements:scenario==='managed-race'||scenario==='routing-requirements'&&routingReady?{featureRequirements:{hooks:true}}:null});break;
case 'account/read':accounts++;routingReady=true;if(scenario==='process-eof-final-account'&&accounts>1)process.exit(2);if(scenario==='hold-final-account'&&accounts>1){fs.writeFileSync(root+'/buffered-plan-ready','synthetic');break;}if(scenario==='late-duplicate-completion'&&accounts>1)done();if(scenario==='cancel-after-end'&&accounts>1)cancelOutput();if(scenario==='routing-ready')notify('account/updated',{authMode:'chatgpt',reason:'workspaceRoutingReady'});result(r,{account:{type:scenario==='api-key'?'apiKey':'chatgpt',email:'fixture@example.invalid',planType:'pro'},userId:scenario==='subject-missing'?null:scenario==='auth-change'&&accounts>1?'changed-user':'fixture-user',requiresOpenaiAuth:true,workspaceRouting:{chatgptAccountId:'workspace_fixture',backendOrigin:'https://chatgpt.com',accountRoutingOverride:'default'}});break;
case 'model/list':{
 const low={reasoningEffort:'low',description:'Synthetic lower effort'},high={reasoningEffort:'high',description:'Synthetic higher effort'};
 const model={id:'display-id',model:'gpt-fixture',displayName:'Fixture model',hidden:false,isDefault:true,supportedReasoningEfforts:[low,high],defaultReasoningEffort:'high'},models=[model];
 if(scenario==='planner-missing-capabilities'){delete model.supportedReasoningEfforts;model.defaultReasoningEffort='low';}
 if(scenario==='planner-null-capabilities')model.supportedReasoningEfforts=null;
 if(scenario==='planner-object-capabilities')model.supportedReasoningEfforts={reasoningEffort:'low'};
 if(scenario==='planner-empty-capabilities')model.supportedReasoningEfforts=[];
 if(scenario==='planner-high-only'||scenario==='planner-unrelated-low')model.supportedReasoningEfforts=[high];
 if(scenario==='planner-unrelated-low')models.push({...model,id:'other-display',model:'gpt-other',isDefault:false,supportedReasoningEfforts:[low]});
 if(scenario==='planner-string-capability')model.supportedReasoningEfforts=['low'];
 if(scenario==='planner-invalid-level')model.supportedReasoningEfforts=[{reasoningEffort:true,description:'Synthetic invalid level'}];
 if(scenario==='planner-missing-description')model.supportedReasoningEfforts=[{reasoningEffort:'low'}];
 if(scenario==='planner-duplicate-low')model.supportedReasoningEfforts=[low,low];
 result(r,{data:models,nextCursor:null});break;
}
case 'thread/start':if(scenario==='thread-account-change')notify('account/updated',{authMode:'chatgpt',reason:null});result(r,{thread:{id:thread}});break;
case 'turn/start':result(r,{turn:{id:turn,status:'inProgress'}});if(scenario==='hang')break;if(scenario==='wire-shape'){emit([]);break;}if(scenario==='byte-limit'){emit({method:'fixture/ignored',params:{private:'x'.repeat(262145)}});break;}if(scenario==='event-limit'){for(let i=0;i<1100;i++)notify('fixture/ignored',{});break;}if(scenario==='final'){done();notify('item/completed',{threadId:thread,turnId:turn,item:{id:'message_fixture',type:'agentMessage',text:'Done.',phase:'final_answer'}});notify('turn/completed',{threadId:thread,turn:{id:turn,status:'completed'}});break;}if(scenario==='cancel-no-tool')cancelOutput();if(scenario==='usage-first'){done();tool();}else{tool();if(scenario==='cancel-early'||scenario==='cancel-forged-state')cancelOutput();if(scenario==='exit-before-usage')process.exit(0);if(scenario==='missing-completion'){notify('turn/completed',{threadId:thread,turn:{id:turn,status:'completed'}});break;}if(scenario==='duplicate-tool')tool();done();if(scenario==='double-completion')done();}break;
case 'turn/interrupt':result(r,{});notify('item/completed',{threadId:thread,turnId:turn,item:{id:'call_fixture',type:'dynamicToolCall',namespace:null,tool:'documents_search',arguments:{query:'approved document'},status:'failed',contentItems:[],success:false,durationMs:1}});if(scenario!=='cancel-after-end')cancelOutput();if(scenario==='cancel-duplicate')cancelOutput();notify('turn/completed',{threadId:thread,turn:{id:turn,status:scenario==='wrong-terminal'?'completed':'interrupted'}});break;
default:emit({id:r.id,error:{code:-32601,message:'unsupported fixture method'}});
}});
"#;
