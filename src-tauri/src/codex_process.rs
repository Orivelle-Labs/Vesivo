//! A dedicated process group and bounded, private stdio. No shell, PATH lookup,
//! transcript log, inherited endpoint, or renderer-controlled argv is available.
use super::codex::{
    MAX_BYTES, MAX_EVENTS, MAX_LINE, ProtocolReason, invalid, protocol_error, stopped,
};
use crate::codex_installation::{InstallationGuard, InstallationUse};
use crate::protocol::{NativeError, NativeResult};
use serde_json::{Value, json};
#[cfg(unix)]
use std::os::unix::process::CommandExt;
use std::{
    collections::VecDeque,
    io::{BufRead, BufReader, Read, Write},
    path::Path,
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex, MutexGuard, Weak,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

#[cfg(test)]
mod tls_stderr {
    use super::*;
    pub(super) const LOG_FILTER:&str="off,codex_http_client::custom_ca=warn,codex_http_client::native_roots=warn";
    const PHRASES:[&[u8];3]=[
        b"failed to build client while using system root certificates",
        b"failed to build client after loading custom CA bundle",
        b"encountered errors while loading native root certificates",
    ];
    const MAX:usize=64;
    const fn prefix(pattern:&[u8])->[usize;MAX] {
        let mut table=[0;MAX];let mut i=1;let mut n=0;
        while i<pattern.len(){while n>0&&pattern[i]!=pattern[n]{n=table[n-1];}if pattern[i]==pattern[n]{n+=1;}table[i]=n;i+=1;}table
    }
    const PREFIX:[[usize;MAX];3]=[prefix(PHRASES[0]),prefix(PHRASES[1]),prefix(PHRASES[2])];
    // Numeric prefix positions only: no raw stderr, substring or error body is retained.
    pub(super) struct Matcher {flags:Arc<std::sync::atomic::AtomicU8>,progress:[usize;3]}
    impl Matcher {
        pub(super) fn new(flags:Arc<std::sync::atomic::AtomicU8>)->Self {Self{flags,progress:[0;3]}}
        pub(super) fn feed(&mut self,chunk:&[u8]) {
            for byte in chunk {for i in 0..3 {
                let p=PHRASES[i];let n=&mut self.progress[i];
                while *n>0&&*byte!=p[*n]{*n=PREFIX[i][*n-1];}
                if *byte==p[*n]{*n+=1;}
                if *n==p.len(){self.flags.fetch_or(1<<i,Ordering::SeqCst);*n=PREFIX[i][*n-1];}
            }}
        }
    }
    #[test]
    fn warning_matcher_recognizes_chunk_boundaries_without_retaining_error_body() {
        use crate::codex::readonly_inspection_trace as trace;
        for (i,phrase) in PHRASES.iter().enumerate() {for split in 0..=phrase.len(){
            let flags=Arc::new(std::sync::atomic::AtomicU8::new(0));let mut matcher=Matcher::new(Arc::clone(&flags));
            matcher.feed(b"private-prefix-canary: ");matcher.feed(&phrase[..split]);matcher.feed(&phrase[split..]);matcher.feed(b": private-error-body-canary\n");
            assert_eq!(flags.load(Ordering::SeqCst),1<<i);
            let output=serde_json::to_string(&trace::tls_diagnostics(flags.load(Ordering::SeqCst))).unwrap();
            assert!(!output.contains("private")&&!output.contains(std::str::from_utf8(phrase).unwrap()));
        }}
        let flags=Arc::new(std::sync::atomic::AtomicU8::new(0));let mut matcher=Matcher::new(Arc::clone(&flags));
        matcher.feed(b"failed to build client while using custom root certificates\nprivate-error-body-canary");assert_eq!(flags.load(Ordering::SeqCst),0);
        for phrase in PHRASES {for byte in phrase {matcher.feed(std::slice::from_ref(byte));}}
        assert_eq!(flags.load(Ordering::SeqCst),7);
        assert_eq!(serde_json::to_value(trace::tls_diagnostics(7)).unwrap(),json!(["system_root_client_build_failed","custom_ca_client_build_failed","native_root_load_errors"]));
        trace::start();assert!(trace::sdk_stderr_flags().is_none());trace::take();
        assert_eq!(LOG_FILTER,"off,codex_http_client::custom_ca=warn,codex_http_client::native_roots=warn");
    }
}

const DEADLINE_MESSAGE: &str = "本机 Codex 已达到本轮时限，未自动重试，已用额度保留。";
fn deadline_error() -> NativeError {
    NativeError::new("process", DEADLINE_MESSAGE)
}
pub(crate) fn is_deadline(error: &NativeError) -> bool {
    // This recognizes only our private factory, never text from the SDK.
    error.kind == "process" && error.message == DEADLINE_MESSAGE
}
fn check_running(runtime: &RuntimeFence, stop: &AtomicBool, deadline: Instant) -> NativeResult<()> {
    runtime.check()?;
    if stop.load(Ordering::SeqCst) {
        Err(stopped())
    } else if Instant::now() >= deadline {
        Err(deadline_error())
    } else {
        Ok(())
    }
}

/// One native runtime's irreversible process quarantine. The lock linearizes
/// actual spawn/ownership registration and proof/ready/result acceptance against
/// quarantine; it is never held over pipe IO, wait/reap or reader drain.
#[derive(Default)]
pub(crate) struct RuntimeFence {
    quarantined: AtomicBool,
    gate: Mutex<Vec<Weak<AtomicBool>>>,
    #[cfg(test)]
    failed_confirmation_after: std::sync::atomic::AtomicUsize,
    #[cfg(test)]
    failed_setup_once: AtomicBool,
    #[cfg(test)]
    spawns: std::sync::atomic::AtomicUsize,
}
fn quarantined() -> NativeError {
    NativeError::new(
        "unsupported",
        "无法确认本机 Codex 进程已安全结束，本次运行已隔离；请完全退出并重新打开 Vesivo。",
    )
}
impl RuntimeFence {
    pub(crate) fn healthy(&self) -> bool {
        !self.quarantined.load(Ordering::SeqCst) && !self.gate.is_poisoned()
    }
    pub(crate) fn check(&self) -> NativeResult<()> {
        if self.healthy() {
            Ok(())
        } else {
            Err(quarantined())
        }
    }
    fn quarantine_locked(&self, jobs: &[Weak<AtomicBool>]) {
        self.quarantined.store(true, Ordering::SeqCst);
        for job in jobs.iter().filter_map(Weak::upgrade) {
            job.store(true, Ordering::SeqCst);
        }
    }
    fn lock(&self) -> NativeResult<MutexGuard<'_, Vec<Weak<AtomicBool>>>> {
        match self.gate.lock() {
            Ok(guard) => Ok(guard),
            Err(error) => {
                self.quarantine_locked(&error.into_inner());
                Err(quarantined())
            }
        }
    }
    pub(crate) fn commit<T>(&self, operation: impl FnOnce() -> NativeResult<T>) -> NativeResult<T> {
        let _guard = self.lock()?;
        self.check()?;
        operation()
    }
    fn spawn<T>(
        &self,
        stop: &Arc<AtomicBool>,
        operation: impl FnOnce() -> NativeResult<T>,
    ) -> NativeResult<T> {
        let mut jobs = self.lock()?;
        self.check()?;
        // The operation returns an already-owned RAII Process, not a bare Child.
        let owned = operation()?;
        jobs.retain(|job| job.strong_count() > 0);
        jobs.push(Arc::downgrade(stop));
        #[cfg(test)]
        self.spawns.fetch_add(1, Ordering::SeqCst);
        Ok(owned)
    }
    fn quarantine(&self) {
        let jobs = self.gate.lock().unwrap_or_else(|error| error.into_inner());
        self.quarantine_locked(&jobs);
    }
    #[cfg(test)]
    pub(crate) fn simulate_unconfirmed_cleanup_on(&self, ordinal: usize) {
        self.failed_confirmation_after
            .store(ordinal, Ordering::SeqCst);
    }
    #[cfg(test)]
    fn simulated_confirmation_failure(&self) -> bool {
        self.failed_confirmation_after
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
            == Ok(1)
    }
    #[cfg(test)]
    pub(crate) fn simulate_partial_setup_failure(&self) {
        self.failed_setup_once.store(true, Ordering::SeqCst);
    }
    #[cfg(test)]
    pub(crate) fn spawn_count(&self) -> usize {
        self.spawns.load(Ordering::SeqCst)
    }
}

pub(crate) struct Process {
    child: Child,
    input: Option<mpsc::SyncSender<zeroize::Zeroizing<Vec<u8>>>>,
    output: Option<mpsc::Receiver<NativeResult<Value>>>,
    readers: Vec<thread::JoinHandle<()>>,
    pub queue: VecDeque<Value>,
    stop: Arc<AtomicBool>,
    deadline: Instant,
    count: usize,
    terminated: bool,
    group_signalled: bool,
    termination_failed: bool,
    installation: Option<InstallationUse>,
    runtime: Arc<RuntimeFence>,
    local_auth: Option<crate::codex_auth::Session>,
    local_login_window: bool,
    local_login_completed: bool,
    local_login_updated: bool,
    public_ca: crate::codex_tls::Guard,
}
impl Process {
    pub fn spawn(
        executable: &Path,
        args: &[String],
        cwd: &Path,
        stop: Arc<AtomicBool>,
        deadline: Instant,
        sandbox_profile: Option<&str>,
        installation: Arc<InstallationGuard>,
        runtime: Arc<RuntimeFence>,
    ) -> NativeResult<Self> {
        let home = installation.home().to_path_buf();
        Self::spawn_owned(
            executable,
            args,
            cwd,
            stop,
            deadline,
            sandbox_profile,
            &home,
            Some(installation),
            runtime,
        )
    }
    /// Only the pinned SDK's first independent startup may create its own ID.
    /// The caller reaps it before acquiring InstallationGuard for every later use.
    pub(crate) fn bootstrap(
        executable: &Path,
        args: &[String],
        cwd: &Path,
        stop: Arc<AtomicBool>,
        deadline: Instant,
        sandbox_profile: Option<&str>,
        codex_home: &Path,
        runtime: Arc<RuntimeFence>,
    ) -> NativeResult<Self> {
        Self::spawn_owned(
            executable,
            args,
            cwd,
            stop,
            deadline,
            sandbox_profile,
            codex_home,
            None,
            runtime,
        )
    }
    fn spawn_owned(
        executable: &Path,
        args: &[String],
        cwd: &Path,
        stop: Arc<AtomicBool>,
        deadline: Instant,
        sandbox_profile: Option<&str>,
        codex_home: &Path,
        installation: Option<Arc<InstallationGuard>>,
        runtime: Arc<RuntimeFence>,
    ) -> NativeResult<Self> {
        check_running(&runtime, &stop, deadline)?;
        let public_ca=crate::codex_tls::Guard::acquire(codex_home)?;
        if let Some(installation) = &installation {
            installation.verify()?;
        }
        let mut command = if let Some(profile) = sandbox_profile {
            #[cfg(not(target_os = "macos"))]
            {
                let _ = profile;
                return Err(NativeError::new(
                    "unsupported",
                    "当前系统不支持所需的 macOS 推理隔离。",
                ));
            }
            #[cfg(target_os = "macos")]
            {
                let mut command = Command::new("/usr/bin/sandbox-exec");
                command.args(["-p", profile]).arg(executable);
                command
            }
        } else {
            // Only project-owned protocol fixtures may omit the OS wrapper.
            #[cfg(not(test))]
            return Err(NativeError::new(
                "unsupported",
                "本机 Codex 隔离配置不可用。",
            ));
            #[cfg(test)]
            Command::new(executable)
        };
        command
            .args(args)
            .current_dir(cwd)
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        crate::codex_owned::environment(&mut command, codex_home, cwd)?;
        command.env("CODEX_CA_CERTIFICATE",public_ca.path()).env("SSL_CERT_FILE",public_ca.path());
        command
            .env("PATH", "/usr/bin:/bin")
            .env("RUST_LOG", "off")
            .env("NO_COLOR", "1")
            // Pinned app-server-transport consumes this marker before starting
            // threads; there is no --remote-control-disabled CLI argument.
            .env("CODEX_INTERNAL_APP_SERVER_REMOTE_CONTROL_DISABLED", "1");
        #[cfg(test)]
        let tls_stderr_flags=crate::codex::readonly_inspection_trace::sdk_stderr_flags();
        #[cfg(test)]
        if tls_stderr_flags.is_some(){command.env("RUST_LOG",tls_stderr::LOG_FILTER);}
        #[cfg(unix)]
        unsafe {
            command.pre_exec(|| {
                libc::umask(0o022);
                if libc::setpgid(0, 0) == -1 {
                    Err(std::io::Error::last_os_error())
                } else {
                    Ok(())
                }
            });
        }
        let mut process = runtime.spawn(&stop, || {
            check_running(&runtime, &stop, deadline)?;
            if let Some(installation) = &installation {
                installation.verify()?;
            }
            public_ca.verify()?;
            let child = command
                .spawn()
                .map_err(|_| NativeError::new("process", "无法启动已核对的本机 Codex。"))?;
            // Actual spawn, full Child/lease ownership and stop registration are
            // committed together. Any subsequent pipe/thread setup error drops
            // this Process through the same bounded teardown and quarantine.
            Ok(Self {
                child,
                input: None,
                output: None,
                readers: Vec::new(),
                queue: VecDeque::new(),
                stop: stop.clone(),
                deadline,
                count: 0,
                terminated: false,
                group_signalled: false,
                termination_failed: false,
                installation: installation.as_ref().map(|guard| guard.begin_use()),
                runtime: Arc::clone(&runtime),
                local_auth: None,
                local_login_window: false,
                local_login_completed: false,
                local_login_updated: false,
                public_ca,
            })
        })?;
        #[cfg(test)]
        if runtime.failed_setup_once.swap(false, Ordering::SeqCst) {
            return Err(stopped());
        }
        let stdin = process.child.stdin.take().ok_or_else(stopped)?;
        let stdout = process.child.stdout.take().ok_or_else(stopped)?;
        let stderr = process.child.stderr.take().ok_or_else(stopped)?;
        let (tx, rx) = mpsc::sync_channel(32);
        let (write_tx, write_rx) = mpsc::sync_channel::<zeroize::Zeroizing<Vec<u8>>>(2);
        let write_errors = tx.clone();
        process.input = Some(write_tx);
        process.output = Some(rx);
        let writer = thread::Builder::new()
            .spawn(move || {
                let mut stdin = stdin;
                while let Ok(bytes) = write_rx.recv() {
                    if stdin.write_all(&bytes).and_then(|_| stdin.flush()).is_err() {
                        let _ = write_errors.try_send(Err(stopped()));
                        break;
                    }
                }
            })
            .map_err(|_| stopped())?;
        process.readers.push(writer);
        let out = thread::Builder::new()
            .spawn(move || {
                let mut reader = BufReader::new(stdout);
                let mut total = 0usize;
                loop {
                    let mut line = Vec::new();
                    let n = match Read::by_ref(&mut reader)
                        .take(MAX_LINE as u64 + 1)
                        .read_until(b'\n', &mut line)
                    {
                        Ok(n) => n,
                        Err(_) => {
                            let _ = tx.send(Err(stopped()));
                            break;
                        }
                    };
                    if n == 0 {
                        let _ = tx.send(Err(stopped()));
                        break;
                    }
                    total = total.saturating_add(n);
                    if line.len() > MAX_LINE || total > MAX_BYTES {
                        let _ = tx.send(Err(protocol_error(ProtocolReason::ByteLimit)));
                        break;
                    }
                    if line.last() != Some(&b'\n') {
                        let _ = tx.send(Err(invalid()));
                        break;
                    }
                    let value = serde_json::from_slice::<Value>(&line)
                        .map_err(|_| invalid())
                        .and_then(|v| if v.is_object() { Ok(v) } else { Err(invalid()) });
                    let bad = value.is_err();
                    if tx.send(value).is_err() || bad {
                        break;
                    }
                }
            })
            .map_err(|_| stopped())?;
        process.readers.push(out);
        let stderr_stop = stop.clone();
        #[cfg(test)]
        let mut tls_stderr_matcher=tls_stderr_flags.map(tls_stderr::Matcher::new);
        let err = thread::Builder::new()
            .spawn(move || {
                let mut stderr = stderr;
                let mut buffer = [0u8; 4096];
                let mut bytes = 0usize;
                while let Ok(n) = stderr.read(&mut buffer) {
                    if n == 0 {
                        break;
                    }
                    bytes = bytes.saturating_add(n);
                    if bytes > MAX_BYTES {
                        stderr_stop.store(true, Ordering::SeqCst);
                        break;
                    }
                    #[cfg(test)] if let Some(matcher)=tls_stderr_matcher.as_mut(){matcher.feed(&buffer[..n]);}
                }
                #[cfg(test)] {use zeroize::Zeroize;buffer.zeroize();}
            })
            .map_err(|_| stopped())?;
        process.readers.push(err);
        Ok(process)
    }
    pub fn send(&self, id: Option<u64>, method: &str, params: Value) -> NativeResult<()> {
        let mut value = serde_json::json!({"method":method});
        value["params"]=params;
        if let Some(id) = id {
            value["id"] = json!(id)
        }
        self.send_value(&mut value)
    }
    fn send_value(&self, value: &mut Value) -> NativeResult<()> {
        // Secret fields exist only in the bounded private pipe. Wipe both the
        // transient JSON Strings and the queued serialized buffer on every exit.
        let encoded = serde_json::to_vec(&value);
        use zeroize::Zeroize;
        for parent in ["params", "result"] {
            for key in ["accessToken", "chatgptAccountId"] {
                if let Some(Value::String(s))=value.get_mut(parent).and_then(|v|v.get_mut(key)) {s.zeroize();}
            }
        }
        let mut bytes = zeroize::Zeroizing::new(encoded.map_err(|_| invalid())?);
        if bytes.len() > 262144 {
            return Err(protocol_error(ProtocolReason::ByteLimit));
        }
        bytes.push(b'\n');
        self.runtime.commit(|| {
            self.check()?;
            self.input
                .as_ref()
                .ok_or_else(stopped)?
                .try_send(bytes)
                .map_err(|_| stopped())
        })
    }
    pub(crate) fn start_local_auth(&mut self, source: Arc<dyn crate::codex_auth::TokenSource>) -> NativeResult<()> {
        self.check()?;
        #[cfg(test)] crate::codex::readonly_inspection_trace::event(crate::codex::readonly_inspection_trace::Stage::LocalAuthRead,false);
        let session=crate::codex_auth::Session::open(source)?;
        self.check()?;
        session.valid_for(self.deadline.saturating_duration_since(Instant::now()))?;
        #[cfg(test)] crate::codex::readonly_inspection_trace::event(crate::codex::readonly_inspection_trace::Stage::LocalAuthRead,true);
        let payload=session.login_payload()?;
        self.local_auth=Some(session);
        self.local_login_window=true;
        let result=self.request(20,"account/login/start",payload)?;
        if result!=serde_json::json!({"type":"chatgptAuthTokens"}) {return Err(crate::codex_auth::unavailable());}
        Ok(())
    }
    pub(crate) fn close_local_login_window(&mut self) {self.local_login_window=false;}
    pub(crate) fn recheck_local_auth(&self) -> NativeResult<()> {
        self.check()?;
        #[cfg(test)] crate::codex::readonly_inspection_trace::event(crate::codex::readonly_inspection_trace::Stage::SourceRecheck,false);
        self.local_auth.as_ref().ok_or_else(crate::codex_auth::unavailable)?.recheck()?;
        #[cfg(test)] crate::codex::readonly_inspection_trace::event(crate::codex::readonly_inspection_trace::Stage::SourceRecheck,true);
        self.check()
    }
    pub(crate) fn local_subject(&self, account:&Value, reread:bool) -> NativeResult<String> {
        self.check()?;
        let auth=self.local_auth.as_ref().ok_or_else(crate::codex_auth::unavailable)?;
        if reread {
            #[cfg(test)] crate::codex::readonly_inspection_trace::event(crate::codex::readonly_inspection_trace::Stage::SourceRecheck,false);
            auth.recheck()?;
            #[cfg(test)] crate::codex::readonly_inspection_trace::event(crate::codex::readonly_inspection_trace::Stage::SourceRecheck,true);
            self.check()?;
        }
        let identity=auth.bind_account(account)?;
        Ok(crate::codex::digest(&serde_json::to_vec(&(crate::codex::subject(account)?,identity)).map_err(|_| invalid())?))
    }
    pub(crate) fn read_local_subject(&mut self, id:u64, reread:bool) -> NativeResult<String> {
        let account=self.request(id,"account/read",serde_json::json!({"refreshToken":false}))?;
        self.local_subject(&account,reread)
    }
    fn consume_local_auth(&mut self, value:&mut Value) -> NativeResult<bool> {
        #[cfg(test)] if let Some(method)=value["method"].as_str() {crate::codex::readonly_inspection_trace::notification(method);}
        if value["method"]=="account/chatgptAuthTokens/refresh" {
            if value.as_object().is_none_or(|v|v.keys().any(|k|!matches!(k.as_str(),"id"|"method"|"params"|"jsonrpc"))) {return Err(crate::codex_auth::unavailable());}
            let id=value.get("id").filter(|id|id.as_u64().is_some() || id.as_str().is_some_and(|s|!s.is_empty() && s.len()<=128 && s.bytes().all(|c|c.is_ascii_alphanumeric() || b"-_:".contains(&c)))).cloned().ok_or_else(crate::codex_auth::unavailable)?;
            self.check()?;
            let params=value.get_mut("params").map(Value::take).ok_or_else(crate::codex_auth::unavailable)?;
            let remaining=self.deadline.saturating_duration_since(Instant::now());
            let result=self.local_auth.as_mut().ok_or_else(crate::codex_auth::unavailable)?.refresh(params,remaining)?;
            let mut reply=serde_json::json!({"id":id});reply["result"]=result;
            self.send_value(&mut reply)?;
            return Ok(true);
        }
        if self.local_login_window && value.get("id").is_none() {
            if value["method"]=="account/login/completed" {
                let p=&value["params"];
                #[cfg(test)] crate::codex::readonly_inspection_trace::completion(p,self.local_login_completed);
                #[cfg(test)] if self.local_login_completed || p["success"]!=true || !p["loginId"].is_null() || !p["error"].is_null() {
                    use crate::codex::readonly_inspection_trace::{self as trace,AuthRejection as R};
                    trace::reject(if self.local_login_completed{R::LoginCompletionRepeated}else if p["success"]!=true{R::LoginCompletionNotSuccessful}else if !p["loginId"].is_null(){R::LoginCompletionHasId}else{R::LoginCompletionHasError});
                }
                if self.local_login_completed || p["success"]!=true || !p["loginId"].is_null() || !p["error"].is_null() {return Err(crate::codex_auth::unavailable());}
                self.local_login_completed=true; return Ok(true);
            }
            if value["method"]=="account/updated" && value["params"]["reason"].is_null() {
                #[cfg(test)] if self.local_login_updated || value["params"]["authMode"]!="chatgptAuthTokens" {
                    use crate::codex::readonly_inspection_trace::{self as trace,AuthRejection as R};
                    trace::reject(if self.local_login_updated{R::AccountUpdateRepeated}else{R::AccountUpdateMode});
                }
                if self.local_login_updated || value["params"]["authMode"]!="chatgptAuthTokens" {return Err(crate::codex_auth::unavailable());}
                self.local_login_updated=true; return Ok(true);
            }
        }
        Ok(false)
    }
    fn check(&self) -> NativeResult<()> {
        check_running(&self.runtime, &self.stop, self.deadline)
    }
    fn receive(&mut self, wait: Duration) -> NativeResult<Option<Value>> {
        self.check()?;
        let wait = wait.min(self.deadline.saturating_duration_since(Instant::now()));
        match self.output.as_ref().ok_or_else(stopped)?.recv_timeout(wait) {
            Ok(v) => {
                self.check()?;
                self.count += 1;
                if self.count > MAX_EVENTS {
                    return Err(protocol_error(ProtocolReason::EventLimit));
                }
                let mut value=v?;
                if self.consume_local_auth(&mut value)? {Ok(None)} else {Ok(Some(value))}
            }
            Err(mpsc::RecvTimeoutError::Timeout) => Ok(None),
            Err(_) => Err(stopped()),
        }
    }
    pub fn next(&mut self, wait: Duration) -> NativeResult<Option<Value>> {
        if let Some(v) = self.queue.pop_front() {
            self.check()?;
            Ok(Some(v))
        } else {
            self.receive(wait)
        }
    }
    pub fn request(&mut self, id: u64, method: &str, params: Value) -> NativeResult<Value> {
        #[cfg(test)] crate::codex::readonly_inspection_trace::rpc(method,false);
        self.send(Some(id), method, params)?;
        loop {
            if let Some(v) = self.receive(Duration::from_millis(20))? {
                if v.get("method").is_some() {
                    if self.queue.len() >= 64 {
                        return Err(protocol_error(ProtocolReason::EventLimit));
                    }
                    self.queue.push_back(v);
                    continue;
                }
                if id == 7 && v["id"] == 6 && v.get("result").is_some() && v.get("error").is_none()
                {
                    if self.queue.len() >= 64 {
                        return Err(protocol_error(ProtocolReason::EventLimit));
                    }
                    self.queue.push_back(v);
                    continue;
                }
                if v["id"] != id || v.get("error").is_some() || v.get("result").is_none() {
                    return Err(invalid());
                }
                #[cfg(test)] crate::codex::readonly_inspection_trace::rpc(method,true);
                return Ok(v["result"].clone());
            }
        }
    }
    /// Kill the whole dedicated group before returning any accepted plan. Readers
    /// are joined after closing channels, so a saturated pipe cannot deadlock quit.
    pub fn finish(&mut self) -> NativeResult<()> {
        self.terminate()?;
        self.public_ca.verify()
    }
    fn unconfirmed(&mut self) -> NativeError {
        self.termination_failed = true;
        self.runtime.quarantine();
        quarantined()
    }
    fn terminate(&mut self) -> NativeResult<()> {
        fn signal_error() -> bool {
            // Darwin can report EPERM for an already-exited zombie-only group.
            // Neither code releases a plan: successful wait/reap below is still
            // mandatory. A live child that cannot be killed fails that wait.
            !matches!(
                std::io::Error::last_os_error().raw_os_error(),
                Some(libc::ESRCH | libc::EPERM)
            )
        }
        if self.terminated {
            return if self.termination_failed {
                Err(self.unconfirmed())
            } else {
                Ok(())
            };
        }
        self.input.take();
        self.output.take();
        if !self.group_signalled {
            #[cfg(unix)]
            unsafe {
                if libc::kill(-(self.child.id() as i32), libc::SIGTERM) == -1 {
                    self.termination_failed |= signal_error();
                }
            }
            // Retain the unreaped child PID through the final group signal.
            thread::sleep(Duration::from_millis(150));
            #[cfg(unix)]
            unsafe {
                if libc::kill(-(self.child.id() as i32), libc::SIGKILL) == -1 {
                    self.termination_failed |= signal_error();
                }
            }
            #[cfg(not(unix))]
            if let Err(error) = self.child.kill() {
                if error.raw_os_error() != Some(libc::ESRCH) {
                    self.termination_failed = true;
                }
            }
            // Never signal this PID/PGID again after any wait attempt, even if
            // that wait errors. A future Drop may retry observing/reaping only.
            self.group_signalled = true;
        }
        // No group signal occurs after this point. A bounded successful
        // try_wait is the final wait/reap confirmation required to release a plan.
        let deadline = Instant::now() + Duration::from_millis(750);
        loop {
            match self.child.try_wait() {
                Ok(Some(_)) => {
                    self.terminated = true;
                    break;
                }
                Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(5)),
                _ => return Err(self.unconfirmed()),
            }
        }
        if self.termination_failed {
            return Err(self.unconfirmed());
        }
        let deadline = Instant::now() + Duration::from_millis(750);
        while self.readers.iter().any(|reader| !reader.is_finished()) {
            if Instant::now() >= deadline {
                return Err(self.unconfirmed());
            }
            thread::sleep(Duration::from_millis(5));
        }
        let mut reader_failed = false;
        for reader in self.readers.drain(..) {
            if reader.join().is_err() {
                reader_failed = true;
            }
        }
        if reader_failed {
            return Err(self.unconfirmed());
        }
        // This fixture-only failure is injected after a real safe reap/drain;
        // it simulates inability to confirm and never leaves a synthetic child.
        #[cfg(test)]
        if self.runtime.simulated_confirmation_failure() {
            return Err(self.unconfirmed());
        }
        if let Some(installation) = &mut self.installation {
            installation.confirm_reaped_and_drained();
        }
        Ok(())
    }
    pub(crate) fn begin_login_wait(&mut self) {
        self.deadline = Instant::now() + Duration::from_secs(600);
    }
    pub(crate) fn shorten_deadline(&mut self, duration: Duration) {
        self.deadline = self.deadline.min(Instant::now() + duration);
    }
}
impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.terminate();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn run_stop_diagnostics_preserve_quarantine_then_cancel_then_deadline_priority() {
        let runtime = RuntimeFence::default();
        let stop = AtomicBool::new(false);
        let past = Instant::now() - Duration::from_millis(1);
        let error = check_running(&runtime, &stop, past).unwrap_err();
        assert!(is_deadline(&error));
        stop.store(true, Ordering::SeqCst);
        let error = check_running(&runtime, &stop, past).unwrap_err();
        assert_eq!(error.kind, "process");
        assert!(!is_deadline(&error));
        runtime.quarantine();
        let error = check_running(&runtime, &stop, past).unwrap_err();
        assert_eq!(error.kind, "unsupported");
        assert!(error.message.contains("本次运行已隔离"));
        assert!(!is_deadline(&error));
        assert!(!is_deadline(&NativeError::new(
            "protocol",
            DEADLINE_MESSAGE
        )));
        assert!(!is_deadline(&NativeError::new(
            "process",
            "untrusted timeout words"
        )));
    }
    #[test]
    fn quarantine_serializes_a_queued_spawn_and_later_result_acceptance() {
        let runtime = Arc::new(RuntimeFence::default());
        let gate = runtime.lock().unwrap();
        let (entered, waiting) = mpsc::channel();
        let attempts = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let worker_runtime = Arc::clone(&runtime);
        let worker_attempts = Arc::clone(&attempts);
        let worker = thread::spawn(move || {
            worker_runtime.check().unwrap();
            entered.send(()).unwrap();
            worker_runtime.spawn(&Arc::new(AtomicBool::new(false)), || {
                worker_attempts.fetch_add(1, Ordering::SeqCst);
                Ok(())
            })
        });
        waiting.recv_timeout(Duration::from_secs(1)).unwrap();
        runtime.quarantine_locked(&gate);
        drop(gate);
        assert_eq!(worker.join().unwrap().unwrap_err().kind, "unsupported");
        assert_eq!(attempts.load(Ordering::SeqCst), 0);
        assert!(runtime.commit(|| Ok(())).is_err());
    }
}
