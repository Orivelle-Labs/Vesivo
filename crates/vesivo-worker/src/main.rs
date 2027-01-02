//! Trusted parent protocol. The reader never owns a database. It can cancel
//! an in-flight call while the single coordinator is blocked in the adapter.
#[cfg(all(windows, feature = "windows-acceptance", not(debug_assertions)))]
compile_error!("The Windows acceptance probe must never be present in a distribution build.");

mod adapter;
#[cfg(windows)]
mod windows;

use std::{
    env,
    io::{self, BufRead, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    thread,
    time::{Duration, Instant},
};
use vesivo_core::{Host, Result, Service, V, internal_method, json, n, s, safe_error, stable_id};
use zeroize::Zeroizing;
const FRAME: usize = 262144;
const REQUEST: usize = 65536;
const OUTPUT: usize = vesivo_core::vision::FRAME_BYTES;
static STOP: AtomicBool = AtomicBool::new(false);
#[cfg(unix)]
extern "C" fn interrupt(_: libc::c_int) {
    STOP.store(true, Ordering::Release)
}
fn send(value: &V) {
    let mut bytes = Zeroizing::new(serde_json::to_vec(value).unwrap_or_default());
    bytes.push(b'\n');
    let mut output = io::stdout().lock();
    if bytes.len() > OUTPUT
        || output
            .write_all(&bytes)
            .and_then(|_| output.flush())
            .is_err()
    {
        STOP.store(true, Ordering::Release)
    }
}

// Only the current operation can receive a callback. A cancelled operation's
// late packets may carry diagnostic evidence, never a new credential or plan.
struct Pending {
    envelope: &'static str,
    key: &'static str,
    id: String,
    sender: SyncSender<V>,
}
#[derive(Default)]
struct Replies(Mutex<Option<Pending>>);
struct Subscription<'a> {
    owner: &'a Replies,
    rx: Receiver<V>,
}
impl Drop for Subscription<'_> {
    fn drop(&mut self) {
        self.owner
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
    }
}
impl Replies {
    fn subscribe(
        &self,
        envelope: &'static str,
        key: &'static str,
        id: &str,
    ) -> Result<Subscription<'_>> {
        let mut slot = self.0.lock().map_err(|_| safe_error("process"))?;
        if slot.is_some() {
            return Err(safe_error("conflict"));
        }
        let (sender, rx) = mpsc::sync_channel(4);
        *slot = Some(Pending {
            envelope,
            key,
            id: id.into(),
            sender,
        });
        Ok(Subscription { owner: self, rx })
    }
    fn deliver(&self, mut packet: V) {
        let guard = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(p) = guard.as_ref()
            && packet[p.envelope][p.key] == p.id
        {
            let _ = p.sender.try_send(packet[p.envelope].take());
        }
    }
}

struct Channel {
    root: PathBuf,
    cli: PathBuf,
    callbacks: Replies,
    generation: AtomicU64,
    active: AtomicU64,
    busy: AtomicBool,
    pending_updates: AtomicUsize,
    analyzing: AtomicBool,
    revision: AtomicU64,
    interruption: Mutex<Option<Interruption>>,
}
// Owned by the first stop request that actually interrupts the active work.
// Later commands have no claim on its progress, even with the same revision.
struct Interruption {
    generation: u64,
    request_id: String,
    revision: u64,
    finish_analysis: bool,
}
// The host clears the environment before entering the private worker profile.
// A runtime inherited from a shell or a legacy supervisor is not admissible.
fn isolated_environment(path: Option<&std::ffi::OsStr>, inherited: bool) -> bool {
    #[cfg(unix)]
    let valid_path = path == Some(std::ffi::OsStr::new("/usr/bin:/bin"));
    #[cfg(windows)]
    let valid_path =
        vesivo_core::windows_job::system_dir().is_ok_and(|dir| path == Some(dir.as_os_str()));
    valid_path && !inherited
}
fn owned(root: &Path, cli: &Path) -> bool {
    let base = root.join("external/v1/worker");
    #[cfg(unix)]
    let (leaf, marker) = ("cli/lark-cli", "owned-seatbelt-v1");
    #[cfg(windows)]
    let (leaf, marker) = ("cli/lark-cli.exe", "owned-desktop-v1");
    root.is_absolute()
        && cli.is_absolute()
        && cli.ends_with(leaf)
        && isolated_environment(
            env::var_os("PATH").as_deref(),
            ["NODE_OPTIONS", "NODE_PATH", "NODE_EXTRA_CA_CERTS"]
                .iter()
                .any(|key| env::var_os(key).is_some()),
        )
        && env::var("VESIVO_EXTERNAL_PROFILE").as_deref() == Ok(marker)
        && env::current_dir().is_ok_and(|d| {
            #[cfg(windows)]
            {
                let cwd = base.join("cwd");
                vesivo_core::platform::check_private_dir(&cwd).is_ok()
                    && vesivo_core::platform::path_id(&cwd).is_ok_and(|id| {
                        vesivo_core::platform::path_id(&d).is_ok_and(|other| id == other)
                    })
            }
            #[cfg(unix)]
            {
                d == base.join("cwd")
            }
        })
        && [
            ("HOME", "home"),
            ("TMPDIR", "tmp"),
            ("TMP", "tmp"),
            ("TEMP", "tmp"),
            ("XDG_CONFIG_HOME", "config"),
            ("XDG_CACHE_HOME", "cache"),
            ("XDG_DATA_HOME", "data"),
            ("XDG_STATE_HOME", "state"),
        ]
        .iter()
        .all(|(key, sub)| env::var_os(key).is_some_and(|p| Path::new(&p) == base.join(sub)))
}
fn transport(
    root: &Path,
    cli: &Path,
    kind: &str,
    params: V,
    cancelled: &dyn Fn() -> bool,
) -> Result<V> {
    #[cfg(unix)]
    {
        adapter::call(root, cli, kind, params, cancelled)
    }
    #[cfg(windows)]
    {
        if !owned(root, cli) {
            return Err(safe_error("unsupported"));
        }
        windows::call(kind, params, cancelled)
    }
}

struct LoginProcess {
    cancelled: Arc<AtomicBool>,
    job: Option<thread::JoinHandle<Result<V>>>,
}
impl LoginProcess {
    fn start(
        job: impl FnOnce(&AtomicBool) -> Result<V> + Send + 'static,
    ) -> Result<vesivo_core::LoginWait> {
        let cancelled = Arc::new(AtomicBool::new(false));
        let signal = cancelled.clone();
        let task = thread::Builder::new()
            .name("vesivo-login".into())
            .spawn(move || job(&signal))
            .map_err(|_| safe_error("process"))?;
        let mut owner = Self {
            cancelled,
            job: Some(task),
        };
        Ok(Box::new(move || owner.poll()))
    }
    fn poll(&mut self) -> Result<Option<V>> {
        if self.job.as_ref().is_some_and(|job| !job.is_finished()) {
            return Ok(None);
        }
        let job = self.job.take().ok_or_else(|| safe_error("process"))?;
        job.join().map_err(|_| safe_error("process"))?.map(Some)
    }
}
impl Drop for LoginProcess {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
        if let Some(job) = self.job.take() {
            let _ = job.join();
        }
    }
}
impl Host for Channel {
    #[cfg(any(windows, target_os = "macos"))]
    fn smaller_jpeg(&self, encoded: &str) -> Option<String> {
        if self.cancelled() {
            return None;
        }
        adapter::smaller_jpeg(encoded)
    }
    fn wait_login(&self, code: &str, slot: Option<uuid::Uuid>) -> Result<vesivo_core::LoginWait> {
        if self.cancelled() || !self.profile_ready() {
            return Err(safe_error("process"));
        }
        let args = json!({"name":"completeLogin","params":{"deviceCode":code},"slot":slot});
        let root = self.root.clone();
        let cli = self.cli.clone();
        LoginProcess::start(move |stop| {
            transport(&root, &cli, "cli", args, &|| {
                stop.load(Ordering::Acquire) || STOP.load(Ordering::Acquire)
            })
        })
    }
    fn emit(&self, event: V) {
        if let Some(r) = event["snapshot"]["revision"].as_u64() {
            self.revision.fetch_max(r, Ordering::AcqRel);
        }
        send(&event)
    }
    fn interrupted_progress(&self, previous_revision: u64) {
        let mut slot = self.interruption.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ticket) = slot.as_mut()
            && ticket.generation == self.active.load(Ordering::Acquire) + 1
            && ticket.revision == previous_revision
            && self.revision.load(Ordering::Acquire) == previous_revision + 1
        {
            ticket.revision += 1;
        }
    }
    #[cfg(windows)]
    fn profile_cleanup_ready(&self) -> bool {
        self.profile_ready() && windows::live()
    }
    fn profile_ready(&self) -> bool {
        #[cfg(windows)]
        if !windows::available() {
            return false;
        }
        owned(&self.root, &self.cli)
    }
    fn set_analyzing(&self, active: bool) {
        self.analyzing.store(active, Ordering::Release);
    }
    fn update_pending(&self) -> bool {
        self.pending_updates.load(Ordering::Acquire) != 0
    }
    fn interruption_pending(&self) -> bool {
        STOP.load(Ordering::Acquire)
            || self.generation.load(Ordering::Acquire) != self.active.load(Ordering::Acquire)
    }
    fn cancelled(&self) -> bool {
        if STOP.load(Ordering::Acquire) {
            return true;
        }
        let generation = self.generation.load(Ordering::Acquire);
        let active = self.active.load(Ordering::Acquire);
        if generation == active {
            return false;
        }
        // A reply handoff may wait for the current analysis alone. A second
        // stop, revocation or the end of that scope reinstates the barrier.
        generation != active + 1
            || !self.analyzing.load(Ordering::Acquire)
            || !self
                .interruption
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_ref()
                .is_some_and(|t| t.generation == generation && t.finish_analysis)
    }
    fn call(&self, kind: &str, mut arg: V) -> Result<V> {
        if !arg.is_object() {
            return Err(safe_error("validation"));
        }
        match kind {
            "cli" | "registration" if self.profile_ready() => {
                transport(&self.root, &self.cli, kind, arg, &|| self.cancelled())
            }
            #[cfg(windows)]
            "credential" | "profile" if self.profile_ready() => {
                transport(&self.root, &self.cli, kind, arg, &|| self.cancelled())
            }
            #[cfg(unix)]
            "credential" => {
                if !self.profile_ready()
                    || !matches!(s(&arg["operation"]), "get" | "set" | "delete")
                    || uuid::Uuid::parse_str(s(&arg["attemptId"])).is_err()
                    || (arg["operation"] == "set"
                        && arg["value"].as_str().is_none_or(|v| v.len() > 16384))
                {
                    return Err(safe_error("validation"));
                }
                let preserve = arg["operation"] == "set";
                if !preserve && self.cancelled() {
                    return Err(safe_error("process"));
                }
                let id = self.id();
                arg["requestId"] = json!(id);
                arg["event"] = json!("credential");
                let reply = self.wait_for(
                    "nativeCredentialReply",
                    "requestId",
                    &id,
                    30000,
                    preserve,
                    &arg,
                )?;
                if reply["ok"] != true
                    || reply
                        .get("value")
                        .is_some_and(|v| v.as_str().is_none_or(|t| t.len() > 16384))
                {
                    return Err(safe_error("storage"));
                }
                Ok(reply["value"].clone())
            }
            "model" => {
                // Separate validated binary parts from the unchanged limit on
                // transcript, tool schema and ordinary request metadata.
                let images = arg.as_object_mut().and_then(|m| m.remove("images"));
                if let Some(parts) = &images
                    && !valid_images(parts)
                {
                    return Err(safe_error("protocol"));
                }
                if arg.to_string().len() > 65536 {
                    return Err(safe_error("protocol"));
                }
                if let Some(parts) = images {
                    arg["images"] = parts;
                }
                // Move the potentially multi-megabyte request into the
                // envelope without serializing a second copy of every JPEG.
                let mut packet = json!({"event":"model"});
                packet["request"] = arg;
                let arg = &packet["request"];
                let id = s(&arg["callId"]);
                let timeout = n(&arg["timeoutMs"]);
                if self.cancelled() {
                    return Err(safe_error("process"));
                }
                if !stable_id(&arg["callId"])
                    || !(1..=vesivo_core::agent_limits::MODEL_TIMEOUT_MS).contains(&timeout)
                    || !arg["messages"].is_array()
                    || !arg["tools"].is_array()
                {
                    return Err(safe_error("protocol"));
                }
                let result = self.wait_for(
                    "nativeModelReply",
                    "callId",
                    id,
                    timeout as u64 + 1500,
                    false,
                    &packet,
                );
                if result.is_err() {
                    send(&json!({"event":"model_cancel","callId":id}));
                }
                let reply = result?;
                if reply["ok"] == true
                    && (reply["modelFingerprint"] != arg["modelFingerprint"]
                        || reply["message"]["role"] != "assistant"
                        || !reply["usage"].is_object()
                        || reply.to_string().len() > 131072)
                {
                    return Err(safe_error("protocol"));
                }
                Ok(reply)
            }
            _ => Err(safe_error("unsupported")),
        }
    }
}
impl Channel {
    fn new(root: PathBuf, cli: PathBuf) -> Self {
        Self {
            root,
            cli,
            callbacks: Default::default(),
            generation: 0.into(),
            active: 0.into(),
            busy: false.into(),
            pending_updates: 0.into(),
            analyzing: false.into(),
            revision: 0.into(),
            interruption: Default::default(),
        }
    }
    fn enqueue_generation(&self, request: &V) -> u64 {
        // Keep reading callback frames while the coordinator finishes its
        // current job. A queued install yields the next scheduling slot, but
        // unlike a user stop it must not interrupt an in-flight operation.
        if request["method"] == "runtime.prepareUpdate" && internal_request(request) {
            self.pending_updates.fetch_add(1, Ordering::AcqRel);
        }
        let current = self.generation.load(Ordering::Acquire);
        if !cancels(request) {
            return current;
        }
        if protective(request) {
            let mut slot = self.interruption.lock().unwrap_or_else(|e| e.into_inner());
            let revision = self.revision.load(Ordering::Acquire);
            if request["expectedRevision"] != revision || !stable_id(&request["requestId"]) {
                // The coordinator still owns validation and duplicate receipts.
                // An already outdated stop must not interrupt unrelated work.
                return current;
            }
            if self.active.load(Ordering::Acquire) == current && self.busy.load(Ordering::Acquire) {
                *slot = Some(Interruption {
                    generation: current + 1,
                    request_id: s(&request["requestId"]).to_owned(),
                    revision,
                    finish_analysis: request["method"] == "agent.takeover"
                        && self.analyzing.load(Ordering::Acquire),
                });
            }
        }
        self.generation.fetch_add(1, Ordering::AcqRel) + 1
    }
    fn activate(&self, request: &mut V, generation: u64) {
        if request["method"] == "runtime.prepareUpdate" && internal_request(request) {
            self.pending_updates.fetch_sub(1, Ordering::AcqRel);
        }
        let mut slot = self.interruption.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ticket) = slot.take_if(|t| t.generation == generation)
            && ticket.request_id == s(&request["requestId"])
            && protective(request)
        {
            // The reader enqueues exactly one cancelling command per generation.
            // Only contiguous, explicitly marked progress can advance its CAS.
            // A real change anywhere in the chain still fails in Service::handle.
            request["expectedRevision"] = json!(ticket.revision);
        }
        self.active.store(generation, Ordering::Release);
    }
    fn wait_for(
        &self,
        envelope: &'static str,
        key: &'static str,
        id: &str,
        timeout: u64,
        preserve: bool,
        request: &V,
    ) -> Result<V> {
        let end = Instant::now() + Duration::from_millis(timeout);
        let subscription = self.callbacks.subscribe(envelope, key, id)?;
        if !preserve && self.cancelled() {
            return Err(safe_error("process"));
        }
        send(request);
        let rx = &subscription.rx;
        let mut diag = None;
        while Instant::now() < end && (preserve || !self.cancelled()) {
            match rx.recv_timeout(Duration::from_millis(40)) {
                Ok(mut reply) => {
                    if envelope == "nativeModelReply" && reply.get("ok").is_none() {
                        if reply.as_object().is_some_and(|o| o.len() == 2) {
                            diag = reply.get("apiLocalDiagnostic").cloned();
                        }
                        continue;
                    }
                    if reply["ok"] == false
                        && reply.get("apiLocalDiagnostic").is_none()
                        && let Some(info) = diag
                    {
                        reply["apiLocalDiagnostic"] = info
                    }
                    if !preserve && self.cancelled() {
                        break;
                    }
                    return Ok(reply);
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                _ => {}
            }
        }
        Err(safe_error(if preserve { "storage" } else { "process" }))
    }
    fn reject(&self, id: &V, kind: &str) {
        send(
            &json!({"requestId":if stable_id(id){s(id)}else{"invalid"},"revision":self.revision.load(Ordering::Acquire),"ok":false,"error":safe_error(kind)}),
        )
    }
}
fn protective(v: &V) -> bool {
    vesivo_core::protective_control(s(&v["method"]), &v["params"])
}
fn internal_request(r: &V) -> bool {
    let method = s(&r["method"]);
    // Only the trusted desktop host writes this pipe. Its model operations
    // reserve the original UI request ID in the shared receipt ledger. The
    // public IPC validator rejects native.bump itself.
    internal_method(method)
        && (method == "native.bump" || s(&r["requestId"]).starts_with("native-"))
}
fn cancels(v: &V) -> bool {
    if v["method"] == "agent.takeover" {
        // Giving work back does not interrupt another conversation. Keep the
        // barrier on an ambiguous direction without granting a revision handoff.
        return v["params"]["takenOver"] != false;
    }
    protective(v)
        || matches!(
            s(&v["method"]),
            "runtime.shutdown"
                | "runtime.sleep"
                | "native.modelChanged"
                | "connection.cancel"
                | "connection.disconnect"
                | "connection.archivePreparation"
                | "agent.policy.save"
                | "agent.policy.inherit"
                | "agent.replies"
                | "agent.drafts"
                | "agent.learning"
                | "agent.focusManage"
                | "agent.focusSave"
                | "chats.update"
                | "data.eraseAll"
                | "data.clearConfiguration"
                | "data.deleteBodies"
        )
}
enum Event {
    Request(V, u64),
    Diagnostic(V),
}
fn reader(host: Arc<Channel>, tx: SyncSender<Event>) {
    let mut input = io::stdin().lock();
    while !STOP.load(Ordering::Acquire) {
        let mut line = Zeroizing::new(Vec::new());
        let Ok(size) =
            std::io::Read::take(&mut input, (FRAME + 1) as u64).read_until(b'\n', &mut line)
        else {
            break;
        };
        if size == 0 || size > FRAME || !line.ends_with(b"\n") {
            break;
        }
        let Ok(v) = serde_json::from_slice::<V>(&line) else {
            host.reject(&V::Null, "protocol");
            continue;
        };
        if v.as_object().is_some_and(|o| o.len() == 1)
            && (v.get("nativeModelReply").is_some() || v.get("nativeCredentialReply").is_some())
        {
            if let Some(r) = v.get("nativeModelReply")
                && r.get("apiLocalDiagnostic").is_some()
                && (r.get("ok").is_none() || r["ok"] == false)
            {
                let _ = tx.try_send(Event::Diagnostic(r.clone()));
            }
            host.callbacks.deliver(v);
            continue;
        }
        if size > REQUEST + 1 {
            host.reject(&v["requestId"], "validation");
            continue;
        }
        let generation = host.enqueue_generation(&v);
        if tx.try_send(Event::Request(v, generation)).is_err() {
            break;
        }
    }
    STOP.store(true, Ordering::Release);
}
fn run() -> Result<()> {
    #[cfg(windows)]
    if env::args_os().nth(1).is_some_and(|s| s == "--feishu-admin") {
        // Installer only. Never open desktop databases or start the CLI.
        return windows::admin(env::args_os().skip(2));
    }
    let var = |name: &str| {
        env::var_os(name)
            .map(PathBuf::from)
            .filter(|v| v.is_absolute())
            .ok_or_else(|| safe_error("unsupported"))
    };
    #[cfg(windows)]
    if env::args_os().len() == 3 {
        let mut args = env::args_os().skip(1);
        let command = args.next().ok_or_else(|| safe_error("validation"))?;
        let value = args
            .next()
            .and_then(|v| v.into_string().ok())
            .ok_or_else(|| safe_error("validation"))?;
        if command == "--feishu-service" {
            return windows::service(value);
        }
        #[cfg(feature = "windows-acceptance")]
        if command == "--windows-acceptance" {
            return windows::acceptance(&value);
        }
        return Err(safe_error("validation"));
    }
    if env::args_os().len() != 1 {
        return Err(safe_error("validation"));
    }
    let (tx, rx) = mpsc::sync_channel(64);
    let host = Arc::new(Channel::new(
        var("VESIVO_DATA_DIR")?,
        var("VESIVO_CLI_PATH")?,
    ));
    if !owned(&host.root, &host.cli) {
        return Err(safe_error("unsupported"));
    }
    #[cfg(all(windows, not(debug_assertions)))]
    {
        use vesivo_core::platform;
        if platform::installation_active() {
            return Err(safe_error("conflict"));
        }
        let intended = platform::desktop_profile()?;
        if platform::path_id(&intended)? != platform::path_id(&host.root)? {
            return Err(safe_error("unsupported"));
        }
    }
    #[cfg(windows)]
    if windows::initialize().is_err() {
        // Keep local access and diagnostics available if provisioning is
        // missing. No desktop-side credential store or CLI is substituted.
        eprintln!("vesivo_worker:feishu_service_unavailable");
    }
    let mut service = Service::open(&host.root, host.clone())?;
    // Only the worker holding the exclusive data directory lock may clean
    // up a previous process's interrupted downloads.
    #[cfg(unix)]
    adapter::cleanup_scratch(&host.root, &host.cli);
    let h = host.clone();
    thread::spawn(move || reader(h, tx));
    let mut next = Instant::now();
    while !STOP.load(Ordering::Acquire) {
        let event = rx.recv_timeout(next.saturating_duration_since(Instant::now()));
        host.busy.store(true, Ordering::Release);
        match event {
            Ok(Event::Request(mut r, generation)) => {
                if STOP.load(Ordering::Acquire) && r["method"] != "snapshot" {
                    break;
                }
                host.activate(&mut r, generation);
                let reply = service.handle(&r, internal_request(&r));
                host.revision
                    .fetch_max(n(&reply["revision"]) as u64, Ordering::AcqRel);
                send(&reply);
            }
            Ok(Event::Diagnostic(reply)) => {
                service.agent_local_diagnostic(&reply)?;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                // A timeout can race the reader. Only activate a new generation
                // when its queued command is dequeued, never on a timer.
                if let Err(err) = service.tick()
                    && err.kind == "storage"
                {
                    return Err(err);
                }
                next = Instant::now() + Duration::from_millis(250);
            }
        }
        host.busy.store(false, Ordering::Release);
    }
    // A closed pipe is a cancellation barrier. Only already queued, read-only
    // snapshot probes may be answered after EOF. Never drain pending mutations.
    for event in rx.try_iter() {
        if let Event::Request(request, _) = event
            && request["method"] == "snapshot"
        {
            send(&service.handle(&request, false));
        }
    }
    Ok(())
}
fn valid_images(value: &V) -> bool {
    use vesivo_core::vision;
    value.as_array().is_some_and(|parts| {
        !parts.is_empty()
            && vision::fits(parts.iter().map(|p| (s(&p["messageId"]), s(&p["jpeg"]))))
            && parts.iter().all(|p| {
                p.as_object().is_some_and(|m| m.len() == 2)
                    && stable_id(&p["messageId"])
                    && s(&p["messageId"]).starts_with("om_")
                    && vision::jpeg(s(&p["jpeg"]))
            })
    })
}

fn main() {
    #[cfg(unix)]
    unsafe {
        libc::umask(0o077);
        for sig in [libc::SIGINT, libc::SIGTERM] {
            libc::signal(sig, interrupt as *const () as libc::sighandler_t);
        }
    }
    std::panic::set_hook(Box::new(|_| eprintln!("vesivo_worker:process_failure")));
    if run().is_err() {
        #[cfg(all(windows, feature = "windows-acceptance"))]
        if env::args_os()
            .nth(1)
            .is_some_and(|s| s == "--windows-acceptance")
        {
            std::process::exit(1);
        }
        eprintln!("vesivo_worker:startup_or_storage_failure");
        std::process::exit(1)
    }
}

#[cfg(test)]
mod worker_tests {
    use super::*;
    fn busy_channel() -> Channel {
        let host = Channel::new(PathBuf::new(), PathBuf::new());
        host.busy.store(true, Ordering::Release);
        host.revision.store(35, Ordering::Release);
        host
    }
    #[test]
    fn only_the_model_receipt_reservation_can_reuse_a_product_id() {
        let id = uuid::Uuid::new_v4().to_string();
        let request = |method: &str, id: &str| json!({"method":method,"requestId":id,"params":{},"expectedRevision":1});
        assert!(internal_request(&request("native.bump", &id)));
        for method in [
            "native.modelChanged",
            "runtime.startup",
            "runtime.shutdown",
            "runtime.prepareUpdate",
            "runtime.cancelUpdate",
        ] {
            assert!(!internal_request(&request(method, &id)));
            assert!(internal_request(&request(method, &format!("native-{id}"))));
        }
        assert!(!internal_request(&request(
            "agent.learnNow",
            &format!("native-{id}")
        )));
    }

    #[test]
    fn queued_updates_yield_between_jobs_without_cancelling_current_work() {
        let host = busy_channel();
        let mut prepare =
            json!({"method":"runtime.prepareUpdate","requestId":"native-first","params":{}});
        let mut retry =
            json!({"method":"runtime.prepareUpdate","requestId":"native-second","params":{}});
        let mut invalid = json!({"method":"runtime.prepareUpdate","requestId":"web","params":{}});
        let generation = host.enqueue_generation(&invalid);
        assert!(!host.update_pending());
        host.activate(&mut invalid, generation);
        let first = host.enqueue_generation(&prepare);
        assert!(host.update_pending());
        assert!(!host.interruption_pending());
        assert!(!host.cancelled());
        let second = host.enqueue_generation(&retry);
        host.activate(&mut prepare, first);
        assert!(host.update_pending());
        host.activate(&mut retry, second);
        assert!(!host.update_pending());
        assert_eq!(first, generation);
        assert_eq!(second, generation);
    }

    #[test]
    fn worker_requires_the_clean_host_environment() {
        #[cfg(unix)]
        let path = Some(std::ffi::OsStr::new("/usr/bin:/bin"));
        #[cfg(windows)]
        let dir = vesivo_core::windows_job::system_dir().unwrap();
        #[cfg(windows)]
        let path = Some(dir.as_os_str());
        assert!(isolated_environment(path, false));
        assert!(!isolated_environment(path, true));
        assert!(!isolated_environment(None, false));
        assert!(!isolated_environment(
            Some(std::ffi::OsStr::new("/opt/bin:/usr/bin:/bin")),
            false
        ));
    }

    #[test]
    fn takeover_lets_only_the_current_analysis_finish_before_the_next_task() {
        let host = busy_channel();
        let mut request = json!({"requestId":"owner","method":"agent.takeover","expectedRevision":35,
            "params":{"chatId":"oc_group","takenOver":true}});
        host.set_analyzing(true);
        let generation = host.enqueue_generation(&request);
        assert!(host.interruption_pending());
        assert!(!host.cancelled());
        host.revision.store(36, Ordering::Release);
        host.interrupted_progress(35);
        host.set_analyzing(false);
        assert!(host.cancelled());
        host.activate(&mut request, generation);
        assert_eq!(request["expectedRevision"], 36);
        assert!(!host.interruption_pending());

        let host = busy_channel();
        host.set_analyzing(true);
        request["expectedRevision"] = json!(35);
        host.enqueue_generation(&request);
        assert!(!host.cancelled());
        host.enqueue_generation(&json!({"requestId":"revoke","method":"reading.revoke",
            "expectedRevision":35,"params":{"grantId":"grant"}}));
        assert!(host.cancelled());
    }
    #[test]
    fn only_the_interrupting_control_follows_its_own_progress() {
        for (method, params) in [
            ("runtime.pause", json!({"paused":true})),
            ("agent.configure", json!({"enabled":false})),
            ("reading.pause", json!({"grantId":"test","paused":true})),
            ("reading.mentions", json!({"enabled":false})),
            ("reading.revoke", json!({"grantId":"test"})),
            (
                "agent.takeover",
                json!({"chatId":"oc_test","takenOver":true}),
            ),
            ("agent.policy.revoke", json!({"policyId":"test"})),
            ("tasks.control", json!({"taskId":"test","action":"pause"})),
        ] {
            let host = busy_channel();
            let mut first =
                json!({"requestId":"first","method":method,"expectedRevision":35,"params":params});
            let mut second = first.clone();
            second["requestId"] = json!("second");
            let a = host.enqueue_generation(&first);
            assert!(host.cancelled());
            let b = host.enqueue_generation(&second);
            for before in 35..37 {
                host.revision.store(before + 1, Ordering::Release);
                host.interrupted_progress(before);
            }
            host.activate(&mut first, a);
            assert_eq!(first["expectedRevision"], 37, "{method}");
            host.activate(&mut second, b);
            assert_eq!(second["expectedRevision"], 35);
            assert!(!host.cancelled());
        }
    }
    #[test]
    fn stale_requests_unrelated_writes_and_resumption_never_inherit_a_revision() {
        let mut r = json!({"method":"runtime.pause","params":{"paused":true},"expectedRevision":34,"requestId":"pause"});
        let host = busy_channel();
        let generation = host.enqueue_generation(&r);
        assert!(!host.cancelled());
        host.activate(&mut r, generation);
        assert_eq!(r["expectedRevision"], 34);

        r["expectedRevision"] = json!(35);
        let generation = host.enqueue_generation(&r);
        // 35 -> 36 was an ordinary change, e.g. an identity mismatch.
        host.revision.store(37, Ordering::Release);
        host.interrupted_progress(36);
        host.activate(&mut r, generation);
        assert_eq!(r["expectedRevision"], 35);

        for (method, params) in [
            ("runtime.pause", json!({"paused":false})),
            ("reading.pause", json!({"grantId":"g","paused":false})),
            ("reading.mentions", json!({"enabled":true})),
            (
                "agent.takeover",
                json!({"chatId":"oc_test","takenOver":false}),
            ),
            ("agent.configure", json!({"enabled":true})),
            ("agent.replies", json!({"scope":"direct","delivery":"auto"})),
            ("data.eraseAll", json!({"confirm":"ERASE_ALL_LOCAL_DATA"})),
        ] {
            let host = busy_channel();
            let mut v =
                json!({"requestId":"other","method":method,"expectedRevision":35,"params":params});
            let generation = host.enqueue_generation(&v);
            host.revision.store(36, Ordering::Release);
            host.interrupted_progress(35);
            host.activate(&mut v, generation);
            assert_eq!(v["expectedRevision"], 35, "{method}");
        }
    }
    #[test]
    fn late_private_replies_never_enter_a_new_request() {
        let replies = Replies::default();
        let old = replies
            .subscribe("nativeModelReply", "callId", "old")
            .unwrap();
        assert!(
            replies
                .subscribe("nativeModelReply", "callId", "overlap")
                .is_err()
        );
        drop(old);
        let active = replies
            .subscribe("nativeCredentialReply", "requestId", "new")
            .unwrap();
        for _ in 0..128 {
            replies.deliver(
                json!({"nativeCredentialReply":{"requestId":"old","ok":true,"value":"discard"}}),
            );
            replies.deliver(json!({"nativeModelReply":{"callId":"new","ok":true}}));
        }
        assert!(active.rx.try_recv().is_err());
        replies.deliver(
            json!({"nativeCredentialReply":{"requestId":"new","ok":true,"value":"accepted"}}),
        );
        assert_eq!(active.rx.try_recv().unwrap()["value"], "accepted");
    }
    #[test]
    fn barriers_only_cancel_on_the_protective_transition() {
        for (m, key) in [
            ("runtime.pause", "paused"),
            ("reading.pause", "paused"),
            ("reading.mentions", "enabled"),
            ("agent.configure", "enabled"),
        ] {
            for flag in [false, true] {
                assert_eq!(
                    cancels(&json!({"method":m,"params":{(key):flag}})),
                    flag == (key == "paused")
                );
            }
        }
        for m in [
            "runtime.shutdown",
            "runtime.sleep",
            "agent.takeover",
            "reading.revoke",
            "data.eraseAll",
            "native.modelChanged",
        ] {
            assert!(cancels(&json!({"method":m})));
        }
        assert!(!cancels(&json!({"method":"snapshot"})));
        assert!(!cancels(
            &json!({"method":"agent.takeover","params":{"takenOver":false}})
        ));
    }
}

#[test]
fn browser_wait_is_nonblocking_and_dropping_the_session_joins_before_return() {
    let (done, rx) = mpsc::sync_channel(1);
    let mut poll = LoginProcess::start(move |stop| {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !stop.load(Ordering::Acquire) && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        done.send(stop.load(Ordering::Acquire)).unwrap();
        Ok(json!({"ok":true,"userOpenId":"ou_late"}))
    })
    .unwrap();
    assert!(poll().unwrap().is_none());
    drop(poll);
    assert!(rx.try_recv().unwrap());
    let mut fresh =
        LoginProcess::start(move |_| Ok(json!({"ok":true,"userOpenId":"ou_new"}))).unwrap();
    let reply = loop {
        if let Some(reply) = fresh().unwrap() {
            break reply;
        }
        thread::yield_now();
    };
    assert_eq!(reply["userOpenId"], "ou_new");
    assert!(fresh().is_err());
}
