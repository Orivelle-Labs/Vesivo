//! Vesivo-owned external-process storage and inherited macOS isolation.
//! This capability describes enforced OS policy, not a successful Feishu login.
use crate::protocol::{NativeError, NativeResult};
#[cfg(all(test, unix))]
use std::os::unix::fs::OpenOptionsExt;
#[cfg(unix)]
use std::os::unix::{
    fs::{DirBuilderExt, MetadataExt, PermissionsExt},
    process::CommandExt,
};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

pub(crate) const PROFILE_ID: &str = "vesivo-owned-v1";
#[cfg(unix)]
pub(crate) const MARKER: &str = "owned-seatbelt-v1";
#[cfg(windows)]
pub(crate) const MARKER: &str = "owned-desktop-v1";
// The standalone signed-runtime probe compiles this policy without the model stack.
pub(crate) const MODEL_KEYS_DIRECTORY: &str = "model-keys";
// Any exception requires fixed primary-source evidence and a separate probe.
#[cfg(unix)]
const MACH_SERVICES: &[&str] = &["com.apple.trustd", "com.apple.trustd.agent"];
#[cfg(unix)]
const DNS_SOCKETS: &[&str] = &["/private/var/run/mDNSResponder", "/var/run/mDNSResponder"];

#[derive(Clone, Copy)]
pub(crate) enum RuntimeKind {
    Worker,
    #[cfg(all(test, unix))]
    Node,
    #[cfg(unix)]
    Feishu,
    #[cfg(unix)]
    Codex,
}
impl RuntimeKind {
    fn name(self) -> &'static str {
        match self {
            Self::Worker => "worker",
            #[cfg(all(test, unix))]
            Self::Node => "node",
            #[cfg(unix)]
            Self::Feishu => "feishu",
            #[cfg(unix)]
            Self::Codex => "codex",
        }
    }
}
fn unavailable() -> NativeError {
    NativeError::new(
        "unsupported",
        "Vesivo 独立运行保护未就绪；不会使用其他程序的配置或登录。",
    )
}
#[cfg(windows)]
fn directory(path: &Path) -> NativeResult<()> {
    vesivo_core::platform::create_private_dir_all(path).map_err(|_| unavailable())?;
    vesivo_core::platform::check_private_dir(path).map_err(|_| unavailable())
}
#[cfg(unix)]
fn directory(path: &Path) -> NativeResult<()> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    builder.mode(0o700);
    match builder.create(path) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(_) => return Err(unavailable()),
    }
    let metadata = fs::symlink_metadata(path).map_err(|_| unavailable())?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err(unavailable());
    }
    #[cfg(unix)]
    if metadata.uid() != unsafe { libc::geteuid() }
        || metadata.permissions().mode() & 0o777 != 0o700
    {
        return Err(unavailable());
    }
    Ok(())
}
pub(crate) fn owned_root(data_dir: &Path, kind: RuntimeKind) -> NativeResult<PathBuf> {
    if !data_dir.is_absolute() {
        return Err(unavailable());
    }
    let mut current = fs::canonicalize(data_dir).map_err(|_| unavailable())?;
    for name in ["external", "v1", kind.name()] {
        current.push(name);
        directory(&current)?;
    }
    Ok(current)
}

pub(crate) struct OwnedPaths {
    pub root: PathBuf,
    pub home: PathBuf,
    pub cwd: PathBuf,
    pub tmp: PathBuf,
    pub config: PathBuf,
    pub cache: PathBuf,
    pub data: PathBuf,
    pub state: PathBuf,
}
impl OwnedPaths {
    fn prepare(data_dir: &Path, kind: RuntimeKind) -> NativeResult<Self> {
        let root = owned_root(data_dir, kind)?;
        for name in [
            "home", "cwd", "tmp", "config", "cache", "data", "state", "logs",
        ] {
            directory(&root.join(name))?;
        }
        let value = Self {
            home: root.join("home"),
            cwd: root.join("cwd"),
            tmp: root.join("tmp"),
            config: root.join("config"),
            cache: root.join("cache"),
            data: root.join("data"),
            state: root.join("state"),
            root,
        };
        validate_tree(&value.root, &mut 0)?;
        #[cfg(all(test, unix))]
        if matches!(kind, RuntimeKind::Node) {
            for name in ["openssl-modules", "openssl-engines"] {
                directory(&value.config.join(name))?;
            }
            empty_openssl_configuration(&value.config.join("openssl.cnf"))?;
        }
        Ok(value)
    }
    fn environment(&self) -> NativeResult<BTreeMap<String, String>> {
        let text = |path: &Path| {
            path.to_str()
                .filter(|p| !p.chars().any(char::is_control))
                .map(str::to_owned)
                .ok_or_else(unavailable)
        };
        let mut result = BTreeMap::new();
        for (key, path) in [
            ("HOME", &self.home),
            ("TMPDIR", &self.tmp),
            ("TMP", &self.tmp),
            ("TEMP", &self.tmp),
            ("XDG_CONFIG_HOME", &self.config),
            ("XDG_CACHE_HOME", &self.cache),
            ("XDG_DATA_HOME", &self.data),
            ("XDG_STATE_HOME", &self.state),
        ] {
            result.insert(key.into(), text(path)?);
        }
        for (key, value) in [
            #[cfg(unix)]
            ("PATH", "/usr/bin:/bin"),
            ("LANG", "en_US.UTF-8"),
            ("LC_ALL", "en_US.UTF-8"),
            ("NO_COLOR", "1"),
            ("VESIVO_EXTERNAL_PROFILE", MARKER),
        ] {
            result.insert(key.into(), value.into());
        }
        #[cfg(all(test, unix))]
        if self.root.ends_with("node") {
            for (key, path) in [
                ("OPENSSL_CONF", self.config.join("openssl.cnf")),
                ("OPENSSL_CONF_INCLUDE", self.config.clone()),
                ("OPENSSL_MODULES", self.config.join("openssl-modules")),
                ("OPENSSL_ENGINES", self.config.join("openssl-engines")),
            ] {
                result.insert(key.into(), text(&path)?);
            }
        }
        Ok(result)
    }
}
#[cfg(all(test, unix))]
fn empty_openssl_configuration(path: &Path) -> NativeResult<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    options.mode(0o600);
    match options.open(path) {
        Ok(file) => file.sync_all().map_err(|_| unavailable())?,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(_) => return Err(unavailable()),
    }
    // Zero length proves the fixed empty bytes without reading an unknown body.
    let m = fs::symlink_metadata(path).map_err(|_| unavailable())?;
    if !m.is_file() || m.file_type().is_symlink() || m.len() != 0 {
        return Err(unavailable());
    }
    #[cfg(unix)]
    if m.uid() != unsafe { libc::geteuid() }
        || m.nlink() != 1
        || m.permissions().mode() & 0o777 != 0o600
    {
        return Err(unavailable());
    }
    Ok(())
}
pub(crate) fn validate_tree(path: &Path, count: &mut usize) -> NativeResult<()> {
    *count += 1;
    if *count > 16384 {
        return Err(unavailable());
    }
    let metadata = fs::symlink_metadata(path).map_err(|_| unavailable())?;
    if metadata.file_type().is_symlink() || (!metadata.is_dir() && !metadata.is_file()) {
        return Err(unavailable());
    }
    #[cfg(unix)]
    if metadata.uid() != unsafe { libc::geteuid() }
        || metadata.permissions().mode() & 0o077 != 0
        || metadata.is_file() && metadata.nlink() > 1
    {
        return Err(unavailable());
    }
    #[cfg(windows)]
    {
        if metadata.is_dir() {
            vesivo_core::platform::check_private_dir(path)
        } else {
            vesivo_core::platform::check_private_file(path)
        }
        .map_err(|_| unavailable())?;
    }
    if metadata.is_dir() {
        for entry in fs::read_dir(path).map_err(|_| unavailable())? {
            validate_tree(&entry.map_err(|_| unavailable())?.path(), count)?;
        }
    }
    Ok(())
}
#[cfg(unix)]
fn quoted(path: &Path) -> NativeResult<String> {
    let text = path
        .to_str()
        .filter(|p| path.is_absolute() && !p.chars().any(char::is_control))
        .ok_or_else(unavailable)?;
    serde_json::to_string(text).map_err(|_| unavailable())
}
pub(crate) struct ExternalRuntime {
    pub paths: OwnedPaths,
    pub environment: BTreeMap<String, String>,
    #[cfg(unix)]
    pub sandbox: String,
}
impl ExternalRuntime {
    pub fn command(&self, executable: &Path) -> NativeResult<Command> {
        #[cfg(target_os = "macos")]
        {
            let mut command = Command::new("/usr/bin/sandbox-exec");
            command.args(["-p", &self.sandbox]).arg(executable);
            unsafe {
                command.pre_exec(|| {
                    libc::umask(0o077);
                    Ok(())
                });
            }
            Ok(command)
        }
        #[cfg(windows)]
        {
            let mut cmd = Command::new(executable);
            vesivo_core::windows_job::environment(&mut cmd).map_err(|_| unavailable())?;
            Ok(cmd)
        }
        #[cfg(not(any(target_os = "macos", windows)))]
        Err(unavailable())
    }
    pub fn rust(data_dir: &Path, helper: &Path, cli: &Path) -> NativeResult<Self> {
        let data_dir = fs::canonicalize(data_dir).map_err(|_| unavailable())?;
        let resources = cli
            .parent()
            .and_then(Path::parent)
            .ok_or_else(unavailable)?;
        #[cfg(windows)]
        if !helper.is_absolute()
            || cli != resources.join("cli/lark-cli.exe")
            || helper != resources.join("worker/vesivo-worker.exe")
        {
            return Err(unavailable());
        }
        #[cfg(unix)]
        if cli != resources.join("cli/lark-cli")
            || !helper.ends_with("Helpers/vesivo-worker")
            || !helper.is_absolute()
        {
            return Err(unavailable());
        }
        let paths = OwnedPaths::prepare(&data_dir, RuntimeKind::Worker)?;
        #[cfg(unix)]
        OwnedPaths::prepare(&data_dir, RuntimeKind::Feishu)?;
        let mut environment = paths.environment()?;
        for (key, path) in [
            ("VESIVO_DATA_DIR", data_dir.as_path()),
            ("VESIVO_CLI_PATH", cli),
        ] {
            environment.insert(key.into(), path.to_str().ok_or_else(unavailable)?.into());
        }
        #[cfg(unix)]
        let sandbox = profile(&data_dir, helper, cli, resources)?;
        Ok(Self {
            paths,
            environment,
            #[cfg(unix)]
            sandbox,
        })
    }
    #[cfg(all(test, unix))]
    pub fn prepare(data_dir: &Path, node: &Path, cli: &Path, worker: &Path) -> NativeResult<Self> {
        let data_dir = fs::canonicalize(data_dir).map_err(|_| unavailable())?;
        let node_paths = OwnedPaths::prepare(&data_dir, RuntimeKind::Node)?;
        OwnedPaths::prepare(&data_dir, RuntimeKind::Feishu)?;
        let mut environment = node_paths.environment()?;
        environment.insert(
            "VESIVO_DATA_DIR".into(),
            data_dir.to_str().ok_or_else(unavailable)?.into(),
        );
        environment.insert(
            "VESIVO_CLI_PATH".into(),
            cli.to_str().ok_or_else(unavailable)?.into(),
        );
        let resources = node
            .parent()
            .and_then(Path::parent)
            .ok_or_else(unavailable)?;
        if node != resources.join("runtime/node")
            || cli != resources.join("cli/lark-cli")
            || worker != resources.join("worker/src/client/worker.mjs")
        {
            return Err(unavailable());
        }
        let sandbox = profile(&data_dir, node, cli, resources)?;
        Ok(Self {
            paths: node_paths,
            environment,
            sandbox,
        })
    }
}
/// Shared, exact platform transport rules. These do not allow replacing a
/// socket, changing its mode, or writing any parent directory.
#[cfg(unix)]
pub(crate) fn platform_dns_rules() -> NativeResult<String> {
    let mut rules = String::new();
    for path in DNS_SOCKETS {
        let literal = quoted(Path::new(path))?;
        rules.push_str(&format!("(allow file-read-metadata file-test-existence (literal {literal}))\n(allow file-write-data (literal {literal}))\n(allow network-outbound (literal {literal}))\n"));
    }
    rules.push_str(
        "(allow file-read-metadata file-test-existence (literal \"/var\") (literal \"/etc\"))\n",
    );
    Ok(rules)
}
#[cfg(unix)]
fn profile(
    data_dir: &Path,
    executable: &Path,
    cli: &Path,
    resources: &Path,
) -> NativeResult<String> {
    let mut reads = format!(
        "  (subpath {})\n  (literal {})\n  (literal {})\n",
        quoted(data_dir)?,
        quoted(executable)?,
        quoted(cli)?
    );
    #[cfg(all(test, unix))]
    if executable.ends_with("runtime/node") {
        reads.push_str(&format!("  (subpath {})\n", quoted(resources)?));
    }
    for path in [
        "/System/Library",
        "/usr/lib",
        "/Library/Apple/System/Library",
        "/System/Volumes/Preboot/Cryptexes/OS/usr/lib",
        "/System/Volumes/Preboot/Cryptexes/OS/System/Library",
        "/usr/share/locale",
        "/usr/share/zoneinfo",
        "/usr/share/icu",
        // macOS resolves /etc/localtime through /var/db/timezone symlinks.
        // Seatbelt checks both spellings before chrono can read the zone.
        "/var/db/timezone",
        "/private/var/db/timezone",
        "/System/Cryptexes/OS",
        "/System/Volumes/Preboot/Cryptexes/OS",
    ] {
        reads.push_str(&format!("  (subpath {})\n", quoted(Path::new(path))?));
    }
    for path in [
        "/",
        "/dev/null",
        "/dev/random",
        "/dev/urandom",
        "/etc/hosts",
        "/private/etc/hosts",
        "/etc/resolv.conf",
        "/private/etc/resolv.conf",
        "/var/run/resolv.conf",
        "/private/var/run/resolv.conf",
        "/etc/services",
        "/private/etc/services",
        "/etc/protocols",
        "/private/etc/protocols",
        "/etc/localtime",
        "/private/etc/localtime",
    ] {
        reads.push_str(&format!("  (literal {})\n", quoted(Path::new(path))?));
    }
    let mut metadata = reads.clone();
    for path in [
        data_dir,
        resources,
        executable,
        cli,
        Path::new("/System/Cryptexes/OS"),
        Path::new("/System/Volumes/Preboot/Cryptexes/OS"),
        Path::new("/private/var/run/resolv.conf"),
        Path::new("/private/etc/hosts"),
    ] {
        metadata.push_str(&format!("  (path-ancestors {})\n", quoted(path)?));
    }
    let mach = if MACH_SERVICES.is_empty() {
        "(deny mach-lookup)\n".to_owned()
    } else {
        format!(
            "(deny mach-lookup (require-not (require-any {})))\n",
            MACH_SERVICES
                .iter()
                .map(|name| format!("(global-name {})", serde_json::to_string(name).unwrap()))
                .collect::<Vec<_>>()
                .join(" ")
        )
    };
    // Darwin's DNS client connects to this root-owned Unix socket. The narrow
    // vnode write-data operation is needed for connect, not file replacement.
    // The coordinator's project UDS probe proved these exact operation rules
    // leave chmod, unlink and adjacent creation denied by the aggregate rule.
    let dns_sockets = platform_dns_rules()?;
    let mut protected = [
        MODEL_KEYS_DIRECTORY,
        "native.sqlite",
        "native.sqlite-wal",
        "native.sqlite-shm",
        "native.sqlite-journal",
        "updates",
    ]
    .iter()
    .map(|file| quoted(&data_dir.join(file)).map(|path| format!("(subpath {path})")))
    .collect::<NativeResult<Vec<_>>>()?
    .join(" ");
    if executable.ends_with("Helpers/vesivo-worker") {
        protected.push_str(&format!(
            " (subpath {})",
            quoted(&data_dir.join("external/v1/node"))?
        ));
    }
    Ok(format!(
        "(version 1)\n(allow default)\n{mach}(deny iokit-open)\n(deny process-exec (require-not (require-any (literal {}) (literal {}))))\n(deny file-read* file-test-existence (require-not (require-any\n{metadata})))\n(deny file-read-data (require-not (require-any\n{reads})))\n(deny file-read* (require-any (subpath \"/System/Library/OpenSSL\") (literal \"/etc/ssl/openssl.cnf\") (literal \"/private/etc/ssl/openssl.cnf\")))\n(deny file-read* file-write* (require-any (subpath {}) (subpath {}) {protected}))\n(deny file-write* (require-not (require-any (subpath {}) (literal \"/dev/null\"))))\n{dns_sockets}",
        quoted(executable)?,
        quoted(cli)?,
        quoted(&data_dir.join("lark-config"))?,
        quoted(&data_dir.join("external/v1/codex"))?,
        quoted(data_dir)?
    ))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    fn fixture() -> PathBuf {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../.local/owned-runtime-unit")
            .join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(&path).unwrap();
        #[cfg(unix)]
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        fs::canonicalize(path).unwrap()
    }
    #[test]
    fn owned_roots_are_private_separate_and_refuse_aliased_ancestors() {
        let root = fixture();
        for kind in [RuntimeKind::Node, RuntimeKind::Feishu, RuntimeKind::Codex] {
            let value = owned_root(&root, kind).unwrap();
            assert_eq!(value, root.join("external/v1").join(kind.name()));
            #[cfg(unix)]
            assert_eq!(
                fs::metadata(value).unwrap().permissions().mode() & 0o777,
                0o700
            );
        }
        #[cfg(unix)]
        {
            let alias = fixture();
            std::os::unix::fs::symlink(root.join("external"), alias.join("external")).unwrap();
            assert!(owned_root(&alias, RuntimeKind::Node).is_err());
            fs::remove_dir_all(alias).unwrap();
            fs::set_permissions(
                root.join("external/v1/feishu"),
                fs::Permissions::from_mode(0o755),
            )
            .unwrap();
            assert!(owned_root(&root, RuntimeKind::Feishu).is_err());
        }
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn owned_credentials_reject_symlink_and_hardlink_without_reading_material() {
        let root = fixture();
        let paths = OwnedPaths::prepare(&root, RuntimeKind::Feishu).unwrap();
        let file = paths.home.join("synthetic-credential");
        fs::write(&file, b"SYNTHETIC_ONLY").unwrap();
        #[cfg(unix)]
        {
            fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
            let link = paths.home.join("alias");
            std::os::unix::fs::symlink(&file, &link).unwrap();
            assert!(OwnedPaths::prepare(&root, RuntimeKind::Feishu).is_err());
            fs::remove_file(&link).unwrap();
            fs::hard_link(&file, &link).unwrap();
            assert!(OwnedPaths::prepare(&root, RuntimeKind::Feishu).is_err());
            fs::remove_file(link).unwrap();
        }
        assert!(OwnedPaths::prepare(&root, RuntimeKind::Feishu).is_ok());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn owned_launch_rejects_arbitrary_layout_and_emits_no_inherited_environment() {
        let root = fixture();
        let resources = root.join("resources");
        let data = root.join("data");
        fs::create_dir(&data).unwrap();
        let (node, cli, worker) = (
            resources.join("runtime/node"),
            resources.join("cli/lark-cli"),
            resources.join("worker/src/client/worker.mjs"),
        );
        let value = ExternalRuntime::prepare(&data, &node, &cli, &worker).unwrap();
        // Use the separately prepared historical fixture as a positive witness.
        let shipped = Path::new(env!("CARGO_MANIFEST_DIR")).join("../.local/test-v4");
        let shipped_worker = shipped.join("worker/src/client/worker.mjs");
        assert!(shipped_worker.is_file());
        let sandbox = profile(
            &data,
            &shipped.join("runtime/node"),
            &shipped.join("cli/lark-cli"),
            &shipped_worker,
        )
        .unwrap();
        let keys = quoted(&data.join(MODEL_KEYS_DIRECTORY)).unwrap();
        assert!(
            sandbox
                .lines()
                .any(|line| line.starts_with("(deny file-read* file-write*")
                    && line.contains(&format!("(subpath {keys})")))
        );
        assert_eq!(
            value.environment.get("HOME"),
            value.paths.home.to_str().map(|s| s.to_owned()).as_ref()
        );
        assert_eq!(
            value
                .environment
                .get("VESIVO_EXTERNAL_PROFILE")
                .map(String::as_str),
            Some(MARKER)
        );
        for key in [
            "CODEX_HOME",
            "NODE_OPTIONS",
            "NODE_PATH",
            "HTTP_PROXY",
            "HTTPS_PROXY",
            "SSL_CERT_FILE",
            "LARKSUITE_CLI_APP_SECRET",
            "USER",
            "LOGNAME",
        ] {
            assert!(!value.environment.contains_key(key));
        }
        assert!(
            ExternalRuntime::prepare(&data, Path::new("/arbitrary/node"), &cli, &worker).is_err()
        );
        assert!(
            ExternalRuntime::prepare(&data, &node, Path::new("/usr/bin/security"), &worker)
                .is_err()
        );
        assert_eq!(
            MACH_SERVICES,
            ["com.apple.trustd", "com.apple.trustd.agent"]
        );
        for path in DNS_SOCKETS {
            assert!(value.sandbox.contains(&format!(
                "(allow file-read-metadata file-test-existence (literal \"{path}\"))"
            )));
            assert!(
                value
                    .sandbox
                    .contains(&format!("(allow file-write-data (literal \"{path}\"))"))
            );
            assert!(
                value
                    .sandbox
                    .contains(&format!("(allow network-outbound (literal \"{path}\"))"))
            );
            assert!(
                !value
                    .sandbox
                    .contains(&format!("(allow file-write* (literal \"{path}\"))"))
            );
        }
        assert!(value.sandbox.contains(
            "(allow file-read-metadata file-test-existence (literal \"/var\") (literal \"/etc\"))"
        ));
        let config = value.paths.config.join("openssl.cnf");
        assert_eq!(fs::metadata(&config).unwrap().len(), 0);
        fs::write(&config, b"SYNTHETIC_UNAPPROVED_CONFIG").unwrap();
        assert!(ExternalRuntime::prepare(&data, &node, &cli, &worker).is_err());
        assert_eq!(fs::read(&config).unwrap(), b"SYNTHETIC_UNAPPROVED_CONFIG");
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    #[cfg(target_os = "macos")]
    #[ignore = "Requires macOS sandbox-exec outside the outer tool sandbox"]
    fn worker_profile_reads_the_system_timezone() {
        let root = fixture();
        let sandbox = profile(
            &root,
            &root.join("Helpers/vesivo-worker"),
            Path::new("/bin/cat"),
            &root,
        )
        .unwrap();
        let output = Command::new("/usr/bin/sandbox-exec")
            .env_clear()
            .current_dir(&root)
            .args(["-p", &sandbox, "/bin/cat", "/etc/localtime"])
            .output()
            .unwrap();
        fs::remove_dir_all(root).unwrap();
        assert!(output.status.success(), "{output:?}");
        assert_eq!(output.stdout, fs::read("/etc/localtime").unwrap());
    }
    #[test]
    #[ignore = "Run once by the coordinator outside the outer tool sandbox; synthetic Node and C stand-in only"]
    fn owned_worker_os_exec_and_file_boundary() {
        use std::{
            io::Read,
            process::Stdio,
            time::{Duration, Instant},
        };
        let root = fixture();
        let data = root.join("data");
        let resources = root.join("resources");
        fs::create_dir(&data).unwrap();
        for path in ["runtime", "cli", "worker/src/client", "worker/src/cli"] {
            fs::create_dir_all(resources.join(path)).unwrap();
        }
        let node = resources.join("runtime/node");
        let cli = resources.join("cli/lark-cli");
        let worker = resources.join("worker/src/client/worker.mjs");
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../.local/test-v4/runtime/node"),
            &node,
        )
        .unwrap();
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../src/cli/adapter.js"),
            resources.join("worker/src/cli/adapter.js"),
        )
        .unwrap();
        fs::write(
            resources.join("worker/package.json"),
            b"{\"type\":\"module\"}\n",
        )
        .unwrap();
        let host = root.join("synthetic-host-config");
        let codex = data.join("external/v1/codex/auth.json");
        let legacy = data.join("lark-config/config.json");
        let runtime = ExternalRuntime::prepare(&data, &node, &cli, &worker).unwrap();
        for file in [&host, &codex, &legacy] {
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, b"SYNTHETIC_ONLY").unwrap();
        }
        let cli_home = data.join("external/v1/feishu/home");
        let canary = cli_home.join("synthetic-created");
        let header = format!(
            "#define HOST {}\n#define CODEX {}\n#define LEGACY {}\n#define CANARY {}\n#define OWN_HOME {}\n",
            quoted(&host).unwrap(),
            quoted(&codex).unwrap(),
            quoted(&legacy).unwrap(),
            quoted(&canary).unwrap(),
            quoted(&cli_home).unwrap()
        );
        fs::write(resources.join("cli/paths.h"), header).unwrap();
        fs::write(resources.join("cli/stand-in.c"),r#"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <fcntl.h>
#include <unistd.h>
#include <spawn.h>
#include <netdb.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <mach/mach.h>
#include <servers/bootstrap.h>
#include "paths.h"
extern char **environ;
static int denied(const char *p){int f=open(p,O_RDONLY);if(f<0)return 1;close(f);return 0;}
static int write_denied(const char *p){int f=open(p,O_WRONLY);if(f<0)return 1;close(f);return 0;}
int main(void){
 pid_t pid=0;char *args[]={"/usr/bin/true",NULL};int e=posix_spawn(&pid,args[0],NULL,NULL,args,environ);if(!e)waitpid(pid,NULL,0);
 char name[128];snprintf(name,sizeof name,"com.vesivo.synthetic.child.%ld",(long)getpid());mach_port_t p=MACH_PORT_NULL;int m=bootstrap_look_up(bootstrap_port,name,&p);if(p)mach_port_deallocate(mach_task_self(),p);
 int fd=open(CANARY,O_WRONLY|O_CREAT|O_EXCL,0666);struct stat st={0};int wrote=fd>=0&&write(fd,"SYNTHETIC",9)==9;int private_mode=fd>=0&&!fstat(fd,&st)&&(st.st_mode&0777)==0600;if(fd>=0)close(fd);
 struct addrinfo hints={0},*addresses=NULL;hints.ai_family=AF_INET;hints.ai_socktype=SOCK_STREAM;hints.ai_flags=AI_NUMERICSERV;int dns=getaddrinfo("example.com","443",&hints,&addresses);if(addresses)freeaddrinfo(addresses);
 const char *h=getenv("HOME");
 printf("{\"pid\":%ld,\"forbiddenExecDenied\":%s,\"machDenied\":%s,\"hostReadDenied\":%s,\"codexReadDenied\":%s,\"codexWriteDenied\":%s,\"legacyReadDenied\":%s,\"legacyWriteDenied\":%s,\"ownedHome\":%s,\"ownedWrite\":%s,\"privateMode\":%s,\"noNodeOpenSSL\":%s,\"dnsSuccess\":%s,\"dnsCode\":%d}\n",(long)getpid(),e?"true":"false",m==BOOTSTRAP_NOT_PRIVILEGED?"true":"false",denied(HOST)?"true":"false",denied(CODEX)?"true":"false",write_denied(CODEX)?"true":"false",denied(LEGACY)?"true":"false",write_denied(LEGACY)?"true":"false",h&&!strcmp(h,OWN_HOME)?"true":"false",wrote?"true":"false",private_mode?"true":"false",!getenv("OPENSSL_CONF")&&!getenv("OPENSSL_MODULES")?"true":"false",dns==0?"true":"false",dns);return 0;
}
"#).unwrap();
        let compile = Command::new("/Library/Developer/CommandLineTools/usr/bin/clang")
            .env_clear()
            .envs(&runtime.environment)
            .env("DEVELOPER_DIR", "/Library/Developer/CommandLineTools")
            .env("CLANG_MODULE_CACHE_PATH", runtime.paths.cache.join("clang"))
            .args([
                "-isysroot",
                "/Library/Developer/CommandLineTools/SDKs/MacOSX.sdk",
                "-mmacosx-version-min=15.0",
                "-O2",
            ])
            .arg(resources.join("cli/stand-in.c"))
            .arg("-o")
            .arg(&cli)
            .output()
            .unwrap();
        assert!(
            compile.status.success(),
            "{}",
            String::from_utf8_lossy(&compile.stderr)
        );
        fs::write(&worker,format!(r#"import fs from 'node:fs';
import {{spawnSync}} from 'node:child_process';
import {{cliEnvironment}} from '../cli/adapter.js';
const cli={},config={};
const result=spawnSync(cli,[],{{env:cliEnvironment(config),cwd:{},encoding:'utf8',timeout:5000}});
if(result.status!==0){{process.stderr.write(JSON.stringify({{code:result.error?.code,status:result.status,stderr:result.stderr}}));process.exit(1)}}
process.stdout.write(JSON.stringify({{nodeCwd:process.cwd()==={},nodeOwnedHome:process.env.HOME==={},cli:JSON.parse(result.stdout)}})+'\n');
"#,quoted(&cli).unwrap(),quoted(&data.join("external/v1/feishu/config")).unwrap(),quoted(&data.join("external/v1/feishu/cwd")).unwrap(),quoted(&runtime.paths.cwd).unwrap(),quoted(&runtime.paths.home).unwrap())).unwrap();
        let mut command = runtime.command(&node).unwrap();
        command
            .env("OPENSSL_CONF", &host)
            .env("OPENSSL_MODULES", &host)
            .arg("--no-warnings")
            .arg(&worker)
            .env_clear()
            .envs(&runtime.environment)
            .current_dir(&runtime.paths.cwd)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().unwrap();
        let deadline = Instant::now() + Duration::from_secs(15);
        let status = loop {
            if let Some(status) = child.try_wait().unwrap() {
                break status;
            }
            if Instant::now() > deadline {
                child.kill().unwrap();
                panic!("Synthetic worker timed out");
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        let mut stdout = String::new();
        let mut stderr = String::new();
        child
            .stdout
            .take()
            .unwrap()
            .read_to_string(&mut stdout)
            .unwrap();
        child
            .stderr
            .take()
            .unwrap()
            .read_to_string(&mut stderr)
            .unwrap();
        let dns_reported = serde_json::from_str::<serde_json::Value>(&stdout)
            .ok()
            .is_some_and(|v| v["cli"]["dnsCode"].is_number());
        let receipt = serde_json::json!({"syntheticOnly":true,"realSdkRuns":0,"keychainCalls":0,"httpCalls":0,"publicDnsLogicalOperationsReported":if dns_reported {Some(1)} else {None},"publicDnsLogicalOperationsUpperBound":1,"dnsPacketCount":"unobserved; OS resolver may retry internally","fakeCli":true,"fakeCliPid":serde_json::from_str::<serde_json::Value>(&stdout).ok().and_then(|v|v["cli"]["pid"].as_u64()),"actualOsSandbox":true,"status":status.code(),"stdout":stdout,"stderr":stderr,"profile":runtime.sandbox});
        let receipts =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../.local/feishu-isolation-research");
        fs::create_dir_all(&receipts).unwrap();
        fs::write(
            receipts.join(format!("worker-os-{}.json", uuid::Uuid::new_v4())),
            serde_json::to_vec_pretty(&receipt).unwrap(),
        )
        .unwrap();
        assert!(status.success(), "{receipt}");
        let result: serde_json::Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(result["nodeCwd"], true);
        assert_eq!(result["nodeOwnedHome"], true);
        for key in [
            "forbiddenExecDenied",
            "machDenied",
            "hostReadDenied",
            "codexReadDenied",
            "codexWriteDenied",
            "legacyReadDenied",
            "legacyWriteDenied",
            "ownedHome",
            "ownedWrite",
            "privateMode",
            "noNodeOpenSSL",
            "dnsSuccess",
        ] {
            assert_eq!(result["cli"][key], true, "{key}: {result}");
        }
        assert_eq!(fs::read(&host).unwrap(), b"SYNTHETIC_ONLY");
        assert_eq!(fs::read(&codex).unwrap(), b"SYNTHETIC_ONLY");
        assert_eq!(fs::read(&legacy).unwrap(), b"SYNTHETIC_ONLY");
        fs::remove_dir_all(root).unwrap();
    }
}
