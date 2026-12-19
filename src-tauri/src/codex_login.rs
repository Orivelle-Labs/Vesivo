//! Pinned public account/login protocol, with one owned process and private URL.
use super::*;

#[cfg(all(test, target_os = "macos"))]
mod real_bootstrap_regression {
    use super::*;

    #[test]
    #[ignore = "real fixed SDK bootstrap only; owned files, no OAuth, model or log query"]
    fn real_owned_bootstrap_initializes_current_sdk_without_login() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../.local/codex-full-bootstrap")
            .join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(&root).unwrap();
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        let root = fs::canonicalize(root).unwrap();
        let runtime = CodexRuntime::new(root.clone());
        let started = Instant::now();
        let outcome = runtime.bootstrap_owned(INSTALLATION);
        let mut result = json!({
            "schemaVersion":1,"purpose":"real production owned bootstrap regression",
            "elapsedMs":started.elapsed().as_millis(),
            "status":if outcome.is_ok(){"passed"}else{"failed"},
            "login":0,"oauth":0,"models":0,"logQueries":0,
            "fixtureRuntime":false,"nativePolicyGuard":true,
            "freshBootstrapProcessesOnSuccess":2
        });
        match &outcome {
            Ok(preflight) => {
                result["supportedVersion"] = json!(VERSION);
                result["startupAndInitializeVersionVerified"] = json!(true);
                result["binarySha256"] = json!(preflight.binary_digest);
                result["installationGuardValid"] = json!(true);
                result["authFileAbsent"] = json!(matches!(
                    fs::symlink_metadata(runtime.codex_home().unwrap().join("auth.json")),
                    Err(error) if error.kind()==std::io::ErrorKind::NotFound));
            }
            Err(error) => {
                result["errorKind"] = json!(error.kind);
                result["errorMessage"] = json!(error.message);
            }
        }
        fs::write(
            root.join("result.json"),
            serde_json::to_vec_pretty(&result).unwrap(),
        )
        .unwrap();
        println!("{}", result);
        let preflight = outcome.unwrap();
        assert_eq!(VERSION, "0.178.0-alpha.5");
        assert_eq!(
            preflight.binary_digest,
            "3b5d27fa797887349bf144e55dfcd1529edb0aee72f073d0f0ec1afacc7a8b56"
        );
        assert_eq!(result["authFileAbsent"], true);
        runtime.ensure_healthy().unwrap();
    }
}

pub(super) struct LoginAttempt {
    id: String,
    url: String,
    expires: u64,
    cancel: Arc<AtomicBool>,
    outcome: Arc<Mutex<Outcome>>,
    worker: Option<std::thread::JoinHandle<()>>,
}
struct Outcome {
    status: &'static str,
    reason: Option<&'static str>,
}
fn stale() -> NativeError {
    NativeError::new("conflict", "此 Codex 连接尝试已失效，请刷新当前状态。")
}
impl LoginAttempt {
    fn public(&self) -> Value {
        let outcome = self.outcome.lock().unwrap_or_else(|e| e.into_inner());
        json!({"attemptId":self.id,"status":outcome.status,"expiresAtMs":self.expires,
            "canOpen":outcome.status == "waiting" && now_ms() < self.expires && !self.cancel.load(Ordering::SeqCst),"reason":outcome.reason})
    }
}
fn valid_login_url(value: &str) -> NativeResult<()> {
    let url = reqwest::Url::parse(value).map_err(|_| invalid())?;
    if url.scheme() != "https"
        || url.host_str() != Some("auth.openai.com")
        || url.port().is_some()
        || url.path() != "/oauth/authorize"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || value.len() > 8192
    {
        return Err(invalid());
    }
    let redirects: Vec<_> = url
        .query_pairs()
        .filter(|(k, _)| k == "redirect_uri")
        .collect();
    if redirects.len() != 1 {
        return Err(invalid());
    }
    let redirect = reqwest::Url::parse(&redirects[0].1).map_err(|_| invalid())?;
    if redirect.scheme() != "http"
        || redirect.host_str() != Some("127.0.0.1")
        || !matches!(redirect.port(), Some(1455 | 1457))
        || redirect.path() != "/auth/callback"
        || !redirect.username().is_empty()
        || redirect.password().is_some()
        || redirect.query().is_some()
        || redirect.fragment().is_some()
    {
        return Err(invalid());
    }
    Ok(())
}
impl CodexRuntime {
    #[cfg(test)]
    fn bootstrap_owned(&self, id: &str) -> NativeResult<Preflight> {
        self.bootstrap_owned_with_stop(id, self.setup_job())
    }
    pub(super) fn bootstrap_owned_with_stop(
        &self,
        id: &str,
        stop: Arc<AtomicBool>,
    ) -> NativeResult<Preflight> {
        let home = self.prepare_home()?;
        if stop.load(Ordering::SeqCst) {
            return Err(stopped());
        }
        match fs::symlink_metadata(home.join(crate::codex_installation::FILE_NAME)) {
            Ok(_) => {
                return self.preflight(id);
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err(unsupported()),
        }
        let executable = self.executable(id)?;
        let binary = hash_binary(&executable)?;
        let scratch = self.scratch()?;
        let mut mcps = BTreeSet::new();
        if let Some(bytes) = read_optional(&home.join("config.toml"), 262144)? {
            read_configuration(&bytes, &mut mcps)?;
        }
        let (args, overrides) = profile_settings(&mcps, &scratch, None)?;
        let sandbox = crate::codex_sandbox::bootstrap_profile(&executable, &scratch.path, &home)?;
        #[cfg(test)]
        let sandbox = if self.fixture.is_some() {
            None
        } else {
            Some(sandbox)
        };
        #[cfg(not(test))]
        let sandbox = Some(sandbox);
        let mut startup = Process::bootstrap(
            &executable,
            &startup_arguments(&args)?,
            &scratch.path.join("cwd"),
            stop.clone(),
            Instant::now() + Duration::from_secs(30),
            sandbox.as_deref(),
            &home,
            Arc::clone(&self.fence),
        )?;
        validate_startup_process(&mut startup)?;
        startup.finish()?;
        let mut process = Process::bootstrap(
            &executable,
            &args,
            &scratch.path.join("cwd"),
            stop.clone(),
            Instant::now() + Duration::from_secs(30),
            sandbox.as_deref(),
            &home,
            Arc::clone(&self.fence),
        )?;
        initialize(&mut process)?;
        let configuration = process.request(
            2,
            "config/read",
            json!({"includeLayers":true,"cwd":scratch.path.join("cwd")}),
        )?;
        validate_live_requirements(&process.request(8, "configRequirements/read", json!({}))?)?;
        reject_setup_requests(&mut process)?;
        process.finish()?;
        scratch.close()?;
        // The SDK creates the UUID under its normal lock/write/fsync mechanism.
        // Native never fabricates, copies or repairs an installation_id.
        let current = self.preflight(id)?;
        if current.binary_digest != binary {
            return Err(changed());
        }
        validate_configuration(&configuration, &overrides, &current)?;
        if stop.load(Ordering::SeqCst) {
            return Err(stopped());
        }
        Ok(current)
    }
    pub fn login_start(self: &Arc<Self>, id: &str, consent: bool) -> NativeResult<Value> {
        self.ensure_healthy()?;
        if !consent || !known_installation(id) {
            return Err(NativeError::new(
                "validation",
                "请明确同意为 Vesivo 建立独立 Codex 登录。",
            ));
        }
        {
            let mut slot = self.login.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(old) = slot.as_mut() {
                if old.worker.as_ref().is_some_and(|w| !w.is_finished()) {
                    return Err(stale());
                }
                if let Some(worker) = old.worker.take() {
                    worker.join().map_err(|_| stopped())?;
                }
            }
        }
        self.invalidate();
        self.clear_contexts()?;
        let stop = self.setup_job();
        let before = self.bootstrap_owned_with_stop(id, stop.clone())?;
        let scratch = self.scratch()?;
        let (args, overrides) = profile(&before, &scratch, None)?;
        let sandbox = self.sandbox(&before, &scratch)?;
        startup_check(
            &before,
            &scratch,
            &args,
            stop.clone(),
            Instant::now() + Duration::from_secs(30),
            sandbox.as_deref(),
            Arc::clone(&self.fence),
        )?;
        if !same_preflight(&before, &self.preflight(id)?) {
            return Err(changed());
        }
        let mut process = Process::spawn(
            &before.executable,
            &args,
            &scratch.path.join("cwd"),
            stop.clone(),
            Instant::now() + Duration::from_secs(30),
            sandbox.as_deref(),
            Arc::clone(&before.installation),
            Arc::clone(&self.fence),
        )?;
        initialize(&mut process)?;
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
        let response = process.request(20,"account/login/start",json!({"type":"chatgpt","codexStreamlinedLogin":false,"useHostedLoginSuccessPage":false}))?;
        if response["type"] != "chatgpt" {
            return Err(invalid());
        }
        let sdk_id = response["loginId"]
            .as_str()
            .filter(|s| uuid::Uuid::parse_str(s).is_ok())
            .ok_or_else(invalid)?
            .to_owned();
        let url = response["authUrl"].as_str().ok_or_else(invalid)?.to_owned();
        valid_login_url(&url)?;
        process.begin_login_wait();
        let attempt_id = uuid::Uuid::new_v4().to_string();
        let outcome = Arc::new(Mutex::new(Outcome {
            status: "waiting",
            reason: None,
        }));
        let cancel = Arc::new(AtomicBool::new(false));
        let expires = now_ms() + 600000;
        let state = Arc::clone(&outcome);
        let wanted = Arc::clone(&cancel);
        let runtime = Arc::clone(self);
        let installation = id.to_owned();
        let worker = std::thread::Builder::new()
            .name("vesivo-codex-login".into())
            .spawn(move || {
                let result = (|| -> NativeResult<&'static str> {
                    loop {
                        if wanted.load(Ordering::SeqCst) {
                            process.shorten_deadline(Duration::from_secs(2));
                            let reply = process.request(
                                21,
                                "account/login/cancel",
                                json!({"loginId":sdk_id}),
                            )?;
                            if !matches!(reply["status"].as_str(), Some("canceled" | "notFound")) {
                                return Err(invalid());
                            }
                            return Ok("canceled");
                        }
                        if now_ms() >= expires {
                            return Ok("expired");
                        }
                        let Some(event) = process.next(Duration::from_millis(20))? else {
                            continue;
                        };
                        if event.get("id").is_some() || event.get("method").is_none() {
                            return Err(invalid());
                        }
                        if event["method"] != "account/login/completed" {
                            continue;
                        }
                        let params = &event["params"];
                        if params["loginId"] != sdk_id
                            || params["success"] != true
                            || !params["error"].is_null()
                        {
                            return Err(NativeError::new("auth", "独立 Codex 登录未完成。"));
                        }
                        subject(&process.request(
                            3,
                            "account/read",
                            json!({"refreshToken":false}),
                        )?)?;
                        validate_configuration(
                            &process.request(
                                2,
                                "config/read",
                                json!({"includeLayers":true,"cwd":scratch.path.join("cwd")}),
                            )?,
                            &overrides,
                            &before,
                        )?;
                        validate_live_requirements(&process.request(
                            8,
                            "configRequirements/read",
                            json!({}),
                        )?)?;
                        reject_setup_requests(&mut process)?;
                        if !same_preflight(&before, &runtime.preflight(&installation)?) {
                            return Err(changed());
                        }
                        return Ok("complete");
                    }
                })();
                let cleanup = process.finish().and_then(|_| scratch.close());
                let mut state = state.lock().unwrap_or_else(|e| e.into_inner());
                match (result, cleanup) {
                    (_, Err(_)) => {
                        state.status = "failed";
                        state.reason =
                            Some("无法确认独立 Codex 已安全结束，请完全退出并重新打开 Vesivo。");
                    }
                    (Ok(status), Ok(())) if !stop.load(Ordering::SeqCst) => {
                        state.status = status;
                        state.reason = if status == "expired" {
                            Some("独立登录已过期，请重新开始。")
                        } else {
                            None
                        };
                    }
                    (Err(error), Ok(())) if is_deadline(&error) && now_ms() >= expires => {
                        state.status = "expired";
                        state.reason = Some("独立登录已过期，请重新开始。");
                    }
                    (_, _) if stop.load(Ordering::SeqCst) => {
                        state.status = "canceled";
                        state.reason = Some("独立登录已停止，请重新连接。");
                    }
                    _ => {
                        state.status = "failed";
                        state.reason =
                            Some("独立 Codex 登录或安全回收未确认，请重新连接或使用 API。");
                    }
                }
            })
            .map_err(|_| stopped())?;
        let attempt = LoginAttempt {
            id: attempt_id,
            url,
            expires,
            cancel,
            outcome,
            worker: Some(worker),
        };
        let public = attempt.public();
        *self.login.lock().unwrap_or_else(|e| e.into_inner()) = Some(attempt);
        Ok(public)
    }
    pub fn login_status(&self, id: &str) -> NativeResult<Value> {
        let slot = self.login.lock().unwrap_or_else(|e| e.into_inner());
        Ok(slot
            .as_ref()
            .filter(|a| a.id == id)
            .ok_or_else(stale)?
            .public())
    }
    pub fn login_open<T>(
        &self,
        id: &str,
        open: impl FnOnce(&str) -> NativeResult<T>,
    ) -> NativeResult<T> {
        let slot = self.login.lock().unwrap_or_else(|e| e.into_inner());
        let attempt = slot.as_ref().filter(|a| a.id == id).ok_or_else(stale)?;
        let outcome = attempt.outcome.lock().unwrap_or_else(|e| e.into_inner());
        if outcome.status != "waiting"
            || now_ms() >= attempt.expires
            || attempt.cancel.load(Ordering::SeqCst)
        {
            return Err(stale());
        }
        // Terminal publication waits until this synchronous effect finishes.
        open(&attempt.url)
    }
    /// Serialize closing with replacement: a late status/cancel cannot destroy a new window.
    pub fn login_close<T>(
        &self,
        id: &str,
        close: impl FnOnce() -> NativeResult<T>,
    ) -> NativeResult<T> {
        let slot = self.login.lock().unwrap_or_else(|e| e.into_inner());
        let _ = slot.as_ref().filter(|a| a.id == id).ok_or_else(stale)?;
        close()
    }
    pub fn login_cancel(&self, id: &str) -> NativeResult<Value> {
        {
            let slot = self.login.lock().unwrap_or_else(|e| e.into_inner());
            slot.as_ref()
                .filter(|a| a.id == id)
                .ok_or_else(stale)?
                .cancel
                .store(true, Ordering::SeqCst);
        }
        let deadline = Instant::now() + Duration::from_secs(4);
        loop {
            let mut slot = self.login.lock().unwrap_or_else(|e| e.into_inner());
            let attempt = slot.as_mut().filter(|a| a.id == id).ok_or_else(stale)?;
            if attempt.worker.as_ref().is_none_or(|w| w.is_finished()) {
                if let Some(worker) = attempt.worker.take() {
                    worker.join().map_err(|_| stopped())?;
                }
                return Ok(attempt.public());
            }
            if Instant::now() >= deadline {
                return Err(stopped());
            }
            drop(slot);
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}
