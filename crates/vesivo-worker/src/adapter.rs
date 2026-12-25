//! The only two Feishu transports. The worker accepts operation names and
//! typed business fields from core, never an argv, working directory or URL.
use chrono::DateTime;
use serde_json::{Value as V, json};
use std::{
    collections::HashSet,
    fs,
    io::{Read, Write},
    os::unix::{fs::MetadataExt, io::AsRawFd},
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use vesivo_core::{Error, Result};
use zeroize::Zeroizing;
mod build;
mod cloud;
mod images;
mod login_log;
#[cfg(target_os = "macos")]
pub(crate) use images::smaller_jpeg;
mod parse;
#[cfg(test)]
mod tests;

const MARKER: &str = "owned-seatbelt-v1";
const ENDPOINT: &str = "https://accounts.feishu.cn/oauth/v1/app/registration";
fn s(v: &V) -> &str {
    v.as_str().unwrap_or_default()
}
fn token(x: &str, min: usize, max: usize) -> bool {
    (min..=max).contains(&x.len())
        && x.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}
fn id(x: &V, prefix: &str) -> bool {
    s(x).strip_prefix(prefix)
        .is_some_and(|t| token(t, 1, usize::MAX))
}
fn uint(v: &V) -> Option<u64> {
    v.as_u64().filter(|n| *n <= 9_007_199_254_740_991)
}
fn datetime(x: &V) -> Option<i64> {
    static VALID: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(
        r"^([0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2})(:[0-9]{2}(?:\.[0-9]{1,3})?)?(Z|[+-][0-9]{2}:[0-9]{2})$").unwrap()
    });
    let cap = VALID.captures(s(x))?;
    let t = format!(
        "{}{}{}",
        &cap[1],
        cap.get(2).map_or(":00", |m| m.as_str()),
        &cap[3]
    );
    Some(DateTime::parse_from_rfc3339(&t).ok()?.timestamp_millis())
}
fn range(start: &V, end: &V) -> Option<(i64, i64)> {
    let (a, b) = (datetime(start)?, datetime(end)?);
    (b > a && b - a <= 31 * 86400000).then_some((a, b))
}

fn fail(kind: &str) -> V {
    json!({"ok":false,"kind":kind})
}
fn stopped(kind: &str, uncertain: bool) -> V {
    json!({"ok":false,"kind":kind,"resultUnknown":uncertain})
}
fn ok(data: V) -> V {
    json!({"ok":true,"kind":"success","identity":"user","data":data})
}
fn transport_error(kind: &str) -> Error {
    Error::new(kind, "独立连接未完成。")
}

pub(crate) fn call(
    root: &Path,
    cli: &Path,
    kind: &str,
    params: V,
    cancelled: &dyn Fn() -> bool,
) -> Result<V> {
    let owned = owned_runtime(root, cli);
    if !owned {
        return Err(transport_error("unsupported"));
    }
    if cancelled() {
        return Err(transport_error("process"));
    }
    match kind {
        "registration" => register(&params, cancelled),
        "cli" => {
            let (name, p) = (s(&params["name"]), &params["params"]);
            let slot = serde_json::from_value(params["slot"].clone())
                .map_err(|_| transport_error("validation"))?;
            let base = vesivo_core::feishu_directory(root, slot);
            if slot.is_some() && !private_profile(&base) {
                return Err(transport_error("storage"));
            }
            let mut cmd = environment(root, cli, &base);
            if matches!(name, "cloudMedia" | "cloudFile") {
                return Ok(images::download_cloud(cmd, name, p, cancelled));
            }
            if name == "messageImage" {
                return Ok(images::download(cmd, p, cancelled));
            }
            let Some(plan) = build::plan(name, p) else {
                return Ok(fail("validation"));
            };
            let log = (name == "completeLogin")
                .then(|| login_log::Attempt::start(&mut cmd, &base.join("logs")))
                .flatten();
            let output = run(cmd, &plan, cancelled);
            let mut result = parse::handle(name, p, &plan, output);
            if let Some(log) = log {
                log.attach(&mut result);
            }
            Ok(result)
        }
        _ => Err(transport_error("unsupported")),
    }
}
pub(crate) fn cleanup_scratch(root: &Path, cli: &Path) {
    if !owned_runtime(root, cli) {
        return;
    }
    let cleanup = |dir: &Path| {
        images::cleanup(&dir.join("cwd"));
        login_log::cleanup(&dir.join("logs"));
    };
    let base = vesivo_core::feishu_directory(root, None);
    cleanup(&base);
    for entry in fs::read_dir(&base).into_iter().flatten().flatten() {
        if entry
            .file_name()
            .to_str()
            .and_then(|n| n.strip_prefix("app-"))
            .is_some_and(|id| uuid::Uuid::parse_str(id).is_ok_and(|v| v.to_string() == id))
            && private_profile(&entry.path())
        {
            cleanup(&entry.path());
        }
    }
}
fn private_dir(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| {
        m.is_dir() && m.uid() == unsafe { libc::geteuid() } && m.mode() & 0o777 == 0o700
    })
}
fn private_profile(base: &Path) -> bool {
    private_dir(base)
        && [
            "home", "cwd", "tmp", "config", "cache", "data", "state", "logs",
        ]
        .iter()
        .all(|name| private_dir(&base.join(name)))
}
fn owned_runtime(root: &Path, cli: &Path) -> bool {
    if !root.is_absolute()
        || !cli.is_absolute()
        || std::env::var("VESIVO_EXTERNAL_PROFILE").as_deref() != Ok(MARKER)
        || std::env::var_os("VESIVO_DATA_DIR").as_deref() != Some(root.as_os_str())
        || std::env::var_os("VESIVO_CLI_PATH").as_deref() != Some(cli.as_os_str())
        || cli.file_name().and_then(|x| x.to_str()) != Some("lark-cli")
        || !fs::symlink_metadata(cli).is_ok_and(|m| m.is_file())
    {
        return false;
    }
    private_dir(&root.join("external"))
        && private_dir(&root.join("external/v1"))
        && private_profile(&vesivo_core::feishu_directory(root, None))
}
fn environment(root: &Path, cli: &Path, base: &Path) -> Command {
    let mut cmd = Command::new(cli);
    cmd.env_clear()
        .current_dir(base.join("cwd"))
        .env("VESIVO_DATA_DIR", root)
        .env("VESIVO_EXTERNAL_PROFILE", MARKER)
        .env("PATH", "/usr/bin:/bin")
        .env("LANG", "en_US.UTF-8")
        .env("LC_ALL", "en_US.UTF-8")
        .env("LARKSUITE_CLI_NO_UPDATE_NOTIFIER", "1")
        .env("LARKSUITE_CLI_NO_SKILLS_NOTIFIER", "1")
        .env("NO_COLOR", "1");
    for (key, folder) in [
        ("HOME", "home"),
        ("TMP", "tmp"),
        ("TEMP", "tmp"),
        ("TMPDIR", "tmp"),
        ("XDG_CONFIG_HOME", "config"),
        ("XDG_CACHE_HOME", "cache"),
        ("XDG_DATA_HOME", "data"),
        ("XDG_STATE_HOME", "state"),
        ("LARKSUITE_CLI_CONFIG_DIR", "config"),
        ("LARKSUITE_CLI_LOG_DIR", "logs"),
    ] {
        cmd.env(key, base.join(folder));
    }
    cmd
}
struct Plan {
    args: Vec<String>,
    input: Zeroizing<Vec<u8>>,
    timeout: Duration,
    cap: usize,
    write: bool,
    dry: bool,
}
struct Output {
    stdout: Zeroizing<Vec<u8>>,
    stderr: Zeroizing<Vec<u8>>,
    exit: Option<i32>,
}
enum Fault {
    Spawn,
    Interrupted,
}
fn non_blocking(pipe: &impl AsRawFd) -> bool {
    // These are new parent ends only. In particular, do not set O_NONBLOCK on
    // the shared worker stdio or change the inherited process group.
    let fd = pipe.as_raw_fd();
    unsafe {
        let flags = libc::fcntl(fd, libc::F_GETFL);
        flags >= 0 && libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) == 0
    }
}
fn drain(reader: &mut impl Read, bytes: &mut Vec<u8>, room: &mut usize) -> std::io::Result<bool> {
    let mut buffer = [0u8; 16384];
    // Yield to the other pipe and cancellation even for a continuously writing child.
    for _ in 0..8 {
        match reader.read(&mut buffer) {
            Ok(0) => return Ok(true),
            Ok(n) if n <= *room => {
                bytes.extend_from_slice(&buffer[..n]);
                *room -= n;
            }
            Ok(_) => return Err(std::io::ErrorKind::InvalidData.into()),
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => return Ok(false),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(false)
}
fn run(
    mut cmd: Command,
    plan: &Plan,
    cancelled: &dyn Fn() -> bool,
) -> std::result::Result<Output, Fault> {
    if cancelled() {
        return Err(Fault::Spawn);
    }
    let mut child = cmd
        .args(&plan.args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| Fault::Spawn)?;
    let mut stdin = child.stdin.take();
    let mut out = child.stdout.take().unwrap();
    let mut err = child.stderr.take().unwrap();
    let mut bytes = plan.input.as_slice();
    let mut room = plan.cap;
    let mut result = Output {
        stdout: Zeroizing::new(Vec::new()),
        stderr: Zeroizing::new(Vec::new()),
        exit: None,
    };
    let start = Instant::now();
    if non_blocking(stdin.as_ref().unwrap()) && non_blocking(&out) && non_blocking(&err) {
        while start.elapsed() < plan.timeout && !cancelled() {
            if let Some(input) = &mut stdin {
                if !bytes.is_empty() {
                    match input.write(bytes) {
                        Ok(n) => bytes = &bytes[n..],
                        Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => bytes = &[],
                        Err(e)
                            if matches!(
                                e.kind(),
                                std::io::ErrorKind::Interrupted | std::io::ErrorKind::WouldBlock
                            ) =>
                        {
                            ()
                        }
                        _ => break,
                    }
                }
                if bytes.is_empty() {
                    stdin = None;
                }
            }
            let before = room;
            let Ok(done_out) = drain(&mut out, &mut result.stdout, &mut room) else {
                break;
            };
            let Ok(done_err) = drain(&mut err, &mut result.stderr, &mut room) else {
                break;
            };
            if done_out && done_err {
                match child.try_wait() {
                    Ok(Some(status)) => {
                        result.exit = status.code();
                        return Ok(result);
                    }
                    Ok(None) => (),
                    Err(_) => break,
                }
            }
            if before == room {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }
    drop(stdin);
    // Only signal an unreaped direct child. The native supervisor owns the
    // outer process group and reclaims descendants when the worker exits.
    unsafe {
        libc::kill(child.id() as i32, libc::SIGTERM);
    }
    let stop = Instant::now();
    while stop.elapsed() < Duration::from_millis(250) {
        if let Ok(Some(_)) = child.try_wait() {
            return Err(Fault::Interrupted);
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let _ = child.kill();
    let _ = child.wait();
    Err(Fault::Interrupted)
}

fn register(p: &V, cancelled: &dyn Fn() -> bool) -> Result<V> {
    let mut form = url::form_urlencoded::Serializer::new(String::new());
    match s(&p["action"]) {
        "begin" => {
            form.append_pair("action", "begin")
                .append_pair("archetype", "PersonalAgent")
                .append_pair("auth_method", "client_secret")
                .append_pair("request_user_info", "open_id tenant_brand");
        }
        "poll" if !s(&p["device_code"]).is_empty() && s(&p["device_code"]).len() <= 8192 => {
            form.append_pair("action", "poll")
                .append_pair("device_code", s(&p["device_code"]));
        }
        _ => return Err(transport_error("validation")),
    }
    let body = form.finish();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| transport_error("process"))?;
    runtime.block_on(async {
        let exchange=async {
            let network=|_|transport_error("network");
            let client=reqwest::Client::builder().no_proxy().https_only(true)
                .redirect(reqwest::redirect::Policy::none()).timeout(Duration::from_secs(30))
                .retry(reqwest::retry::never()).build().map_err(network)?;
            let mut response=client.post(ENDPOINT).header("content-type","application/x-www-form-urlencoded").body(body).send().await.map_err(network)?;
            let status=response.status();
            if status.is_redirection(){return Err(transport_error("network"))}
            let mut bytes=Zeroizing::new(Vec::new());
            while let Some(chunk)=response.chunk().await.map_err(network)? {
                if chunk.len()>32768-bytes.len(){return Err(transport_error("protocol"))}
                bytes.extend_from_slice(&chunk);
            }
            let value:V=serde_json::from_slice(&bytes).map_err(|_|transport_error("protocol"))?;
            if !value.is_object(){return Err(transport_error("protocol"))}
            if !status.is_success()&&value["error"].is_null(){return Err(transport_error("network"))}
            Ok(value)
        };
        tokio::pin!(exchange);
        loop{
            tokio::select!{
                biased;
                result=&mut exchange=>return result,
                _=tokio::time::sleep(Duration::from_millis(75))=>if cancelled(){return Err(transport_error("process"))},
            }
        }
    })
}
