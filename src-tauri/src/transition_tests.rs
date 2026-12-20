// These exercises use project-local engineering artifacts only. They cannot
// approve an artifact for installation, alter updater trust or open a real vault.
use super::super::tests::scratch;
use super::*;
use crate::{model, takeover, worker};
use std::sync::Arc;

struct NoCredentials;
impl model::Vault for NoCredentials {
    fn get(&self, _: &str) -> NativeResult<Vec<u8>> {
        panic!("unexpected credential read")
    }
    fn set(&self, _: &str, _: &[u8]) -> NativeResult<()> {
        panic!("unexpected credential write")
    }
    fn delete(&self, _: &str) -> NativeResult<()> {
        panic!("unexpected credential removal")
    }
}
fn candidate(name: &str) -> (Vec<u8>, Value) {
    let run = std::env::var("VESIVO_TEST_PAIR").unwrap();
    assert!(run.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'));
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../.local")
        .join(run)
        .join(name);
    let proof: Value =
        serde_json::from_slice(&fs::read(path.join("engineering.json")).unwrap()).unwrap();
    let bytes = fs::read(path.join("Vesivo.app.tar.gz")).unwrap();
    assert_eq!(proof["distribution"], "engineering-only");
    assert_eq!(proof["releaseReady"], false);
    assert_eq!(proof["updater"], "manual");
    assert_eq!(
        proof["archiveSha256"],
        format!("{:x}", Sha256::digest(&bytes))
    );
    (bytes, proof)
}
fn inspect(app: &Path, proof: &Value) {
    let version = proof["version"].as_str().unwrap();
    let programs = read_bundle(app, version).unwrap();
    assert_eq!(programs.len(), if version == "1.1.0" { 4 } else { 3 });
    for (binary, identifier) in programs {
        let requirement = format!("=identifier \"{identifier}\"");
        assert!(
            Command::new("/usr/bin/codesign")
                .args(["--verify", "--strict", "-R", &requirement])
                .arg(binary)
                .output()
                .unwrap()
                .status
                .success()
        );
    }
    let path = app.join(worker::transition::HELPER);
    let hash = format!("{:x}", Sha256::digest(fs::read(&path).unwrap()));
    assert_eq!(proof["workerSha256"], hash);
    let host = fs::read(app.join("Contents/MacOS/vesivo")).unwrap();
    assert!(host.windows(hash.len()).any(|w| w == hash.as_bytes()));
    // Ad-hoc test artifacts must never pass the release gate.
    assert!(verify_bundle(app, version, app.parent().unwrap()).is_err());
}

fn boot(
    app: &Path,
    data: &Path,
    version: &str,
    activation: Option<&Activation>,
    expected_dark: bool,
) -> Value {
    let directory = fs::File::open(data).unwrap();
    directory.try_lock().unwrap();
    assert!(fs::File::open(data).unwrap().try_lock().is_err());
    let guard = takeover::Takeover::begin(data, version, activation.map(Activation::id)).unwrap();
    let vault = Arc::new(
        model::ModelStore::open_with_vault(&data.join("native.sqlite"), Arc::new(NoCredentials))
            .unwrap(),
    );
    let assets = worker::Assets {
        cli: app.join("Contents/Resources/resources/cli/lark-cli"),
        node: PathBuf::new(),
        worker: PathBuf::new(),
    };
    let worker = worker::Worker::start(
        assets,
        app.join(worker::transition::HELPER),
        data,
        vault,
        Arc::new(|_| {}),
    )
    .unwrap();
    worker.sync_model_metadata().unwrap();
    let call = |m: &str, p: Value, rev: Option<u64>| {
        let reply = worker.internal(m, p, rev).unwrap();
        assert_eq!(reply["ok"], true, "{m}: {reply}");
        reply["data"].clone()
    };
    let mut state = call("snapshot", json!({}), None);
    assert_eq!(state["runtime"]["engine"], "rust");
    assert_eq!(state["runtime"]["paused"], true);
    assert_eq!(state["runtime"]["externalProfile"]["state"], "ready");
    assert_eq!(
        state["preferences"]["appearance"],
        if expected_dark { "dark" } else { "system" }
    );
    guard.checked().unwrap();
    if let Some(a) = activation {
        a.confirm().unwrap();
        a.confirm().unwrap();
        assert!(a.rollback().is_err())
    }
    guard.commit().unwrap();
    if activation.is_none() {
        guard.cleanup().unwrap();
    }
    takeover::registered(data, version).unwrap();
    call("runtime.startup", json!({}), None);
    if !expected_dark {
        call(
            "preferences.save",
            json!({"appearance":"dark","defaultMarker":true,"automaticUpdates":false}),
            state["revision"].as_u64(),
        );
    }
    assert_eq!(
        call("runtime.prepareUpdate", json!({}), None),
        json!({"ready":true})
    );
    call("runtime.shutdown", json!({}), None);
    worker.stop().unwrap();
    drop(worker);
    assert!(!data.join("client.owner").exists());
    assert!(!data.join("external/v1/node").exists());
    assert!(uuid::Uuid::parse_str(state["agent"]["focus"]["version"].as_str().unwrap()).is_ok());
    state["agent"]["focus"]["version"] = json!("session");
    state
}

#[test]
#[ignore = "requires project-local original 1.0.0 application, actual pinned certificates and macOS codesign"]
fn original_signed_app_verifies_for_recovery() {
    let app = PathBuf::from(std::env::var_os("VESIVO_TEST_ORIGINAL").unwrap())
        .canonicalize()
        .unwrap();
    let dir = scratch();
    verify_bundle(&app, "1.0.0", &dir).unwrap();
    assert!(verify_bundle(&app, "1.1.0", &dir).is_err());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
#[ignore = "requires project-local engineering pair and macOS seatbelt"]
fn engineering_archives_real_workers_swap_recover_and_retry() {
    let dir = scratch();
    let data = dir.join("data");
    let root = data.join("updates");
    private_dir(&data).unwrap();
    let (t, t_proof) = candidate("T");
    let (r, r_proof) = candidate("R");
    assert_eq!(t_proof["commit"], r_proof["commit"]);
    let app = extract(&t, &dir).unwrap();
    inspect(&app, &t_proof);
    let fresh_t = boot(&app, &data, "1.1.0", None, false);
    let restart_t = boot(&app, &data, "1.1.0", None, true);
    private_dir(&root).unwrap();
    for interrupted in [true, false] {
        let mut tx = Transaction {
            id: uuid::Uuid::new_v4(),
            from: "1.1.0".into(),
            to: "1.2.0".into(),
            original: app.metadata().unwrap().ino(),
            replacement: 0,
        };
        let sibling = tx.sibling(&app);
        private_dir(&sibling).unwrap();
        let other = extract(&r, &sibling).unwrap();
        inspect(&other, &r_proof);
        tx.replacement = other.metadata().unwrap().ino();
        let backup_dir = tx.backup(&root);
        private_dir(&backup_dir).unwrap();
        backup(&data, &backup_dir).unwrap();
        let staged = Staged {
            app: app.clone(),
            tx,
            armed: false,
        };
        // Test the filesystem cutover directly, having asserted that both
        // archives are refused by the production signer above.
        staged.record_and_swap(&root).unwrap();
        let tx: Transaction =
            serde_json::from_slice(&fs::read(root.join(PENDING)).unwrap()).unwrap();
        let a = Activation {
            app: app.clone(),
            root: root.clone(),
            tx,
        };
        inspect(&app, &r_proof);
        inspect(&other, &t_proof);
        fs::write(backup_dir.join("starting"), b"").unwrap();
        if interrupted {
            let g = takeover::Takeover::begin(&data, "1.2.0", Some(a.id())).unwrap();
            drop(g);
            takeover::rollback(&data, "1.2.0", Some(a.id())).unwrap();
            assert!(!a.confirmed().unwrap());
            swap(&app, &other).unwrap();
            assert!(
                Activation::begin_at(root.clone(), app.clone(), "1.1.0")
                    .unwrap()
                    .is_none()
            );
            assert_eq!(restart_t, boot(&app, &data, "1.1.0", None, true));
        } else {
            assert_eq!(restart_t, boot(&app, &data, "1.2.0", Some(&a), true));
            a.finish().unwrap();
            assert!(!root.join(PENDING).exists());
            assert_eq!(restart_t, boot(&app, &data, "1.2.0", None, true));
            let clean = dir.join("fresh-r");
            private_dir(&clean).unwrap();
            assert_eq!(fresh_t, boot(&app, &clean, "1.2.0", None, false));
            assert!(takeover::Takeover::begin(&data, "1.1.0", None).is_err());
            let extra = app.join("Contents/Resources/resources/runtime");
            fs::create_dir(&extra).unwrap();
            assert!(read_bundle(&app, "1.2.0").is_err());
            fs::remove_dir(extra).unwrap();
            fs::write(app.join(worker::transition::HELPER), b"substituted").unwrap();
            assert!(read_bundle(&app, "1.2.0").is_err());
        }
    }
    fs::remove_dir_all(dir).unwrap();
}

// kqueue receives kernel fork events even for children too short-lived for ps.
// Scope: this helper, from registration immediately after spawn through EOF.
// This is not a trace of Tauri, a logged-in CLI or a production Mac.
#[cfg(target_os = "macos")]
fn observe_idle_helper(app: &Path, dir: &Path) {
    use crate::external_runtime::ExternalRuntime;
    use std::{
        io::{BufRead, BufReader},
        os::fd::{AsRawFd, FromRawFd, OwnedFd},
        process::Stdio,
    };
    let exe = app.join(worker::transition::HELPER);
    let cli = app.join("Contents/Resources/resources/cli/lark-cli");
    let mut runtime = ExternalRuntime::rust(dir, &exe, &cli).unwrap();
    runtime.sandbox.push_str("(deny network*)\n");
    assert_eq!(runtime.environment["PATH"], "/usr/bin:/bin");
    assert!(!runtime.sandbox.contains("/runtime/node"));
    assert!(
        !runtime
            .environment
            .keys()
            .any(|k| k.starts_with("NODE") || k.starts_with("OPENSSL"))
    );
    // SAFETY: the return value is tested before transferring ownership.
    let queue = unsafe { libc::kqueue() };
    assert!(queue >= 0);
    let fd = unsafe { OwnedFd::from_raw_fd(queue) };
    let mut child = runtime
        .command(&exe)
        .unwrap()
        .env_clear()
        .envs(runtime.environment)
        .current_dir(runtime.paths.cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let interest = libc::kevent {
        ident: child.id() as usize,
        filter: libc::EVFILT_PROC,
        flags: libc::EV_ADD | libc::EV_ENABLE | libc::EV_CLEAR,
        fflags: libc::NOTE_FORK | libc::NOTE_EXIT,
        data: 0,
        udata: std::ptr::null_mut(),
    };
    // SAFETY: one initialized registration and no output buffers.
    assert_eq!(
        unsafe {
            libc::kevent(
                fd.as_raw_fd(),
                &interest,
                1,
                std::ptr::null_mut(),
                0,
                std::ptr::null(),
            )
        },
        0
    );
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let mut seq = 0;
    let mut rev = 0;
    let mut request = |method: &str, params: Value| {
        seq += 1;
        let id = format!("native-{seq}");
        writeln!(
            input,
            "{}",
            json!({"requestId":id,"method":method,"params":params,"expectedRevision":rev})
        )
        .unwrap();
        loop {
            let mut row = String::new();
            assert!(output.read_line(&mut row).unwrap() > 0);
            let v: Value = serde_json::from_str(&row).unwrap();
            if v["event"] == "state" {
                continue;
            }
            assert_eq!(v["requestId"], id, "unapproved outbound call: {v}");
            rev = v["revision"].as_u64().unwrap();
            return v;
        }
    };
    assert_eq!(
        request("snapshot", json!({}))["data"]["runtime"]["engine"],
        "rust"
    );
    assert_eq!(request("runtime.startup", json!({}))["ok"], true);
    assert_eq!(
        request("runtime.pause", json!({"paused":false}))["ok"],
        true
    );
    assert_eq!(
        request("memory.samples", json!({}))["error"]["kind"],
        "validation"
    );
    for i in 0..60 {
        if i == 15 {
            assert_eq!(request("runtime.sleep", json!({}))["ok"], true);
        }
        if i == 18 {
            assert_eq!(request("runtime.wake", json!({}))["ok"], true);
        }
        let v = request("snapshot", json!({}));
        assert_eq!(v["data"]["runtime"]["sleeping"], (15..18).contains(&i));
        assert_eq!(v["data"]["writesEnabled"], false);
        std::thread::sleep(Duration::from_secs(1));
    }
    assert_eq!(request("runtime.shutdown", json!({}))["ok"], true);
    drop(input);
    let mut event = std::mem::MaybeUninit::<libc::kevent>::uninit();
    let timeout = libc::timespec {
        tv_sec: 5,
        tv_nsec: 0,
    };
    // SAFETY: a single output element is read only when kevent delivered it.
    let count = unsafe {
        libc::kevent(
            fd.as_raw_fd(),
            std::ptr::null(),
            0,
            event.as_mut_ptr(),
            1,
            &timeout,
        )
    };
    if count != 1 {
        let _ = child.kill();
        let _ = child.wait();
        panic!("missing exit notification");
    }
    let event = unsafe { event.assume_init() };
    let flags = event.fflags;
    if flags & libc::NOTE_FORK != 0 {
        let _ = child.kill();
    }
    assert!(child.wait().unwrap().success());
    assert_eq!(flags & libc::NOTE_FORK, 0);
    assert_ne!(flags & libc::NOTE_EXIT, 0);
    assert!(!dir.join("client.owner").exists());
    println!(
        "{} events: snapshot/sleep/wake/rejection/shutdown, 60s, fork=0, exit=1",
        app.parent().unwrap().file_name().unwrap().to_string_lossy()
    );
}

#[test]
#[cfg(target_os = "macos")]
#[ignore = "requires the two local engineering bundles, macOS sandbox and kqueue"]
fn pair_idle_lifetime_fork_events() {
    std::thread::scope(|scope| {
        for name in ["T", "R"] {
            scope.spawn(move || {
                let (_, proof) = candidate(name);
                let app = Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../.local")
                    .join(std::env::var("VESIVO_TEST_PAIR").unwrap())
                    .join(name)
                    .join(NAME)
                    .canonicalize()
                    .unwrap();
                inspect(&app, &proof);
                let dir = scratch();
                observe_idle_helper(&app, &dir);
                fs::remove_dir_all(dir).unwrap();
            });
        }
    });
}
