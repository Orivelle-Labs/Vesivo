use crate::protocol::{NativeError, NativeResult, ProductRequest};
use crate::{
    agent_model::ModelRequest,
    model::{CredentialRequest, ModelStore},
};
use serde::Deserialize;
use serde_json::{Value, json};
#[cfg(any(test, not(windows)))]
use sha2::{Digest, Sha256};
#[cfg(all(test, unix))]
use std::os::unix::fs::PermissionsExt;
#[cfg(unix)]
use std::os::unix::process::CommandExt;
#[cfg(unix)]
use std::process::{Child, ChildStdin};
use std::{
    collections::{HashMap, VecDeque},
    fs,
    io::{BufRead, BufReader, Read, Write},
    path::{Component, Path, PathBuf},
    process::Stdio,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};
#[cfg(windows)]
use {std::fs::File as ChildStdin, vesivo_core::windows_job::JobChild as Child};

#[cfg(test)]
mod model_tests;
mod organization;
#[cfg_attr(windows, path = "worker/resources_windows.rs")]
pub(crate) mod transition;
const MAX_LINE: usize = vesivo_core::vision::FRAME_BYTES;
const MANIFEST: &str = include_str!("../resources/manifest.json");
#[cfg(any(test, not(windows)))]
const RUNTIME_LOCK: &str = include_str!("../../config/runtime-lock.json");
const CLI_LOCK: &str = include_str!("../../config/cli-lock.json");
#[cfg(any(test, not(windows)))]
const SOURCE_REVIEW: &str = include_str!("../../config/phase3-assets.json");
const RELEASE_CONFIG: &str = include_str!("../../config/release.json");
fn independent_profile(snapshot: &Value) -> bool {
    snapshot["runtime"]["externalProfile"]["profile"] == crate::external_runtime::PROFILE_ID
        && snapshot["runtime"]["externalProfile"]["state"] == "ready"
        && snapshot["connection"]["profile"] == crate::external_runtime::PROFILE_ID
        && snapshot["connection"]["sharedStorageAccepted"] == false
        && snapshot["connection"]["independentStorageAccepted"] == true
}
fn verified_protection(snapshot: &Value) -> bool {
    vesivo_core::verified_feishu_protection(&snapshot["connection"])
}
#[cfg(any(test, not(windows)))]
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Manifest {
    schema_version: u32,
    #[serde(default)]
    phase: Option<u32>,
    node_version: String,
    cli_version: String,
    #[serde(default, deserialize_with = "release_if_present")]
    release: Option<ReleaseManifest>,
    files: Vec<Asset>,
}
#[cfg(any(test, not(windows)))]
#[derive(Deserialize)]
#[serde(untagged)]
enum ReleaseManifest {
    #[cfg(test)]
    DeveloperId(DeveloperIdRelease),
    SelfSigned(SelfSignedRelease),
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[cfg(test)]
struct DeveloperIdRelease {
    protocol_version: u32,
    bundle_identifier: String,
    version: String,
    build_number: String,
    source_commit: String,
    team_identifier: String,
    signing_identity_sha1: String,
    upstream_binaries: UpstreamBinaries,
}
#[cfg(any(test, not(windows)))]
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SelfSignedRelease {
    protocol_version: u32,
    bundle_identifier: String,
    version: String,
    build_number: String,
    source_commit: String,
    signer: SelfSignedSigner,
    upstream_binaries: UpstreamBinaries,
}
#[cfg(any(test, not(windows)))]
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SelfSignedSigner {
    kind: String,
    subject: String,
    certificate_sha256: String,
    certificate_sha1: String,
}
#[cfg(any(test, not(windows)))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpstreamBinaries {
    #[serde(rename = "runtime/node")]
    node: String,
    #[serde(rename = "cli/lark-cli")]
    cli: String,
}
// Missing is allowed for historical protocols; an explicit null is not a release record.
#[cfg(any(test, not(windows)))]
fn release_if_present<'de, D>(deserializer: D) -> Result<Option<ReleaseManifest>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    ReleaseManifest::deserialize(deserializer).map(Some)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Asset {
    path: String,
    sha256: String,
    #[serde(default)]
    executable: bool,
}
pub struct Assets {
    #[cfg(test)]
    pub node: PathBuf,
    pub cli: PathBuf,
    #[cfg(test)]
    pub worker: PathBuf,
}

fn resource_failure() -> NativeError {
    NativeError::new(
        "storage",
        "连接组件校验未通过，已停止运行。请从原分发来源重新安装 Vesivo；本机数据会保留。",
    )
}
#[cfg(test)]
fn manifest_phase(version: u32, phase: Option<u32>) -> NativeResult<bool> {
    match (version, phase) {
        (1, None) => Ok(false),
        (2, Some(3)) => Ok(true),
        (3, Some(4)) => Ok(true),
        (4, Some(4)) => Ok(true),
        _ => Err(resource_failure()),
    }
}
fn inventory(
    root: &Path,
    relative: &Path,
    files: &mut std::collections::HashSet<String>,
    directories: &mut std::collections::HashSet<String>,
) -> NativeResult<()> {
    for entry in fs::read_dir(root.join(relative)).map_err(|_| resource_failure())? {
        let entry = entry.map_err(|_| resource_failure())?;
        let path = relative.join(entry.file_name());
        let kind = entry.file_type().map_err(|_| resource_failure())?;
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if entry
                .metadata()
                .map_err(|_| resource_failure())?
                .file_attributes()
                & windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT
                != 0
            {
                return Err(resource_failure());
            }
        }
        if kind.is_dir() {
            let key = path.to_str().ok_or_else(resource_failure)?.to_owned();
            if (!cfg!(windows) && key.contains('\\')) || !directories.insert(key.replace('\\', "/"))
            {
                return Err(resource_failure());
            }
            inventory(root, &path, files, directories)?;
        } else if kind.is_file() {
            let key = path
                .to_str()
                .ok_or_else(resource_failure)?
                .replace('\\', "/");
            if (!cfg!(windows) && path.to_string_lossy().contains('\\')) || !files.insert(key) {
                return Err(resource_failure());
            }
        } else {
            return Err(resource_failure());
        }
    }
    Ok(())
}
fn verify_inventory(root: &Path, expected: &std::collections::HashSet<String>) -> NativeResult<()> {
    let mut actual = std::collections::HashSet::new();
    let mut directories = std::collections::HashSet::new();
    inventory(root, Path::new(""), &mut actual, &mut directories)?;
    actual.remove("manifest.json");
    let expected_directories: std::collections::HashSet<String> = expected
        .iter()
        .flat_map(|path| {
            Path::new(path)
                .ancestors()
                .skip(1)
                .filter(|parent| !parent.as_os_str().is_empty())
                .map(|parent| parent.to_string_lossy().replace('\\', "/"))
        })
        .collect();
    if &actual != expected || directories != expected_directories {
        return Err(resource_failure());
    }
    Ok(())
}
fn valid_hex(value: &str, length: usize) -> bool {
    value.len() == length && value.bytes().all(|b| b.is_ascii_hexdigit())
}
fn safe_resource_path(value: &str) -> bool {
    !value.is_empty()
        && !value.contains('\\')
        && !value.split('/').any(|part| matches!(part, "" | "." | ".."))
        && !Path::new(value).is_absolute()
        && Path::new(value)
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
}
fn verify_compiled_resource(root: &Path, relative: &str, expected: &str) -> NativeResult<()> {
    if !safe_resource_path(relative) {
        return Err(resource_failure());
    }
    let parts: Vec<_> = relative.split('/').collect();
    let mut path = root.to_path_buf();
    for (index, part) in parts.iter().enumerate() {
        path.push(part);
        let metadata = fs::symlink_metadata(&path).map_err(|_| resource_failure())?;
        let last = index + 1 == parts.len();
        if metadata.file_type().is_symlink()
            || (!last && !metadata.is_dir())
            || (last && (!metadata.is_file() || metadata.len() != expected.len() as u64))
        {
            return Err(resource_failure());
        }
    }
    #[cfg(unix)]
    let file = {
        use std::ffi::CString;
        use std::os::fd::{AsRawFd, FromRawFd};
        use std::os::unix::fs::OpenOptionsExt;
        // Anchor traversal to descriptors as well as checking the layout above.
        // An intermediate directory replaced by a symlink cannot redirect a read.
        let mut directory = fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(root)
            .map_err(|_| resource_failure())?;
        let mut result = None;
        for (index, part) in parts.iter().enumerate() {
            let last = index + 1 == parts.len();
            let name = CString::new(*part).map_err(|_| resource_failure())?;
            let flags = libc::O_RDONLY
                | libc::O_NOFOLLOW
                | libc::O_CLOEXEC
                | if last {
                    libc::O_NONBLOCK
                } else {
                    libc::O_DIRECTORY
                };
            let fd = unsafe { libc::openat(directory.as_raw_fd(), name.as_ptr(), flags) };
            if fd < 0 {
                return Err(resource_failure());
            }
            let opened = unsafe { fs::File::from_raw_fd(fd) };
            if last {
                result = Some(opened);
                break;
            }
            directory = opened;
        }
        result.ok_or_else(resource_failure)?
    };
    #[cfg(not(unix))]
    let file = fs::File::open(path).map_err(|_| resource_failure())?;
    let metadata = file.metadata().map_err(|_| resource_failure())?;
    if !metadata.is_file() || metadata.len() != expected.len() as u64 {
        return Err(resource_failure());
    }
    let mut actual = Vec::with_capacity(expected.len() + 1);
    file.take(expected.len() as u64 + 1)
        .read_to_end(&mut actual)
        .map_err(|_| resource_failure())?;
    if actual != expected.as_bytes() {
        return Err(resource_failure());
    }
    Ok(())
}
#[cfg(any(test, not(windows)))]
fn distribution_files() -> NativeResult<std::collections::HashSet<String>> {
    let review: Value = serde_json::from_str(SOURCE_REVIEW).map_err(|_| resource_failure())?;
    let mut expected: std::collections::HashSet<String> = [
        "runtime/node",
        "cli/lark-cli",
        "worker/package.json",
        "worker/config/runtime-lock.json",
        "worker/config/cli-lock.json",
        "worker/config/phase3-assets.json",
        "licenses/node-LICENSE",
        "licenses/lark-cli-LICENSE",
        "licenses/lucide-LICENSE",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    let sources = review["reviewedSources"]
        .as_array()
        .ok_or_else(resource_failure)?;
    if review["schemaVersion"] != 1 || review["phase"] != 3 || sources.is_empty() {
        return Err(resource_failure());
    }
    for source in sources {
        let source = source.as_str().ok_or_else(resource_failure)?;
        if !safe_resource_path(source)
            || !source.starts_with("src/")
            || !(source.ends_with(".js") || source.ends_with(".mjs"))
            || !expected.insert(format!("worker/{source}"))
        {
            return Err(resource_failure());
        }
    }
    Ok(expected)
}
#[cfg(test)]
fn verify_release_metadata(schema_version: u32, release: &ReleaseManifest) -> NativeResult<()> {
    let config: Value = serde_json::from_str(RELEASE_CONFIG).map_err(|_| resource_failure())?;
    let runtime: Value = serde_json::from_str(RUNTIME_LOCK).map_err(|_| resource_failure())?;
    let cli: Value = serde_json::from_str(CLI_LOCK).map_err(|_| resource_failure())?;
    let (bundle_identifier, version, build_number, source_commit, upstream) =
        match (schema_version, release) {
            (3, ReleaseManifest::DeveloperId(release)) => {
                if release.protocol_version != 1
                    || !valid_hex(&release.signing_identity_sha1, 40)
                    || release.team_identifier.len() != 10
                    || !release
                        .team_identifier
                        .bytes()
                        .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit())
                {
                    return Err(resource_failure());
                }
                (
                    &release.bundle_identifier,
                    &release.version,
                    &release.build_number,
                    &release.source_commit,
                    &release.upstream_binaries,
                )
            }
            (4, ReleaseManifest::SelfSigned(release)) => {
                let signer = &release.signer;
                // Runtime trusts the compiled public pins. Release tooling
                // verifies the actual code-signing certificate before sealing.
                let pin = &config["signing"];
                if release.protocol_version != 2
                    || signer.kind != "self-signed"
                    || signer.subject.trim().is_empty()
                    || !valid_hex(&signer.certificate_sha256, 64)
                    || !valid_hex(&signer.certificate_sha1, 40)
                    || pin["kind"] != signer.kind
                    || pin["subject"] != signer.subject
                    || pin["certificateSha256"] != signer.certificate_sha256
                    || pin["certificateSha1"] != signer.certificate_sha1
                {
                    return Err(resource_failure());
                }
                (
                    &release.bundle_identifier,
                    &release.version,
                    &release.build_number,
                    &release.source_commit,
                    &release.upstream_binaries,
                )
            }
            _ => return Err(resource_failure()),
        };
    if bundle_identifier != "app.vesivo.client"
        || config["bundleIdentifier"] != *bundle_identifier
        || config["version"] != *version
        || config["buildNumber"] != *build_number
        || !valid_hex(source_commit, 40)
        || runtime["binary"]["sha256"] != upstream.node
        || cli["binary"]["sha256"] != upstream.cli
    {
        return Err(resource_failure());
    }
    Ok(())
}
// Product startup has exactly one resource protocol and one executable.
// v4 parsing remains available to the signed installer for rollback only.
pub fn verify_assets(root: &Path) -> NativeResult<(Assets, PathBuf)> {
    transition::v5_assets(root, MANIFEST)
}

#[cfg(test)]
fn legacy_fixture(root: &Path) -> NativeResult<Assets> {
    let text = fs::read_to_string(root.join("manifest.json")).map_err(|_| resource_failure())?;
    verify_assets_with_manifest(root, &text)
}

#[cfg(test)]
fn verify_assets_with_manifest(root: &Path, manifest: &str) -> NativeResult<Assets> {
    if fs::symlink_metadata(root)
        .map_err(|_| resource_failure())?
        .file_type()
        .is_symlink()
    {
        return Err(resource_failure());
    }
    let m: Manifest = serde_json::from_str(manifest).map_err(|_| resource_failure())?;
    let phase_three = manifest_phase(m.schema_version, m.phase)?;
    let distribution = matches!(m.schema_version, 3 | 4);
    if m.node_version != "v24.18.0" || m.cli_version != "1.0.100" || m.files.is_empty() {
        return Err(resource_failure());
    }
    if distribution {
        verify_release_metadata(
            m.schema_version,
            m.release.as_ref().ok_or_else(resource_failure)?,
        )?;
        // The adjacent file is a copy for inspection, never the trust anchor.
        verify_compiled_resource(root, "manifest.json", manifest)?;
        for (path, expected) in [
            ("worker/config/runtime-lock.json", RUNTIME_LOCK),
            ("worker/config/cli-lock.json", CLI_LOCK),
            ("worker/config/phase3-assets.json", SOURCE_REVIEW),
        ] {
            verify_compiled_resource(root, path, expected)?;
        }
    } else if m.release.is_some() {
        return Err(resource_failure());
    }
    let mut seen = std::collections::HashSet::new();
    for a in m.files {
        let relative = Path::new(&a.path);
        if !safe_resource_path(&a.path)
            || !valid_hex(&a.sha256, 64)
            || !seen.insert(a.path.clone())
            || (distribution
                && a.executable != matches!(a.path.as_str(), "runtime/node" | "cli/lark-cli"))
        {
            return Err(resource_failure());
        }
        let mut file_path = root.to_path_buf();
        for part in relative.components() {
            file_path.push(part.as_os_str());
            if fs::symlink_metadata(&file_path)
                .map_err(|_| resource_failure())?
                .file_type()
                .is_symlink()
            {
                return Err(resource_failure());
            }
        }
        let metadata = fs::metadata(&file_path).map_err(|_| resource_failure())?;
        if !metadata.is_file() {
            return Err(resource_failure());
        }
        #[cfg(unix)]
        if (a.executable && metadata.permissions().mode() & 0o111 == 0)
            || (distribution && (metadata.permissions().mode() & 0o111 != 0) != a.executable)
        {
            return Err(resource_failure());
        }
        let mut f = fs::File::open(&file_path).map_err(|_| resource_failure())?;
        let mut hash = Sha256::new();
        let mut chunk = [0u8; 65536];
        loop {
            let n = f.read(&mut chunk).map_err(|_| resource_failure())?;
            if n == 0 {
                break;
            }
            hash.update(&chunk[..n]);
        }
        if format!("{:x}", hash.finalize()) != a.sha256 {
            return Err(resource_failure());
        }
        if !distribution && (a.path == "cli/lark-cli" || a.path == "runtime/node") {
            let lock_text = if a.path == "cli/lark-cli" {
                CLI_LOCK
            } else {
                RUNTIME_LOCK
            };
            let lock: Value = serde_json::from_str(lock_text).map_err(|_| resource_failure())?;
            if lock["binary"]["sha256"].as_str() != Some(a.sha256.as_str()) {
                return Err(resource_failure());
            }
        }
    }
    if distribution && seen != distribution_files()? {
        return Err(resource_failure());
    }
    for required in [
        "runtime/node",
        "cli/lark-cli",
        "worker/src/client/worker.mjs",
        "worker/package.json",
    ] {
        if !seen.contains(required) {
            return Err(resource_failure());
        }
    }
    if phase_three {
        for required in [
            "worker/src/messages/send-service.js",
            "worker/src/agent/runtime.mjs",
            "worker/src/agent/database.mjs",
            "worker/src/agent/schema.mjs",
            "worker/src/client/native-model.mjs",
            "worker/src/client/agent-tools.mjs",
            "worker/src/cli/agent-adapter.mjs",
            "worker/config/phase3-assets.json",
        ] {
            if !seen.contains(required) {
                return Err(resource_failure());
            }
        }
    }
    verify_inventory(root, &seen)?;
    Ok(Assets {
        #[cfg(test)]
        node: root.join("runtime/node"),
        cli: root.join("cli/lark-cli"),
        #[cfg(test)]
        worker: root.join("worker/src/client/worker.mjs"),
    })
}

fn shutdown_unconfirmed(signal_failed: bool) -> NativeError {
    NativeError::new(
        "process",
        if signal_failed {
            "随包运行组件的停止信号或进程回收尚未确认，请稍后再次退出。"
        } else {
            "随包运行组件及其子进程的回收尚未确认，请稍后再次退出。"
        },
    )
}
/// Keep the leader's unreaped PID through the last group signal. After any
/// reap attempt, an old PID/PGID may be reused: retries can only observe it.
struct WorkerChild {
    child: Child,
    group_signalled: bool,
    reaped: bool,
    signal_failed: bool,
    #[cfg(test)]
    fail_confirmation_once: bool,
    #[cfg(test)]
    signal_attempts: Arc<AtomicUsize>,
}
impl WorkerChild {
    fn new(child: Child) -> Self {
        Self {
            child,
            group_signalled: false,
            reaped: false,
            signal_failed: false,
            #[cfg(test)]
            fail_confirmation_once: false,
            #[cfg(test)]
            signal_attempts: Arc::new(AtomicUsize::new(0)),
        }
    }
    #[cfg(unix)]
    fn signal_group(&mut self, signal: libc::c_int) {
        #[cfg(test)]
        self.signal_attempts.fetch_add(1, Ordering::SeqCst);
        if unsafe { libc::kill(-(self.child.id() as i32), signal) } == -1 {
            // A signal error alone proves neither a live nor an absent group.
            // Keep the diagnostic; only the independent observations below can
            // establish actual convergence despite an earlier syscall failure.
            self.signal_failed = true;
        }
    }
    #[cfg(unix)]
    fn group_absent(&self) -> NativeResult<bool> {
        match unsafe { libc::kill(-(self.child.id() as i32), 0) } {
            0 => Ok(false),
            _ if std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH) => Ok(true),
            _ => Err(shutdown_unconfirmed(true)),
        }
    }
    #[cfg(windows)]
    fn group_absent(&self) -> NativeResult<bool> {
        self.child.empty().map_err(|_| shutdown_unconfirmed(true))
    }
    fn stop(&mut self) -> NativeResult<()> {
        if !self.group_signalled {
            let grace = Duration::from_millis(1200);
            #[cfg(unix)]
            {
                self.signal_group(libc::SIGTERM);
                // Keep the leader's PID until the last group signal,
                // including when a resistant child outlives the leader.
                thread::sleep(grace);
                self.signal_group(libc::SIGKILL);
            }
            // On Windows the private input pipe has been closed. Let the
            // worker release its database and owner records on EOF. Only a
            // job that does not finish within the grace period needs a kill.
            #[cfg(windows)]
            if !matches!(self.child.wait_timeout(grace), Ok(Some(_))) && self.child.kill().is_err()
            {
                self.signal_failed = true;
            }
            self.group_signalled = true;
        }
        // No signal is ever sent below this point, even after a failed wait.
        let until = Instant::now() + Duration::from_millis(750);
        loop {
            if !self.reaped {
                match self.child.try_wait() {
                    Ok(Some(_)) => self.reaped = true,
                    Ok(None) => {}
                    Err(_) => return Err(shutdown_unconfirmed(self.signal_failed)),
                }
            }
            let absent = if self.reaped {
                match self.group_absent() {
                    Ok(absent) => absent,
                    Err(_) => {
                        // Darwin may briefly report EPERM for a zombie-only
                        // group. Keep observing, but only ESRCH can confirm it.
                        self.signal_failed = true;
                        false
                    }
                }
            } else {
                false
            };
            if absent {
                // Inject only after the real synthetic group has disappeared;
                // the fault test cannot leave an owned fixture process alive.
                #[cfg(test)]
                if std::mem::take(&mut self.fail_confirmation_once) {
                    return Err(shutdown_unconfirmed(false));
                }
                return Ok(());
            }
            if Instant::now() >= until {
                return Err(shutdown_unconfirmed(self.signal_failed));
            }
            thread::sleep(Duration::from_millis(5));
        }
    }
}

// Bind a GUI click to a finite ordered list. One task and one inference
// per receipt, with no way to reconstruct the exception from SQLite.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PlannedBatch {
    chat_id: String,
    grant_id: String,
    count: usize,
    binding: String,
    samples_sha256: String,
    #[serde(default)]
    image_plan_hash: Option<String>,
    confirmation: bool,
    #[serde(skip)]
    chat_revision: u64,
}
struct ManualSummary {
    request_id: String,
    revision: u64,
    session: String,
    alias: String,
    model: String,
    generation: Value,
    selection: Option<Value>,
    current: PlannedBatch,
    pending: VecDeque<PlannedBatch>,
    expires: Instant,
    batch: Value,
    claimed: Option<(String, String)>,
    delivered: bool,
}
fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
fn manual_task(t: &Value) -> bool {
    t["learning"]["manual"] == true
        || t["businessKey"]
            .as_str()
            .is_some_and(|key| key.starts_with("learning:manual:"))
}
fn explicit_grant(s: &Value, grant: &Value, chat: &str, now: u64) -> bool {
    grant.is_string()
        && s["readGrants"].as_array().is_some_and(|gs| {
            gs.iter().any(|g| {
                g["grantId"] == *grant
                    && g["decision"] == "allowed"
                    && (g["expiresAtMs"].as_u64().is_some_and(|end| end > now)
                        || g["scope"] == "global"
                            && g["automatic"] == true
                            && g.get("expiresAtMs") == Some(&Value::Null)
                            && g.get("maxWindowsPerChat") == Some(&Value::Null))
                    && g["chatIds"]
                        .as_array()
                        .is_some_and(|ids| ids.iter().any(|id| id == chat))
            })
        })
}
impl ManualSummary {
    fn request(r: &ProductRequest, s: &Value) -> Option<Self> {
        let learning = &s["agent"]["learning"];
        if r.method != "agent.learnNow"
            || crate::protocol::validate_request(r).is_err()
            || learning["running"] != false
        {
            return None;
        }
        let selection = r.params.get("selection");
        // A conversation click never inherits the automatic learning queue.
        // Its receipt covers one chat, ordered identifiers and payload hashes.
        let selected;
        let plan = if let Some(v) = selection {
            selected = vec![
                json!({"chatId":v["chatId"],"grantId":v["grantId"],"count":v["samples"].as_array()?.len(),
                "samplesSha256":vesivo_core::digest(&v["samples"]),"binding":vesivo_core::digest(v),"confirmation":true}),
            ];
            &selected
        } else {
            learning["manualPlan"].as_array()?
        };
        let mut pending = VecDeque::new();
        let mut total = 0usize;
        let mut needs_confirmation = false;
        for entry in plan {
            let mut item: PlannedBatch = serde_json::from_value(entry.clone()).ok()?;
            if !(1..=vesivo_core::LEARNING_BATCH_LIMIT).contains(&item.count)
                || !valid_hex(&item.binding, 64)
                || !valid_hex(&item.samples_sha256, 64)
                || item
                    .image_plan_hash
                    .as_ref()
                    .is_some_and(|hash| !valid_hex(hash, 64) || learning["includeImages"] != true)
                || !explicit_grant(s, &entry["grantId"], &item.chat_id, now_ms())
            {
                return None;
            }
            let chat = s["chats"]
                .as_array()?
                .iter()
                .find(|c| c["chatId"] == item.chat_id)?;
            item.chat_revision = chat["permissionRevision"].as_u64()?;
            needs_confirmation |= item.confirmation;
            total = total.checked_add(item.count)?;
            pending.push_back(item);
        }
        let revision = s["revision"].as_u64()?;
        if selection.is_none() {
            let binding = vesivo_core::learning_plan_binding(plan)?;
            let confirmation = needs_confirmation.then(|| json!(binding));
            let since = learning["manualSinceRevision"].as_u64().unwrap_or(revision);
            if !(since..=revision).contains(&r.expected_revision?)
                || !learning["generation"].is_string()
                || learning["manualCount"].as_u64()? != total as u64
                || learning.get("confirmation") != confirmation.as_ref()
                || learning.get("confirmation") != r.params.get("confirmation")
            {
                return None;
            }
        } else if r.expected_revision? > revision {
            return None;
        }
        let ticket = Self {
            request_id: r.request_id.clone(),
            revision,
            session: s["connection"]["sessionId"].as_str()?.to_owned(),
            alias: s["connection"]["accountAlias"].as_str()?.to_owned(),
            model: r.params["modelFingerprint"].as_str()?.to_owned(),
            generation: learning["generation"].clone(),
            selection: selection.cloned(),
            current: pending.pop_front()?,
            pending,
            delivered: false,
            expires: Instant::now().checked_add(Duration::from_secs(125 * plan.len() as u64))?,
            batch: Value::Null,
            claimed: None,
        };
        ticket.scope(s).then_some(ticket)
    }
    fn scope(&self, s: &Value) -> bool {
        let learning = &s["agent"]["learning"];
        let now = now_ms();
        if Instant::now() >= self.expires
            || !independent_profile(s)
            || !verified_protection(s)
            || s["connection"]["identityState"] != "verified"
            || s["connection"]["accountAlias"] != self.alias
            || s["connection"]["sessionId"] != self.session
            || s["runtime"]["paused"] != false
            || s["runtime"]["sleeping"] != false
            || self.selection.is_none()
                && (learning["enabled"] != true || learning["modelFingerprint"] != self.model)
            || learning["generation"] != self.generation
            || self.current.image_plan_hash.is_some() && learning["includeImages"] != true
            || s["agent"]["modelFingerprint"] != self.model
            || !s["chats"].as_array().is_some_and(|cs| {
                cs.iter().any(|c| {
                    c["chatId"] == self.current.chat_id
                        && c["permissionRevision"] == self.current.chat_revision
                        && c["selected"] == true
                        && c["selectable"] == true
                        && c["paused"] == false
                        && c["decision"] == "allowed"
                        && c["readMode"] != "off"
                        && (c.get("expiresAtMs") == Some(&Value::Null)
                            || c["expiresAtMs"].as_u64().is_some_and(|end| end > now))
                })
            })
        {
            return false;
        }
        if self.batch.is_null() {
            return true;
        }
        let grant = &self.batch["grantId"];
        if learning["running"] != true || !explicit_grant(s, grant, &self.current.chat_id, now) {
            return false;
        }
        let Some(policies) = s["agent"]["policies"].as_array() else {
            return false;
        };
        match policies
            .iter()
            .find(|p| p["chatId"] == self.current.chat_id)
        {
            None => self.current.confirmation,
            Some(p)
                if self.selection.is_some() && vesivo_core::retired_summary_policy(p, grant) =>
            {
                self.current.confirmation && p["accountKey"] == self.batch["accountKey"]
            }
            Some(p) => {
                p["accountKey"] == self.batch["accountKey"]
                    && p["source"] == "owner_gui"
                    && p["chatRevision"] == self.current.chat_revision
                    && p["readGrantId"] == *grant
                    && p["enabled"] == true
                    && p["readBlocked"] != true
                    && p["revoked"] != true
                    && p["modelConsent"] == true
                    && (self.current.confirmation && p["inherited"] == true
                        || p["modelFingerprint"] == self.model
                            && (p["expiresAtMs"].as_u64().is_some_and(|end| end > now)
                                || continuous_draft_policy(s, p, &self.current.chat_id)))
            }
        }
    }
    fn accept(&mut self, v: &Value) -> bool {
        let s = &v["data"];
        if v["requestId"] != self.request_id
            || v["ok"] != true
            || v["duplicate"] == true
            || !self.batch.is_null()
            || !v["revision"]
                .as_u64()
                .is_some_and(|rev| rev > self.revision)
            || v["revision"] != s["revision"]
            || s["schemaVersion"] != 2
            || s["phase"] != 3
        {
            return false;
        }
        self.accept_batch(s)
    }
    fn accept_batch(&mut self, s: &Value) -> bool {
        let batch = &s["agent"]["learning"]["manualRequest"];
        if batch["chatId"] != self.current.chat_id
            || batch["grantId"] != self.current.grant_id
            || batch["binding"] != self.current.binding
            || batch["samplesSha256"] != self.current.samples_sha256
            || !batch["key"].as_str().is_some_and(|k| {
                k.strip_prefix("learning:manual:")
                    .is_some_and(|id| uuid::Uuid::parse_str(id).is_ok())
            })
            || !batch["accountKey"]
                .as_str()
                .is_some_and(|k| valid_hex(k, 64) && self.alias == format!("account-{}", &k[..12]))
        {
            return false;
        }
        self.batch = batch.clone();
        self.scope(s)
    }
    fn task_matches(&self, t: &Value) -> bool {
        let info = &t["learning"];
        t["businessKey"] == self.batch["key"]
            && t["status"] == "running"
            && t["accountKey"] == self.batch["accountKey"]
            && t["chatId"] == self.current.chat_id
            && t["bodyDeleted"] != true
            && info["manual"] == true
            && info.get("selection") == self.selection.as_ref()
            && info["imagePlanHash"].as_str() == self.current.image_plan_hash.as_deref()
            && info["generation"] == self.generation
            && info["modelFingerprint"] == self.model
            && info["grantId"] == self.batch["grantId"]
            && info["samples"]
                .as_array()
                .is_some_and(|a| a.len() == self.current.count)
            && vesivo_core::digest(&info["samples"]) == self.batch["samplesSha256"]
    }
    fn can_run(&self, s: &Value, r: &ModelRequest) -> bool {
        !self.delivered
            && self.scope(s)
            && !self.batch.is_null()
            && r.task_id == r.policy_id
            && r.policy_version == 1
            && r.account_key == self.batch["accountKey"]
            && r.chat_id == self.current.chat_id
            && r.model_fingerprint == self.model
            && s["agent"]["tasks"].as_array().is_some_and(|tasks| {
                tasks.iter().any(|t| {
                    t["taskId"] == r.task_id
                        && self.task_matches(t)
                        && learning_images_match(s, t, r)
                        && t["steps"]
                            .as_array()
                            .and_then(|steps| steps.last())
                            .is_some_and(|step| {
                                step["name"] == "model"
                                    && step["status"] == "running"
                                    && step["stepId"] == r.call_id
                            })
                })
            })
    }
    fn claim(&mut self, s: &Value, r: &ModelRequest) -> bool {
        static TOOL: std::sync::LazyLock<Value> = std::sync::LazyLock::new(|| {
            serde_json::from_str::<Vec<Value>>(include_str!(
                "../../crates/vesivo-core/src/agent/tools.json"
            ))
            .expect("embedded tools")
            .into_iter()
            .find(|t| t["name"] == "memory_search")
            .expect("learning tool")
        });
        if self.claimed.is_some()
            || !self.can_run(s, r)
            || r.validate().is_err()
            || r.tools.len() != 1
            || json!(r.tools[0]) != *TOOL
            || r.messages.len() != 2
            || r.messages[0].role != "system"
            || r.messages[1].role != "user"
            || r.messages[0].content.as_deref()
                != Some(if self.selection.is_some() {
                    vesivo_core::SUMMARY_PROMPT
                } else {
                    vesivo_core::LEARNING_PROMPT
                })
            || !r.messages[1]
                .content
                .as_deref()
                .and_then(|data| serde_json::from_str::<Value>(data).ok())
                .is_some_and(|data| {
                    if let Some(selection) = &self.selection {
                        // The model sees the original string. A duplicate JSON key can
                        // hide unselected text when parsed, so require the core's wire form.
                        return vesivo_core::matches_summary_prompt(selection, &data)
                            && r.messages[1].content.as_deref() == Some(data.to_string().as_str());
                    }
                    let rows = if data.is_array() {
                        &data
                    } else {
                        let Some(memories) = s["agent"]["memories"].as_array() else {
                            return false;
                        };
                        let hints = vesivo_core::learning_hints(
                            memories,
                            &self.current.chat_id,
                            now_ms() as i64,
                        );
                        if !data.as_object().is_some_and(|fields| fields.len() == 2)
                            || hints.is_empty()
                            || data["existing"] != json!(hints)
                        {
                            return false;
                        }
                        &data["samples"]
                    };
                    rows.as_array().is_some_and(|rows| {
                        rows.len() == self.current.count && rows.iter().all(Value::is_object)
                    })
                })
        {
            return false;
        }
        self.claimed = Some((r.call_id.clone(), vesivo_core::digest(&json!(r))));
        true
    }
}

pub struct Worker {
    child: Mutex<Option<WorkerChild>>,
    stdin: Mutex<Option<ChildStdin>>,
    pending: Mutex<HashMap<String, mpsc::Sender<Value>>>,
    pub revision: AtomicU64,
    stopped: AtomicBool,
    credential_context: Mutex<(Option<String>, bool, u64)>,
    auth_navigation: crate::auth_navigation::AuthNavigation,
    model_context: Mutex<Value>,
    manual_summary: Arc<Mutex<Option<ManualSummary>>>,
    organization: Mutex<organization::Gate>,
    model_metadata: Mutex<Value>,
    model_jobs: AtomicUsize,
    model: Arc<ModelStore>,
}
impl Worker {
    pub fn start(
        assets: Assets,
        helper: PathBuf,
        data_dir: &Path,
        credential_store: Arc<ModelStore>,
        on_snapshot: Arc<dyn Fn(Value) + Send + Sync>,
    ) -> NativeResult<Arc<Self>> {
        let external =
            crate::external_runtime::ExternalRuntime::rust(data_dir, &helper, &assets.cli)?;
        let mut cmd = external.command(&helper)?;
        #[cfg(unix)]
        cmd.env_clear();
        cmd.current_dir(&external.paths.cwd)
            .envs(&external.environment);
        Self::spawn(cmd, credential_store, on_snapshot)
    }
    // Only the original supervisor regression fixtures can use the historical
    // interpreter. They exercise cancellation and process-group failure modes.
    #[cfg(all(test, unix))]
    fn start_legacy_fixture(
        assets: Assets,
        data_dir: &Path,
        credential_store: Arc<ModelStore>,
        on_snapshot: Arc<dyn Fn(Value) + Send + Sync>,
    ) -> NativeResult<Arc<Self>> {
        let external = crate::external_runtime::ExternalRuntime::prepare(
            data_dir,
            &assets.node,
            &assets.cli,
            &assets.worker,
        )?;
        let mut cmd = external.command(&assets.node)?;
        cmd.args(["--no-warnings"])
            .arg(&assets.worker)
            .current_dir(&external.paths.cwd)
            .env_clear();
        cmd.envs(&external.environment);
        Self::spawn(cmd, credential_store, on_snapshot)
    }
    fn spawn(
        mut cmd: std::process::Command,
        credential_store: Arc<ModelStore>,
        on_snapshot: Arc<dyn Fn(Value) + Send + Sync>,
    ) -> NativeResult<Arc<Self>> {
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(unix)]
        unsafe {
            cmd.pre_exec(|| {
                if libc::setpgid(0, 0) == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        #[cfg(unix)]
        let child = cmd.spawn();
        #[cfg(windows)]
        let child = Child::spawn(&cmd, 1);
        let mut child = child.map_err(|_| NativeError::new("process", "无法启动随包运行组件。"))?;
        let input = child
            .stdin
            .take()
            .ok_or_else(|| NativeError::new("process", "运行组件通道不可用。"))?;
        let output = child
            .stdout
            .take()
            .ok_or_else(|| NativeError::new("process", "运行组件通道不可用。"))?;
        let errors = child.stderr.take();
        let worker = Arc::new(Self {
            child: Mutex::new(Some(WorkerChild::new(child))),
            stdin: Mutex::new(Some(input)),
            pending: Mutex::new(HashMap::new()),
            revision: AtomicU64::new(0),
            stopped: AtomicBool::new(false),
            credential_context: Mutex::new((None, false, 0)),
            auth_navigation: Default::default(),
            model_context: Mutex::new(Value::Null),
            manual_summary: Default::default(),
            organization: Default::default(),
            model_metadata: Mutex::new(Value::Null),
            model_jobs: AtomicUsize::new(0),
            model: credential_store.clone(),
        });
        let (credentials_tx, credentials_rx) = mpsc::sync_channel::<Value>(8);
        let credential_worker = Arc::downgrade(&worker);
        thread::spawn(move || {
            while let Ok(value) = credentials_rx.recv() {
                let Some(worker) = credential_worker.upgrade() else {
                    break;
                };
                let id = value["requestId"].as_str().unwrap_or("invalid").to_owned();
                let request = serde_json::from_value::<CredentialRequest>(value);
                let result = match request {
                    Ok(p) => {
                        let attempt = p.attempt_id.clone();
                        credential_store.credential(p, || {
                            let c = worker
                                .credential_context
                                .lock()
                                .unwrap_or_else(|e| e.into_inner());
                            c.1 && c.0.as_deref() == Some(attempt.as_str())
                                && !worker.stopped.load(Ordering::SeqCst)
                        })
                    }
                    Err(_) => Err(NativeError::new("validation", "内部凭据请求格式无效。")),
                };
                let response = match result {
                    Ok(Some(v)) => {
                        json!({"nativeCredentialReply":{"requestId":id,"ok":true,"value":v}})
                    }
                    Ok(None) => json!({"nativeCredentialReply":{"requestId":id,"ok":true}}),
                    Err(e) => {
                        json!({"nativeCredentialReply":{"requestId":id,"ok":false,"error":{"kind":e.kind,"message":e.message}}})
                    }
                };
                let mut bytes =
                    zeroize::Zeroizing::new(serde_json::to_vec(&response).unwrap_or_default());
                bytes.push(b'\n');
                if let Some(stdin) = worker
                    .stdin
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .as_mut()
                {
                    let _ = stdin.write_all(&bytes);
                }
            }
        });
        if let Some(mut errors) = errors {
            thread::spawn(move || {
                let mut chunk = [0u8; 8192];
                while let Ok(n) = errors.read(&mut chunk) {
                    if n == 0 {
                        break;
                    }
                }
            });
        }
        let weak = Arc::downgrade(&worker);
        thread::spawn(move || {
            let mut reader = BufReader::new(output);
            loop {
                let mut line = zeroize::Zeroizing::new(Vec::new());
                let read = reader
                    .by_ref()
                    .take((MAX_LINE + 1) as u64)
                    .read_until(b'\n', &mut line);
                if !matches!(read,Ok(n)if n>0) || line.len() > MAX_LINE {
                    break;
                }
                let Ok(value) = serde_json::from_slice::<Value>(&line) else {
                    break;
                };
                let Some(worker) = weak.upgrade() else {
                    break;
                };
                if value.get("event").and_then(Value::as_str) == Some("state") {
                    worker.accept_snapshot_or_reply(value, on_snapshot.as_ref());
                } else if value.get("event").and_then(Value::as_str) == Some("model") {
                    worker.begin_model(value);
                } else if value.get("event").and_then(Value::as_str) == Some("model_cancel") {
                    if let Some(id) = value["callId"].as_str() {
                        worker.end_manual_summary(Some(id));
                        worker.organization().finish(id, false);
                        worker.model.cancel_call(id);
                        if let Some(diagnostic) = worker.model.api_local_diagnostic(id) {
                            worker.model_diagnostic_reply(id, diagnostic);
                        }
                    }
                } else if value.get("event").and_then(Value::as_str) == Some("credential") {
                    if credentials_tx.try_send(value).is_err() {
                        break;
                    }
                } else if value["requestId"].as_str().is_some() {
                    worker.accept_snapshot_or_reply(value, on_snapshot.as_ref());
                }
            }
            if let Some(worker) = weak.upgrade() {
                worker.reader_closed();
            }
        });
        Ok(worker)
    }
    /// Shared by the actual JSONL reader and synthetic frame tests. Context
    /// ingestion must remain before callback / pending-reply delivery.
    fn accept_snapshot_or_reply(&self, mut value: Value, on_snapshot: &dyn Fn(Value)) {
        // Keep the preview revision and one-use receipt private to the supervisor.
        fn public_snapshot(snapshot: &mut Value) {
            if let Some(agent) = snapshot.get_mut("agent").and_then(Value::as_object_mut) {
                agent.remove("organizationRequest");
            }
            if let Some(tasks) = snapshot
                .pointer_mut("/agent/tasks")
                .and_then(Value::as_array_mut)
            {
                // The running classifier is an authorization receipt for the
                // supervisor, never a task or conversation for the renderer.
                tasks.retain(|t| t["extraction"].is_null() && t["delegationAnalysis"].is_null());
                for task in tasks.iter_mut().filter_map(Value::as_object_mut) {
                    task.remove("imageRequest");
                }
            }
            if let Some(fields) = snapshot
                .pointer_mut("/agent/learning")
                .and_then(Value::as_object_mut)
            {
                fields.remove("manualRequest");
                fields.remove("manualPlan");
                fields.remove("manualSinceRevision");
                fields.remove("organizationModel");
            }
        }
        if value.get("event").and_then(Value::as_str) == Some("state") {
            if let Some(snapshot) = value.get("snapshot") {
                self.update_credential_context(snapshot);
                if let Some(revision) = snapshot["revision"].as_u64() {
                    self.revision.fetch_max(revision, Ordering::SeqCst);
                }
                let mut outward = snapshot.clone();
                public_snapshot(&mut outward);
                on_snapshot(outward);
            }
        } else if let Some(id) = value["requestId"].as_str() {
            if let Some(data) = value.get("data") {
                self.update_credential_context(data);
                if let Some(snapshot) = data.get("snapshot") {
                    self.update_credential_context(snapshot);
                }
            }
            if let Some(revision) = value["revision"].as_u64() {
                self.revision.fetch_max(revision, Ordering::SeqCst);
            }
            self.acknowledge_summary(id, &value);
            self.organization().acknowledge(id, &value);
            if let Some(tx) = self
                .pending
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(id)
            {
                if let Some(data) = value.get_mut("data") {
                    public_snapshot(data);
                    if let Some(snapshot) = data.get_mut("snapshot") {
                        public_snapshot(snapshot)
                    }
                }
                let _ = tx.send(value);
            }
        }
    }
    fn reader_closed(&self) {
        self.end_manual_summary(None);
        *self.organization() = organization::Gate::default();
        self.stopped.store(true, Ordering::SeqCst);
        self.model.cancel_all();
        self.pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }
    fn request_manual_summary(&self, request: &ProductRequest) -> NativeResult<()> {
        if request.method != "agent.learnNow" {
            return Ok(());
        }
        let context = self.model_context.lock().unwrap_or_else(|e| e.into_inner());
        let mut slot = self
            .manual_summary
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if slot.as_ref().is_some_and(|m| Instant::now() < m.expires) {
            return Err(NativeError::new("conflict", "正在总结。"));
        }
        let Some(ticket) = ManualSummary::request(request, &context) else {
            return Err(NativeError::new("conflict", "请重新核对本次学习范围。"));
        };
        let until = ticket.expires;
        *slot = Some(ticket);
        let pending = Arc::downgrade(&self.manual_summary);
        let model = Arc::downgrade(&self.model);
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep_until(until.into()).await;
            let expired = pending.upgrade().and_then(|slot| {
                let mut slot = slot.lock().unwrap_or_else(|e| e.into_inner());
                slot.take_if(|m| m.expires == until)
            });
            if let Some((id, _)) = expired.and_then(|m| m.claimed)
                && let Some(model) = model.upgrade()
            {
                model.cancel_call(&id);
            }
        });
        Ok(())
    }
    fn end_manual_summary(&self, id: Option<&str>) {
        let mut slot = self
            .manual_summary
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if id.is_none_or(|id| {
            slot.as_ref().is_some_and(|m| {
                m.request_id == id || m.claimed.as_ref().is_some_and(|(call, _)| call == id)
            })
        }) {
            *slot = None
        }
    }
    fn finish_manual_call(&self, id: &str, success: bool) {
        let mut slot = self
            .manual_summary
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if let Some(m) = slot.as_mut()
            && m.claimed.as_ref().is_some_and(|(call, _)| call == id)
        {
            if success && !m.pending.is_empty() {
                // Wait for the core to persist this batch before permitting the
                // next one. A malformed response ends the run without advancing.
                m.claimed = None;
                m.delivered = true;
            } else {
                *slot = None;
            }
        }
    }
    fn acknowledge_summary(&self, id: &str, value: &Value) {
        let mut slot = self
            .manual_summary
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if let Some(ticket) = slot.as_mut()
            && ticket.request_id == id
            && !ticket.accept(value)
        {
            *slot = None
        }
    }
    fn maintain_summary(&self, snapshot: &Value) -> bool {
        let mut slot = self
            .manual_summary
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let Some(m) = slot.as_mut() else { return false };
        if m.delivered && snapshot["agent"]["learning"]["manualRequest"] != m.batch {
            let Some(next) = m.pending.pop_front() else {
                *slot = None;
                return false;
            };
            m.current = next;
            if !m.accept_batch(snapshot) {
                *slot = None;
                return false;
            }
            m.delivered = false;
        }
        let active = m.claimed.is_some();
        let waiting = !active && snapshot["agent"]["learning"]["manualRequest"] == m.batch;
        let current = m.batch.is_null()
            || waiting
            || snapshot["agent"]["tasks"]
                .as_array()
                .is_some_and(|tasks| tasks.iter().any(|t| m.task_matches(t)));
        if !m.scope(snapshot) || !current {
            if let Some((id, _)) = &m.claimed {
                self.model.cancel_call(id);
            }
            *slot = None;
            return false;
        }
        active
    }
    fn route_manual(s: &Value, r: &ModelRequest) -> bool {
        r.task_id == r.policy_id
            || s["agent"]["tasks"].as_array().is_some_and(|tasks| {
                tasks
                    .iter()
                    .any(|t| t["taskId"] == r.task_id && manual_task(t))
            })
    }
    fn claim_summary_if_manual(&self, r: &ModelRequest) -> bool {
        let snapshot = self.model_context.lock().unwrap_or_else(|e| e.into_inner());
        !Self::route_manual(&snapshot, r)
            || self
                .manual_summary
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_mut()
                .is_some_and(|ticket| ticket.claim(&snapshot, r))
    }

    fn organization(&self) -> std::sync::MutexGuard<'_, organization::Gate> {
        self.organization.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn request_model_job(&self, request: &ProductRequest) -> NativeResult<()> {
        if request.method == "memory.organize" {
            let context = self.model_context.lock().unwrap_or_else(|e| e.into_inner());
            self.organization().request(request, &context)
        } else {
            self.request_manual_summary(request)
        }
    }
    fn claim_model_request(&self, r: &ModelRequest) -> bool {
        if r.is_organization_route() {
            let context = self.model_context.lock().unwrap_or_else(|e| e.into_inner());
            self.organization().claim(&context, r)
        } else {
            self.claim_summary_if_manual(r)
        }
    }
    fn update_credential_context(&self, snapshot: &Value) {
        if snapshot["schemaVersion"] == 1 && snapshot["phase"] == 2
            || snapshot["schemaVersion"] == 2 && snapshot["phase"] == 3
        {
            let attempt = snapshot["connection"]["attemptId"]
                .as_str()
                .map(str::to_owned);
            let accepted = independent_profile(snapshot);
            let revision = snapshot["revision"].as_u64().unwrap_or(0);
            let mut context = self
                .credential_context
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if revision >= context.2 {
                self.auth_navigation
                    .observe_context(attempt.as_deref(), accepted);
                *context = (attempt, accepted, revision);
            }
        }
        if snapshot["schemaVersion"] == 2 && snapshot["phase"] == 3 {
            let mut context = self.model_context.lock().unwrap_or_else(|e| e.into_inner());
            if snapshot["revision"].as_u64().unwrap_or(0)
                >= context["revision"].as_u64().unwrap_or(0)
            {
                *context = snapshot.clone();
                let manual = self.maintain_summary(snapshot);
                let organizing = self.organization().maintain(snapshot, &self.model);
                if snapshot["runtime"]["paused"] != false
                    || snapshot["runtime"]["sleeping"] != false
                    || snapshot["agent"]["enabled"] != true && !manual && !organizing
                    || snapshot["connection"]["identityState"] != "verified"
                    || !independent_profile(snapshot)
                    || !verified_protection(snapshot)
                {
                    if snapshot["runtime"]["sleeping"] != false {
                        // Sleep (including unknown/missing sleep state) still
                        // closes every purpose, not merely agent inference.
                        self.model.cancel_all();
                    } else {
                        self.model.cancel_production();
                    }
                }
            }
        }
    }
    pub(crate) fn current_feishu_page(&self) -> Option<crate::lifecycle::FeishuPage> {
        let snapshot = self.model_context.lock().unwrap_or_else(|e| e.into_inner());
        if !independent_profile(&snapshot) {
            return None;
        }
        crate::lifecycle::FeishuPage::from_snapshot(&snapshot)
    }
    pub(crate) fn auth_navigation_window(
        &self,
        existing: bool,
    ) -> NativeResult<crate::auth_navigation::WindowGeneration> {
        if self.stopped.load(Ordering::SeqCst) {
            return Err(NativeError::new(
                "process",
                "本机运行组件已停止，独立授权未继续。",
            ));
        }
        let context = self
            .credential_context
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        self.auth_navigation
            .window(context.0.as_deref(), context.1, existing)
    }
    pub(crate) fn auth_navigation_current(
        &self,
        window: &crate::auth_navigation::WindowGeneration,
    ) -> bool {
        if self.stopped.load(Ordering::SeqCst) {
            return false;
        }
        let context = self
            .credential_context
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        self.auth_navigation
            .is_current(window, context.0.as_deref(), context.1)
    }
    pub(crate) fn close_auth_navigation(
        &self,
        window: Option<&crate::auth_navigation::WindowGeneration>,
    ) {
        self.auth_navigation.close(window);
    }
    // Derive the route from the same native task snapshot as authorization.
    // Model requests and tool arguments cannot supply a model or a provider.
    fn model_purpose(&self, r: &ModelRequest) -> Option<crate::protocol::ModelPurpose> {
        let snapshot = self.model_context.lock().unwrap_or_else(|e| e.into_inner());
        if r.is_organization_route() {
            return self
                .organization()
                .allowed(&snapshot, r)
                .then_some(crate::protocol::ModelPurpose::Learning);
        }
        snapshot["agent"]["tasks"]
            .as_array()?
            .iter()
            .find(|t| {
                t["taskId"] == r.task_id
                    && t["accountKey"] == r.account_key
                    && t["chatId"] == r.chat_id
                    && t["status"] == "running"
            })
            .map(task_purpose)
    }
    fn model_allowed(&self, r: &ModelRequest) -> bool {
        if self.stopped.load(Ordering::SeqCst) {
            return false;
        }
        let s = self.model_context.lock().unwrap_or_else(|e| e.into_inner());
        if r.is_organization_route() {
            return self.organization().allowed(&s, r);
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        if Self::route_manual(&s, r) {
            return self
                .manual_summary
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_ref()
                .is_some_and(|ticket| {
                    ticket.can_run(&s, r)
                        && ticket.claimed.as_ref().is_some_and(|(id, hash)| {
                            id == &r.call_id && *hash == vesivo_core::digest(&json!(r))
                        })
                });
        }
        let Some(task) = vesivo_core::items(&s["agent"]["tasks"]).iter().find(|t| {
            t["taskId"] == r.task_id
                && t["accountKey"] == r.account_key
                && t["chatId"] == r.chat_id
                && t["status"] == "running"
        }) else {
            return false;
        };
        let learning = s["agent"]["learning"]["enabled"] == true
            && s["agent"]["learning"]["modelFingerprint"] == r.model_fingerprint
            && r.tools.len() == 1
            && r.tools[0].name == "memory_search"
            && task["learning"]["generation"] == s["agent"]["learning"]["generation"]
            && task["learning"]["generation"].is_string()
            && task["learning"]["modelFingerprint"] == r.model_fingerprint;
        let extraction = task["businessKey"]
            .as_str()
            .is_some_and(|k| k.starts_with("extract:"));
        if extraction != r.is_task_extraction()
            || extraction != task["extraction"].is_object()
            || extraction && !current_extraction(&s, task, r, now)
        {
            return false;
        }
        let delegation = task["businessKey"]
            .as_str()
            .is_some_and(|k| k.starts_with("delegate-analysis:"));
        if delegation != r.is_delegation_analysis()
            || delegation != task["delegationAnalysis"].is_object()
            || delegation && !current_delegation(&s, task, r, now)
            || task["delegation"].is_object()
        {
            return false;
        }
        let non_reply = delegation || extraction || non_reply_task(task, r);
        let cloud = !vesivo_core::items(&task["cloudSources"]).is_empty();
        if cloud
            && (s["agent"]["replySettings"]["cloudDocuments"] != true
                || !task["cloudGeneration"].is_string()
                || task["bodyDeleted"] == true
                || !task["learning"].is_null()
                || !task["review"].is_null()
                || !vesivo_core::items(&task["cloudSources"])
                    .iter()
                    .all(|mid| vesivo_core::items(&task["contextMessageIds"]).contains(mid)))
        {
            return false;
        }
        let uses_images =
            cloud || !r.images.is_empty() || !vesivo_core::items(&task["imageSources"]).is_empty();
        let Some(p) = vesivo_core::items(&s["agent"]["policies"])
            .iter()
            .find(|p| {
                p["policyId"] == r.policy_id
                    && p["version"] == r.policy_version
                    && p["accountKey"] == r.account_key
                    && p["chatId"] == r.chat_id
            })
        else {
            return false;
        };
        // Speaking in the unthreaded chat pauses only that stream. An
        // explicit chat handoff has no autoUntil and still covers all topics.
        let separate_topic = p["takenOver"] == true
            && p["autoUntil"].as_u64().is_some_and(|until| until > 0)
            && vesivo_core::valid_thread_id(&task["threadId"]);
        independent_profile(&s)
            && verified_protection(&s)
            && s["runtime"]["paused"] == false
            && s["runtime"]["sleeping"] == false
            && s["connection"]["identityState"] == "verified"
            && s["agent"]["enabled"] == true
            && s["agent"]["modelFingerprint"].as_str() == Some(r.model_fingerprint.as_str())
            && p["enabled"] == true
            && p["revoked"] == false
            && p["readBlocked"] != true
            && (p["takenOver"] == false
                || separate_topic
                || p["takenOver"] == true
                    && (learning
                        || non_reply && explicit_grant(&s, &p["readGrantId"], &r.chat_id, now)))
            && p["modelConsent"] == true
            && (!uses_images
                || explicit_grant(&s, &p["readGrantId"], &r.chat_id, now)
                    && vesivo_core::items(&s["readGrants"])
                        .iter()
                        .any(|g| g["grantId"] == p["readGrantId"] && g["collectionPaused"] != true))
            && p["modelFingerprint"] == r.model_fingerprint
            && (p["expiresAtMs"].as_u64().is_some_and(|x| x > now)
                || continuous_draft_policy(&s, p, &r.chat_id))
            && (task["learning"].is_null()
                || learning
                    && (task["learning"].get("manual").is_none()
                        || task["learning"]["manual"] == false
                            && s["agent"]["learning"]["scheduled"] == true
                            && p["readGrantId"] == task["learning"]["grantId"]
                            && explicit_grant(&s, &task["learning"]["grantId"], &r.chat_id, now)))
            && if task["learning"].is_object() {
                learning_images_match(&s, task, r)
            } else {
                image_context_matches(task, r)
            }
            && current_focus_task(&s, task, r, now)
            && s["chats"].as_array().is_some_and(|c| {
                c.iter().any(|c| {
                    c["chatId"] == r.chat_id
                        && c["selected"] == true
                        && c["paused"] == false
                        && (c["takenOver"] != true
                            || learning
                            || non_reply
                            || separate_topic && c["chatType"] == "group")
                        && c["selectable"] == true
                        && c["decision"] == "allowed"
                        && (c["expiresAtMs"].is_null()
                            || c["expiresAtMs"].as_u64().is_some_and(|x| x > now))
                })
            })
    }
    fn model_reply(&self, call_id: &str, result: NativeResult<Value>) {
        let reply = match result {
            Ok(v) => v,
            Err(e) => {
                let mut reply =
                    json!({"callId":call_id,"ok":false,"error":e.private_model_error()});
                if let Some(diagnostic) = e.api_local_diagnostic {
                    reply["apiLocalDiagnostic"] = json!(diagnostic);
                }
                reply
            }
        };
        self.write_model_reply(reply);
    }
    fn model_diagnostic_reply(
        &self,
        call_id: &str,
        diagnostic: crate::agent_model::ApiLocalDiagnostic,
    ) {
        self.write_model_reply(json!({"callId":call_id,"apiLocalDiagnostic":diagnostic}));
    }
    fn write_model_reply(&self, reply: Value) {
        let mut bytes = zeroize::Zeroizing::new(
            serde_json::to_vec(&json!({"nativeModelReply":reply})).unwrap_or_default(),
        );
        bytes.push(b'\n');
        if let Some(stdin) = self
            .stdin
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_mut()
        {
            let _ = stdin.write_all(&bytes);
        }
    }
    fn begin_model(self: &Arc<Self>, mut value: Value) {
        let id = value["request"]["callId"]
            .as_str()
            .unwrap_or("invalid")
            .to_owned();
        let Some(request) = value
            .as_object_mut()
            .filter(|event| {
                event.len() == 2 && event.get("event").and_then(Value::as_str) == Some("model")
            })
            .and_then(|event| event.remove("request"))
            .and_then(|request| serde_json::from_value::<ModelRequest>(request).ok())
        else {
            self.model_reply(
                &id,
                Err(NativeError::new("validation", "内部模型请求格式无效。")),
            );
            return;
        };
        if self.model_jobs.fetch_add(1, Ordering::SeqCst) >= 2 {
            self.model_jobs.fetch_sub(1, Ordering::SeqCst);
            self.model_reply(
                &id,
                Err(NativeError::new("conflict", "已有模型请求正在执行。")),
            );
            return;
        }
        if !self.claim_model_request(&request) {
            self.model_jobs.fetch_sub(1, Ordering::SeqCst);
            self.model_reply(
                &id,
                Err(NativeError::new("permission", "本次学习授权已变化。")),
            );
            return;
        }
        let generation = self.model.inference_generation();
        let worker = Arc::downgrade(self);
        thread::spawn(move || {
            let Some(worker) = worker.upgrade() else {
                return;
            };
            let mut result = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(runtime) => match worker.model_purpose(&request) {
                    Some(purpose) => {
                        runtime.block_on(worker.model.infer_for(request.clone(), purpose, || {
                            worker.model.inference_generation() == generation
                                && worker.model_allowed(&request)
                                && worker.model_purpose(&request) == Some(purpose)
                        }))
                    }
                    None => Err(NativeError::new("permission", "任务已失效。")),
                },
                Err(_) => Err(NativeError::new("process", "本机模型执行器不可用。")),
            };
            // This thread is independent of the JSONL reader. Publish readiness
            // loss before delivering any result, and compare with the last value
            // actually injected into the coordinator so an old call cannot republish a newer
            // configuration and cancel its newly started work.
            if let Err(mut error) = worker.sync_model_metadata() {
                error.api_local_diagnostic =
                    result.as_ref().err().and_then(|e| e.api_local_diagnostic);
                result = Err(error);
            }
            if request.is_organization_route() {
                worker.organization().finish(&id, result.is_ok());
            } else {
                worker.finish_manual_call(&id, result.is_ok());
            }
            worker.model_jobs.fetch_sub(1, Ordering::SeqCst);
            worker.model_reply(&id, result);
        });
    }
    pub(crate) fn idle_for_update(&self) -> bool {
        // A native model can remove its active call before its owning thread
        // finishes credential and metadata work.
        self.model_jobs.load(Ordering::SeqCst) == 0 && self.model.idle_for_update()
    }
    pub fn call(&self, request: ProductRequest) -> NativeResult<Value> {
        self.call_with_timeout(request, Duration::from_secs(125))
    }
    pub(crate) fn call_with_timeout(
        &self,
        request: ProductRequest,
        timeout: Duration,
    ) -> NativeResult<Value> {
        if self.stopped.load(Ordering::SeqCst) {
            return Err(NativeError::new(
                "process",
                "本机运行组件已停止，请退出后重新打开 Vesivo。",
            ));
        }
        let id = request.request_id.clone();
        let (tx, rx) = mpsc::channel();
        {
            let mut pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
            if pending.contains_key(&id) {
                return Err(NativeError::new(
                    "conflict",
                    "这项操作正在进行，请等待当前结果。",
                ));
            }
            pending.insert(id.clone(), tx);
        }
        let mut bytes = serde_json::to_vec(&request)
            .map_err(|_| NativeError::new("validation", "无法编码请求。"))?;
        if let Err(e) = self.request_model_job(&request) {
            self.pending
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&id);
            return Err(e);
        }
        bytes.push(b'\n');
        // Queue protective controls before cancelling inference. A resulting
        // model callback uses the same stdin lock and must arrive after the
        // command that cancelled it, including requests from the menu bar.
        // The worker knows whether this is an analysis or a possible reply.
        // Let it cancel the latter by call ID without losing a running summary.
        let cancel_model = request.method != "agent.takeover"
            && vesivo_core::protective_control(&request.method, &request.params)
            && request.expected_revision == Some(self.revision.load(Ordering::SeqCst));
        let write = self
            .stdin
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_mut()
            .is_some_and(|input| input.write_all(&bytes).is_ok());
        if !write {
            if request.method == "agent.learnNow" {
                self.end_manual_summary(Some(&id));
            }
            if request.method == "memory.organize" {
                self.organization().abandon(&id);
            }
            self.pending
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&id);
            return Err(NativeError::new("process", "无法向本机运行组件提交操作。"));
        }
        if cancel_model {
            if matches!(
                request.method.as_str(),
                "reading.pause" | "reading.mentions"
            ) {
                // Pausing collection leaves independent login and credential
                // checks alone, just like a worker-side model_cancel.
                self.model.cancel_production();
            } else {
                self.model.cancel_all();
            }
        }
        let result = rx.recv_timeout(timeout).map_err(|_| {
            NativeError::new(
                "unknown",
                "本机操作结果尚未确认。请刷新状态，不要重复提交。",
            )
        });
        if result.is_err() {
            if request.method == "agent.learnNow" {
                self.end_manual_summary(Some(&id));
            }
            if request.method == "memory.organize" {
                self.organization().abandon(&id);
            }
            self.pending
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&id);
        }
        result
    }
    pub fn internal(
        &self,
        method: &str,
        params: Value,
        expected_revision: Option<u64>,
    ) -> NativeResult<Value> {
        self.call(ProductRequest {
            request_id: format!("native-{}", uuid::Uuid::new_v4()),
            method: method.to_owned(),
            params,
            expected_revision,
        })
    }
    fn close_input(&self) {
        // A blocked writer must not make shutdown unbounded. Once the job
        // has stopped we can retry taking the pipe without sending more data.
        if let Ok(mut stdin) = self.stdin.try_lock() {
            stdin.take();
        }
    }
    pub fn stop(&self) -> NativeResult<()> {
        self.end_manual_summary(None);
        *self.organization() = organization::Gate::default();
        self.stopped.store(true, Ordering::SeqCst);
        self.model.cancel_all();
        let codex_stopped = self.model.clear_contexts();
        self.pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        #[cfg(windows)]
        self.close_input();
        let helper_stopped = {
            let mut slot = self.child.lock().unwrap_or_else(|e| e.into_inner());
            match slot.as_mut() {
                Some(child) => match child.stop() {
                    Ok(()) => {
                        // None means confirmed, never merely "stop attempted".
                        slot.take();
                        Ok(())
                    }
                    Err(error) => Err(error),
                },
                None => Ok(()),
            }
        };
        self.close_input();
        codex_stopped.and(helper_stopped)
    }
    pub fn sync_model_metadata(&self) -> NativeResult<()> {
        let mut injected = self
            .model_metadata
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let metadata = match self.model.internal_metadata() {
            Ok(metadata) => metadata,
            Err(error) => {
                if !injected.is_null() {
                    let reply =
                        self.internal("native.modelChanged", json!({"model":null}), None)?;
                    if reply["ok"] == true {
                        *injected = Value::Null;
                    }
                }
                return Err(error);
            }
        };
        if *injected == metadata {
            return Ok(());
        }
        let reply = self.internal("native.modelChanged", json!({"model":metadata}), None)?;
        if reply["ok"] != true {
            return Err(NativeError::new(
                "process",
                "原生模型状态同步尚未完成，代理活动已停止。",
            ));
        }
        *injected = metadata;
        Ok(())
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resource_manifest_rejects_traversal_and_unlocked_layout() {
        let root = Path::new(".");
        for manifest in [
            r#"{"schemaVersion":1,"nodeVersion":"v24.18.0","cliVersion":"1.0.100","files":[{"path":"../escape","sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}]}"#,
            r#"{"schemaVersion":1,"nodeVersion":"v25","cliVersion":"1.0.100","files":[]}"#,
        ] {
            assert!(verify_assets_with_manifest(root, manifest).is_err());
        }
    }
    #[cfg(unix)]
    #[test]
    fn phase_three_resource_manifest_requires_reviewed_agent_modules() {
        assert_eq!(manifest_phase(1, None).unwrap(), false);
        assert_eq!(manifest_phase(2, Some(3)).unwrap(), true);
        for (version, phase) in [(1, Some(3)), (2, None), (2, Some(2)), (3, Some(3))] {
            assert!(manifest_phase(version, phase).is_err());
        }
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../.local/test-v4");
        let mut m: Value =
            serde_json::from_slice(&fs::read(fixture.join("manifest.json")).unwrap()).unwrap();
        assert!(legacy_fixture(&fixture).is_ok());
        assert!(verify_assets(&fixture).is_err());
        m["schemaVersion"] = json!(2);
        m["phase"] = json!(3);
        m["files"]
            .as_array_mut()
            .unwrap()
            .retain(|f| f["path"] != "worker/src/messages/send-service.js");
        assert!(
            verify_assets_with_manifest(
                &Path::new(env!("CARGO_MANIFEST_DIR")).join("../.local/test-v4"),
                &m.to_string()
            )
            .is_err()
        );
        m["unreviewed"] = json!(true);
        assert!(serde_json::from_value::<Manifest>(m).is_err());
    }
    #[test]
    fn resource_inventory_rejects_unlisted_files_and_symlinks() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../.local/native-assets-unit")
            .join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(dir.join("worker")).unwrap();
        fs::write(dir.join("manifest.json"), "{}").unwrap();
        fs::write(dir.join("worker/allowed.mjs"), "export{}").unwrap();
        let expected = std::collections::HashSet::from(["worker/allowed.mjs".to_owned()]);
        assert!(verify_inventory(&dir, &expected).is_ok());
        fs::write(dir.join("worker/extra.mjs"), "export{}").unwrap();
        assert!(verify_inventory(&dir, &expected).is_err());
        fs::remove_file(dir.join("worker/extra.mjs")).unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.join("worker/allowed.mjs"), dir.join("worker/link.mjs"))
                .unwrap();
            assert!(verify_inventory(&dir, &expected).is_err());
        }
        fs::remove_dir_all(dir).unwrap();
    }
    struct DistributionFixture {
        root: PathBuf,
        manifest: Value,
    }
    impl DistributionFixture {
        fn new() -> Self {
            let root = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../.local/phase4-test")
                .join(format!("native-assets-{}", uuid::Uuid::new_v4()));
            fs::create_dir_all(&root).unwrap();
            let mut paths: Vec<_> = distribution_files().unwrap().into_iter().collect();
            paths.sort();
            let files: Vec<_> = paths
                .into_iter()
                .map(|path| {
                    let bytes = match path.as_str() {
                        "worker/config/runtime-lock.json" => RUNTIME_LOCK,
                        "worker/config/cli-lock.json" => CLI_LOCK,
                        "worker/config/phase3-assets.json" => SOURCE_REVIEW,
                        _ => "synthetic final resource bytes; no code signature is claimed\n",
                    };
                    let target = root.join(&path);
                    fs::create_dir_all(target.parent().unwrap()).unwrap();
                    fs::write(&target, bytes).unwrap();
                    let executable = matches!(path.as_str(), "runtime/node" | "cli/lark-cli");
                    #[cfg(unix)]
                    fs::set_permissions(
                        &target,
                        fs::Permissions::from_mode(if executable { 0o755 } else { 0o644 }),
                    )
                    .unwrap();
                    json!({"path":path,"sha256":format!("{:x}",Sha256::digest(bytes)),"executable":executable})
                })
                .collect();
            let runtime: Value = serde_json::from_str(RUNTIME_LOCK).unwrap();
            let cli: Value = serde_json::from_str(CLI_LOCK).unwrap();
            let config: Value = serde_json::from_str(RELEASE_CONFIG).unwrap();
            let manifest = json!({
                "schemaVersion":3,"phase":4,"nodeVersion":"v24.18.0","cliVersion":"1.0.100",
                "release":{
                    "protocolVersion":1,"bundleIdentifier":config["bundleIdentifier"],
                    "version":config["version"],"buildNumber":config["buildNumber"],
                    "sourceCommit":"a".repeat(40),"teamIdentifier":"TESTTEAM01",
                    "signingIdentitySha1":"b".repeat(40),
                    "upstreamBinaries":{"runtime/node":runtime["binary"]["sha256"],"cli/lark-cli":cli["binary"]["sha256"]}
                },"files":files
            });
            let fixture = Self { root, manifest };
            fixture.save(&fixture.manifest);
            fixture
        }
        fn self_signed() -> Self {
            let mut fixture = Self::new();
            let config: Value = serde_json::from_str(RELEASE_CONFIG).unwrap();
            fixture.manifest["schemaVersion"] = json!(4);
            let release = fixture.manifest["release"].as_object_mut().unwrap();
            release.remove("teamIdentifier");
            release.remove("signingIdentitySha1");
            release.insert("protocolVersion".into(), json!(2));
            release.insert(
                "signer".into(),
                json!({
                    "kind":config["signing"]["kind"],
                    "subject":config["signing"]["subject"],
                    "certificateSha256":config["signing"]["certificateSha256"],
                    "certificateSha1":config["signing"]["certificateSha1"]
                }),
            );
            fixture.save(&fixture.manifest);
            fixture
        }
        fn save(&self, value: &Value) -> String {
            let text = value.to_string();
            fs::write(self.root.join("manifest.json"), &text).unwrap();
            text
        }
        fn verify(&self) -> NativeResult<Assets> {
            verify_assets_with_manifest(&self.root, &self.manifest.to_string())
        }
    }
    impl Drop for DistributionFixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }
    #[cfg(unix)]
    #[test]
    fn distribution_manifest_separates_final_resource_bytes_from_upstream_source_locks() {
        for fixture in [
            DistributionFixture::new(),
            DistributionFixture::self_signed(),
        ] {
            assert!(fixture.verify().is_ok());
            assert_eq!(manifest_phase(3, Some(4)).unwrap(), true);
            assert_eq!(manifest_phase(4, Some(4)).unwrap(), true);
            // A hypothetical signed artifact has different bytes, but the download lock
            // still refers to the original upstream binary. Historical rules stay strict.
            let mut legacy = fixture.manifest.clone();
            legacy["schemaVersion"] = json!(2);
            legacy["phase"] = json!(3);
            legacy.as_object_mut().unwrap().remove("release");
            assert!(verify_assets_with_manifest(&fixture.root, &legacy.to_string()).is_err());
            assert!(fixture.verify().is_ok());
        }
    }
    #[cfg(unix)]
    #[test]
    fn distribution_manifest_rejects_metadata_drift_unknown_fields_and_protocol_downgrades() {
        let fixture = DistributionFixture::new();
        for (path, value) in [
            ("/phase", json!(3)),
            ("/release", Value::Null),
            ("/release/protocolVersion", json!(2)),
            ("/release/bundleIdentifier", json!("app.other.client")),
            ("/release/version", json!("0.3.0")),
            ("/release/buildNumber", json!("1")),
            ("/release/sourceCommit", json!("not-a-commit")),
            ("/release/teamIdentifier", json!("developer")),
            ("/release/signingIdentitySha1", json!("-")),
            (
                "/release/upstreamBinaries/runtime~1node",
                json!("0".repeat(64)),
            ),
        ] {
            let mut value_manifest = fixture.manifest.clone();
            *value_manifest.pointer_mut(path).unwrap() = value;
            let text = fixture.save(&value_manifest);
            assert!(
                verify_assets_with_manifest(&fixture.root, &text).is_err(),
                "accepted {path}"
            );
        }
        for (path, key) in [
            ("/release", "unreviewed"),
            ("/release/upstreamBinaries", "extra"),
        ] {
            let mut manifest = fixture.manifest.clone();
            manifest
                .pointer_mut(path)
                .unwrap()
                .as_object_mut()
                .unwrap()
                .insert(key.into(), json!(true));
            let text = fixture.save(&manifest);
            assert!(verify_assets_with_manifest(&fixture.root, &text).is_err());
        }
        let mut historical = fixture.manifest.clone();
        historical["schemaVersion"] = json!(2);
        historical["phase"] = json!(3);
        historical["release"] = Value::Null;
        assert!(serde_json::from_value::<Manifest>(historical).is_err());
    }
    #[cfg(unix)]
    #[test]
    fn distribution_manifest_uses_compiled_text_instead_of_an_editable_sidecar() {
        for fixture in [
            DistributionFixture::new(),
            DistributionFixture::self_signed(),
        ] {
            let trusted = fixture.manifest.to_string();
            fs::write(fixture.root.join("manifest.json"), format!("{trusted}\n")).unwrap();
            assert!(fixture.verify().is_err());
            fs::write(fixture.root.join("manifest.json"), "{}").unwrap();
            assert!(fixture.verify().is_err());
            let mut replacement = fixture.manifest.clone();
            let path = "worker/src/client/worker.mjs";
            fs::write(fixture.root.join(path), "replaced worker").unwrap();
            for file in replacement["files"].as_array_mut().unwrap() {
                if file["path"] == path {
                    file["sha256"] = json!(format!("{:x}", Sha256::digest("replaced worker")));
                }
            }
            fixture.save(&replacement);
            assert!(verify_assets_with_manifest(&fixture.root, &trusted).is_err());
        }
    }
    #[cfg(unix)]
    #[test]
    fn distribution_early_text_reads_refuse_oversized_files_and_every_symlink_component() {
        for fixture in [
            DistributionFixture::new(),
            DistributionFixture::self_signed(),
        ] {
            let manifest = fixture.manifest.to_string();
            for (relative, expected) in [
                ("manifest.json", manifest.as_str()),
                ("worker/config/runtime-lock.json", RUNTIME_LOCK),
                ("worker/config/cli-lock.json", CLI_LOCK),
                ("worker/config/phase3-assets.json", SOURCE_REVIEW),
            ] {
                let path = fixture.root.join(relative);
                // A large, sparse replacement must fail the length check, before any
                // buffer is allocated based on the file's attacker-controlled size.
                let file = fs::File::create(&path).unwrap();
                file.set_len(64 * 1024 * 1024).unwrap();
                drop(file);
                assert!(verify_compiled_resource(&fixture.root, relative, expected).is_err());
                assert!(fixture.verify().is_err());
                fs::write(&path, expected).unwrap();
                #[cfg(unix)]
                {
                    let target = fixture.root.join("synthetic-external-text");
                    fs::write(&target, expected).unwrap();
                    fs::remove_file(&path).unwrap();
                    std::os::unix::fs::symlink(&target, &path).unwrap();
                    // Target bytes match exactly. Only rejecting the link prevents
                    // this helper from treating an out-of-inventory file as trusted.
                    assert!(verify_compiled_resource(&fixture.root, relative, expected).is_err());
                    assert!(fixture.verify().is_err());
                    fs::remove_file(&path).unwrap();
                    fs::remove_file(target).unwrap();
                    fs::write(&path, expected).unwrap();
                }
            }
            #[cfg(unix)]
            {
                let original = fixture.root.join("worker/config");
                let moved = fixture.root.join("worker/config-moved");
                fs::rename(&original, &moved).unwrap();
                std::os::unix::fs::symlink(&moved, &original).unwrap();
                assert!(
                    verify_compiled_resource(
                        &fixture.root,
                        "worker/config/runtime-lock.json",
                        RUNTIME_LOCK
                    )
                    .is_err()
                );
                assert!(fixture.verify().is_err());
                fs::remove_file(&original).unwrap();
                fs::rename(moved, original).unwrap();
            }
            assert!(fixture.verify().is_ok());
        }
    }
    #[cfg(unix)]
    #[test]
    fn distribution_inventory_rejects_extra_empty_directories_and_signature_sidefiles() {
        for fixture in [
            DistributionFixture::new(),
            DistributionFixture::self_signed(),
        ] {
            for extra in [
                "extra",
                "worker/src/agent/unreviewed",
                "runtime/_CodeSignature",
            ] {
                fs::create_dir_all(fixture.root.join(extra)).unwrap();
                assert!(
                    fixture.verify().is_err(),
                    "accepted extra directory {extra}"
                );
                fs::remove_dir_all(fixture.root.join(extra)).unwrap();
            }
            fs::create_dir_all(fixture.root.join("runtime/_CodeSignature")).unwrap();
            fs::write(
                fixture.root.join("runtime/_CodeSignature/CodeResources"),
                "unreviewed",
            )
            .unwrap();
            assert!(fixture.verify().is_err());
            fs::remove_dir_all(fixture.root.join("runtime/_CodeSignature")).unwrap();
            let mut extra = fixture.manifest.clone();
            fs::write(fixture.root.join("worker/extra.mjs"), "unreviewed").unwrap();
            extra["files"].as_array_mut().unwrap().push(json!({"path":"worker/extra.mjs","sha256":format!("{:x}",Sha256::digest("unreviewed"))}));
            let text = fixture.save(&extra);
            assert!(verify_assets_with_manifest(&fixture.root, &text).is_err());
        }
    }
    #[cfg(unix)]
    #[test]
    fn distribution_resources_reject_tampering_missing_sources_and_untrusted_locks() {
        for fixture in [
            DistributionFixture::new(),
            DistributionFixture::self_signed(),
        ] {
            let path = fixture.root.join("runtime/node");
            fs::write(&path, "changed after signing").unwrap();
            assert!(fixture.verify().is_err());
            fs::write(
                &path,
                "synthetic final resource bytes; no code signature is claimed\n",
            )
            .unwrap();
            assert!(fixture.verify().is_ok());
            let lock = fixture.root.join("worker/config/runtime-lock.json");
            fs::write(&lock, "{}").unwrap();
            let mut modified = fixture.manifest.clone();
            for file in modified["files"].as_array_mut().unwrap() {
                if file["path"] == "worker/config/runtime-lock.json" {
                    file["sha256"] = json!(format!("{:x}", Sha256::digest("{}")));
                }
            }
            let text = fixture.save(&modified);
            assert!(verify_assets_with_manifest(&fixture.root, &text).is_err());
            fs::write(lock, RUNTIME_LOCK).unwrap();
            fixture.save(&fixture.manifest);
            fs::remove_file(fixture.root.join("worker/src/messages/send-service.js")).unwrap();
            assert!(fixture.verify().is_err());
        }
    }
    #[cfg(unix)]
    #[test]
    fn distribution_resources_reject_symlinks_escape_paths_and_executable_flag_changes() {
        for fixture in [
            DistributionFixture::new(),
            DistributionFixture::self_signed(),
        ] {
            for path in [
                "../escape",
                "/absolute",
                "worker/./same",
                "worker//same",
                "worker\\escape",
            ] {
                let mut manifest = fixture.manifest.clone();
                manifest["files"][0]["path"] = json!(path);
                let text = fixture.save(&manifest);
                assert!(
                    verify_assets_with_manifest(&fixture.root, &text).is_err(),
                    "accepted {path}"
                );
            }
            let mut manifest = fixture.manifest.clone();
            manifest["files"][0]["executable"] = json!(false);
            let text = fixture.save(&manifest);
            assert!(verify_assets_with_manifest(&fixture.root, &text).is_err());
            fixture.save(&fixture.manifest);
            #[cfg(unix)]
            {
                let source = fixture.root.join("worker/src/client/worker.mjs");
                fs::set_permissions(&source, fs::Permissions::from_mode(0o755)).unwrap();
                assert!(fixture.verify().is_err());
                fs::set_permissions(&source, fs::Permissions::from_mode(0o644)).unwrap();
                fs::remove_file(&source).unwrap();
                std::os::unix::fs::symlink(fixture.root.join("worker/package.json"), &source)
                    .unwrap();
                assert!(fixture.verify().is_err());
            }
        }
    }
    #[cfg(unix)]
    #[test]
    fn self_signed_distribution_requires_the_exact_compiled_signer_pins_and_metadata() {
        let fixture = DistributionFixture::self_signed();
        assert!(fixture.verify().is_ok());
        for (path, value) in [
            ("/schemaVersion", json!(3)),
            ("/phase", json!(3)),
            ("/nodeVersion", json!("v25")),
            ("/release", Value::Null),
            ("/release/protocolVersion", json!(1)),
            ("/release/bundleIdentifier", json!("app.other.client")),
            ("/release/buildNumber", json!("1")),
            ("/release/sourceCommit", json!("not-a-commit")),
            ("/release/signer", Value::Null),
            ("/release/signer/kind", json!("developer-id")),
            ("/release/signer/subject", json!("Vesivo Code Signing ")),
            ("/release/signer/certificateSha256", json!("a".repeat(64))),
            ("/release/signer/certificateSha1", json!("b".repeat(40))),
            (
                "/release/upstreamBinaries/runtime~1node",
                json!("c".repeat(64)),
            ),
        ] {
            let mut manifest = fixture.manifest.clone();
            *manifest.pointer_mut(path).unwrap() = value;
            let text = fixture.save(&manifest);
            assert!(
                verify_assets_with_manifest(&fixture.root, &text).is_err(),
                "accepted {path}"
            );
        }
        // Neither Developer ID fields nor notarization flags are part of this
        // exact self-signed protocol, including when the attempted value is null.
        for (parent, key, value) in [
            ("/release", "teamIdentifier", Value::Null),
            ("/release", "teamIdentifier", json!("")),
            ("/release", "teamIdentifier", json!("TESTTEAM01")),
            ("/release", "signingIdentitySha1", json!("b".repeat(40))),
            ("/release", "notarized", json!(true)),
            (
                "/release/signer",
                "publicCertificate",
                json!("adjacent.der"),
            ),
            ("/release/signer", "ignorePin", json!(true)),
            ("/release/upstreamBinaries", "unreviewed", json!(true)),
        ] {
            let mut manifest = fixture.manifest.clone();
            manifest
                .pointer_mut(parent)
                .unwrap()
                .as_object_mut()
                .unwrap()
                .insert(key.into(), value);
            let text = fixture.save(&manifest);
            assert!(
                verify_assets_with_manifest(&fixture.root, &text).is_err(),
                "accepted {key}"
            );
        }
        for key in ["kind", "subject", "certificateSha256", "certificateSha1"] {
            let mut manifest = fixture.manifest.clone();
            manifest["release"]["signer"]
                .as_object_mut()
                .unwrap()
                .remove(key);
            let text = fixture.save(&manifest);
            assert!(
                verify_assets_with_manifest(&fixture.root, &text).is_err(),
                "accepted missing {key}"
            );
        }
    }
    #[cfg(unix)]
    #[test]
    fn distribution_protocols_never_mix_self_signed_and_developer_id_identities() {
        let developer = DistributionFixture::new();
        let self_signed = DistributionFixture::self_signed();
        for (fixture, schema, protocol) in [
            (&developer, 4, 1),
            (&developer, 4, 2),
            (&self_signed, 3, 2),
            (&self_signed, 3, 1),
        ] {
            let mut manifest = fixture.manifest.clone();
            manifest["schemaVersion"] = json!(schema);
            manifest["release"]["protocolVersion"] = json!(protocol);
            let text = fixture.save(&manifest);
            assert!(verify_assets_with_manifest(&fixture.root, &text).is_err());
        }
        // This remains a separately supported historical Developer ID protocol,
        // not an empty-Team compatibility route for the new self-signed signer.
        developer.save(&developer.manifest);
        assert!(developer.verify().is_ok());
        self_signed.save(&self_signed.manifest);
        assert!(self_signed.verify().is_ok());
    }
    #[test]
    fn focus_continuous_inbox_is_bound_to_the_matching_permission() {
        let s = json!({"readGrants":[{"grantId":"global","scope":"global","decision":"allowed","automatic":true,"expiresAtMs":null,"maxWindowsPerChat":null,"chatIds":["oc_group"]}]});
        let p = json!({"inherited":true,"draftOnly":true,"expiresAtMs":null,"readGrantId":"global","actions":["reply"]});
        assert!(continuous_draft_policy(&s, &p, "oc_group"));
        assert!(!continuous_draft_policy(&s, &p, "oc_elsewhere"));
        for (key, val) in [
            ("inherited", json!(false)),
            ("actions", json!(["reply", "create_tasks"])),
            ("readGrantId", json!("another")),
            ("expiresAtMs", json!(1)),
        ] {
            let mut changed = p.clone();
            changed[key] = val;
            assert!(!continuous_draft_policy(&s, &changed, "oc_group"));
        }
        let mut expired = s.clone();
        expired["readGrants"][0]
            .as_object_mut()
            .unwrap()
            .remove("expiresAtMs");
        assert!(!continuous_draft_policy(&expired, &p, "oc_group"));
        assert!(matches!(
            task_purpose(&json!({"businessKey":"focus-reply:x"})),
            crate::protocol::ModelPurpose::Reply
        ));
        assert!(matches!(
            task_purpose(&json!({"businessKey":"focus-analysis:x"})),
            crate::protocol::ModelPurpose::Task
        ));
    }
    #[test]
    fn focus_rule_must_still_authorize_the_exact_inference_and_route() {
        let mut r = model_fixture_request();
        let mut s = model_fixture_snapshot(&r);
        let mut t = json!({"businessKey":"focus-analysis:run","focusAnalysis":"rule1"});
        s["agent"]["focus"] = json!({"rules":[{"ruleId":"rule1","chatId":r.chat_id,"active":true,"until":51,"modelFingerprint":r.model_fingerprint}]});
        s["agent"]["policies"][0]["readGrantId"] = json!("g");
        s["readGrants"] =
            json!([{"grantId":"g","decision":"allowed","expiresAtMs":null,"chatIds":[r.chat_id]}]);
        assert!(!current_focus_task(&s, &t, &r, 50));
        r.tools[0].name = "memory_search".into();
        assert!(current_focus_task(&s, &t, &r, 50));
        assert!(!current_focus_task(&s, &t, &r, 51));
        let mut legacy = s.clone();
        legacy["agent"]["focus"]["rules"][0]["confirm"] = json!(true);
        assert!(current_focus_task(&legacy, &t, &r, 50));
        for invalid in [json!(false), Value::Null, json!(1), json!("true")] {
            legacy["agent"]["focus"]["rules"][0]["confirm"] = invalid;
            assert!(!current_focus_task(&legacy, &t, &r, 50));
        }
        t = json!({"businessKey":"focus-reply:run","focusDraft":{"ruleId":"rule1"}});
        assert!(!current_focus_task(&s, &t, &r, 50));
        r.tools[0].name = "messages_reply".into();
        assert!(current_focus_task(&s, &t, &r, 50));
        s["readGrants"][0]["collectionPaused"] = json!(true);
        assert!(!current_focus_task(&s, &t, &r, 50));
        s["readGrants"][0]["collectionPaused"] = json!(false);
        s["agent"]["focus"]["rules"][0]["ruleId"] = json!("rule2");
        assert!(!current_focus_task(&s, &t, &r, 50));
    }
    fn model_fixture_request() -> ModelRequest {
        serde_json::from_value(json!({"callId":"model-fixture","taskId":"task-1","accountKey":"a".repeat(64),"chatId":"oc_fixture","policyId":"policy-1","policyVersion":1,"modelFingerprint":"b".repeat(64),"messages":[{"role":"user","content":"Read selected document"}],"tools":[{"name":"documents_search","description":"Search selected documents","parameters":{"type":"object","properties":{}}}],"timeoutMs":5000})).unwrap()
    }
    fn model_fixture_snapshot(r: &ModelRequest) -> Value {
        json!({"schemaVersion":2,"phase":3,"revision":1,"runtime":{"paused":false,"sleeping":false,"externalProfile":{"profile":"vesivo-owned-v1","state":"ready"}},"connection":{"identityState":"verified","sharedStorageAccepted":false,"profile":"vesivo-owned-v1","independentStorageAccepted":true,"refresh":{"tokenType":"DPoP","dpopKeyStatus":"available","dpopKeyProvider":"software-file","dpopKeySecurityLevel":"L3"}},"chats":[{"chatId":r.chat_id,"selected":true,"paused":false,"selectable":true,"decision":"allowed","expiresAtMs":null}],"agent":{"enabled":true,"modelFingerprint":r.model_fingerprint,"policies":[{"policyId":r.policy_id,"version":r.policy_version,"accountKey":r.account_key,"chatId":r.chat_id,"enabled":true,"revoked":false,"readBlocked":false,"takenOver":false,"modelConsent":true,"modelFingerprint":r.model_fingerprint,"expiresAtMs":std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64+60000}],"tasks":[{"taskId":r.task_id,"accountKey":r.account_key,"chatId":r.chat_id,"status":"running"}]}})
    }
    fn credential_purpose_fixture() -> (PathBuf, Arc<Worker>, Arc<AtomicUsize>) {
        struct MockVault(Arc<AtomicUsize>);
        impl crate::model::Vault for MockVault {
            fn set(&self, _: &str, _: &[u8]) -> NativeResult<()> {
                Ok(())
            }
            fn get(&self, _: &str) -> NativeResult<Vec<u8>> {
                self.0.fetch_add(1, Ordering::SeqCst);
                Ok(b"synthetic-credential-only-key".to_vec())
            }
            fn delete(&self, _: &str) -> NativeResult<()> {
                panic!("fixture must not delete credentials")
            }
        }
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../.local/credential-purpose-fixtures")
            .join(uuid::Uuid::new_v4().to_string());
        vesivo_core::platform::create_private_dir_all(&dir).unwrap();
        let reads = Arc::new(AtomicUsize::new(0));
        let model = Arc::new(
            ModelStore::open_with_vault(
                &dir.join("native.sqlite"),
                Arc::new(MockVault(reads.clone())),
            )
            .unwrap(),
        );
        model
            .save(crate::protocol::ModelSave {
                models: Default::default(),
                protocol: "openai-responses".into(),
                endpoint: "https://synthetic.invalid/credential-only".into(),
                model: "synthetic-model".into(),
                api_key: Some("synthetic-key".into()),
            })
            .unwrap();
        let worker = Arc::new(Worker {
            child: Mutex::new(None),
            stdin: Mutex::new(None),
            pending: Mutex::new(HashMap::new()),
            revision: AtomicU64::new(0),
            stopped: AtomicBool::new(false),
            credential_context: Mutex::new((None, false, 0)),
            auth_navigation: Default::default(),
            model_context: Mutex::new(Value::Null),
            manual_summary: Default::default(),
            organization: Default::default(),
            model_metadata: Mutex::new(Value::Null),
            model_jobs: AtomicUsize::new(0),
            model,
        });
        (dir, worker, reads)
    }
    #[test]
    fn owner_decision_pass_requires_a_live_bound_reply_and_no_tools() {
        let (dir, worker, reads) = credential_purpose_fixture();
        let mut r = model_fixture_request();
        r.messages = serde_json::from_value(json!([
            {"role":"system","content":vesivo_core::OWNER_DECISION_PROMPT},
            {"role":"user","content":"fixture"}
        ]))
        .unwrap();
        assert!(r.validate().is_err());
        r.tools.clear();
        r.validate().unwrap();
        let mut state = model_fixture_snapshot(&r);
        let t = &mut state["agent"]["tasks"][0];
        t["businessKey"] = json!("inbox:fixture");
        t["source"] = json!({"type":"message","messageIds":["om_one"]});
        t["steps"] = json!([{"stepId":r.call_id,"status":"running","name":"model"}]);
        t["imageRequest"] = json!({"decision":true,"taskId":r.task_id,"callId":r.call_id,
            "start":0,"count":0,"inputHash":vesivo_core::sha256("fixture")});
        let allowed = |s: &Value, req: &ModelRequest| {
            *worker.model_context.lock().unwrap() = s.clone();
            worker.model_allowed(req)
        };
        assert!(allowed(&state, &r));
        // A post-draft review cannot borrow a pre-draft check's permission,
        // even with the same worker, task, step and user payload.
        let mut review = r.clone();
        review.messages[0].content = Some(vesivo_core::OWNER_FACT_REVIEW_PROMPT.into());
        review.validate().unwrap();
        assert!(!allowed(&state, &review));
        let mut reviewing = state.clone();
        reviewing["agent"]["tasks"][0]["imageRequest"]["factReview"] = json!(true);
        assert!(allowed(&reviewing, &review));
        assert!(!allowed(&reviewing, &r));
        review.tools = model_fixture_request().tools;
        assert!(review.validate().is_err());
        let mut delegated = state.clone();
        let job = &mut delegated["agent"]["tasks"][0];
        job["businessKey"] = json!("owner:fixture");
        job["source"]["type"] = json!("owner_gui");
        job["source"]["messageIds"] = json!([]);
        assert!(!allowed(&delegated, &r));
        delegated["agent"]["tasks"][0]["instruction"] = json!("follow up");
        assert!(allowed(&delegated, &r));
        delegated["agent"]["tasks"][0]["trigger"] = json!("message");
        assert!(!allowed(&delegated, &r));
        delegated["agent"]["tasks"][0]["source"]["messageIds"] = json!(["om_one"]);
        assert!(allowed(&delegated, &r));
        delegated["agent"]["tasks"][0]["localOnly"] = json!(true);
        assert!(!allowed(&delegated, &r));
        for path in [
            "/agent/tasks/0/businessKey",
            "/agent/tasks/0/steps/0/stepId",
            "/agent/tasks/0/source/type",
            "/agent/tasks/0/imageRequest/callId",
            "/agent/tasks/0/imageRequest/inputHash",
            "/agent/tasks/0/imageRequest/decision",
            "/agent/policies/0/modelConsent",
        ] {
            let mut edited = state.clone();
            *edited.pointer_mut(path).unwrap() = Value::Null;
            assert!(!allowed(&edited, &r), "{path}");
        }
        state["agent"]["policies"][0]["readGrantId"] = json!("grant");
        state["readGrants"] = json!([{"grantId":"grant","chatIds":[r.chat_id],"scope":"global","automatic":true,
            "maxWindowsPerChat":null,"expiresAtMs":null,"decision":"allowed","collectionPaused":false}]);
        let t = &mut state["agent"]["tasks"][0];
        t["contextMessageIds"] = json!(["om_one", "om_two"]);
        t["imageSources"] = json!(["om_one", "om_two"]);
        assert!(!allowed(&state, &r));
        state["agent"]["tasks"][0]["imageRequest"]["start"] = json!(2);
        assert!(allowed(&state, &r)); // completed synthesis
        state["agent"]["tasks"][0]["imageRequest"]["start"] = json!(0);
        for (i, id) in ["om_one", "om_two"].into_iter().enumerate() {
            r.images.push(crate::agent_model::ModelImage {
                message_id: id.into(),
                jpeg: String::new(),
            });
            state["agent"]["tasks"][0]["imageRequest"]["count"] = json!(i + 1);
            assert_eq!(allowed(&state, &r), i == 1);
        }
        r.images.reverse();
        assert!(!allowed(&state, &r));
        assert_eq!(reads.load(Ordering::SeqCst), 0);
        drop(worker);
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn cloud_observations_are_bound_to_visible_sources_consent_and_call() {
        let (dir, worker, reads) = credential_purpose_fixture();
        let mut r = model_fixture_request();
        r.tools.clear();
        r.messages=serde_json::from_value(json!([{"role":"system","content":vesivo_core::cloud::OBSERVE},{"role":"user","content":"fixture"}])).unwrap();
        r.validate().unwrap();
        let mut state = model_fixture_snapshot(&r);
        state["agent"]["replySettings"] = json!({"cloudDocuments":true});
        state["agent"]["policies"][0]["readGrantId"] = json!("grant");
        state["readGrants"] = json!([{"grantId":"grant","chatIds":[r.chat_id],"scope":"global","automatic":true,"maxWindowsPerChat":null,"expiresAtMs":null,"decision":"allowed","collectionPaused":false}]);
        let t = &mut state["agent"]["tasks"][0];
        t["contextMessageIds"] = json!(["om_document"]);
        t["cloudSources"] = json!(["om_document"]);
        t["cloudGeneration"] = json!("enabled");
        t["imageRequest"] = json!({"cloud":true,"taskId":r.task_id,"callId":r.call_id,"inputHash":vesivo_core::sha256("fixture"),"imageHash":vesivo_core::digest(&json!([]))});
        let allowed = |s: &Value| {
            *worker.model_context.lock().unwrap() = s.clone();
            worker.model_allowed(&r)
        };
        assert!(allowed(&state));
        for path in [
            "/agent/tasks/0/contextMessageIds",
            "/agent/tasks/0/imageRequest/inputHash",
            "/agent/tasks/0/cloudGeneration",
            "/agent/replySettings/cloudDocuments",
            "/readGrants/0/decision",
        ] {
            let mut edited = state.clone();
            *edited.pointer_mut(path).unwrap() = Value::Null;
            assert!(!allowed(&edited), "{path}");
        }
        assert_eq!(reads.load(Ordering::SeqCst), 0);
        drop(worker);
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn vision_request_must_match_the_live_task_turn_and_read_grant() {
        let (dir, worker, reads) = credential_purpose_fixture();
        let mut r = model_fixture_request();
        let mut snapshot = model_fixture_snapshot(&r);
        snapshot["agent"]["policies"][0]["readGrantId"] = json!("grant");
        snapshot["readGrants"] = json!([{"grantId":"grant","chatIds":[r.chat_id],"scope":"global","automatic":true,
            "maxWindowsPerChat":null,"expiresAtMs":null,"decision":"allowed","collectionPaused":false}]);
        snapshot["agent"]["tasks"][0]["contextMessageIds"] = json!(["om_first", "om_second"]);
        snapshot["agent"]["tasks"][0]["imageSources"] = json!(["om_first", "om_second"]);
        let allowed = |s: &Value, req: &ModelRequest| {
            *worker.model_context.lock().unwrap() = s.clone();
            worker.model_allowed(req)
        };
        assert!(!allowed(&snapshot, &r));
        for id in ["om_first", "om_second"] {
            r.images.push(crate::agent_model::ModelImage {
                message_id: id.into(),
                jpeg: String::new(),
            });
        }
        assert!(allowed(&snapshot, &r));
        r.images.reverse();
        assert!(!allowed(&snapshot, &r));
        r.images.reverse();
        for (path, replacement) in [
            ("/readGrants/0/collectionPaused", json!(true)),
            ("/readGrants/0/decision", json!("revoked")),
            ("/readGrants/0/chatIds", json!(["oc_other"])),
            ("/agent/tasks/0/learning", json!({"manual":true})),
            ("/agent/tasks/0/contextMessageIds", json!(["om_first"])),
            ("/agent/policies/0/takenOver", json!(true)),
            ("/agent/policies/0/modelConsent", json!(false)),
        ] {
            let mut s = snapshot.clone();
            if path.ends_with("learning") {
                s["agent"]["tasks"][0]["learning"] = replacement;
            } else {
                *s.pointer_mut(path).unwrap() = replacement;
            }
            assert!(!allowed(&s, &r), "{path}");
        }
        assert_eq!(reads.load(Ordering::SeqCst), 0);
        drop(worker);
        fs::remove_dir_all(dir).unwrap();
    }
    #[cfg(unix)]
    #[test]
    fn codex_setup_purpose_survives_real_snapshot_audit_while_production_stops() {
        let mut all_setup_alive = true;
        for mode in 0..4 {
            let (dir, worker, reads) = credential_purpose_fixture();
            let request = model_fixture_request();
            let mut snapshot = model_fixture_snapshot(&request);
            snapshot["runtime"]["paused"] = json!(true);
            snapshot["agent"]["enabled"] = json!(false);
            snapshot["connection"]["identityState"] = json!("unverified");
            worker.accept_snapshot_or_reply(json!({"event":"state","snapshot":snapshot}), &|_| {});
            assert!(!worker.model_allowed(&request));
            let setup = worker.model.codex.setup_job();
            let production = worker.model.codex.job();
            snapshot["revision"] = json!(2);
            let (tx, rx) = mpsc::channel();
            worker
                .pending
                .lock()
                .unwrap()
                .insert("synthetic-codex-audit".into(), tx);
            if mode == 0 || mode == 2 {
                worker.accept_snapshot_or_reply(
                    json!({"event":"state","snapshot":snapshot}),
                    &|_| {},
                );
            }
            let data = match mode {
                0 => Value::Null,
                3 => json!({"snapshot":snapshot}),
                _ => snapshot,
            };
            worker.accept_snapshot_or_reply(
                json!({"requestId":"synthetic-codex-audit","ok":true,"revision":2,"data":data}),
                &|_| {},
            );
            assert!(rx.recv_timeout(Duration::from_secs(1)).is_ok());
            assert!(production.load(Ordering::SeqCst));
            let setup_alive = !setup.load(Ordering::SeqCst);
            println!(
                "codex_purpose_snapshot mode={mode} setup_alive={setup_alive} production_stopped=true sdk_vault_network=0"
            );
            all_setup_alive &= setup_alive;
            assert!(!worker.model_allowed(&request));
            assert_eq!(reads.load(Ordering::SeqCst), 0);
            drop(setup);
            drop(production);
            drop(worker);
            fs::remove_dir_all(dir).unwrap();
        }
        assert!(
            all_setup_alive,
            "paused/off/unverified audit must not cancel explicit Codex setup"
        );
    }
    #[cfg(unix)]
    #[test]
    fn codex_setup_and_production_both_stop_for_sleep_and_explicit_full_cancellation() {
        for cause in 0..6 {
            let (dir, worker, reads) = credential_purpose_fixture();
            let setup = worker.model.codex.setup_job();
            let production = worker.model.codex.job();
            if cause == 2 {
                // Like real operation owners, release both handles after they
                // observe cancellation so clear_contexts can confirm quiescence.
                let owner = thread::spawn(move || {
                    let until = Instant::now() + Duration::from_secs(1);
                    while !(setup.load(Ordering::SeqCst) && production.load(Ordering::SeqCst))
                        && Instant::now() < until
                    {
                        thread::sleep(Duration::from_millis(1));
                    }
                    (
                        setup.load(Ordering::SeqCst),
                        production.load(Ordering::SeqCst),
                    )
                });
                worker.stop().unwrap();
                assert_eq!(owner.join().unwrap(), (true, true));
                assert_eq!(reads.load(Ordering::SeqCst), 0);
                drop(worker);
                fs::remove_dir_all(dir).unwrap();
                continue;
            }
            match cause {
                0 | 1 => {
                    let mut snapshot = model_fixture_snapshot(&model_fixture_request());
                    if cause == 0 {
                        snapshot["runtime"]["sleeping"] = json!(true);
                    } else {
                        snapshot["runtime"]
                            .as_object_mut()
                            .unwrap()
                            .remove("sleeping");
                    }
                    worker.accept_snapshot_or_reply(
                        json!({"event":"state","snapshot":snapshot}),
                        &|_| {},
                    );
                }
                2 => unreachable!(),
                3 => worker.reader_closed(),
                4 => worker.model.cancel_all(),
                _ => worker.model.codex.invalidate(),
            }
            assert!(
                setup.load(Ordering::SeqCst),
                "setup survived full cancellation cause={cause}"
            );
            assert!(
                production.load(Ordering::SeqCst),
                "production survived full cancellation cause={cause}"
            );
            assert_eq!(reads.load(Ordering::SeqCst), 0);
            drop(setup);
            drop(production);
            drop(worker);
            fs::remove_dir_all(dir).unwrap();
        }
    }
    #[test]
    fn bearer_model_access_requires_verified_compatible_metadata_and_cancels_on_drift() {
        for (field, value) in [
            ("/connection/dpopMode", json!("required")),
            ("/connection/dpopMode", Value::Null),
            ("/connection/dpopPinned", json!(true)),
            ("/connection/refresh/status", json!("reported")),
            ("/connection/refresh/tokenType", json!("unrecognized")),
            ("/connection/refresh/dpopKeyStatus", json!("missing")),
            ("/connection/identityState", json!("unverified")),
        ] {
            let (dir, worker, reads) = credential_purpose_fixture();
            let request = model_fixture_request();
            let mut snapshot = model_fixture_snapshot(&request);
            snapshot["connection"]["dpopMode"] = json!("preferred");
            snapshot["connection"]["dpopPinned"] = Value::Null;
            snapshot["connection"]["refresh"] =
                json!({"status":"local_metadata","tokenType":"Bearer","dpopKeyStatus":null});
            worker.accept_snapshot_or_reply(json!({"event":"state","snapshot":snapshot}), &|_| {});
            assert!(worker.model_allowed(&request));
            let before = worker.model.inference_generation();
            *snapshot.pointer_mut(field).unwrap() = value;
            snapshot["revision"] = json!(2);
            worker.accept_snapshot_or_reply(json!({"event":"state","snapshot":snapshot}), &|_| {});
            assert!(worker.model.inference_generation() > before);
            assert!(!worker.model_allowed(&request));
            assert_eq!(reads.load(Ordering::SeqCst), 0);
            drop(worker);
            fs::remove_dir_all(dir).unwrap();
        }
    }
    #[test]
    fn credential_purpose_all_production_context_conditions_still_cancel_inference() {
        for (field, value) in [
            ("/runtime/paused", json!(true)),
            ("/agent/enabled", json!(false)),
            ("/connection/identityState", json!("unverified")),
            ("/runtime/externalProfile/state", json!("blocked")),
            ("/runtime/externalProfile/profile", json!("other")),
            ("/connection/profile", json!("reconnect-required")),
            ("/connection/sharedStorageAccepted", json!(true)),
            ("/connection/independentStorageAccepted", json!(false)),
            ("/connection/refresh/tokenType", json!("Bearer")),
            ("/connection/refresh/dpopKeyStatus", json!("unavailable")),
            ("/connection/refresh/dpopKeyProvider", json!("unknown")),
            ("/connection/refresh/dpopKeySecurityLevel", json!("L2")),
        ] {
            let (dir, worker, reads) = credential_purpose_fixture();
            let request = model_fixture_request();
            let mut snapshot = model_fixture_snapshot(&request);
            worker.accept_snapshot_or_reply(json!({"event":"state","snapshot":snapshot}), &|_| {});
            assert!(worker.model_allowed(&request));
            let before = worker.model.inference_generation();
            *snapshot.pointer_mut(field).unwrap() = value;
            snapshot["revision"] = json!(2);
            worker.accept_snapshot_or_reply(json!({"event":"state","snapshot":snapshot}), &|_| {});
            assert!(worker.model.inference_generation() > before);
            assert!(!worker.model_allowed(&request));
            assert_eq!(reads.load(Ordering::SeqCst), 0);
            drop(worker);
            fs::remove_dir_all(dir).unwrap();
        }
    }
    #[test]
    fn sleep_unknown_sleep_stop_eof_and_full_cancellation_stop_inference_without_reading_keys() {
        for cause in 0..5 {
            let (dir, worker, reads) = credential_purpose_fixture();
            let before = worker.model.inference_generation();
            if cause < 2 {
                let mut snapshot = model_fixture_snapshot(&model_fixture_request());
                if cause == 0 {
                    snapshot["runtime"]["sleeping"] = json!(true);
                } else {
                    snapshot["runtime"]
                        .as_object_mut()
                        .unwrap()
                        .remove("sleeping");
                }
                worker.accept_snapshot_or_reply(
                    json!({"event":"state","snapshot":snapshot}),
                    &|_| {},
                );
            } else if cause == 2 {
                worker.stop().unwrap();
            } else if cause == 3 {
                worker.reader_closed();
            } else {
                worker.model.cancel_all();
            }
            assert!(worker.model.inference_generation() > before);
            assert_eq!(reads.load(Ordering::SeqCst), 0);
            drop(worker);
            fs::remove_dir_all(dir).unwrap();
        }
    }
    #[test]
    fn auth_navigation_uses_current_cached_binding_without_worker_or_vault_requests() {
        struct NoVault;
        impl crate::model::Vault for NoVault {
            fn set(&self, _: &str, _: &[u8]) -> NativeResult<()> {
                panic!("unexpected Vault set")
            }
            fn get(&self, _: &str) -> NativeResult<Vec<u8>> {
                panic!("unexpected Vault get")
            }
            fn delete(&self, _: &str) -> NativeResult<()> {
                panic!("unexpected Vault delete")
            }
        }
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../.local/auth-navigation-unit")
            .join(uuid::Uuid::new_v4().to_string());
        vesivo_core::platform::create_private_dir_all(&dir).unwrap();
        let model = Arc::new(
            ModelStore::open_with_vault(&dir.join("native.sqlite"), Arc::new(NoVault)).unwrap(),
        );
        let w = Worker {
            child: Mutex::new(None),
            stdin: Mutex::new(None),
            pending: Mutex::new(HashMap::new()),
            revision: AtomicU64::new(0),
            stopped: AtomicBool::new(false),
            credential_context: Mutex::new((None, false, 0)),
            auth_navigation: Default::default(),
            model_context: Mutex::new(Value::Null),
            manual_summary: Default::default(),
            organization: Default::default(),
            model_metadata: Mutex::new(Value::Null),
            model_jobs: AtomicUsize::new(0),
            model,
        };
        let mut snapshot = model_fixture_snapshot(&model_fixture_request());
        snapshot["connection"]["attemptId"] = json!("synthetic-attempt-a");
        snapshot["connection"]["sessionId"] = json!("session-a");
        snapshot["connection"]["configState"] = json!("preparing");
        snapshot["connection"]["oauthState"] = json!("waiting_browser");
        snapshot["connection"]["canOpenBrowser"] = json!(true);
        w.update_credential_context(&snapshot);
        assert!(matches!(
            w.current_feishu_page(),
            Some(crate::lifecycle::FeishuPage::Setup(_))
        ));
        let generation = w.auth_navigation_window(false).unwrap();
        assert!(w.auth_navigation_current(&generation));
        w.close_auth_navigation(None);
        snapshot["revision"] = json!(2);
        snapshot["connection"]["oauthState"] = json!("cancelled");
        w.update_credential_context(&snapshot);
        assert!(w.current_feishu_page().is_none());
        assert!(!w.auth_navigation_current(&generation));
        snapshot["revision"] = json!(3);
        snapshot["connection"]["attemptId"] = json!("synthetic-attempt-b");
        snapshot["connection"]["sessionId"] = json!("session-b");
        snapshot["connection"]["configState"] = json!("ready");
        snapshot["connection"]["oauthState"] = json!("polling");
        w.update_credential_context(&snapshot);
        assert!(
            w.auth_navigation_window(true).is_err(),
            "an existing old label cannot become the new attempt"
        );
        let current = w.auth_navigation_window(false).unwrap();
        assert!(w.auth_navigation_current(&current));
        let mut stale = snapshot.clone();
        stale["revision"] = json!(2);
        stale["connection"]["attemptId"] = json!("synthetic-attempt-a");
        stale["connection"]["oauthState"] = json!("complete");
        w.update_credential_context(&stale);
        assert!(
            matches!(w.current_feishu_page(), Some(crate::lifecycle::FeishuPage::Login(id)) if id == "session-b")
        );
        assert!(!w.auth_navigation_current(&generation));
        snapshot["revision"] = json!(4);
        snapshot["connection"]["independentStorageAccepted"] = json!(false);
        w.update_credential_context(&snapshot);
        assert!(w.current_feishu_page().is_none());
        assert!(!w.auth_navigation_current(&current));
        assert!(w.pending.lock().unwrap().is_empty());
        drop(w);
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn native_task_snapshot_routes_replies_work_reviews_and_both_learning_triggers() {
        use crate::protocol::ModelPurpose::*;
        for (task, expected) in [
            (json!({"businessKey":"inbox:ev"}), Reply),
            (json!({"businessKey":"commitment:ev"}), Task),
            (json!({"businessKey":"review:ev","review":{}}), Review),
            (json!({"learning":{"manual":true}}), Learning),
            (json!({"learning":{"manual":false}}), Learning),
        ] {
            assert_eq!(task_purpose(&task), expected);
        }
    }

    #[test]
    fn native_model_context_rejects_stale_policy_account_task_and_conversation_state() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../.local/native-context-unit")
            .join(uuid::Uuid::new_v4().to_string());
        vesivo_core::platform::create_private_dir_all(&dir).unwrap();
        // Empty metadata only: this check never accesses SystemVault / Keychain.
        let model = Arc::new(ModelStore::open(&dir).unwrap());
        let r = model_fixture_request();
        let snapshot = model_fixture_snapshot(&r);
        let w = Worker {
            child: Mutex::new(None),
            stdin: Mutex::new(None),
            pending: Mutex::new(HashMap::new()),
            revision: AtomicU64::new(0),
            stopped: AtomicBool::new(false),
            credential_context: Mutex::new((None, false, 0)),
            auth_navigation: Default::default(),
            model_context: Mutex::new(Value::Null),
            manual_summary: Default::default(),
            organization: Default::default(),
            model_metadata: Mutex::new(Value::Null),
            model_jobs: AtomicUsize::new(0),
            model,
        };
        w.update_credential_context(&snapshot);
        assert!(w.model_allowed(&r));
        for (thread, until, allowed) in [
            (json!("omt_a"), json!(1_800_000), true),
            (json!("omt_a"), Value::Null, false),
            (json!("omt_a"), json!(-1), false),
            (json!("other"), json!(1_800_000), false),
            (Value::Null, json!(1_800_000), false),
        ] {
            let mut scoped = snapshot.clone();
            scoped["agent"]["tasks"][0]["threadId"] = thread;
            scoped["chats"][0]["chatType"] = json!("group");
            scoped["chats"][0]["takenOver"] = json!(true);
            scoped["agent"]["policies"][0]["takenOver"] = json!(true);
            scoped["agent"]["policies"][0]["autoUntil"] = until;
            *w.model_context.lock().unwrap() = scoped;
            assert_eq!(w.model_allowed(&r), allowed);
        }
        for (path, v) in [
            ("/runtime/paused", json!(true)),
            ("/runtime/sleeping", json!(true)),
            ("/runtime/externalProfile/state", json!("blocked")),
            ("/runtime/externalProfile/profile", json!("unknown")),
            ("/connection/profile", json!("reconnect-required")),
            ("/connection/independentStorageAccepted", json!(false)),
            ("/connection/sharedStorageAccepted", json!(true)),
            ("/connection/refresh/tokenType", json!("Bearer")),
            ("/connection/refresh/dpopKeyStatus", json!("unavailable")),
            (
                "/connection/refresh/dpopKeyProvider",
                json!("macos-keychain"),
            ),
            ("/connection/refresh/dpopKeySecurityLevel", json!("L1")),
            ("/connection/identityState", json!("unverified")),
            ("/agent/enabled", json!(false)),
            ("/agent/modelFingerprint", json!("c".repeat(64))),
            ("/agent/policies/0/version", json!(2)),
            ("/agent/policies/0/accountKey", json!("c".repeat(64))),
            ("/agent/policies/0/takenOver", json!(true)),
            ("/agent/policies/0/readBlocked", json!(true)),
            ("/agent/policies/0/expiresAtMs", json!(1)),
            ("/agent/tasks/0/status", json!("cancelled")),
            ("/chats/0/selected", json!(false)),
            ("/chats/0/decision", json!("revoked")),
            ("/chats/0/expiresAtMs", json!(1)),
        ] {
            let mut s = snapshot.clone();
            *s.pointer_mut(path).unwrap() = v;
            *w.model_context.lock().unwrap() = s;
            assert!(!w.model_allowed(&r), "context accepted {path}");
        }
        *w.model_context.lock().unwrap() = snapshot.clone();
        // An explicit handoff keeps the inbox policy's read-only
        // task route. All model and grant checks still apply to every attempt.
        let mut extract = r.clone();
        extract.tools.clear();
        assert!(extract.validate().is_err());
        let input = r#"{"messages":[{"id":1,"text":"我明天整理日报","candidate":true}],"open":[]}"#;
        extract.messages = serde_json::from_value(json!([
          {"role":"system","content":vesivo_core::TASK_EXTRACTION_PROMPT},
          {"role":"user","content":input}]))
        .unwrap();
        extract.validate().unwrap();
        assert!(!w.model_allowed(&extract));
        let mut context = snapshot.clone();
        context["chats"][0]["takenOver"] = json!(true);
        context["readGrants"] = json!([{"grantId":"extract-grant","scope":"global","automatic":true,
            "collectionPaused":false,"expiresAtMs":null,"maxWindowsPerChat":null,"decision":"allowed","chatIds":[r.chat_id]}]);
        let policy = &mut context["agent"]["policies"][0];
        policy["takenOver"] = json!(true);
        policy["readGrantId"] = json!("extract-grant");
        policy["inherited"] = json!(true);
        policy["draftOnly"] = json!(true);
        policy["actions"] = json!(["reply"]);
        policy["expiresAtMs"] = Value::Null;
        context["agent"]["taskExtraction"] = json!({"generation":"gen1","grantId":"extract-grant","modelFingerprint":r.model_fingerprint});
        let task = &mut context["agent"]["tasks"][0];
        task["businessKey"] = json!("extract:job");
        task["steps"] = json!([{"stepId":r.call_id,"name":"model","status":"running"}]);
        task["extraction"] = json!({"generation":"gen1","grantId":"extract-grant","inputHash":vesivo_core::sha256(input)});
        *w.model_context.lock().unwrap() = context.clone();
        assert!(w.model_allowed(&extract));
        assert!(matches!(
            w.model_purpose(&extract),
            Some(crate::protocol::ModelPurpose::Task)
        ));
        assert!(!w.model_allowed(&r));
        let mut tampered = extract.clone();
        tampered.messages[1].content = Some("other".to_owned());
        assert!(!w.model_allowed(&tampered));
        for (path, value) in [
            ("/agent/taskExtraction", Value::Null),
            ("/agent/tasks/0/steps/0/stepId", json!("different")),
            ("/agent/taskExtraction/generation", json!("later")),
            ("/agent/policies/0/draftOnly", json!(false)),
            ("/readGrants/0/collectionPaused", json!(true)),
            ("/readGrants/0/decision", json!("denied")),
            ("/agent/policies/0/modelConsent", json!(false)),
            ("/agent/policies/0/readGrantId", json!("other")),
            ("/agent/tasks/0/businessKey", json!("inbox:test")),
        ] {
            let mut changed = context.clone();
            *changed.pointer_mut(path).unwrap() = value;
            *w.model_context.lock().unwrap() = changed;
            assert!(!w.model_allowed(&extract), "allowed {path}");
        }
        let mut studying = snapshot.clone();
        studying["agent"]["policies"][0]["takenOver"] = json!(true);
        studying["chats"][0]["takenOver"] = json!(true);
        let mut analysis = r.clone();
        analysis.tools = vec![crate::agent_model::Tool {
            name: "memory_search".into(),
            description: "read only".into(),
            parameters: json!({}),
        }];
        studying["agent"]["learning"] =
            json!({"generation":"study","enabled":true,"modelFingerprint":r.model_fingerprint});
        studying["agent"]["tasks"][0]["learning"] =
            json!({"generation":"study","modelFingerprint":r.model_fingerprint});
        *w.model_context.lock().unwrap() = studying.clone();
        assert!(w.model_allowed(&analysis));
        analysis.tools[0].name = "messages_reply".into();
        assert!(!w.model_allowed(&analysis));
        analysis.tools[0].name = "memory_search".into();
        studying["agent"]["enabled"] = json!(false);
        *w.model_context.lock().unwrap() = studying;
        assert!(!w.model_allowed(&analysis));
        *w.model_context.lock().unwrap() = snapshot.clone();
        let mut older = snapshot.clone();
        older["revision"] = json!(0);
        older["agent"]["enabled"] = json!(false);
        w.update_credential_context(&older);
        assert!(w.model_allowed(&r));
        drop(w);
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn api_local_diagnostic_actual_jsonl_cancel_snapshot_arrives_before_vault_release() {
        use crate::{
            agent_model::{ApiLocalDiagnostic, ApiLocalStage, ApiTermination},
            model::Vault,
            protocol::ModelSave,
        };
        struct BlockingVault {
            entered: Mutex<Option<mpsc::Sender<()>>>,
            release: Mutex<mpsc::Receiver<()>>,
        }
        impl Vault for BlockingVault {
            fn set(&self, _: &str, _: &[u8]) -> NativeResult<()> {
                Ok(())
            }
            fn delete(&self, _: &str) -> NativeResult<()> {
                Ok(())
            }
            fn get(&self, _: &str) -> NativeResult<Vec<u8>> {
                if let Some(tx) = self.entered.lock().unwrap().take() {
                    tx.send(()).unwrap();
                }
                self.release
                    .lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(5))
                    .map_err(|_| NativeError::new("auth", "synthetic Vault wait ended"))?;
                Ok(b"CANARY-valid-synthetic-key".to_vec())
            }
        }
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../.local/native-api-stage-jsonl")
            .join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(&root).unwrap();
        let root = fs::canonicalize(root).unwrap();
        let resources = root.join("resources");
        let data = root.join("data");
        for path in [
            resources.join("runtime"),
            resources.join("cli"),
            resources.join("worker/src/client"),
            data.clone(),
        ] {
            fs::create_dir_all(path).unwrap();
        }
        fs::set_permissions(&data, fs::Permissions::from_mode(0o700)).unwrap();
        let node = resources.join("runtime/node");
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../.local/test-v4/runtime/node"),
            &node,
        )
        .unwrap();
        let cli = resources.join("cli/lark-cli");
        fs::write(&cli, b"synthetic CLI placeholder; never executed").unwrap();
        for name in ["native-model.mjs", "schema.mjs"] {
            fs::copy(
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../src/client")
                    .join(name),
                resources.join("worker/src/client").join(name),
            )
            .unwrap();
        }
        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let store = Arc::new(
            ModelStore::open_with_vault(
                &data.join("native.sqlite"),
                Arc::new(BlockingVault {
                    entered: Mutex::new(Some(entered_tx)),
                    release: Mutex::new(release_rx),
                }),
            )
            .unwrap(),
        );
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        store
            .save(ModelSave {
                models: Default::default(),
                protocol: "openai-responses".into(),
                endpoint: format!("http://{}/v1", listener.local_addr().unwrap()),
                model: "fixture-model".into(),
                api_key: Some("fixture-key".into()),
            })
            .unwrap();
        let mut request = model_fixture_request();
        request.timeout_ms = 5000;
        request.model_fingerprint = store.fingerprint().unwrap().unwrap();
        let snapshot = model_fixture_snapshot(&request);
        let fixture = resources.join("worker/src/client/worker.mjs");
        let script=r#"import{createInterface}from'node:readline';
import{NativeModel}from'./native-model.mjs';
const snapshot=SNAPSHOT;const request=REQUEST;const replies=[],diagnostics=[],settled=[];let metadataChanges=0;
const model=new NativeModel(event=>process.stdout.write(JSON.stringify(event)+'\n'));
const abort=new AbortController();
createInterface({input:process.stdin}).on('line',line=>{
 const r=JSON.parse(line);
 if(r.nativeModelReply){replies.push(r.nativeModelReply);model.receive(r.nativeModelReply);return;}
 if(r.method==='native.modelChanged')metadataChanges++;
 if(r.method==='start'){
  process.stdout.write(JSON.stringify({event:'state',snapshot})+'\n');
  model.complete(request,{signal:abort.signal,onLocalDiagnostic:value=>diagnostics.push(value)}).then(value=>settled.push(value));
 }
 if(r.method==='cancel')abort.abort();
 if(r.method==='runtime.shutdown')model.close();
 process.stdout.write(JSON.stringify({requestId:r.requestId,revision:1,ok:true,data:r.method==='probe'?{replies,diagnostics,settled,pending:model.pending.size,metadataChanges}:snapshot})+'\n');
});"#.replace("SNAPSHOT",&snapshot.to_string()).replace("REQUEST",&serde_json::to_string(&request).unwrap());
        fs::write(&fixture, script).unwrap();
        let worker = Worker::start_legacy_fixture(
            Assets {
                node: node.clone(),
                cli,
                worker: fixture,
            },
            &data,
            store.clone(),
            Arc::new(|_| {}),
        )
        .unwrap();
        worker.sync_model_metadata().unwrap();
        let initial =
            worker.internal("probe", json!({}), None).unwrap()["data"]["metadataChanges"].clone();
        worker.internal("start", json!({}), None).unwrap();
        let entered = entered_rx.recv_timeout(Duration::from_secs(2)).is_ok();
        worker.internal("cancel", json!({}), None).unwrap();
        let until = Instant::now() + Duration::from_secs(1);
        let mut observed = json!({});
        while Instant::now() < until {
            observed = worker.internal("probe", json!({}), None).unwrap()["data"].clone();
            if observed["replies"].as_array().is_some_and(|a| a.len() >= 2)
                && observed["diagnostics"]
                    .as_array()
                    .is_some_and(|a| a.len() == 1)
                && observed["settled"].as_array().is_some_and(|a| a.len() == 1)
            {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        let lease_held = store.api_credential_read_pending();
        let _ = release_tx.send(());
        let until = Instant::now() + Duration::from_secs(2);
        while store.api_credential_read_pending() && Instant::now() < until {
            thread::sleep(Duration::from_millis(1));
        }
        let lease_released = !store.api_credential_read_pending();
        let stopped = worker.stop();
        let expected = json!(ApiLocalDiagnostic {
            stage: ApiLocalStage::VaultCall,
            termination: ApiTermination::Stopped
        });
        let replies = observed["replies"].as_array().unwrap();
        assert!(entered && lease_held && lease_released);
        let diagnostic = replies
            .iter()
            .find(|r| r.get("ok").is_none())
            .expect("cancel snapshot missing");
        assert_eq!(diagnostic.as_object().unwrap().len(), 2);
        assert_eq!(diagnostic["callId"], request.call_id);
        assert_eq!(diagnostic["apiLocalDiagnostic"], expected);
        let terminal = replies
            .iter()
            .find(|r| r["ok"] == false)
            .expect("ordinary cancellation reply missing");
        assert_eq!(terminal["error"]["kind"], "process");
        assert_eq!(terminal["apiLocalDiagnostic"], expected);
        assert_eq!(observed["diagnostics"], json!([expected]));
        assert_eq!(observed["settled"][0]["error"]["kind"], "process");
        assert_eq!(observed["pending"], 0);
        assert_eq!(
            observed["metadataChanges"], initial,
            "diagnostic caused metadata update"
        );
        assert!(!observed.to_string().contains("CANARY"));
        assert!(matches!(listener.accept(),Err(e) if e.kind()==std::io::ErrorKind::WouldBlock));
        assert_eq!(worker.model_jobs.load(Ordering::SeqCst), 0);
        stopped.unwrap();
        println!(
            "synthetic_api_local_jsonl real_native_model=true cancel_snapshot_two_keys=true before_vault_release=true callback_once=true completion_stays_process=true ordinary_reply=true no_metadata_change=true late_key_http=0 sdk_keychain=0"
        );
        drop(worker);
        drop(store);
        fs::remove_dir_all(root).unwrap();
    }
    #[cfg(target_os = "macos")]
    #[test]
    fn actual_private_model_bridge_replies_before_blocked_vault_release() {
        use crate::{model::Vault, protocol::ModelSave};
        struct BlockingVault {
            entered: Mutex<Option<mpsc::Sender<()>>>,
            release: Mutex<mpsc::Receiver<()>>,
        }
        impl Vault for BlockingVault {
            fn set(&self, _: &str, _: &[u8]) -> NativeResult<()> {
                Ok(())
            }
            fn delete(&self, _: &str) -> NativeResult<()> {
                Ok(())
            }
            fn get(&self, _: &str) -> NativeResult<Vec<u8>> {
                if let Some(tx) = self.entered.lock().unwrap().take() {
                    tx.send(()).unwrap();
                }
                self.release
                    .lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(5))
                    .map_err(|_| NativeError::new("auth", "synthetic Vault wait ended"))?;
                Ok(b"synthetic-valid-api-key".to_vec())
            }
        }
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../.local/native-credential-bridge")
            .join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(&root).unwrap();
        let root = fs::canonicalize(root).unwrap();
        let resources = root.join("resources");
        let data = root.join("data");
        for path in [
            resources.join("runtime"),
            resources.join("cli"),
            resources.join("worker/src/client"),
            data.clone(),
        ] {
            fs::create_dir_all(path).unwrap();
        }
        fs::set_permissions(&data, fs::Permissions::from_mode(0o700)).unwrap();
        let node = resources.join("runtime/node");
        // Only the existing project Node cache is copied; no installed SDK or
        // real CLI is executed. Keep ExternalRuntime's exact resource layout.
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../.local/test-v4/runtime/node"),
            &node,
        )
        .unwrap();
        let cli = resources.join("cli/lark-cli");
        fs::write(&cli, b"synthetic CLI placeholder; never executed").unwrap();
        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let store = Arc::new(
            ModelStore::open_with_vault(
                &data.join("native.sqlite"),
                Arc::new(BlockingVault {
                    entered: Mutex::new(Some(entered_tx)),
                    release: Mutex::new(release_rx),
                }),
            )
            .unwrap(),
        );
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        store
            .save(ModelSave {
                models: Default::default(),
                protocol: "openai-responses".into(),
                endpoint: format!("http://{}/v1", listener.local_addr().unwrap()),
                model: "fixture-model".into(),
                api_key: Some("fixture-private-key".into()),
            })
            .unwrap();
        let mut request = model_fixture_request();
        request.timeout_ms = 1000;
        request.model_fingerprint = store.fingerprint().unwrap().unwrap();
        let snapshot = model_fixture_snapshot(&request);
        let fixture = resources.join("worker/src/client/worker.mjs");
        let script=r#"import{createInterface}from'node:readline';const snapshot=SNAPSHOT;const request=REQUEST;let reply=null;createInterface({input:process.stdin}).on('line',line=>{const r=JSON.parse(line);if(r.nativeModelReply){reply=r.nativeModelReply;return;}if(r.method==='start'){process.stdout.write(JSON.stringify({event:'state',snapshot})+'\n');process.stdout.write(JSON.stringify({event:'model',request})+'\n');}process.stdout.write(JSON.stringify({requestId:r.requestId,revision:1,ok:true,data:r.method==='probe'?{reply}:snapshot})+'\n');});"#.replace("SNAPSHOT",&snapshot.to_string()).replace("REQUEST",&serde_json::to_string(&request).unwrap());
        fs::write(&fixture, script).unwrap();
        let worker = Worker::start_legacy_fixture(
            Assets {
                node: node.clone(),
                cli,
                worker: fixture,
            },
            &data,
            store.clone(),
            Arc::new(|_| {}),
        )
        .unwrap();
        // Match real bootstrap: ready API metadata is already injected. The
        // credential timeout must not manufacture a readiness-change RPC.
        worker.sync_model_metadata().unwrap();
        let started = Instant::now();
        worker.internal("start", json!({}), None).unwrap();
        let entered = entered_rx.recv_timeout(Duration::from_secs(2)).is_ok();
        let until = started + Duration::from_millis(1500);
        let mut reply = Value::Null;
        while Instant::now() < until {
            reply = worker.internal("probe", json!({}), None).unwrap()["data"]["reply"].clone();
            if !reply.is_null() {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        let elapsed = started.elapsed();
        let lease_held = store.api_credential_read_pending();
        // Leave the valid policy/fingerprint/current context in place while
        // releasing a valid late key; count real loopback transport starts.
        let _ = release_tx.send(());
        let until = Instant::now() + Duration::from_secs(2);
        while store.api_credential_read_pending() && Instant::now() < until {
            thread::sleep(Duration::from_millis(1));
        }
        let lease_released = !store.api_credential_read_pending();
        let mut connections = 0;
        let until = Instant::now() + Duration::from_millis(100);
        while Instant::now() < until {
            match listener.accept() {
                Ok((stream, _)) => {
                    connections += 1;
                    drop(stream);
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(1))
                }
                Err(_) => panic!("synthetic listener failed"),
            }
        }
        let stopped = worker.stop();
        assert!(entered && lease_held && lease_released);
        assert!(elapsed < Duration::from_millis(1500));
        assert!(
            reply["callId"] == request.call_id
                && reply["ok"] == false
                && reply["error"]["kind"] == "auth",
            "Worker did not deliver the credential failure before release"
        );
        assert!(!reply.to_string().contains("synthetic-valid-api-key"));
        assert_eq!(connections, 0, "valid late key started an HTTP connection");
        stopped.unwrap();
        println!(
            "synthetic_worker_credential_reply elapsed_ms={} reply_auth_before_release=true lease_released_after_read=true valid_late_key_http_connections={connections} sdk_keychain=0 node_sha256={:x}",
            elapsed.as_millis(),
            Sha256::digest(fs::read(node).unwrap())
        );
        drop(worker);
        drop(store);
        fs::remove_dir_all(root).unwrap();
    }
    #[cfg(target_os = "macos")]
    #[test]
    fn unavailable_codex_detection_preserves_api_restart_and_http_tool_bridge() {
        use crate::{model::Vault, protocol::ModelSave};
        use std::net::TcpListener;

        #[derive(Default)]
        struct MemoryVault {
            values: Mutex<HashMap<String, Vec<u8>>>,
            writes: AtomicUsize,
            reads: AtomicUsize,
        }
        impl Vault for MemoryVault {
            fn set(&self, account: &str, value: &[u8]) -> NativeResult<()> {
                self.writes.fetch_add(1, Ordering::SeqCst);
                self.values
                    .lock()
                    .unwrap()
                    .insert(account.into(), value.to_vec());
                Ok(())
            }
            fn get(&self, account: &str) -> NativeResult<Vec<u8>> {
                self.reads.fetch_add(1, Ordering::SeqCst);
                Ok(self.values.lock().unwrap().get(account).unwrap().clone())
            }
            fn delete(&self, _: &str) -> NativeResult<()> {
                panic!("this fixture never deletes a credential");
            }
        }

        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../.local/api-without-codex-fixtures")
            .join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(&root).unwrap();
        let root = fs::canonicalize(root).unwrap();
        let data = root.join("data");
        fs::create_dir(&data).unwrap();
        fs::set_permissions(&data, fs::Permissions::from_mode(0o700)).unwrap();
        let missing = root.join("not-installed/codex");
        let missing_home = root.join("not-installed/home");
        let inject_missing = |store: &mut ModelStore| {
            // The existing test-only installation override enters the same
            // detect() used by model.codex.detect, without statting the real SDK.
            Arc::get_mut(&mut store.codex).unwrap().fixture =
                Some((missing.clone(), missing_home.clone()));
            assert_eq!(store.codex.detect(), json!({"installations": []}));
        };
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let endpoint = format!("http://{}/v1", listener.local_addr().unwrap());
        let (requests_tx, requests_rx) = mpsc::channel();
        let vault = Arc::new(MemoryVault::default());
        let mut initial =
            ModelStore::open_with_vault(&data.join("native.sqlite"), vault.clone()).unwrap();
        inject_missing(&mut initial);
        assert!(initial.metadata().unwrap().is_null());
        initial
            .save(ModelSave {
                models: Default::default(),
                protocol: "openai-responses".into(),
                endpoint: endpoint.clone(),
                model: "synthetic-api-model".into(),
                api_key: Some("CANARY-synthetic-api-key".into()),
            })
            .unwrap();
        let saved = initial.saved().unwrap().unwrap();
        let fingerprint = initial.fingerprint().unwrap();
        let metadata = initial.metadata().unwrap();
        assert_eq!(metadata["ready"], true);
        assert_eq!(initial.codex.detect(), json!({"installations": []}));
        assert_eq!(initial.metadata().unwrap(), metadata);
        drop(initial);
        let mut restored =
            ModelStore::open_with_vault(&data.join("native.sqlite"), vault.clone()).unwrap();
        inject_missing(&mut restored);
        assert_eq!(restored.fingerprint().unwrap(), fingerprint);
        assert_eq!(restored.saved().unwrap().unwrap().account, saved.account);
        assert_eq!(restored.metadata().unwrap(), metadata);
        restored
            .save(ModelSave {
                models: Default::default(),
                protocol: "openai-responses".into(),
                endpoint,
                model: "synthetic-api-model".into(),
                api_key: None,
            })
            .unwrap();
        assert_eq!(restored.saved().unwrap().unwrap().account, saved.account);
        assert_eq!(vault.writes.load(Ordering::SeqCst), 1);
        assert_eq!(vault.reads.load(Ordering::SeqCst), 0);
        let store = Arc::new(restored);

        let resources = root.join("resources");
        for directory in ["runtime", "cli", "worker/src/client"] {
            fs::create_dir_all(resources.join(directory)).unwrap();
        }
        let node = resources.join("runtime/node");
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../.local/test-v4/runtime/node"),
            &node,
        )
        .unwrap();
        let lock: Value = serde_json::from_str(RUNTIME_LOCK).unwrap();
        assert_eq!(
            format!("{:x}", Sha256::digest(fs::read(&node).unwrap())),
            lock["binary"]["sha256"]
        );
        let cli = resources.join("cli/lark-cli");
        fs::write(&cli, b"synthetic CLI placeholder; never executed").unwrap();
        for name in ["native-model.mjs", "schema.mjs"] {
            fs::copy(
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../src/client")
                    .join(name),
                resources.join("worker/src/client").join(name),
            )
            .unwrap();
        }
        let mut request = model_fixture_request();
        request.call_id = "synthetic-api-first".into();
        request.model_fingerprint = store.fingerprint().unwrap().unwrap();
        request.messages[0].content = Some("Find the violet-pebble synthetic memory.".into());
        request.tools = serde_json::from_value(json!([{
            "name":"memory_search","description":"Search the synthetic local fixture",
            "parameters":{"type":"object","properties":{"query":{"type":"string"}},"required":["query"],"additionalProperties":false}
        }])).unwrap();
        let snapshot = model_fixture_snapshot(&request);
        let fixture = resources.join("worker/src/client/worker.mjs");
        let script = r#"import{createInterface}from'node:readline';
import{NativeModel}from'./native-model.mjs';
const snapshot=SNAPSHOT,request=REQUEST;
const state={results:[],toolExecutions:0,done:false,failed:false};
const model=new NativeModel(value=>process.stdout.write(JSON.stringify(value)+'\n'));
async function run(){
 const first=await model.complete(request);state.results.push(first);
 if(first.ok!==true)throw Error('first_failed');
 const call=first.message.toolCalls?.[0];
 if(first.message.toolCalls.length!==1||call.name!=='memory_search'||call.arguments.query!=='violet-pebble')throw Error('unexpected_tool');
 // Synthetic tool execution only; this is not product memory-store acceptance.
 const memories=[{query:'violet-pebble',text:'violet-pebble result'}];
 const result={matches:memories.filter(row=>row.query===call.arguments.query).map(row=>({text:row.text}))};
 state.toolExecutions++;
 const second={...request,callId:'synthetic-api-second',messages:[...request.messages,first.message,{role:'tool',content:JSON.stringify(result),toolCallId:call.id}]};
 state.results.push(await model.complete(second));state.done=true;
}
createInterface({input:process.stdin}).on('line',line=>{
 const value=JSON.parse(line);
 if(value.nativeModelReply){model.receive(value.nativeModelReply);return;}
 if(value.method==='start'){
  process.stdout.write(JSON.stringify({event:'state',snapshot})+'\n');
  run().catch(()=>{state.failed=true;state.done=true;});
 }
 if(value.method==='runtime.shutdown')model.close();
 process.stdout.write(JSON.stringify({requestId:value.requestId,revision:1,ok:true,data:value.method==='probe'?{...state,pending:model.pending.size}:snapshot})+'\n');
});"#.replace("SNAPSHOT", &snapshot.to_string()).replace("REQUEST", &serde_json::to_string(&request).unwrap());
        fs::write(&fixture, script).unwrap();
        let worker = Worker::start_legacy_fixture(
            Assets {
                node,
                cli,
                worker: fixture,
            },
            &data,
            store.clone(),
            Arc::new(|_| {}),
        )
        .unwrap();
        worker.sync_model_metadata().unwrap();
        // Start the request deadline after preparing and verifying the runtime.
        let server = thread::spawn(move || {
            let bodies = [
                r#"{"status":"completed","output":[{"type":"function_call","call_id":"synthetic-memory-call","name":"memory_search","arguments":"{\"query\":\"violet-pebble\"}"}],"usage":{"input_tokens":10,"output_tokens":4,"total_tokens":14}}"#,
                r#"{"status":"completed","output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":"Saved synthetic memory: violet-pebble result."}]}],"usage":{"input_tokens":20,"output_tokens":5,"total_tokens":25}}"#,
            ];
            let until = Instant::now() + Duration::from_secs(15);
            for body in bodies {
                let mut connection = loop {
                    match listener.accept() {
                        Ok((connection, _)) => break connection,
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                            assert!(Instant::now() < until, "local HTTP request missing");
                            thread::sleep(Duration::from_millis(5));
                        }
                        Err(_) => panic!("local HTTP accept failed"),
                    }
                };
                // On macOS an accepted socket may inherit O_NONBLOCK. The
                // bounded read below must wait for the request after accept.
                connection.set_nonblocking(false).unwrap();
                connection
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut bytes = Vec::new();
                let mut chunk = [0u8; 4096];
                let payload = loop {
                    let count = connection.read(&mut chunk).unwrap();
                    assert!(count > 0 && bytes.len() + count <= 65536);
                    bytes.extend_from_slice(&chunk[..count]);
                    if let Some(end) = bytes.windows(4).position(|p| p == b"\r\n\r\n") {
                        let headers = String::from_utf8_lossy(&bytes[..end]);
                        let length: usize = headers
                            .lines()
                            .find_map(|line| {
                                line.to_ascii_lowercase()
                                    .strip_prefix("content-length:")
                                    .and_then(|value| value.trim().parse().ok())
                            })
                            .unwrap();
                        if bytes.len() >= end + 4 + length {
                            assert!(headers.starts_with("POST /v1/responses "));
                            assert!(
                                headers
                                    .to_ascii_lowercase()
                                    .contains("authorization: bearer canary-synthetic-api-key")
                            );
                            break serde_json::from_slice::<Value>(
                                &bytes[end + 4..end + 4 + length],
                            )
                            .unwrap();
                        }
                    }
                };
                requests_tx.send(payload).unwrap();
                write!(connection, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            }
        });
        worker.internal("start", json!({}), None).unwrap();
        let until = Instant::now() + Duration::from_secs(8);
        let mut result = Value::Null;
        while Instant::now() < until {
            result = worker.internal("probe", json!({}), None).unwrap()["data"].clone();
            if result["done"] == true {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        worker.stop().unwrap();
        assert_eq!(result["done"], true);
        assert_eq!(result["failed"], false);
        assert_eq!(result["pending"], 0);
        assert_eq!(result["toolExecutions"], 1);
        assert_eq!(result["results"].as_array().unwrap().len(), 2);
        for (index, usage) in [
            (
                0,
                json!({"promptTokens":10,"completionTokens":4,"totalTokens":14}),
            ),
            (
                1,
                json!({"promptTokens":20,"completionTokens":5,"totalTokens":25}),
            ),
        ] {
            assert_eq!(result["results"][index]["ok"], true);
            for key in ["promptTokens", "completionTokens", "totalTokens"] {
                assert_eq!(result["results"][index]["usage"][key], usage[key]);
            }
        }
        assert_eq!(
            result["results"][1]["message"]["content"],
            "Saved synthetic memory: violet-pebble result."
        );
        assert!(!result.to_string().contains("CANARY"));
        assert_eq!(vault.writes.load(Ordering::SeqCst), 1);
        assert_eq!(vault.reads.load(Ordering::SeqCst), 2);
        assert_eq!(store.codex.detect(), json!({"installations": []}));
        let first = requests_rx.recv_timeout(Duration::from_secs(1)).unwrap();
        let second = requests_rx.recv_timeout(Duration::from_secs(1)).unwrap();
        assert_eq!(first["model"], "synthetic-api-model");
        assert_eq!(second["input"][1]["call_id"], "synthetic-memory-call");
        assert_eq!(second["input"][2]["type"], "function_call_output");
        assert_eq!(second["input"][2]["call_id"], "synthetic-memory-call");
        assert!(
            second["input"][2]["output"]
                .as_str()
                .unwrap()
                .contains("violet-pebble result")
        );
        assert!(requests_rx.try_recv().is_err());
        server.join().unwrap();
        assert!(!missing.exists() && !missing_home.exists());
        println!(
            "simulated_codex_unavailable detect_empty=true api_save_restore=true blank_key_reused=true production_native_jsonl=true local_http_rounds=2 synthetic_memory_tools=1 sdk_keychain_external_provider=0"
        );
        drop(worker);
        drop(store);
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn actual_private_model_bridge_keeps_worker_requests_responsive() {
        use crate::{model::Vault, protocol::ModelSave};
        use std::net::TcpListener;
        #[derive(Default)]
        struct MemoryVault(Mutex<HashMap<String, Vec<u8>>>);
        impl Vault for MemoryVault {
            fn set(&self, a: &str, k: &[u8]) -> NativeResult<()> {
                self.0.lock().unwrap().insert(a.into(), k.to_vec());
                Ok(())
            }
            fn get(&self, a: &str) -> NativeResult<Vec<u8>> {
                Ok(self.0.lock().unwrap().get(a).unwrap().clone())
            }
            fn delete(&self, a: &str) -> NativeResult<()> {
                self.0.lock().unwrap().remove(a);
                Ok(())
            }
        }
        let assets =
            legacy_fixture(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../.local/test-v4"))
                .unwrap();
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../.local/native-bridge-unit")
            .join(uuid::Uuid::new_v4().to_string());
        vesivo_core::platform::create_private_dir_all(&dir).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}/v1", listener.local_addr().unwrap());
        let (seen_tx, seen_rx) = mpsc::channel();
        let server = thread::spawn(move || {
            let (mut c, _) = listener.accept().unwrap();
            c.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
            let mut data = Vec::new();
            let mut chunk = [0; 8192];
            loop {
                let n = c.read(&mut chunk).unwrap();
                assert!(n > 0);
                data.extend_from_slice(&chunk[..n]);
                if let Some(i) = data.windows(4).position(|b| b == b"\r\n\r\n") {
                    let h = String::from_utf8_lossy(&data[..i]);
                    let len = h
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .and_then(|s| s.trim().parse::<usize>().ok())
                        })
                        .unwrap_or(0);
                    if data.len() >= i + 4 + len {
                        break;
                    }
                }
            }
            seen_tx.send(()).unwrap();
            thread::sleep(Duration::from_millis(400));
            let body = r#"{"status":"completed","output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":"Selected document result."}]}],"usage":{"total_tokens":5}}"#;
            write!(c,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
        });
        let store = Arc::new(
            ModelStore::open_with_vault(
                &dir.join("native.sqlite"),
                Arc::new(MemoryVault::default()),
            )
            .unwrap(),
        );
        store
            .save(ModelSave {
                models: Default::default(),
                protocol: "openai-responses".into(),
                endpoint,
                model: "native-only-model".into(),
                api_key: Some("native-only-key".into()),
            })
            .unwrap();
        let mut request = model_fixture_request();
        request.model_fingerprint = store.fingerprint().unwrap().unwrap();
        let snapshot = model_fixture_snapshot(&request);
        // Match the production sandbox's resource layout without modifying bundled assets.
        let resources = fs::canonicalize(&dir).unwrap().join("resources");
        for directory in ["runtime", "cli", "worker/src/client"] {
            fs::create_dir_all(resources.join(directory)).unwrap();
        }
        let node = resources.join("runtime/node");
        let cli = resources.join("cli/lark-cli");
        fs::copy(assets.node, &node).unwrap();
        fs::copy(assets.cli, &cli).unwrap();
        let fixture = resources.join("worker/src/client/worker.mjs");
        let script=r#"import{createInterface}from'node:readline';const snapshot=SNAPSHOT;const request=REQUEST;let reply=null;createInterface({input:process.stdin}).on('line',line=>{const r=JSON.parse(line);if(r.nativeModelReply){reply=r.nativeModelReply;return;}if(r.method==='start'){process.stdout.write(JSON.stringify({event:'state',snapshot})+'\n');process.stdout.write(JSON.stringify({event:'model',request})+'\n');}process.stdout.write(JSON.stringify({requestId:r.requestId,revision:1,ok:true,data:r.method==='probe'?{reply}:snapshot})+'\n');});"#.replace("SNAPSHOT",&snapshot.to_string()).replace("REQUEST",&serde_json::to_string(&request).unwrap());
        fs::write(&fixture, script).unwrap();
        let worker = Worker::start_legacy_fixture(
            Assets {
                node,
                cli,
                worker: fixture,
            },
            &dir,
            store.clone(),
            Arc::new(|_| {}),
        )
        .unwrap();
        worker.internal("start", json!({}), None).unwrap();
        seen_rx.recv_timeout(Duration::from_secs(3)).unwrap();
        let start = Instant::now();
        assert!(worker.internal("snapshot", json!({}), None).unwrap()["ok"] == true);
        assert!(start.elapsed() < Duration::from_millis(250));
        let until = Instant::now() + Duration::from_secs(3);
        let mut result = Value::Null;
        while Instant::now() < until {
            result = worker.internal("probe", json!({}), None).unwrap()["data"]["reply"].clone();
            if !result.is_null() {
                break;
            }
            thread::sleep(Duration::from_millis(30));
        }
        assert_eq!(result["ok"], true);
        assert_eq!(result["usage"]["totalTokens"], 5);
        assert!(!result.to_string().contains("native-only-key"));
        worker.stop().unwrap();
        drop(worker);
        drop(store);
        server.join().unwrap();
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(target_os = "macos")]
    fn shutdown_fixture(script: &str) -> (PathBuf, Arc<Worker>, Arc<ModelStore>) {
        struct NoVault;
        impl crate::model::Vault for NoVault {
            fn set(&self, _: &str, _: &[u8]) -> NativeResult<()> {
                panic!("shutdown fixture must not access Keychain")
            }
            fn get(&self, _: &str) -> NativeResult<Vec<u8>> {
                panic!("shutdown fixture must not access Keychain")
            }
            fn delete(&self, _: &str) -> NativeResult<()> {
                panic!("shutdown fixture must not access Keychain")
            }
        }
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../.local/test-v4");
        let assets = legacy_fixture(&root).expect("run npm run test:fixtures before native tests");
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../.local/native-process-test")
            .join(uuid::Uuid::new_v4().to_string());
        vesivo_core::platform::create_private_dir_all(&dir).unwrap();
        let dir = fs::canonicalize(dir).unwrap();
        let resources = dir.join("resources");
        let data = dir.join("data");
        for path in [
            &data,
            &resources.join("runtime"),
            &resources.join("cli"),
            &resources.join("worker/src/client"),
        ] {
            fs::create_dir_all(path).unwrap();
        }
        fs::set_permissions(&data, fs::Permissions::from_mode(0o700)).unwrap();
        // Preserve the production's exact managed layout, without invoking a
        // CLI. The only descendant below is the same bundled Node fixture.
        let node = resources.join("runtime/node");
        let cli = resources.join("cli/lark-cli");
        let fixture = resources.join("worker/src/client/worker.mjs");
        fs::copy(&assets.node, &node).unwrap();
        fs::write(&cli, b"UNUSED_SYNTHETIC_CLI_CODE").unwrap();
        fs::write(&fixture, script).unwrap();
        let store = Arc::new(
            ModelStore::open_with_vault(&data.join("native.sqlite"), Arc::new(NoVault)).unwrap(),
        );
        let worker = Worker::start_legacy_fixture(
            Assets {
                node,
                cli,
                worker: fixture,
            },
            &data,
            store.clone(),
            Arc::new(|_| {}),
        )
        .unwrap();
        (dir, worker, store)
    }
    #[cfg(target_os = "macos")]
    #[test]
    fn actual_owned_process_group_reaps_worker_and_term_resistant_child() {
        let (dir, worker, store) = shutdown_fixture(
            r#"
import {spawn} from 'node:child_process';
import {createInterface} from 'node:readline';
const child=spawn(process.execPath,['--input-type=module','-e',"process.on('SIGTERM',()=>{});console.log('ready');setInterval(()=>{},1000)"],{stdio:['ignore','pipe','ignore']});
const ready=new Promise(resolve=>child.stdout.once('data',resolve));
createInterface({input:process.stdin}).on('line',async line=>{const r=JSON.parse(line);await ready;process.stdout.write(JSON.stringify({requestId:r.requestId,revision:0,ok:true,data:{workerPid:process.pid,childPid:child.pid,path:process.env.PATH,nodeVersion:process.version}})+'\n');});
"#,
        );
        let reply = worker.internal("snapshot", json!({}), None).unwrap();
        let pid = reply["data"]["workerPid"].as_i64().unwrap() as i32;
        let child = reply["data"]["childPid"].as_i64().unwrap() as i32;
        assert_eq!(reply["data"]["nodeVersion"], "v24.18.0");
        assert_eq!(reply["data"]["path"], "/usr/bin:/bin");
        assert_eq!(unsafe { libc::getpgid(pid) }, pid);
        let start = Instant::now();
        worker.stop().unwrap();
        assert!(start.elapsed() < Duration::from_secs(3));
        let until = Instant::now() + Duration::from_secs(3);
        while Instant::now() < until && unsafe { libc::kill(child, 0) } == 0 {
            thread::sleep(Duration::from_millis(20));
        }
        let child_alive = unsafe { libc::kill(child, 0) } == 0;
        if child_alive {
            unsafe {
                libc::kill(child, libc::SIGKILL);
            }
        }
        assert!(!child_alive, "native stop left an owned child alive");
        assert_eq!(unsafe { libc::kill(pid, 0) }, -1);
        drop(worker);
        drop(store);
        fs::remove_dir_all(dir).unwrap();
    }
    #[cfg(target_os = "macos")]
    #[test]
    fn unconfirmed_worker_shutdown_retains_context_and_retry_never_resignals() {
        let (dir, worker, store) = shutdown_fixture(
            r#"
import {createInterface} from 'node:readline';
createInterface({input:process.stdin}).on('line',line=>{const r=JSON.parse(line);process.stdout.write(JSON.stringify({requestId:r.requestId,revision:0,ok:true,data:{workerPid:process.pid}})+'\n');});
"#,
        );
        let reply = worker.internal("snapshot", json!({}), None).unwrap();
        let pid = reply["data"]["workerPid"].as_i64().unwrap() as i32;
        assert_eq!(unsafe { libc::getpgid(pid) }, pid);
        let attempts = {
            let mut slot = worker.child.lock().unwrap();
            let child = slot.as_mut().unwrap();
            child.fail_confirmation_once = true;
            Arc::clone(&child.signal_attempts)
        };
        let start = Instant::now();
        assert!(worker.stop().is_err());
        assert!(start.elapsed() < Duration::from_secs(3));
        {
            let slot = worker.child.lock().unwrap();
            let child = slot
                .as_ref()
                .expect("unconfirmed cleanup lost its Child context");
            assert!(child.group_signalled && child.reaped);
            assert!(
                !child.fail_confirmation_once,
                "fault must follow a real confirmed reap"
            );
        }
        assert_eq!(attempts.load(Ordering::SeqCst), 2);
        assert!(
            worker.internal("snapshot", json!({}), None).is_err(),
            "cleanup failure reopened work"
        );
        worker.stop().unwrap();
        assert!(worker.child.lock().unwrap().is_none());
        assert_eq!(
            attempts.load(Ordering::SeqCst),
            2,
            "retry signalled a potentially reused PID/PGID"
        );
        assert_eq!(unsafe { libc::kill(pid, 0) }, -1);
        drop(worker);
        drop(store);
        fs::remove_dir_all(dir).unwrap();
    }
}

// A summary gets one complete input, never an unrelated drafting image,
// an intermediate observation pass, or a text fallback with missing pictures.
fn learning_images_match(s: &Value, task: &Value, r: &ModelRequest) -> bool {
    let info = &task["learning"];
    let stage = &task["imageRequest"];
    if task["bodyDeleted"] == true
        || !task["review"].is_null()
        || !vesivo_core::items(&task["imageSources"]).is_empty()
        || !vesivo_core::items(&task["cloudSources"]).is_empty()
    {
        return false;
    }
    let ids = r.images.iter().map(|i| i.message_id.as_str());
    let prompt = if let Some(selection) = info.get("selection") {
        if !manual_task(task)
            || !vesivo_core::valid_summary_selection(selection)
            || !vesivo_core::items(&selection["samples"])
                .iter()
                .flat_map(|row| {
                    std::iter::repeat_n(
                        vesivo_core::s(&row["id"]),
                        vesivo_core::n(&row["imageCount"]) as usize,
                    )
                })
                .eq(ids)
        {
            return false;
        }
        vesivo_core::SUMMARY_PROMPT
    } else {
        if r.images.is_empty() {
            return info.get("imagePlanHash").is_none() && stage.is_null();
        }
        let cfg = &s["agent"]["learning"];
        if cfg["enabled"] != true
            || cfg["includeImages"] != true
            || !cfg["imagesSince"].as_u64().is_some_and(|start| {
                start > 0
                    && cfg["since"].as_u64().is_some_and(|at| at <= start)
                    && info["slot"].as_u64().is_some_and(|at| at >= start)
            })
            || info["imagePlanHash"] != vesivo_core::digest(&json!(ids.collect::<Vec<_>>()))
        {
            return false;
        }
        vesivo_core::LEARNING_PROMPT
    };
    if r.images.is_empty() {
        return stage.is_null();
    }
    stage["learning"] == true
        && stage["taskId"] == r.task_id
        && stage["callId"] == r.call_id
        && r.messages.len() == 2
        && r.messages[0].role == "system"
        && r.messages[0].content.as_deref() == Some(prompt)
        && r.messages[1].role == "user"
        && r.tools.len() == 1
        && r.tools[0].name == "memory_search"
        && stage["inputHash"]
            == vesivo_core::sha256(r.messages[1].content.as_deref().unwrap_or_default())
        && stage["imageHash"]
            == vesivo_core::vision::binding(
                r.images
                    .iter()
                    .map(|i| (i.message_id.as_str(), i.jpeg.as_str())),
            )
        && vesivo_core::items(&task["steps"])
            .last()
            .is_some_and(|step| {
                step["stepId"] == r.call_id
                    && step["name"] == "model"
                    && step["status"] == "running"
            })
        && explicit_grant(s, &info["grantId"], &r.chat_id, now_ms())
        && vesivo_core::items(&s["readGrants"]).iter().any(|g| {
            g["grantId"] == info["grantId"]
                && g["collectionPaused"] != true
                && g["maxRequestsPerWindow"]
                    .as_u64()
                    .is_some_and(|max| max >= r.images.len() as u64)
        })
}

// The focus rule is an additional constraint. A model plan cannot opt into a
// different route or acquire the action set of a delegated conversation.
fn image_context_matches(task: &Value, r: &ModelRequest) -> bool {
    let sources = vesivo_core::items(&task["imageSources"]);
    let stage = &task["imageRequest"];
    let review = r.is_owner_fact_review();
    let decision = r.is_owner_decision() || review;
    if decision != (stage["decision"] == true) || review != (stage["factReview"] == true) {
        return false;
    }
    if decision {
        // This no-tool pass belongs to one live task and its exact input.
        // It may see all its images, or the completed text synthesis only.
        if !vesivo_core::owner_decision_turn(task)
            || vesivo_core::items(&task["source"]["messageIds"]).is_empty()
                && !(task["source"]["type"] == "owner_gui"
                    && task["trigger"] != "message"
                    && task["instruction"]
                        .as_str()
                        .is_some_and(|v| !v.trim().is_empty()))
            || !vesivo_core::items(&task["steps"]).iter().any(|step| {
                step["stepId"] == r.call_id
                    && step["name"] == "model"
                    && step["status"] == "running"
            })
        {
            return false;
        }
    }
    if stage["cloud"] == true || r.is_cloud_observation() {
        let originals = vesivo_core::items(&task["cloudSources"]);
        return !originals.is_empty()
            && r.is_cloud_observation()
            && stage["cloud"] == true
            && stage["taskId"] == r.task_id
            && stage["callId"] == r.call_id
            && stage["inputHash"]
                == vesivo_core::sha256(r.messages[1].content.as_deref().unwrap_or_default())
            && stage["imageHash"] == vesivo_core::digest(&json!(r.images))
            && r.images
                .iter()
                .all(|part| originals.iter().any(|mid| mid == &part.message_id));
    }
    if sources.is_empty() && !decision {
        return r.images.is_empty() && stage.is_null();
    }
    if !task["learning"].is_null()
        || !task["review"].is_null()
        || task["bodyDeleted"] == true
        || !sources
            .iter()
            .all(|mid| vesivo_core::items(&task["contextMessageIds"]).contains(mid))
    {
        return false;
    }
    let expected = if stage.is_null() {
        if r.tools.is_empty() {
            return false;
        }
        sources
    } else {
        // An extraction may read only this exact slice and cannot call tools.
        // A text-only synthesis must cover the entire ordered image sequence.
        let (Some(start), Some(count), Some(text)) = (
            stage["start"].as_u64(),
            stage["count"].as_u64(),
            r.messages
                .get(1)
                .filter(|m| m.role == "user")
                .and_then(|m| m.content.as_deref()),
        ) else {
            return false;
        };
        if stage["callId"] != r.call_id
            || stage["taskId"] != r.task_id
            || stage["inputHash"] != vesivo_core::sha256(text)
            || count != r.images.len() as u64
            || start > sources.len() as u64
        {
            return false;
        }
        if count == 0 {
            return start == sources.len() as u64 && (decision || !r.tools.is_empty());
        }
        if decision {
            if start != 0 || count != sources.len() as u64 {
                return false;
            }
        } else if !r.is_image_observation() {
            return false;
        }
        let Some(slice) = sources.get(start as usize..(start + count) as usize) else {
            return false;
        };
        slice
    };
    expected.len() == r.images.len()
        && expected
            .iter()
            .zip(&r.images)
            .all(|(mid, p)| mid == &p.message_id)
}
// During a handoff the trusted task and its offered tools must both exclude
// replies. Focus consent, image slices and the read grant are checked separately.
fn non_reply_task(task: &Value, r: &ModelRequest) -> bool {
    if !task["focusDraft"].is_null() || r.tools.iter().any(|tool| tool.name == "messages_reply") {
        return false;
    }
    let key = task["businessKey"].as_str().unwrap_or_default();
    if key.starts_with("focus-analysis:") {
        return task["focusAnalysis"].is_string();
    }
    if key.starts_with("review:") {
        return task["review"].is_object()
            && r.tools.len() == 1
            && r.tools[0].name == "memory_search";
    }
    (key.starts_with("owner:") || key.starts_with("commitment:"))
        && task["source"]["type"] == "owner_gui"
        && task["localOnly"] != true
}
// No tools, no images, and exactly the prompt authorized by the running job.
// A stale queue entry, a general owner task or a handoff grants no such route.
// The model receives a numbered directory, never a tool with routing rights.
// Every contributing chat must still be authorized at the native boundary.
fn current_delegation(s: &Value, t: &Value, r: &ModelRequest, now: u64) -> bool {
    let job = &t["delegationAnalysis"];
    let bindings = vesivo_core::items(&job["bindings"]);
    r.is_delegation_analysis()
        && t["learning"].is_null()
        && t["review"].is_null()
        && t["focusDraft"].is_null()
        && t["focusAnalysis"].is_null()
        && t["bodyDeleted"] != true
        && t["localOnly"] != true
        && job["promptHash"]
            == vesivo_core::sha256(r.messages[0].content.as_deref().unwrap_or_default())
        && job["inputHash"]
            == vesivo_core::sha256(r.messages[1].content.as_deref().unwrap_or_default())
        && vesivo_core::items(&t["steps"]).iter().any(|step| {
            step["stepId"] == r.call_id && step["name"] == "model" && step["status"] == "running"
        })
        && (1..=64).contains(&bindings.len())
        && bindings[0]["policyId"] == r.policy_id
        && bindings[0]["version"] == r.policy_version
        && bindings[0]["chatId"] == r.chat_id
        && bindings.iter().all(|b| {
            let chat = vesivo_core::s(&b["chatId"]);
            b["accountKey"] == r.account_key
                && b["modelFingerprint"] == r.model_fingerprint
                && explicit_grant(s, &b["readGrantId"], chat, now)
                && vesivo_core::items(&s["readGrants"])
                    .iter()
                    .any(|g| g["grantId"] == b["readGrantId"] && g["collectionPaused"] != true)
                && vesivo_core::items(&s["chats"]).iter().any(|c| {
                    c["chatId"] == chat
                        && c["selected"] == true
                        && c["paused"] == false
                        && c["selectable"] == true
                        && c["decision"] == "allowed"
                        && b["chatRevision"] == vesivo_core::n(&c["permissionRevision"])
                        && (c["expiresAtMs"].is_null()
                            || c["expiresAtMs"].as_u64().is_some_and(|v| v > now))
                })
                && vesivo_core::items(&s["agent"]["policies"]).iter().any(|p| {
                    [
                        "accountKey",
                        "chatId",
                        "policyId",
                        "version",
                        "readGrantId",
                        "chatRevision",
                        "modelFingerprint",
                    ]
                    .iter()
                    .all(|&key| b[key] == p[key])
                        && p["source"] == "owner_gui"
                        && p["enabled"] == true
                        && p["revoked"] == false
                        && p["readBlocked"] != true
                        && p["modelConsent"] == true
                        && (p["expiresAtMs"].as_u64().is_some_and(|end| end > now)
                            || continuous_draft_policy(s, p, chat))
                })
        })
}
fn current_extraction(s: &Value, t: &Value, r: &ModelRequest, now: u64) -> bool {
    let grant = &s["agent"]["taskExtraction"];
    let job = &t["extraction"];
    grant["generation"].is_string()
        && grant["generation"] == job["generation"]
        && grant["grantId"] == job["grantId"]
        && grant["modelFingerprint"] == r.model_fingerprint
        && t["learning"].is_null()
        && t["review"].is_null()
        && t["focusDraft"].is_null()
        && t["bodyDeleted"] != true
        && t["localOnly"] != true
        && r.messages
            .get(1)
            .and_then(|m| m.content.as_deref())
            .is_some_and(|input| job["inputHash"] == vesivo_core::sha256(input))
        && vesivo_core::items(&t["steps"]).iter().any(|step| {
            step["stepId"] == r.call_id && step["name"] == "model" && step["status"] == "running"
        })
        && explicit_grant(s, &grant["grantId"], &r.chat_id, now)
        && vesivo_core::items(&s["readGrants"]).iter().any(|g| {
            g["grantId"] == grant["grantId"]
                && g["scope"] == "global"
                && g["automatic"] == true
                && g["collectionPaused"] != true
        })
        && vesivo_core::items(&s["agent"]["policies"]).iter().any(|p| {
            p["policyId"] == r.policy_id
                && p["version"] == r.policy_version
                && p["readGrantId"] == grant["grantId"]
                && p["inherited"] == true
                && p["draftOnly"] == true
        })
}
fn current_focus_task(s: &Value, t: &Value, r: &ModelRequest, now: u64) -> bool {
    let key = t["businessKey"].as_str().unwrap_or_default();
    let (rule, tool) = if key.starts_with("focus-analysis:") {
        (&t["focusAnalysis"], "memory_search")
    } else if key.starts_with("focus-reply:") {
        (&t["focusDraft"]["ruleId"], "messages_reply")
    } else {
        return true;
    };
    rule.is_string()
        && (r.is_image_observation()
            || r.is_cloud_observation()
            || tool == "messages_reply" && (r.is_owner_decision() || r.is_owner_fact_review())
            || r.tools.len() == 1 && r.tools[0].name == tool)
        && s["agent"]["focus"]["rules"]
            .as_array()
            .is_some_and(|rules| {
                rules.iter().any(|f| {
                    f["ruleId"] == *rule
                        && f["chatId"] == r.chat_id
                        // Current snapshots omit the old per-rule confirmation.
                        // A legacy value, if present, must still be explicitly true.
                        && matches!(f.get("confirm"), None | Some(Value::Bool(true)))
                        && f["active"] == true
                        && f["modelFingerprint"] == r.model_fingerprint
                        && (f.get("until") == Some(&Value::Null)
                            || f["until"].as_u64().is_some_and(|end| end > now))
                })
            })
        && s["agent"]["policies"].as_array().is_some_and(|policies| {
            policies.iter().any(|p| {
                p["policyId"] == r.policy_id
                    && p["readGrantId"].is_string()
                    && s["readGrants"].as_array().is_some_and(|grants| {
                        grants.iter().any(|g| {
                            g["grantId"] == p["readGrantId"]
                                && g["decision"] == "allowed"
                                && g["collectionPaused"] != true
                                && (g.get("expiresAtMs") == Some(&Value::Null)
                                    || g["expiresAtMs"].as_u64().is_some_and(|end| end > now))
                                && g["chatIds"]
                                    .as_array()
                                    .is_some_and(|ids| ids.iter().any(|id| id == &r.chat_id))
                        })
                    })
            })
        })
}

// An unbounded deadline exists only for the inherited, reply-only policy
// paired with an explicitly continuous and currently authorized inbox.
fn continuous_draft_policy(s: &Value, p: &Value, chat: &str) -> bool {
    p.get("expiresAtMs") == Some(&Value::Null)
        && p["draftOnly"] == true
        && p["inherited"] == true
        && p["actions"] == json!(["reply"])
        && p["readGrantId"].is_string()
        && s["readGrants"].as_array().is_some_and(|grants| {
            grants.iter().any(|g| {
                g["grantId"] == p["readGrantId"]
                    && g["decision"] == "allowed"
                    && g["scope"] == "global"
                    && g["automatic"] == true
                    && g.get("expiresAtMs") == Some(&Value::Null)
                    && g.get("maxWindowsPerChat") == Some(&Value::Null)
                    && g["chatIds"]
                        .as_array()
                        .is_some_and(|ids| ids.iter().any(|id| id == chat))
            })
        })
}

fn task_purpose(task: &Value) -> crate::protocol::ModelPurpose {
    use crate::protocol::ModelPurpose::*;
    if task["learning"].is_object() {
        Learning
    } else if task["review"].is_object() {
        Review
    } else if task["businessKey"]
        .as_str()
        .is_some_and(|key| key.starts_with("inbox:") || key.starts_with("focus-reply:"))
    {
        Reply
    } else {
        Task
    }
}
