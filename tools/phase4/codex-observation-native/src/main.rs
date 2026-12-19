//! Preparation-only until a separate exact approval binding is supplied.
#![allow(dead_code)] // Direct production modules include unrelated entry points/tests.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::unix::{
        fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
        process::CommandExt,
    },
    path::{Component, Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

// Only this minimal, static-error adapter differs from product protocol.rs.
// It cannot carry provider data and does not change any imported guard decision.
mod protocol {
    #[derive(Debug)]
    pub(crate) struct NativeError {
        pub kind: &'static str,
        pub message: &'static str,
    }
    impl NativeError {
        pub fn new(kind: &'static str, message: &'static str) -> Self {
            Self { kind, message }
        }
    }
    pub(crate) type NativeResult<T> = Result<T, NativeError>;
}
use vesivo_codex_startup_observation::{
    installation as codex_installation, owned as codex_owned, sandbox as codex_sandbox,
};
mod production_pure {
    include!(concat!(env!("OUT_DIR"), "/production_pure.rs"));
}

const PLAN_SHA: &str = "46ddb89b3410e185024ba841fcc1f24cdbdc2d102fa95298324831909e32398b";
const EXPECTED_SDK_SHA: &str = "e1c3d034b7fd295d160d6ab412357f9c54241c8ed7a2a861f4730b8a4dd88ddb";
const MAX_MS: u64 = 30_000;
const SDK_READ_LIMIT: usize = 1_048_576;
const BASE_REL: &str = ".local/codex-current-startup-observation";
const OWNER_REL: &str = ".local/codex-current-startup-observation/owner-approval.json";
const BINDING_REL: &str = ".local/codex-current-startup-observation/approved-startup-binding.json";
type SafeResult<T> = Result<T, &'static str>;

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Reference {
    path: String,
    sha256: String,
}
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Binding {
    schema_version: u32,
    origin: String,
    plan_sha256: String,
    producer_sha256: String,
    sdk_sha256: String,
    approval_reference: Reference,
    run_name: String,
}
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OwnerApproval {
    schema_version: u32,
    owner_approved: bool,
    plan_sha256: String,
    producer_sha256: String,
    sdk_sha256: String,
    maximum_sdk_processes: u32,
    maximum_duration_ms: u64,
    machine_policy_metadata: bool,
    parent_home_for_management_metadata_only: bool,
    forced_preference_booleans: bool,
    preference_values: bool,
    sdk_version_process: bool,
    login: bool,
    oauth: bool,
    models: bool,
    network_activity_not_fully_instrumented_acknowledged: bool,
}
fn valid_sha(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        && s.bytes().any(|b| b != b'0')
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
enum RuntimeVersionReport {
    #[serde(rename = "0.171.0-alpha.13")]
    Alpha13,
    #[serde(rename = "0.171.0-alpha.13.2")]
    Alpha13_2,
    #[serde(rename = "not_observed")]
    NotObserved,
    #[serde(rename = "unrecognized")]
    Unrecognized,
}
fn digest_text(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn runtime_version_report(output: &Value) -> RuntimeVersionReport {
    match output.get("appServerVersion") {
        None => RuntimeVersionReport::NotObserved,
        Some(Value::String(value)) if value == "0.171.0-alpha.13" => RuntimeVersionReport::Alpha13,
        Some(Value::String(value)) if value == "0.171.0-alpha.13.2" => {
            RuntimeVersionReport::Alpha13_2
        }
        Some(_) => RuntimeVersionReport::Unrecognized,
    }
}
fn retain_sdk_hash(observed: &mut Option<String>, actual: String) -> SafeResult<()> {
    if !digest_text(&actual) {
        return Err("sdk_file_rejected");
    }
    let matches = actual == EXPECTED_SDK_SHA;
    *observed = Some(actual);
    if matches {
        Ok(())
    } else {
        Err("sdk_file_binding_changed")
    }
}
fn observation_metadata(
    mut result: Value,
    observed: Option<&str>,
    version: RuntimeVersionReport,
) -> Value {
    result["expectedSdkSha256"] = json!(EXPECTED_SDK_SHA);
    result["observedSdkSha256"] = json!(observed.filter(|value| digest_text(value)));
    result["stableFdIdentityEstablished"] = json!(false);
    result["runtimeVersionReport"] = json!(version);
    result["reportOnly"] = json!(true);
    result["productionVersionUnchanged"] = json!(true);
    result["productionSupportedVersion"] = json!(production_pure::VERSION);
    result
}
fn approve(
    b: &Binding,
    o: &OwnerApproval,
    owner_hash: &str,
    producer_hash: &str,
) -> SafeResult<()> {
    if b.schema_version != 1
        || b.origin != "approved_sdk_startup"
        || b.plan_sha256 != PLAN_SHA
        || b.run_name != "run-01"
        || b.approval_reference.path != OWNER_REL
        || !valid_sha(&b.approval_reference.sha256)
        || b.approval_reference.sha256 != owner_hash
        || !valid_sha(&b.producer_sha256)
        || b.producer_sha256 != producer_hash
        || !valid_sha(&b.sdk_sha256)
        || b.sdk_sha256 != EXPECTED_SDK_SHA
        || o.schema_version != 1
        || !o.owner_approved
        || o.plan_sha256 != PLAN_SHA
        || o.producer_sha256 != b.producer_sha256
        || o.sdk_sha256 != b.sdk_sha256
        || o.maximum_sdk_processes != 1
        || o.maximum_duration_ms != MAX_MS
        || !o.machine_policy_metadata
        || !o.parent_home_for_management_metadata_only
        || !o.forced_preference_booleans
        || o.preference_values
        || o.sdk_version_process
        || o.login
        || o.oauth
        || o.models
        || !o.network_activity_not_fully_instrumented_acknowledged
    {
        return Err("approval_binding_rejected");
    }
    Ok(())
}
fn project_root() -> SafeResult<PathBuf> {
    fs::canonicalize(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.."))
        .map_err(|_| "project_root_unavailable")
}
fn check_private_dir(path: &Path) -> SafeResult<()> {
    let m = fs::symlink_metadata(path).map_err(|_| "private_directory_unavailable")?;
    if !m.is_dir()
        || m.file_type().is_symlink()
        || m.uid() != unsafe { libc::geteuid() }
        || m.mode() & 0o7777 != 0o700
    {
        return Err("private_directory_rejected");
    }
    Ok(())
}
fn relative_project_file(root: &Path, rel: &str) -> SafeResult<PathBuf> {
    let relative = Path::new(rel);
    if relative.is_absolute()
        || relative
            .components()
            .any(|c| !matches!(c, Component::Normal(_)))
    {
        return Err("project_path_rejected");
    }
    let mut current = root.to_owned();
    let parts: Vec<_> = relative.components().collect();
    for part in &parts[..parts.len().saturating_sub(1)] {
        current.push(part.as_os_str());
        let m = fs::symlink_metadata(&current).map_err(|_| "project_path_unavailable")?;
        if !m.is_dir() || m.file_type().is_symlink() {
            return Err("project_path_rejected");
        }
    }
    Ok(root.join(relative))
}
fn private_input(path: &Path) -> SafeResult<Vec<u8>> {
    let mut f = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK)
        .open(path)
        .map_err(|_| "private_input_unavailable")?;
    let m = f.metadata().map_err(|_| "private_input_unavailable")?;
    if !m.is_file()
        || m.uid() != unsafe { libc::geteuid() }
        || m.mode() & 0o7777 != 0o600
        || m.nlink() != 1
        || m.len() > 1_048_576
    {
        return Err("private_input_rejected");
    }
    let mut bytes = Vec::new();
    Read::by_ref(&mut f)
        .take(1_048_577)
        .read_to_end(&mut bytes)
        .map_err(|_| "private_input_unavailable")?;
    if bytes.len() > 1_048_576 {
        return Err("private_input_rejected");
    }
    Ok(bytes)
}
fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn write_new(path: &Path, value: &Value) -> SafeResult<()> {
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)
        .map_err(|_| "receipt_write_failed")?;
    f.write_all(&serde_json::to_vec_pretty(value).map_err(|_| "receipt_write_failed")?)
        .map_err(|_| "receipt_write_failed")?;
    f.write_all(b"\n").map_err(|_| "receipt_write_failed")?;
    f.sync_all().map_err(|_| "receipt_write_failed")
}
fn utc_now() -> SafeResult<String> {
    let elapsed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| "clock_unavailable")?;
    let seconds = libc::time_t::try_from(elapsed.as_secs()).map_err(|_| "clock_unavailable")?;
    let mut out = std::mem::MaybeUninit::<libc::tm>::uninit();
    if unsafe { libc::gmtime_r(&seconds, out.as_mut_ptr()) }.is_null() {
        return Err("clock_unavailable");
    }
    let t = unsafe { out.assume_init() };
    Ok(format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        t.tm_year + 1900,
        t.tm_mon + 1,
        t.tm_mday,
        t.tm_hour,
        t.tm_min,
        t.tm_sec,
        elapsed.subsec_millis()
    ))
}
fn policy_before_deadline(deadline: Instant) -> SafeResult<()> {
    let (tx, rx) = mpsc::sync_channel(1);
    thread::Builder::new()
        .name("policy-metadata".into())
        .spawn(move || {
            let ok = codex_owned::PolicyGuard::native().check().is_ok();
            let _ = tx.send(ok);
        })
        .map_err(|_| "machine_policy_observation_unconfirmed")?;
    match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
        Ok(true) => Ok(()),
        Ok(false) => Err("machine_policy_rejected"),
        Err(_) => Err("machine_policy_observation_unconfirmed"),
    }
}
fn command(
    executable: &Path,
    args: &[String],
    home: &Path,
    cwd: &Path,
    profile: &str,
) -> SafeResult<Command> {
    let mut c = Command::new("/usr/bin/sandbox-exec");
    c.args(["-p", profile])
        .arg(executable)
        .args(args)
        .current_dir(cwd)
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    codex_owned::environment(&mut c, home, cwd).map_err(|_| "owned_environment_rejected")?;
    c.env("PATH", "/usr/bin:/bin")
        .env("RUST_LOG", "off")
        .env("NO_COLOR", "1")
        .env("CODEX_INTERNAL_APP_SERVER_REMOTE_CONTROL_DISABLED", "1");
    unsafe {
        c.pre_exec(|| {
            libc::umask(0o022);
            if libc::setpgid(0, 0) == -1 {
                Err(std::io::Error::last_os_error())
            } else {
                Ok(())
            }
        });
    }
    Ok(c)
}
fn nonblocking(fd: std::os::fd::RawFd) -> SafeResult<()> {
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    if flags < 0 || unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
        Err("stdio_setup_failed")
    } else {
        Ok(())
    }
}
fn drain<R: Read>(r: &mut R, keep: Option<&mut Vec<u8>>, total: &mut usize) -> SafeResult<()> {
    let mut keep = keep;
    let mut buf = [0u8; 8192];
    loop {
        match r.read(&mut buf) {
            Ok(0) => return Ok(()),
            Ok(n) => {
                *total = total.saturating_add(n);
                if *total > SDK_READ_LIMIT {
                    return Err("stdio_limit");
                }
                if let Some(k) = keep.as_deref_mut() {
                    k.extend_from_slice(&buf[..n]);
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return Err("stdio_read_failed"),
        }
    }
}
fn group_empty(group: i32) -> bool {
    (unsafe { libc::kill(-group, 0) }) == -1
        && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
}
fn signal_owned(group: i32, signal: i32) -> SafeResult<()> {
    if group <= 1 || group == unsafe { libc::getpgrp() } {
        return Err("process_group_rejected");
    }
    if unsafe { libc::kill(-group, signal) } == -1
        && std::io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH)
    {
        return Err("owned_signal_failed");
    }
    Ok(())
}
struct Reap {
    status: Option<ExitStatus>,
    empty: bool,
    term: bool,
    kill: bool,
}
fn reap(child: &mut Child, group: i32, end: Instant, request_stop: bool) -> Reap {
    let mut result = Reap {
        status: None,
        empty: false,
        term: false,
        kill: false,
    };
    if request_stop {
        result.term = signal_owned(group, libc::SIGTERM).is_ok();
    }
    let kill_at = Instant::now() + Duration::from_secs(1);
    loop {
        if result.status.is_none() {
            result.status = child.try_wait().ok().flatten();
        }
        result.empty = group_empty(group);
        if result.status.is_some() && result.empty {
            return result;
        }
        if !result.term {
            result.term = signal_owned(group, libc::SIGTERM).is_ok();
        }
        if Instant::now() >= kill_at && !result.kill {
            result.kill = signal_owned(group, libc::SIGKILL).is_ok();
        }
        if Instant::now() >= end {
            return result;
        }
        thread::sleep(Duration::from_millis(5));
    }
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ExecutionBinding<'a> {
    schema_version: u32,
    origin: &'a str,
    pid: u32,
    parent_pid: u32,
    process_group: u32,
    started_at: &'a str,
    ended_at: &'a str,
}
fn utc_millis(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() != 24
        || [4, 7].iter().any(|&i| b[i] != b'-')
        || b[10] != b'T'
        || b[13] != b':'
        || b[16] != b':'
        || b[19] != b'.'
        || b[23] != b'Z'
    {
        return None;
    }
    let number = |a: usize, z: usize| -> Option<i64> {
        let p = b.get(a..z)?;
        if !p.iter().all(u8::is_ascii_digit) {
            return None;
        }
        s.get(a..z)?.parse().ok()
    };
    let (y, m, d, h, min, sec, ms) = (
        number(0, 4)?,
        number(5, 7)?,
        number(8, 10)?,
        number(11, 13)?,
        number(14, 16)?,
        number(17, 19)?,
        number(20, 23)?,
    );
    if y < 1 || !(1..=12).contains(&m) || h > 23 || min > 59 || sec > 59 {
        return None;
    }
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let months = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    if d < 1 || d > months[(m - 1) as usize] {
        return None;
    }
    let prev = y - 1;
    let days = prev * 365 + prev / 4 - prev / 100
        + prev / 400
        + months[..(m - 1) as usize].iter().sum::<i64>()
        + d
        - 1;
    Some((((days * 24 + h) * 60 + min) * 60 + sec) * 1000 + ms)
}
fn execution_binding(
    pid: u32,
    parent: u32,
    group: u32,
    start: &str,
    end: &str,
    elapsed_ms: u128,
    confirmed: bool,
) -> SafeResult<Value> {
    let wall_duration = utc_millis(end).and_then(|e| utc_millis(start).map(|s| e - s));
    if pid <= 1
        || parent <= 1
        || group != pid
        || pid == parent
        || elapsed_ms > u128::from(MAX_MS)
        || !confirmed
        || !wall_duration.is_some_and(|ms| (0..=MAX_MS as i64).contains(&ms))
    {
        return Err("execution_binding_unconfirmed");
    }
    serde_json::to_value(ExecutionBinding {
        schema_version: 1,
        origin: "approved_sdk_startup",
        pid,
        parent_pid: parent,
        process_group: group,
        started_at: start,
        ended_at: end,
    })
    .map_err(|_| "execution_binding_unconfirmed")
}
fn preparation_before_spawn(elapsed: Duration) -> SafeResult<()> {
    if elapsed < Duration::from_secs(20) {
        Ok(())
    } else {
        Err("preparation_deadline")
    }
}
fn run_approved(root: &Path, b: &Binding, operation_started: Instant) -> SafeResult<()> {
    let base = root.join(BASE_REL);
    check_private_dir(&base)?;
    let run = base.join(&b.run_name); // fixed run-01; create_new, never reuse or recursive mkdir.
    let mut builder = fs::DirBuilder::new();
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder
        .create(&run)
        .map_err(|_| "run_already_exists_or_unavailable")?;
    write_new(
        &run.join("startup-reservation.json"),
        &json!({"schemaVersion":1,"origin":"approved_sdk_startup","reservedAt":utc_now()?,"planSha256":PLAN_SHA,"producerSha256":b.producer_sha256,"ownerApprovalSha256":b.approval_reference.sha256,"maximumSdkProcesses":1,"maximumDurationMs":MAX_MS}),
    )?;
    let mut sdk_started = false;
    let mut file_detection_attempted = false;
    let mut last_spawn = None;
    let mut observed_sdk_sha256 = None;
    let mut version_report = RuntimeVersionReport::NotObserved;
    let outcome = (|| -> SafeResult<Value> {
        // File-only detection, no --version process. This is not runtime version proof.
        file_detection_attempted = true;
        let actual = production_pure::sdk_file_hash().map_err(|_| "sdk_file_rejected")?;
        retain_sdk_hash(&mut observed_sdk_sha256, actual)?;
        policy_before_deadline(Instant::now() + Duration::from_secs(5))?;
        let owned = run.join("owned");
        codex_owned::private_directory(&owned).map_err(|_| "owned_directory_rejected")?;
        let home = owned.join("codex-home");
        codex_owned::prepare(&home).map_err(|_| "owned_directory_rejected")?;
        let scratch = owned.join("scratch");
        codex_owned::private_directory(&scratch).map_err(|_| "owned_directory_rejected")?;
        let cwd = scratch.join("cwd");
        codex_owned::private_directory(&cwd).map_err(|_| "owned_directory_rejected")?;
        let mut instructions = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(scratch.join("instructions.md"))
            .map_err(|_| "owned_directory_rejected")?;
        instructions
            .write_all(include_bytes!(
                "../../../../src-tauri/instructions/vesivo-codex-v1.md"
            ))
            .map_err(|_| "owned_directory_rejected")?;
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(scratch.join("openssl.cnf"))
            .map_err(|_| "owned_directory_rejected")?;
        let args =
            production_pure::arguments(&scratch).map_err(|_| "production_arguments_rejected")?;
        let args_digest = digest(&serde_json::to_vec(&args).map_err(|_| "source_digest_failed")?);
        let profile = codex_sandbox::bootstrap_profile(
            Path::new(production_pure::executable()),
            &scratch,
            &home,
        )
        .map_err(|_| "production_sandbox_rejected")?;
        let mut cmd = command(
            Path::new(production_pure::executable()),
            &args,
            &home,
            &cwd,
            &profile,
        )?;
        let started_at = utc_now()?;
        let start = Instant::now();
        let end = start + Duration::from_millis(MAX_MS);
        let stop_read = start + Duration::from_secs(26);
        preparation_before_spawn(operation_started.elapsed())?;
        let mut child = cmd.spawn().map_err(|_| "sdk_spawn_failed")?;
        sdk_started = true;
        let pid = child.id();
        let parent = std::process::id();
        let group = unsafe { libc::getpgid(pid as i32) };
        let observed_group = u32::try_from(group).ok().filter(|g| *g > 0);
        last_spawn = Some(
            json!({"pid":pid,"parentPid":parent,"processGroup":observed_group,"startedAt":started_at,"exitConfirmed":false,"ownProcessGroupEmpty":false}),
        );
        // From this point every branch reaps/signals only our setpgid child group.
        let observed = (|| -> SafeResult<&'static str> {
            write_new(
                &run.join("startup-spawn.json"),
                last_spawn.as_ref().unwrap(),
            )?;
            if group != pid as i32 || pid == parent {
                return Err("process_group_rejected");
            }
            use std::os::fd::AsRawFd;
            let mut stdout = child.stdout.take().ok_or("stdio_setup_failed")?;
            let mut stderr = child.stderr.take().ok_or("stdio_setup_failed")?;
            drop(child.stdin.take());
            nonblocking(stdout.as_raw_fd())?;
            nonblocking(stderr.as_raw_fd())?;
            let mut output = Vec::new();
            let (mut stdout_bytes, mut stderr_bytes) = (0usize, 0usize);
            loop {
                drain(&mut stdout, Some(&mut output), &mut stdout_bytes)?;
                drain(&mut stderr, None, &mut stderr_bytes)?;
                if child
                    .try_wait()
                    .map_err(|_| "sdk_wait_unconfirmed")?
                    .is_some()
                {
                    break;
                }
                if Instant::now() >= stop_read {
                    return Err("startup_deadline");
                }
                thread::sleep(Duration::from_millis(5));
            }
            drain(&mut stdout, Some(&mut output), &mut stdout_bytes)?;
            drain(&mut stderr, None, &mut stderr_bytes)?;
            // stdout stays in bounded memory; only exactly one structured record is classified.
            let value: Value =
                serde_json::from_slice(&output).map_err(|_| "startup_output_unrecognized")?;
            version_report = runtime_version_report(&value);
            Ok(production_pure::output_class(&value))
        })();
        let cleanup = reap(&mut child, pid as i32, end, observed.is_err());
        let elapsed = start.elapsed().as_millis();
        let ended_at = utc_now().ok();
        let confirmed = cleanup.status.is_some() && cleanup.empty && group == pid as i32;
        last_spawn = Some(
            json!({"pid":pid,"parentPid":parent,"processGroup":observed_group,"startedAt":started_at,"endedAt":ended_at,"exitConfirmed":cleanup.status.is_some(),"ownProcessGroupEmpty":cleanup.empty}),
        );
        let binding = ended_at.as_ref().and_then(|at| {
            execution_binding(pid, parent, pid, &started_at, at, elapsed, confirmed).ok()
        });
        if let Some(binding) = &binding {
            write_new(&run.join("execution-binding.json"), binding)?;
        }
        let installation_created =
            fs::symlink_metadata(home.join(codex_installation::FILE_NAME)).is_ok();
        let installation_valid = if confirmed && installation_created {
            codex_installation::verify_sdk_created(&home).is_ok()
        } else {
            false
        };
        Ok(
            json!({"schemaVersion":1,"origin":"approved_sdk_startup","binding":binding,"pid":pid,"parentPid":parent,"processGroup":observed_group,"startedAt":started_at,"endedAt":ended_at,"monotonicElapsedNs":start.elapsed().as_nanos(),"elapsedToCleanupMs":elapsed,"errorClass":observed.unwrap_or_else(|e|e),"exitConfirmed":cleanup.status.is_some(),"exitCode":cleanup.status.and_then(|s|s.code()),"ownProcessGroupEmpty":cleanup.empty,"termAttemptCompleted":cleanup.term,"killAttemptCompleted":cleanup.kill,"withinThirtySeconds":elapsed<=u128::from(MAX_MS),"sdkProcessesStarted":1,"sdkVersionProcessesStarted":0,"sdkFileDetectionCount":1,"installationIdCreatedBySdk":installation_created,"installationGuardAcceptedIfPresent":installation_valid,"productionSandboxProfileVersion":codex_sandbox::PROFILE_VERSION,"argvSha256":args_digest,"profileSha256":digest(profile.as_bytes()),"environment":"production_codex_owned_env_clear","machinePolicyGuard":"production_native_guard","rawStdoutPersisted":false,"rawStderrPersisted":false,"loginOrModelRequestsSentByProducer":0,"sdkInternalNetworkInstrumented":false}),
        )
    })();
    let result=outcome.unwrap_or_else(|code|json!({"schemaVersion":1,"origin":"approved_sdk_startup","errorClass":code,"sdkProcessesStarted":u32::from(sdk_started),"sdkFileDetectionCount":u32::from(file_detection_attempted),"spawnMetadata":last_spawn,"rawStdoutPersisted":false,"rawStderrPersisted":false}));
    let result = observation_metadata(result, observed_sdk_sha256.as_deref(), version_report);
    write_new(&run.join("producer-result.json"), &result)
}
fn main_result() -> SafeResult<()> {
    let operation_started = Instant::now();
    let argv: Vec<_> = std::env::args_os().skip(1).collect();
    if argv.len() != 2 || argv[0] != "--binding" {
        return Err("approved_binding_required");
    }
    let root = project_root()?;
    let path = relative_project_file(&root, BINDING_REL)?;
    if PathBuf::from(&argv[1]) != path {
        return Err("approved_binding_path_rejected");
    }
    let b: Binding =
        serde_json::from_slice(&private_input(&path)?).map_err(|_| "approval_binding_rejected")?;
    if b.approval_reference.path != OWNER_REL {
        return Err("approval_binding_rejected");
    }
    let owner_bytes = private_input(&relative_project_file(&root, OWNER_REL)?)?;
    let owner: OwnerApproval =
        serde_json::from_slice(&owner_bytes).map_err(|_| "approval_binding_rejected")?;
    let self_path = std::env::current_exe().map_err(|_| "producer_binding_unavailable")?;
    let self_bytes = fs::read(self_path).map_err(|_| "producer_binding_unavailable")?;
    approve(&b, &owner, &digest(&owner_bytes), &digest(&self_bytes))?;
    run_approved(&root, &b, operation_started)
}
fn main() {
    match main_result() {
        Ok(()) => println!("producer_receipt_saved"),
        Err(code) => {
            eprintln!("{code}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod observation_preparation_tests {
    use super::*;
    fn synthetic() -> (Binding, OwnerApproval) {
        let b = Binding {
            schema_version: 1,
            origin: "approved_sdk_startup".into(),
            plan_sha256: PLAN_SHA.into(),
            producer_sha256: "a".repeat(64),
            sdk_sha256: EXPECTED_SDK_SHA.into(),
            approval_reference: Reference {
                path: OWNER_REL.into(),
                sha256: "c".repeat(64),
            },
            run_name: "run-01".into(),
        };
        let o = OwnerApproval {
            schema_version: 1,
            owner_approved: true,
            plan_sha256: PLAN_SHA.into(),
            producer_sha256: b.producer_sha256.clone(),
            sdk_sha256: b.sdk_sha256.clone(),
            maximum_sdk_processes: 1,
            maximum_duration_ms: MAX_MS,
            machine_policy_metadata: true,
            parent_home_for_management_metadata_only: true,
            forced_preference_booleans: true,
            preference_values: false,
            sdk_version_process: false,
            login: false,
            oauth: false,
            models: false,
            network_activity_not_fully_instrumented_acknowledged: true,
        };
        (b, o)
    }
    #[test]
    #[ignore = "real fixed SDK startup; owned project files, no login/model/log query"]
    fn real_sdk_preferences_sync_uses_owned_files() {
        use std::os::fd::AsRawFd;
        let operation_started = Instant::now();
        let root = project_root().unwrap();
        let run = root.join(".local/codex-preferences-real-regression");
        let mut builder = fs::DirBuilder::new();
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder
            .create(&run)
            .expect("real regression must not be replayed");
        write_new(
            &run.join("reservation.json"),
            &json!({
                "schemaVersion":1,"at":utc_now().unwrap(),
                "purpose":"authorized Codex isolation fix regression",
                "maximumSdkProcesses":1,"sdkFileDetectionCount":1,
                "maximumDurationMs":30000,"login":0,"models":0,"logQueries":0
            }),
        )
        .unwrap();
        let sdk = production_pure::sdk_file_hash().unwrap();
        assert_eq!(sdk, EXPECTED_SDK_SHA, "fixed SDK changed before regression");
        policy_before_deadline(Instant::now() + Duration::from_secs(5)).unwrap();
        let owned = run.join("owned");
        codex_owned::private_directory(&owned).unwrap();
        let home = owned.join("codex-home");
        codex_owned::prepare(&home).unwrap();
        let scratch = owned.join("scratch");
        codex_owned::private_directory(&scratch).unwrap();
        let cwd = scratch.join("cwd");
        codex_owned::private_directory(&cwd).unwrap();
        for (name, contents) in [
            (
                "instructions.md",
                include_bytes!("../../../../src-tauri/instructions/vesivo-codex-v1.md").as_slice(),
            ),
            ("openssl.cnf", b"".as_slice()),
        ] {
            let mut file = OpenOptions::new()
                .create_new(true)
                .write(true)
                .mode(0o600)
                .open(scratch.join(name))
                .unwrap();
            file.write_all(contents).unwrap();
        }
        let args = production_pure::arguments(&scratch).unwrap();
        let profile = codex_sandbox::bootstrap_profile(
            Path::new(production_pure::executable()),
            &scratch,
            &home,
        )
        .unwrap();
        let mut cmd = command(
            Path::new(production_pure::executable()),
            &args,
            &home,
            &cwd,
            &profile,
        )
        .unwrap();
        for (key, expected) in [
            ("HOME", owned.join("home")),
            ("CFFIXED_USER_HOME", owned.join("home")),
            ("CODEX_HOME", home.clone()),
        ] {
            assert_eq!(
                cmd.get_envs()
                    .find(|(name, _)| *name == key)
                    .and_then(|(_, value)| value),
                Some(expected.as_os_str())
            );
        }
        assert!(profile.contains("(deny user-preference-read user-preference-write)"));
        assert!(!profile.contains("(allow user-preference-"));
        let started_at = utc_now().unwrap();
        let started = Instant::now();
        let deadline = started + Duration::from_secs(30);
        preparation_before_spawn(operation_started.elapsed()).unwrap();
        let mut child = cmd.spawn().unwrap();
        let pid = child.id();
        let group = unsafe { libc::getpgid(pid as i32) };
        let output = (|| -> SafeResult<Value> {
            if group != pid as i32 {
                return Err("process_group_rejected");
            }
            let mut stdout = child.stdout.take().ok_or("stdio_setup_failed")?;
            let mut stderr = child.stderr.take().ok_or("stdio_setup_failed")?;
            drop(child.stdin.take());
            nonblocking(stdout.as_raw_fd())?;
            nonblocking(stderr.as_raw_fd())?;
            let (mut bytes, mut out_count, mut err_count) = (Vec::new(), 0, 0);
            loop {
                drain(&mut stdout, Some(&mut bytes), &mut out_count)?;
                drain(&mut stderr, None, &mut err_count)?;
                if child
                    .try_wait()
                    .map_err(|_| "sdk_wait_unconfirmed")?
                    .is_some()
                {
                    break;
                }
                if Instant::now() >= started + Duration::from_secs(26) {
                    return Err("startup_deadline");
                }
                thread::sleep(Duration::from_millis(5));
            }
            drain(&mut stdout, Some(&mut bytes), &mut out_count)?;
            serde_json::from_slice(&bytes).map_err(|_| "startup_output_unrecognized")
        })();
        let cleanup = reap(&mut child, pid as i32, deadline, output.is_err());
        let exit = cleanup.status.and_then(|status| status.code());
        let sync_ok = output.as_ref().is_ok_and(|value| {
            value.is_object()
                && value.get("error").is_none()
                && matches!(
                    value.get("appServerVersion").and_then(Value::as_str),
                    Some("0.171.0-alpha.13" | "0.171.0-alpha.13.2")
                )
                && value
                    .get("configRequirements")
                    .and_then(|v| v.get("requirements"))
                    .is_some_and(|v| v.is_null() || v.as_object().is_some_and(|o| o.is_empty()))
        });
        let version = output
            .as_ref()
            .map(runtime_version_report)
            .unwrap_or(RuntimeVersionReport::NotObserved);
        let class = output
            .as_ref()
            .map(production_pure::output_class)
            .unwrap_or_else(|code| *code);
        let elapsed = started.elapsed().as_millis();
        let ended_at = utc_now().unwrap();
        let binding = execution_binding(
            pid,
            std::process::id(),
            pid,
            &started_at,
            &ended_at,
            elapsed,
            cleanup.status.is_some() && cleanup.empty && group == pid as i32,
        )
        .ok();
        let within_window = elapsed <= u128::from(MAX_MS) && binding.is_some();
        let result = observation_metadata(
            json!({
                "schemaVersion":1,"purpose":"source fix real startup regression",
                "sdkFileDetectionCount":1,"sdkProcessesStarted":1,"sdkVersionProcessesStarted":0,
                "startedAt":started_at,"endedAt":ended_at,"elapsedMs":elapsed,
                "binding":binding,"withinThirtySeconds":within_window,
                "pid":pid,"processGroup":group,"exitCode":exit,
                "exitConfirmed":cleanup.status.is_some(),"ownProcessGroupEmpty":cleanup.empty,
                "managementSyncCleared":sync_ok,"startupClass":class,
                "productionStartupAccepted":class=="startup_configuration_accepted",
                "rawStdoutPersisted":false,"rawStderrPersisted":false,
                "login":0,"models":0,"logQueries":0,
                "sandboxProfileVersion":codex_sandbox::PROFILE_VERSION
            }),
            Some(&sdk),
            version,
        );
        write_new(&run.join("result.json"), &result).unwrap();
        println!("{}", serde_json::to_string(&result).unwrap());
        assert!(cleanup.status.is_some() && cleanup.empty && group == pid as i32);
        assert!(within_window, "SDK exceeded original startup window");
        assert_eq!(exit, Some(0));
        assert!(sync_ok, "SDK startup still reports an error: {class}");
    }
    #[test]
    fn preparation_approval_and_binding_guards_are_pure_fail_closed() {
        let (b, o) = synthetic();
        assert!(approve(&b, &o, &"c".repeat(64), &"a".repeat(64)).is_ok());
        assert_eq!(
            PLAN_SHA,
            "46ddb89b3410e185024ba841fcc1f24cdbdc2d102fa95298324831909e32398b"
        );
        assert_eq!(
            EXPECTED_SDK_SHA,
            "e1c3d034b7fd295d160d6ab412357f9c54241c8ed7a2a861f4730b8a4dd88ddb"
        );
        assert_eq!(BASE_REL, ".local/codex-current-startup-observation");
        assert_eq!(
            OWNER_REL,
            ".local/codex-current-startup-observation/owner-approval.json"
        );
        assert_eq!(
            BINDING_REL,
            ".local/codex-current-startup-observation/approved-startup-binding.json"
        );
        for variant in 0..10 {
            let (mut b, mut o) = synthetic();
            match variant {
                0 => o.owner_approved = false,
                1 => o.plan_sha256 = "d".repeat(64),
                2 => b.approval_reference.path = "old-owner.json".into(),
                3 => o.maximum_sdk_processes = 2,
                4 => o.maximum_duration_ms = 30_001,
                5 => o.preference_values = true,
                6 => o.machine_policy_metadata = false,
                7 => o.parent_home_for_management_metadata_only = false,
                8 => {
                    b.sdk_sha256 =
                        "3b6d00deea5fabc50ad34be1872b8e4ead1638d23c68fabb7837edc07f0cf1e0".into();
                    o.sdk_sha256 = b.sdk_sha256.clone();
                }
                _ => b.sdk_sha256 = "unbound".into(),
            };
            assert!(approve(&b, &o, &"c".repeat(64), &"a".repeat(64)).is_err());
        }
        assert!(approve(&b, &o, &"d".repeat(64), &"a".repeat(64)).is_err());
        let (mut old_binding, old_owner) = synthetic();
        old_binding.approval_reference.path =
            ".local/codex-startup-observation/owner-approval.json".into();
        assert!(approve(&old_binding, &old_owner, &"c".repeat(64), &"a".repeat(64)).is_err());
        let binding = execution_binding(
            1234,
            1233,
            1234,
            "2026-11-30T00:00:00.000Z",
            "2026-11-30T00:00:01.000Z",
            1000,
            true,
        )
        .unwrap();
        assert_eq!(binding.as_object().unwrap().len(), 7);
        assert_eq!(binding["origin"], "approved_sdk_startup");
        assert!(execution_binding(1234, 1233, 1235, "a", "b", 1000, true).is_err());
        assert!(execution_binding(1234, 1233, 1234, "a", "b", 30001, true).is_err());
        assert!(execution_binding(1234, 1233, 1234, "a", "b", 1000, false).is_err());
        assert!(execution_binding(1234, 1233, 1234, "a", "b", 1000, true).is_err());
        assert!(
            execution_binding(
                1234,
                1233,
                1234,
                "2026-11-30T00:00:01.000Z",
                "2026-11-30T00:00:00.000Z",
                1000,
                true
            )
            .is_err()
        );
        assert!(
            execution_binding(
                1234,
                1233,
                1234,
                "2026-11-30T00:00:00.000Z",
                "2026-11-30T00:00:30.001Z",
                1000,
                true
            )
            .is_err()
        );
    }
    #[test]
    fn preparation_production_arguments_and_fixed_error_canaries_are_pure() {
        let scratch = Path::new("/synthetic-owned/scratch");
        let args = production_pure::arguments(scratch).unwrap();
        assert!(
            args.windows(2)
                .any(|a| a == ["app-server", "--strict-config"])
        );
        assert!(args.iter().any(|a| a == "--print-startup-config"));
        assert!(
            !args
                .iter()
                .any(|a| a == "--stdio" || a == "--version" || a == "login")
        );
        assert!(
            args.iter()
                .any(|a| a.starts_with("model_instructions_file=")
                    && a.contains("/synthetic-owned/scratch/instructions.md"))
        );
        assert!(args.iter().any(|a| a == "sandbox_mode=\"read-only\""));
        assert!(
            args.iter()
                .any(|a| a == "cli_auth_credentials_store=\"file\"")
        );
        let raw = json!({"error":{"code":-32000,"message":"failed to load configuration: CANARY_PRIVATE","data":{"reason":"configLoad","detail":"Failed to synchronize managed preferences"}}});
        assert_eq!(
            production_pure::output_class(&raw),
            "managed_preferences_sync"
        );
        assert_eq!(
            production_pure::output_class(&json!({"error":null})),
            "other_startup_error"
        );
        let safe = json!({"class":production_pure::output_class(&raw)}).to_string();
        assert!(!safe.contains("CANARY_PRIVATE"));
        assert_eq!(
            production_pure::output_class(
                &json!({"appServerVersion":production_pure::VERSION,"configRequirements":{"requirements":{}}})
            ),
            "startup_configuration_accepted"
        );
        assert_eq!(
            production_pure::output_class(
                &json!({"appServerVersion":production_pure::VERSION,"configRequirements":{"requirements":{"CANARY_PRIVATE":true}}})
            ),
            "startup_configuration_rejected"
        );
    }
    #[test]
    fn preparation_current_hash_and_version_reports_are_closed_without_acceptance() {
        assert!(preparation_before_spawn(Duration::from_millis(19_999)).is_ok());
        for elapsed in [
            Duration::from_millis(20_000),
            Duration::from_millis(20_001),
            Duration::from_secs(60),
        ] {
            assert_eq!(
                preparation_before_spawn(elapsed).unwrap_err(),
                "preparation_deadline"
            );
        }
        let mut observed = None;
        assert!(retain_sdk_hash(&mut observed, EXPECTED_SDK_SHA.into()).is_ok());
        for status in ["observed", "failed"] {
            let saved = observation_metadata(
                json!({"status":status}),
                observed.as_deref(),
                RuntimeVersionReport::NotObserved,
            );
            assert_eq!(saved["observedSdkSha256"], EXPECTED_SDK_SHA);
            assert_eq!(saved["stableFdIdentityEstablished"], false);
        }
        let old = "3b6d00deea5fabc50ad34be1872b8e4ead1638d23c68fabb7837edc07f0cf1e0";
        assert_eq!(
            retain_sdk_hash(&mut observed, old.into()).unwrap_err(),
            "sdk_file_binding_changed"
        );
        assert_eq!(
            observation_metadata(
                json!({"errorClass":"sdk_file_binding_changed"}),
                observed.as_deref(),
                RuntimeVersionReport::NotObserved
            )["observedSdkSha256"],
            old
        );
        assert_eq!(
            retain_sdk_hash(&mut observed, "0".repeat(64)).unwrap_err(),
            "sdk_file_binding_changed"
        );
        assert_eq!(
            observation_metadata(
                json!({}),
                observed.as_deref(),
                RuntimeVersionReport::NotObserved
            )["observedSdkSha256"],
            "0".repeat(64)
        );
        let cases = [
            (json!({}), "not_observed"),
            (
                json!({"appServerVersion":"0.171.0-alpha.13"}),
                "0.171.0-alpha.13",
            ),
            (
                json!({"appServerVersion":"0.171.0-alpha.13.2"}),
                "0.171.0-alpha.13.2",
            ),
            (json!({"appServerVersion":"PRIVATE_CANARY"}), "unrecognized"),
            (json!({"appServerVersion":null}), "unrecognized"),
            (
                json!({"appServerVersion":{"private":"PRIVATE_CANARY"}}),
                "unrecognized",
            ),
        ];
        for (output, expected) in cases {
            let saved = observation_metadata(
                json!({}),
                Some("PRIVATE_CANARY"),
                runtime_version_report(&output),
            );
            assert_eq!(saved["runtimeVersionReport"], expected);
            assert_eq!(saved["observedSdkSha256"], Value::Null);
            assert_eq!(saved["reportOnly"], true);
            assert_eq!(saved["productionVersionUnchanged"], true);
            assert_eq!(
                saved["productionSupportedVersion"],
                production_pure::VERSION
            );
            assert!(!saved.to_string().contains("PRIVATE_CANARY"));
        }
        assert_eq!(
            production_pure::output_class(
                &json!({"appServerVersion":"0.171.0-alpha.99","configRequirements":{"requirements":{}}})
            ),
            "startup_configuration_rejected"
        );
        assert_eq!(
            production_pure::output_class(
                &json!({"appServerVersion":"0.171.0-alpha.13.2","configRequirements":{"requirements":{}},"error":{"code":-32000,"message":"failed to load configuration: PRIVATE_CANARY","data":{"reason":"configLoad","detail":"Failed to synchronize managed preferences"}}})
            ),
            "managed_preferences_sync"
        );
    }
}
