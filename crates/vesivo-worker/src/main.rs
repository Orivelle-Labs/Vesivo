//! Trusted parent protocol. The reader never owns a database. It can cancel
//! an in-flight call while the single coordinator is blocked in the adapter.
mod adapter;

use std::{
    env,
    io::{self, BufRead, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    thread,
    time::{Duration, Instant},
};
use vesivo_core::{Host, Result, Service, V, internal_method, json, n, s, safe_error, stable_id};
use zeroize::Zeroizing;
const FRAME: usize = 262144;
const REQUEST: usize = 65536;
const OUTPUT: usize = 8 * 1024 * 1024;
static STOP: AtomicBool = AtomicBool::new(false);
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
    revision: AtomicU64,
}
fn owned(root: &Path, cli: &Path) -> bool {
    let base = root.join("external/v1/worker");
    root.is_absolute()
        && cli.is_absolute()
        && cli.ends_with("cli/lark-cli")
        && env::var("VESIVO_EXTERNAL_PROFILE").as_deref() == Ok("owned-seatbelt-v1")
        && env::current_dir().is_ok_and(|d| d == base.join("cwd"))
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
    fn wait_login(&self, code: &str) -> Result<vesivo_core::LoginWait> {
        if self.cancelled() || !self.profile_ready() {
            return Err(safe_error("process"));
        }
        let args = json!({"name":"completeLogin","params":{"deviceCode":code}});
        let root = self.root.clone();
        let cli = self.cli.clone();
        LoginProcess::start(move |stop| {
            adapter::call(&root, &cli, "cli", args, &|| {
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
    fn profile_ready(&self) -> bool {
        owned(&self.root, &self.cli)
    }
    fn cancelled(&self) -> bool {
        STOP.load(Ordering::Acquire)
            || self.generation.load(Ordering::Acquire) != self.active.load(Ordering::Acquire)
    }
    fn call(&self, kind: &str, mut arg: V) -> Result<V> {
        if !arg.is_object() {
            return Err(safe_error("validation"));
        }
        match kind {
            "cli" | "registration" if self.profile_ready() => {
                adapter::call(&self.root, &self.cli, kind, arg, &|| self.cancelled())
            }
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
                let id = s(&arg["callId"]);
                let timeout = n(&arg["timeoutMs"]);
                if self.cancelled() {
                    return Err(safe_error("process"));
                }
                if !stable_id(&arg["callId"])
                    || !(1..=60000).contains(&timeout)
                    || !arg["messages"].is_array()
                    || !arg["tools"].is_array()
                    || arg.to_string().len() > 65536
                {
                    return Err(safe_error("protocol"));
                }
                let result = self.wait_for(
                    "nativeModelReply",
                    "callId",
                    id,
                    timeout as u64 + 1500,
                    false,
                    &json!({"event":"model","request":arg}),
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
fn cancels(v: &V) -> bool {
    match s(&v["method"]) {
        "runtime.pause" | "reading.pause" => v["params"]["paused"] == true,
        "agent.configure" => v["params"]["enabled"] == false,
        "tasks.control" => matches!(s(&v["params"]["action"]), "pause" | "cancel"),
        m => matches!(
            m,
            "runtime.shutdown"
                | "runtime.sleep"
                | "native.modelChanged"
                | "connection.cancel"
                | "connection.disconnect"
                | "connection.archivePreparation"
                | "agent.takeover"
                | "agent.policy.revoke"
                | "agent.policy.save"
                | "agent.policy.inherit"
                | "agent.replies"
                | "agent.drafts"
                | "agent.learning"
                | "agent.focusManage"
                | "agent.focusSave"
                | "chats.update"
                | "reading.revoke"
                | "data.eraseAll"
                | "data.clearConfiguration"
                | "data.deleteBodies"
        ),
    }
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
        if v["method"] == "runtime.prepareUpdate" && host.busy.load(Ordering::Acquire) {
            host.reject(&v["requestId"], "conflict");
            continue;
        }
        let generation = if cancels(&v) {
            host.generation.fetch_add(1, Ordering::AcqRel) + 1
        } else {
            host.generation.load(Ordering::Acquire)
        };
        if tx.try_send(Event::Request(v, generation)).is_err() {
            break;
        }
    }
    STOP.store(true, Ordering::Release);
}
fn run() -> Result<()> {
    let var = |name: &str| {
        env::var_os(name)
            .map(PathBuf::from)
            .filter(|v| v.is_absolute())
            .ok_or_else(|| safe_error("unsupported"))
    };
    if env::args_os().len() != 1 {
        return Err(safe_error("validation"));
    }
    let (tx, rx) = mpsc::sync_channel(64);
    let host = Arc::new(Channel {
        root: var("VESIVO_DATA_DIR")?,
        cli: var("VESIVO_CLI_PATH")?,
        callbacks: Default::default(),
        generation: 0.into(),
        active: 0.into(),
        busy: false.into(),
        revision: 0.into(),
    });
    if !host.profile_ready() {
        return Err(safe_error("unsupported"));
    }
    let mut service = Service::open(&host.root, host.clone())?;
    let h = host.clone();
    thread::spawn(move || reader(h, tx));
    let mut next = Instant::now();
    while !STOP.load(Ordering::Acquire) {
        let event = rx.recv_timeout(next.saturating_duration_since(Instant::now()));
        host.busy.store(true, Ordering::Release);
        match event {
            Ok(Event::Request(r, generation)) => {
                if STOP.load(Ordering::Acquire) && r["method"] != "snapshot" {
                    break;
                }
                host.active.store(generation, Ordering::Release);
                let internal =
                    internal_method(s(&r["method"])) && s(&r["requestId"]).starts_with("native-");
                let reply = service.handle(&r, internal);
                host.revision
                    .fetch_max(n(&reply["revision"]) as u64, Ordering::AcqRel);
                send(&reply);
            }
            Ok(Event::Diagnostic(reply)) => {
                service.agent_local_diagnostic(&reply)?;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                host.active
                    .store(host.generation.load(Ordering::Acquire), Ordering::Release);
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
fn main() {
    unsafe {
        libc::umask(0o077);
        for sig in [libc::SIGINT, libc::SIGTERM] {
            libc::signal(sig, interrupt as *const () as libc::sighandler_t);
        }
    }
    std::panic::set_hook(Box::new(|_| eprintln!("vesivo_worker:process_failure")));
    if run().is_err() {
        eprintln!("vesivo_worker:startup_or_storage_failure");
        std::process::exit(1)
    }
}

#[cfg(test)]
mod worker_tests {
    use super::*;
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
