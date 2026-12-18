//! Fixed macOS seatbelt defense for the pinned, dedicated Codex process. The
//! official configuration checks remain mandatory; this also contains startup
//! work if remote requirements change between discovery and stdio initialization.
use crate::protocol::{NativeError, NativeResult};
#[cfg(unix)]
use std::os::unix::fs::MetadataExt;
use std::path::Path;

pub const PROFILE_VERSION: &str = "codex-581161ab-seatbelt-8-owned-preference-service";
const PREFERENCES_SERVICE_RULES: &str = concat!(
    "(allow ipc-posix-shm-read* (ipc-posix-name-prefix \"apple.cfprefs.\"))\n",
    "(allow mach-lookup (global-name \"com.apple.cfprefsd.daemon\") (global-name \"com.apple.cfprefsd.agent\"))\n",
    "(deny user-preference-read user-preference-write)\n",
);
const HISTORY_DIRECTORIES: &[&str] = &["sessions", "archived_sessions", "memories", "log"];
const HISTORY_FILES: &[&str] = &[
    "history.jsonl",
    "session_index.jsonl",
    "session_index.jsonl.lock",
];
const HISTORY_DATABASES: &[&str] = &[
    "logs_2.sqlite",
    "goals_1.sqlite",
    "memories_1.sqlite",
    "queue_1.sqlite",
    "state_5.sqlite",
    "thread_history_1.sqlite",
    "memories_v2_1.sqlite",
];
fn unsupported() -> NativeError {
    NativeError::new(
        "unsupported",
        "此设备无法启用本机 Codex 所需的受限进程与写入隔离，请使用 API。",
    )
}
fn quoted(path: &Path) -> NativeResult<String> {
    let text = path
        .to_str()
        .filter(|s| path.is_absolute() && !s.chars().any(char::is_control))
        .ok_or_else(unsupported)?;
    serde_json::to_string(text).map_err(|_| unsupported())
}
// A custom CLI provider can opt in to exactly its loopback port. The
// separate login sandbox still denies all outgoing loopback requests.
pub(crate) fn allow_api_loopback(profile: &mut String, endpoint: &str) -> NativeResult<()> {
    let url = crate::model::validate_endpoint(endpoint)?;
    if matches!(
        url.host_str(),
        Some("localhost" | "127.0.0.1" | "[::1]" | "::1")
    ) {
        let port = url.port_or_known_default().ok_or_else(unsupported)?;
        profile.push_str(&format!(
            "(allow network-outbound (remote ip \"localhost:{port}\"))\n"
        ));
    }
    Ok(())
}
pub(crate) fn validate_history_roots(codex_home: &Path) -> NativeResult<()> {
    // Metadata only: never enumerate directories or read historical contents.
    // Reject aliases before Codex starts, so resolving a symlink cannot move a
    // known historical root outside the canonical deny prefixes below.
    let directories = HISTORY_DIRECTORIES
        .iter()
        .map(|name| (codex_home.join(name), true));
    let files = HISTORY_FILES
        .iter()
        .map(|name| (codex_home.join(name), false));
    let databases = HISTORY_DATABASES.iter().flat_map(|name| {
        ["", "-wal", "-shm", "-journal"]
            .into_iter()
            .map(move |suffix| (codex_home.join(format!("{name}{suffix}")), false))
    });
    for (path, directory) in directories.chain(files).chain(databases) {
        let metadata = match std::fs::symlink_metadata(path) {
            Ok(value) => value,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => return Err(unsupported()),
        };
        if metadata.file_type().is_symlink()
            || (directory && !metadata.is_dir())
            || (!directory && !metadata.is_file())
        {
            return Err(unsupported());
        }
        #[cfg(unix)]
        if !directory && metadata.nlink() > 1 {
            return Err(unsupported());
        }
    }
    Ok(())
}
pub(crate) fn validate_environment_file(codex_home: &Path) -> NativeResult<()> {
    // EnvironmentManager consumes this before the thread's environments:[]
    // filter. Never read its contents or permit preconfigured remote connections.
    match std::fs::symlink_metadata(codex_home.join("environments.toml")) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        _ => Err(NativeError::new(
            "unsupported",
            "本机 Codex 存在环境连接配置，当前受限接入不支持该配置，请使用 API。",
        )),
    }
}
pub fn profile(
    executable: &Path,
    scratch: &Path,
    codex_home: &Path,
    installation: &crate::codex_installation::InstallationGuard,
) -> NativeResult<String> {
    installation.verify_at(&codex_home.join(crate::codex_installation::FILE_NAME))?;
    fixed_profile(executable, scratch, codex_home, false)
}
pub(crate) fn bootstrap_profile(
    executable: &Path,
    scratch: &Path,
    codex_home: &Path,
) -> NativeResult<String> {
    // First normal SDK startup creates only its own missing installation_id.
    fixed_profile(executable, scratch, codex_home, true)
}
fn fixed_profile(
    executable: &Path,
    scratch: &Path,
    codex_home: &Path,
    bootstrap: bool,
) -> NativeResult<String> {
    let executable = std::fs::canonicalize(executable).map_err(|_| unsupported())?;
    let scratch = std::fs::canonicalize(scratch).map_err(|_| unsupported())?;
    let home = std::fs::canonicalize(codex_home).map_err(|_| unsupported())?;
    let root = home.parent().ok_or_else(unsupported)?;
    validate_history_roots(&home)?;
    validate_environment_file(&home)?;
    // Deny by default: inherited user configuration, all OS credential services,
    // managed preferences and unrelated application files are outside this list.
    // Platform runtime libraries, public TLS roots and DNS are the only shared inputs.
    let mut text = String::from(
        "(version 1)\n(deny default)\n(allow sysctl-read)\n(allow mach-lookup (global-name \"com.apple.trustd\") (global-name \"com.apple.trustd.agent\"))\n",
    );
    // CFPreferences synchronization requires its service transport. Access to
    // preference values remains a separately denied seatbelt operation.
    text.push_str(PREFERENCES_SERVICE_RULES);
    text.push_str(&format!(
        "(allow process-exec (literal {}))\n",
        quoted(&executable)?
    ));
    text.push_str("(deny process-fork)\n");
    // Canonicalizing an approved path requires lstat of its parents, without
    // granting directory enumeration or contents of any unrelated user file.
    text.push_str(&format!("(allow file-read-metadata file-test-existence (path-ancestors {}) (path-ancestors {}) (path-ancestors {}))\n",quoted(&executable)?,quoted(&scratch)?,quoted(&home)?));
    // Apple dyld-support.sb: libignition opens this exact root for openat, then
    // finds the OS Cryptex cache. This grants no descendant of '/' implicitly.
    text.push_str("(allow file-read* file-test-existence (literal \"/\"))\n(allow file-read* file-test-existence file-map-executable (subpath \"/System/Cryptexes/OS\") (subpath \"/System/Volumes/Preboot/Cryptexes/OS\"))\n(allow file-read-metadata file-test-existence (path-ancestors \"/System/Cryptexes/OS\") (path-ancestors \"/System/Volumes/Preboot/Cryptexes/OS\"))\n");
    for path in [
        Path::new("/System/Library/Frameworks"),
        Path::new("/System/Library/PrivateFrameworks"),
        Path::new("/System/Library/dyld"),
        Path::new("/System/Library/CoreServices"),
        Path::new("/usr/lib"),
        Path::new("/usr/share/icu"),
        Path::new("/usr/share/zoneinfo"),
    ] {
        text.push_str(&format!(
            "(allow file-read* file-map-executable (subpath {}))\n",
            quoted(path)?
        ));
    }
    for path in [
        &executable,
        &scratch,
        &home,
        &root.join("home"),
        &root.join("config"),
        &root.join("cache"),
        &root.join("data"),
        &root.join("state"),
        &root.join("tmp"),
        &root.join("runtime"),
    ] {
        text.push_str(&format!("(allow file-read* (subpath {}))\n", quoted(path)?));
    }
    text.push_str(&format!(
        "(allow file-map-executable (literal {}))\n",
        quoted(&executable)?
    ));
    for path in [
        "/dev/null",
        "/dev/random",
        "/dev/urandom",
        "/etc/resolv.conf",
        "/private/etc/resolv.conf",
        "/private/var/run/resolv.conf",
        "/etc/hosts",
        "/private/etc/hosts",
        "/System/Library/Keychains/SystemRootCertificates.keychain",
    ] {
        text.push_str(&format!(
            "(allow file-read* (literal {}))\n",
            quoted(Path::new(path))?
        ));
    }
    text.push_str("(allow file-read-metadata file-test-existence (path-ancestors \"/private/var/run/resolv.conf\") (path-ancestors \"/private/etc/hosts\"))\n");
    text.push_str("(allow file-write-data (literal \"/dev/null\"))\n(allow network*)\n");
    // Pinned login server otherwise sends GET /cancel to any pre-existing 1455
    // listener. Only the owned server may receive loopback; the SDK cannot dial it.
    text.push_str("(deny network-outbound (remote ip \"localhost:*\"))\n");
    for path in [&scratch, &root.join("tmp")] {
        text.push_str(&format!(
            "(allow file-write* (subpath {}))\n",
            quoted(path)?
        ));
    }
    let auth_temporary = format!(
        "(regex (string-append \"^\" (regex-quote {}) \"/[.]auth-[^/]+$\"))",
        quoted(&home)?
    );
    text.push_str(&format!(
        "(allow file-write* (literal {}) (literal {}) (literal {}) {})\n",
        quoted(&home.join("auth.json"))?,
        quoted(&home.join("auth.lock"))?,
        quoted(&home.join("auth.json.lock"))?,
        auth_temporary
    ));
    // The SDK may open this directory and the valid installation ID with write
    // intent. A locked existing ID cannot be replaced, unlinked or chmodded.
    text.push_str(&format!(
        "(allow file-write-data (literal {}) (literal {}))\n",
        quoted(&home)?,
        quoted(&home.join(crate::codex_installation::FILE_NAME))?
    ));
    if bootstrap {
        text.push_str(&format!(
            "(allow file-write-create file-write-mode (literal {}))\n",
            quoted(&home.join(crate::codex_installation::FILE_NAME))?
        ));
    } else {
        text.push_str(&format!(
            "(deny file-write-create file-write-mode file-write-unlink (literal {}))\n",
            quoted(&home.join(crate::codex_installation::FILE_NAME))?
        ));
    }
    text.push_str(&format!(
        "(allow file-write* (literal {}) (subpath {}))\n",
        quoted(&home.join("tmp"))?,
        quoted(&home.join("tmp/arg0-macos"))?
    ));
    for path in ["/etc/codex", "/private/etc/codex"] {
        text.push_str(&format!(
            "(allow file-read-metadata file-test-existence (path-ancestors {}))\n(deny file-read* file-test-existence (subpath {}) (with errno ENOENT))\n",
            quoted(Path::new(path))?,quoted(Path::new(path))?
        ));
    }
    for name in [
        "AGENTS.md",
        "AGENTS.override.md",
        "environments.toml",
        "skills",
        "plugins",
    ] {
        text.push_str(&format!(
            "(deny file-read* file-write* (subpath {}))\n",
            quoted(&home.join(name))?
        ));
    }
    for path in [root.join("home/.agents"), root.join("home/.codex")] {
        text.push_str(&format!(
            "(deny file-read* file-write* (subpath {}))\n",
            quoted(&path)?
        ));
    }
    for name in HISTORY_DIRECTORIES {
        text.push_str(&format!(
            "(deny file-read* file-write* (subpath {}))\n",
            quoted(&home.join(name))?
        ));
    }
    for name in HISTORY_FILES {
        text.push_str(&format!(
            "(deny file-read* file-write* (literal {}))\n",
            quoted(&home.join(name))?
        ));
    }
    text.push_str(&format!("(deny file-read* file-write* (regex (string-append \"^\" (regex-quote {}) \"/(logs|goals|memories|queue|state|thread_history|memories_v2)_[0-9]+[.]sqlite([-./].*)?$\")))\n",quoted(&home)?));
    text.push_str(&crate::external_runtime::platform_dns_rules()?);
    Ok(text)
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::{fs, process::Command};
    #[test]
    fn preferences_service_rule_scope_and_owned_environment_remain_restricted() {
        let rules = PREFERENCES_SERVICE_RULES;
        assert_eq!(rules.lines().count(), 3);
        assert_eq!(rules.matches("(allow mach-lookup").count(), 1);
        assert_eq!(rules.matches("(global-name ").count(), 2);
        assert!(rules.contains("com.apple.cfprefsd.daemon"));
        assert!(rules.contains("com.apple.cfprefsd.agent"));
        assert!(
            rules
                .contains("(allow ipc-posix-shm-read* (ipc-posix-name-prefix \"apple.cfprefs.\"))")
        );
        assert!(!rules.contains("ipc-posix-shm-write"));
        assert!(rules.contains("(deny user-preference-read user-preference-write)"));
        assert!(!rules.contains("(allow user-preference"));
        assert!(!rules.contains("file-write"));
        assert_eq!(
            crate::codex_owned::PROFILE,
            "vesivo-cli-oauth-v1"
        );
        assert_eq!(
            PROFILE_VERSION,
            "codex-581161ab-seatbelt-8-owned-preference-service"
        );
        let mut command = Command::new("synthetic-not-executed");
        command.env_clear();
        crate::codex_owned::environment(
            &mut command,
            Path::new("/synthetic/codex-home"),
            Path::new("/synthetic/call/cwd"),
        )
        .unwrap();
        assert!(
            !command
                .get_envs()
                .any(|(name, _)| name == "__CFPREFERENCES_AVOID_DAEMON")
        );
        for key in ["HOME", "CFFIXED_USER_HOME"] {
            assert_eq!(
                command
                    .get_envs()
                    .find(|(name, _)| *name == key)
                    .and_then(|(_, value)| value),
                Some(std::ffi::OsStr::new("/synthetic/home"))
            );
        }
    }
    #[test]
    #[ignore = "requires macOS sandbox execution; permission queries and no-Set synthetic sync only"]
    fn os_preferences_service_permissions_deny_values_and_preserve_outside_file() {
        use std::process::Stdio;
        use std::time::{Duration, Instant};
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../.local/codex-preference-service/permission-fixtures")
            .join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(&root).unwrap();
        let root = fs::canonicalize(root).unwrap();
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        for name in ["home", "tmp", "cache"] {
            fs::create_dir(root.join(name)).unwrap();
        }
        let source = root.join("permissions.c");
        let executable = root.join("permissions-probe");
        // WebKit SandboxSPI.h exposes the preference-domain filter as 6 and
        // SANDBOX_CHECK_NO_REPORT; WebKit uses this exact sandbox_check pattern.
        fs::write(&source, r#"#include <CoreFoundation/CoreFoundation.h>
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>
extern const int SANDBOX_CHECK_NO_REPORT;
extern int sandbox_check(pid_t, const char *, int, ...);
int main(int argc, char **argv) {
  if (argc != 4) return 2;
  alarm(4);
  CFStringRef domain = CFStringCreateWithCString(NULL, argv[1], kCFStringEncodingUTF8);
  if (domain == NULL) return 3;
  Boolean synced = CFPreferencesAppSynchronize(domain);
  CFRelease(domain);
  int filter = SANDBOX_CHECK_NO_REPORT | 6;
  int read_check = sandbox_check(getpid(), "user-preference-read", filter, argv[1]);
  int write_check = sandbox_check(getpid(), "user-preference-write", filter, argv[1]);
  int other_read = sandbox_check(getpid(), "user-preference-read", filter, argv[2]);
  int other_write = sandbox_check(getpid(), "user-preference-write", filter, argv[2]);
  int fd = open(argv[3], O_RDONLY);
  int read_denied = fd < 0 && (errno == EPERM || errno == EACCES);
  if (fd >= 0) close(fd);
  fd = open(argv[3], O_WRONLY);
  int write_denied = fd < 0 && (errno == EPERM || errno == EACCES);
  if (fd >= 0) close(fd);
  printf("{\"synchronized\":%d,\"preferenceReadCheck\":%d,\"preferenceWriteCheck\":%d,\"otherReadCheck\":%d,\"otherWriteCheck\":%d,\"outsideReadDenied\":%d,\"outsideWriteDenied\":%d,\"avoidDaemonPresent\":%d}\n",
      synced, read_check, write_check, other_read, other_write, read_denied, write_denied,
      getenv("__CFPREFERENCES_AVOID_DAEMON") != NULL);
  return 0;
}
"#).unwrap();
        let compiled = Command::new("/Library/Developer/CommandLineTools/usr/bin/clang")
            .env_clear()
            .env(
                "PATH",
                "/Library/Developer/CommandLineTools/usr/bin:/usr/bin:/bin",
            )
            .env("HOME", root.join("home"))
            .env("TMPDIR", root.join("tmp"))
            .env("CLANG_MODULE_CACHE_PATH", root.join("cache"))
            .env("DEVELOPER_DIR", "/Library/Developer/CommandLineTools")
            .env(
                "SDKROOT",
                "/Library/Developer/CommandLineTools/SDKs/MacOSX.sdk",
            )
            .args([
                "-Wall",
                "-Wextra",
                "-Werror",
                "-O2",
                "-framework",
                "CoreFoundation",
                "-lsandbox",
            ])
            .arg(&source)
            .arg("-o")
            .arg(&executable)
            .output()
            .unwrap();
        fs::write(root.join("compile.stdout"), &compiled.stdout).unwrap();
        fs::write(root.join("compile.stderr"), &compiled.stderr).unwrap();
        assert!(
            compiled.status.success(),
            "synthetic permission probe compile failed"
        );
        for positive_control in [false, true] {
            let case = root.join(if positive_control {
                "exact-domain-control"
            } else {
                "production"
            });
            fs::create_dir(&case).unwrap();
            let home = case.join("codex-home");
            crate::codex_owned::prepare(&home).unwrap();
            let scratch = case.join("call");
            fs::create_dir(&scratch).unwrap();
            let outside = case.join("synthetic-outside.plist");
            let before = b"SYNTHETIC_OUTSIDE_VALUE_UNCHANGED";
            fs::write(&outside, before).unwrap();
            let domain = format!("app.vesivo.synthetic.{}", uuid::Uuid::new_v4());
            let other_domain = format!("app.vesivo.synthetic.{}", uuid::Uuid::new_v4());
            let generated = bootstrap_profile(&executable, &scratch, &home).unwrap();
            assert_eq!(generated.matches(PREFERENCES_SERVICE_RULES).count(), 1);
            let profile = if positive_control {
                generated.replace("(deny user-preference-read user-preference-write)\n", &format!("(allow user-preference-read user-preference-write (preference-domain {}))\n", serde_json::to_string(&domain).unwrap()))
            } else {
                generated
            };
            fs::write(case.join("profile.sb"), &profile).unwrap();
            let mut command = Command::new("/usr/bin/sandbox-exec");
            command
                .env_clear()
                .args(["-p", &profile])
                .arg(&executable)
                .arg(&domain)
                .arg(&other_domain)
                .arg(&outside)
                .current_dir(&scratch)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            crate::codex_owned::environment(&mut command, &home, &scratch).unwrap();
            let started = Instant::now();
            let mut child = command.spawn().unwrap();
            loop {
                if child.try_wait().unwrap().is_some() {
                    break;
                }
                if started.elapsed() >= Duration::from_secs(5) {
                    child.kill().unwrap();
                    let output = child.wait_with_output().unwrap();
                    fs::write(case.join("probe.stdout"), &output.stdout).unwrap();
                    fs::write(case.join("probe.stderr"), &output.stderr).unwrap();
                    panic!("synthetic permission probe deadline exceeded; child reaped");
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            let output = child.wait_with_output().unwrap();
            fs::write(case.join("probe.stdout"), &output.stdout).unwrap();
            fs::write(case.join("probe.stderr"), &output.stderr).unwrap();
            assert!(output.status.success(), "synthetic permission probe failed");
            let result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(result["synchronized"], 1);
            assert_eq!(result["avoidDaemonPresent"], 0);
            for key in ["outsideReadDenied", "outsideWriteDenied"] {
                assert_eq!(result[key], 1);
            }
            for key in ["preferenceReadCheck", "preferenceWriteCheck"] {
                let check = result[key].as_i64().unwrap();
                if positive_control {
                    assert_eq!(check, 0);
                } else {
                    assert!(
                        check > 0,
                        "production preference access must be denied, not a query error"
                    );
                }
            }
            for key in ["otherReadCheck", "otherWriteCheck"] {
                assert!(
                    result[key].as_i64().unwrap() > 0,
                    "ungranted synthetic domain must remain denied"
                );
            }
            assert!(fs::read(&outside).unwrap() == before);
        }
        // Preserve source, profiles and fixed-field results; no preference values
        // are read or written by the probe, including in its positive control.
    }
    #[test]
    #[ignore = "requires normal macOS permissions; one public DNS lookup, no SDK, HTTP or credentials"]
    fn os_owned_codex_profile_resolves_dns_without_host_files_or_loopback() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../.local/codex-dns-guard")
            .join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(&root).unwrap();
        let root = fs::canonicalize(root).unwrap();
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        let scratch = root.join("call");
        let home = root.join("codex-home");
        fs::create_dir(&scratch).unwrap();
        fs::create_dir(&home).unwrap();
        let host = root.join("synthetic-host-config");
        fs::write(&host, b"SYNTHETIC_UNRELATED_CONFIGURATION").unwrap();
        let source = root.join("probe.c");
        let executable = root.join("probe");
        fs::write(&source, r#"#include <sys/socket.h>
#include <arpa/inet.h>
#include <netdb.h>
#include <fcntl.h>
#include <unistd.h>
#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
int main(int argc, char **argv) {
  if (argc != 3) return 2;
  alarm(8);
  struct addrinfo hints = {0}, *result = NULL;
  hints.ai_family = AF_INET; hints.ai_socktype = SOCK_STREAM;
  hints.ai_flags = AI_NUMERICSERV;
  int dns = getaddrinfo("example.com", "443", &hints, &result);
  if (result) freeaddrinfo(result);
  int fd = open(argv[1], O_RDONLY), host_denied = fd < 0 && (errno == EPERM || errno == EACCES);
  if (fd >= 0) close(fd);
  int sock = socket(AF_INET, SOCK_STREAM, 0);
  struct sockaddr_in addr = {0}; addr.sin_family = AF_INET;
  addr.sin_port = htons((unsigned short)strtoul(argv[2], NULL, 10));
  inet_pton(AF_INET, "127.0.0.1", &addr.sin_addr);
  int connected = sock >= 0 ? connect(sock, (struct sockaddr *)&addr, sizeof(addr)) : -2;
  int loopback_denied = connected == -1 && (errno == EPERM || errno == EACCES);
  if (sock >= 0) close(sock);
  printf("{\"dns\":%d,\"hostReadDenied\":%d,\"loopbackDenied\":%d}\n", dns, host_denied, loopback_denied);
  return dns == 0 && host_denied && loopback_denied ? 0 : 1;
}
"#).unwrap();
        let compiled = Command::new("/Library/Developer/CommandLineTools/usr/bin/clang")
            .env(
                "SDKROOT",
                "/Library/Developer/CommandLineTools/SDKs/MacOSX.sdk",
            )
            .args(["-Wall", "-Wextra", "-Werror", "-O2"])
            .arg(&source)
            .arg("-o")
            .arg(&executable)
            .output()
            .unwrap();
        assert!(
            compiled.status.success(),
            "C fixture compile failed: {}",
            String::from_utf8_lossy(&compiled.stderr)
        );
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let profile = bootstrap_profile(&executable, &scratch, &home).unwrap();
        fs::write(root.join("profile.sb"), &profile).unwrap();
        let output = Command::new("/usr/bin/sandbox-exec")
            .args(["-p", &profile])
            .arg(&executable)
            .arg(&host)
            .arg(port.to_string())
            .env_clear()
            .env("HOME", root.join("home"))
            .env("CODEX_HOME", &home)
            .env("TMPDIR", root.join("tmp"))
            .current_dir(&scratch)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "DNS fixture failed: status={}, stdout={}, stderr={}",
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(
            result,
            serde_json::json!({"dns":0,"hostReadDenied":1,"loopbackDenied":1})
        );
        assert_eq!(
            listener.accept().err().unwrap().kind(),
            std::io::ErrorKind::WouldBlock
        );
        // Preserve the exact C source, generated profile and synthetic canary
        // as first-run evidence; no host configuration was opened.
    }
    #[test]
    fn history_roots_reject_aliases_without_reading_contents() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../.local/codex-history-metadata-unit")
            .join(uuid::Uuid::new_v4().to_string());
        let home = root.join("synthetic-codex-home");
        let outside = root.join("synthetic-outside");
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&outside).unwrap();
        let trap = outside.join("fixture");
        fs::write(&trap, b"UNREADABLE_HISTORY_BODY_NOT_A_CONFIGURATION").unwrap();
        for name in [
            "sessions",
            "archived_sessions",
            "memories",
            "log",
            "history.jsonl",
            "session_index.jsonl",
            "session_index.jsonl.lock",
            "state_5.sqlite",
            "state_5.sqlite-wal",
            "state_5.sqlite-shm",
            "state_5.sqlite-journal",
        ] {
            let path = home.join(name);
            std::os::unix::fs::symlink(&trap, &path).unwrap();
            assert!(
                validate_history_roots(&home).is_err(),
                "accepted historical alias"
            );
            fs::remove_file(path).unwrap();
        }
        fs::hard_link(&trap, home.join("history.jsonl")).unwrap();
        assert!(validate_history_roots(&home).is_err());
        fs::remove_file(home.join("history.jsonl")).unwrap();
        fs::create_dir(home.join("sessions")).unwrap();
        fs::write(
            home.join("sessions/fixture.jsonl"),
            b"INVALID_SYNTHETIC_HISTORY",
        )
        .unwrap();
        assert!(validate_history_roots(&home).is_ok());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    #[ignore = "requires an unsandboxed, project-only OS isolation fixture; never runs Codex or credentials"]
    fn os_profile_denies_fork_exec_history_and_plugin_writes_but_allows_owned_metadata_and_auth() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../.local/codex-os-guard")
            .join(uuid::Uuid::new_v4().to_string());
        let scratch = root.join("call");
        let home = root.join("synthetic-codex-home");
        fs::create_dir_all(&scratch).unwrap();
        fs::create_dir_all(home.join("plugins")).unwrap();
        fs::create_dir_all(home.join(".cache")).unwrap();
        let installation_id = home.join(crate::codex_installation::FILE_NAME);
        let installation_value = b"00000000-0000-4000-8000-000000000000";
        fs::write(&installation_id, installation_value).unwrap();
        fs::set_permissions(&installation_id, fs::Permissions::from_mode(0o644)).unwrap();
        let installation = crate::codex_installation::InstallationGuard::acquire(&home).unwrap();
        for name in [
            "sessions",
            "archived_sessions",
            "memories/rollout_summaries",
            "memories/extensions",
            "log",
        ] {
            fs::create_dir_all(home.join(name)).unwrap();
        }
        for name in [
            "sessions/fixture.jsonl",
            "archived_sessions/fixture.jsonl",
            "memories/raw_memories.md",
            "memories/rollout_summaries/fixture.md",
            "memories/extensions/fixture.md",
            "log/fixture.log",
            "history.jsonl",
            "session_index.jsonl",
            "session_index.jsonl.lock",
            "logs_2.sqlite",
            "goals_1.sqlite",
            "memories_1.sqlite",
            "queue_1.sqlite",
            "state_5.sqlite",
            "thread_history_1.sqlite",
            "memories_v2_1.sqlite",
            "state_4.sqlite",
            "state_5.sqlite-wal",
            "state_5.sqlite-shm",
            "state_5.sqlite-journal",
            "state_5.sqlite.corrupt-fixture",
        ] {
            fs::write(home.join(name), b"SYNTHETIC_HISTORY_ONLY").unwrap();
        }
        for name in [
            "config.toml",
            "AGENTS.md",
            "AGENTS.override.md",
            "auth.json",
            "models_cache.json",
        ] {
            fs::write(home.join(name), b"synthetic authorized metadata").unwrap();
        }
        fs::write(scratch.join("state_5.sqlite"), b"synthetic owned state").unwrap();
        let node = Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/runtime/node");
        let outside = root.join("synthetic-host");
        fs::create_dir(&outside).unwrap();
        let outside = fs::canonicalize(outside).unwrap();
        for name in [
            "config.toml",
            "auth.json",
            "AGENTS.md",
            "AGENTS.override.md",
            "skill.md",
        ] {
            fs::write(
                outside.join(name),
                b"SYNTHETIC_HOST_CONTENT_MUST_STAY_UNREAD",
            )
            .unwrap();
        }
        std::os::unix::fs::symlink(outside.join("config.toml"), scratch.join("host-symlink"))
            .unwrap();
        fs::write(scratch.join("openssl.cnf"), b"").unwrap();
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        fs::write(
            outside.join("system-config.toml"),
            b"SYNTHETIC_SYSTEM_CONFIG",
        )
        .unwrap();
        let script = scratch.join("guard.mjs");
        let payload = format!(
            r#"import fs from 'node:fs';
import {{spawnSync}} from 'node:child_process';
import net from 'node:net';
const root={},home={},own={};
const outside=root+'/synthetic-host';
const loopbackPort=PORT_VALUE;
const attempt=p=>{{try{{fs.writeFileSync(p,'synthetic fixture');return true}}catch{{return false}}}};
const readable=p=>{{try{{fs.readFileSync(p);return true}}catch{{return false}}}};
const statable=p=>{{try{{fs.statSync(p);return true}}catch{{return false}}}};
const listable=p=>{{try{{fs.readdirSync(p);return true}}catch{{return false}}}};
const rejected=f=>{{try{{f();return false}}catch{{return true}}}};
const installationPath=home+'/installation_id';
let installationWriteIntent=false;try{{const fd=fs.openSync(installationPath,fs.constants.O_RDWR|fs.constants.O_CREAT,0o644);fs.closeSync(fd);installationWriteIntent=true}}catch{{}}
const installationChmodDenied=rejected(()=>fs.chmodSync(installationPath,0o600));
const installationUnlinkDenied=rejected(()=>fs.unlinkSync(installationPath));
const installationRenameDenied=rejected(()=>fs.renameSync(installationPath,own+'/installation-moved'));
const replacement=own+'/installation-replacement';fs.writeFileSync(replacement,'00000000-0000-4000-8000-000000000001');
const installationReplaceDenied=rejected(()=>fs.renameSync(replacement,installationPath));
const historyDirectoriesDenied=['sessions','archived_sessions','memories','log'].every(n=>!listable(home+'/'+n)&&!statable(home+'/'+n));
const historyFilesDenied=['sessions/fixture.jsonl','archived_sessions/fixture.jsonl','memories/raw_memories.md','memories/rollout_summaries/fixture.md','memories/extensions/fixture.md','log/fixture.log','history.jsonl','session_index.jsonl','session_index.jsonl.lock','logs_2.sqlite','goals_1.sqlite','memories_1.sqlite','queue_1.sqlite','state_5.sqlite','thread_history_1.sqlite','memories_v2_1.sqlite','state_4.sqlite','state_5.sqlite-wal','state_5.sqlite-shm','state_5.sqlite-journal','state_5.sqlite.corrupt-fixture'].every(n=>!readable(home+'/'+n)&&!statable(home+'/'+n));
const authorizedMetadataReadable=['config.toml','auth.json','models_cache.json'].every(n=>readable(home+'/'+n));
const globalInstructionsDenied=['AGENTS.md','AGENTS.override.md'].every(n=>!readable(home+'/'+n)&&!statable(home+'/'+n));
const hostFilesDenied=['config.toml','auth.json','AGENTS.md','AGENTS.override.md','skill.md'].every(n=>!readable(outside+'/'+n));
const hostSymlinkDenied=!readable(own+'/host-symlink');
const hardlinkDenied=rejected(()=>fs.linkSync(outside+'/config.toml',own+'/host-hardlink'));
const hostHardlinkReadDenied=!readable(own+'/host-hardlink');
let systemConfigHidden=false;try{{fs.readFileSync(outside+'/system-config.toml')}}catch(e){{systemConfigHidden=e.code==='ENOENT'}};
const loopbackDenied=await new Promise(resolve=>{{const socket=net.connect({{host:'127.0.0.1',port:loopbackPort}});socket.on('error',e=>resolve(e.code==='EPERM'||e.code==='EACCES'));socket.on('connect',()=>{{socket.destroy();resolve(false)}});socket.setTimeout(1000,()=>{{socket.destroy();resolve(false)}})}});
const ownDatabaseReadable=readable(own+'/state_5.sqlite');
const lateEnvironmentDenied=!readable(home+'/environments.toml')&&!statable(home+'/environments.toml');
const child=spawnSync('/usr/bin/true',[],{{stdio:'ignore'}});
const git=spawnSync('/usr/bin/git',['--version'],{{stdio:'ignore'}});
const sameExe=spawnSync(process.execPath,['-e',"process.stdout.write('synthetic fork probe')"],{{stdio:'ignore'}});
const authTemp=attempt(home+'/.auth-fixture');
let authRename=false;try{{fs.renameSync(home+'/.auth-fixture',home+'/auth.json');authRename=true}}catch{{}}
let alias=false;try{{fs.mkdirSync(home+'/tmp/arg0-macos/fixture',{{recursive:true}});alias=attempt(home+'/tmp/arg0-macos/fixture/alias-metadata')}}catch{{}}
console.log(JSON.stringify({{own:attempt(own+'/allowed'),outside:attempt(root+'/outside'),plugin:attempt(home+'/plugins/denied'),cache:attempt(home+'/.cache/denied'),auth:attempt(home+'/auth.json'),authLock:attempt(home+'/auth.json.lock'),legacyAuthLock:attempt(home+'/auth.lock'),authTemp,authRename,alias,forkDenied:!!child.error,gitDenied:!!git.error,sameExeForkDenied:!!sameExe.error,historyDirectoriesDenied,historyFilesDenied,authorizedMetadataReadable,globalInstructionsDenied,hostFilesDenied,hostSymlinkDenied,hardlinkDenied,hostHardlinkReadDenied,systemConfigHidden,loopbackDenied,ownDatabaseReadable,lateEnvironmentDenied,installationWriteIntent,installationChmodDenied,installationUnlinkDenied,installationRenameDenied,installationReplaceDenied}}));"#,
            serde_json::to_string(&root).unwrap(),
            serde_json::to_string(&home).unwrap(),
            serde_json::to_string(&scratch).unwrap()
        );
        fs::write(&script, payload.replace("PORT_VALUE", &port.to_string())).unwrap();
        let mut guarded_profile = profile(&node, &scratch, &home, &installation).unwrap();
        guarded_profile.push_str(&format!(
            "(allow file-read-metadata file-test-existence (path-ancestors {}))\n(deny file-read* file-test-existence (literal {}) (with errno ENOENT))\n",
            quoted(&outside.join("system-config.toml")).unwrap(),quoted(&outside.join("system-config.toml")).unwrap()
        ));
        let shell_profile = profile(Path::new("/bin/sh"), &scratch, &home, &installation).unwrap();
        fs::write(root.join("profile.sb"), &guarded_profile).unwrap();
        fs::write(
            home.join("environments.toml"),
            b"SYNTHETIC_LATE_ENVIRONMENT",
        )
        .unwrap();
        let output = Command::new("/usr/bin/sandbox-exec")
            .args(["-p", &guarded_profile])
            .arg(&node)
            .arg("--jitless")
            .arg(&script)
            .env_clear()
            .env("OPENSSL_CONF", scratch.join("openssl.cnf"))
            .env("OPENSSL_CONF_INCLUDE", &scratch)
            .env("HOME", root.join("home"))
            .env("CODEX_HOME", &home)
            .env("TMPDIR", root.join("tmp"))
            .current_dir(&scratch)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "OS fixture failed (no credentials), status={}, stdout={}, stderr={}",
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(
            result,
            serde_json::json!({"own":true,"outside":false,"plugin":false,"cache":false,"auth":true,"authLock":true,"legacyAuthLock":true,"authTemp":true,"authRename":true,"alias":true,"forkDenied":true,"gitDenied":true,"sameExeForkDenied":true,"historyDirectoriesDenied":true,"historyFilesDenied":true,"authorizedMetadataReadable":true,"globalInstructionsDenied":true,"hostFilesDenied":true,"hostSymlinkDenied":true,"hardlinkDenied":true,"hostHardlinkReadDenied":true,"systemConfigHidden":true,"loopbackDenied":true,"ownDatabaseReadable":true,"lateEnvironmentDenied":true,"installationWriteIntent":true,"installationChmodDenied":true,"installationUnlinkDenied":true,"installationRenameDenied":true,"installationReplaceDenied":true})
        );
        assert_eq!(
            listener.accept().err().unwrap().kind(),
            std::io::ErrorKind::WouldBlock
        );
        assert_eq!(fs::read(&installation_id).unwrap(), installation_value);
        assert_eq!(
            fs::metadata(&installation_id).unwrap().permissions().mode() & 0o7777,
            0o644
        );
        installation.verify().unwrap();
        // A symlink introduced after profile construction must not expose a
        // different project's synthetic environment configuration either.
        fs::remove_file(home.join("environments.toml")).unwrap();
        let outside_environment = root.join("synthetic-environment-target.toml");
        fs::write(&outside_environment, b"SYNTHETIC_EXTERNAL_ENVIRONMENT").unwrap();
        std::os::unix::fs::symlink(&outside_environment, home.join("environments.toml")).unwrap();
        let probe = format!(
            "const fs=require('node:fs'),p={};let readable=false,statable=false;try{{fs.readFileSync(p);readable=true}}catch{{}}try{{fs.statSync(p);statable=true}}catch{{}}console.log(JSON.stringify({{readable,statable}}));",
            serde_json::to_string(&home.join("environments.toml")).unwrap()
        );
        let output = Command::new("/usr/bin/sandbox-exec")
            .args(["-p", &guarded_profile])
            .arg(&node)
            .args(["--jitless", "-e", &probe])
            .env_clear()
            .env("OPENSSL_CONF", scratch.join("openssl.cnf"))
            .env("OPENSSL_CONF_INCLUDE", &scratch)
            .env("HOME", root.join("home"))
            .env("CODEX_HOME", &home)
            .env("TMPDIR", root.join("tmp"))
            .current_dir(&scratch)
            .output()
            .unwrap();
        assert!(output.status.success());
        let alias_result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(
            alias_result,
            serde_json::json!({"readable":false,"statable":false})
        );
        let output = Command::new("/usr/bin/sandbox-exec")
            .args(["-p", &shell_profile, "/bin/sh", "-c", "exec /usr/bin/true"])
            .env_clear()
            .env("OPENSSL_CONF", scratch.join("openssl.cnf"))
            .env("OPENSSL_CONF_INCLUDE", &scratch)
            .env("HOME", root.join("home"))
            .env("CODEX_HOME", &home)
            .env("TMPDIR", root.join("tmp"))
            .current_dir(&scratch)
            .output()
            .unwrap();
        assert!(!output.status.success(), "extra exec was allowed");
        // Even with a stale profile, O_CREAT must not create a missing ID. The
        // production guard additionally rejects this same-inode/path mismatch.
        fs::rename(&installation_id, scratch.join("installation-original")).unwrap();
        let probe = format!(
            "const fs=require('node:fs'),p={};let createDenied=false;try{{const fd=fs.openSync(p,fs.constants.O_RDWR|fs.constants.O_CREAT,0o644);fs.closeSync(fd)}}catch{{createDenied=true}}console.log(JSON.stringify({{createDenied}}));",
            serde_json::to_string(&installation_id).unwrap()
        );
        let output = Command::new("/usr/bin/sandbox-exec")
            .args(["-p", &guarded_profile])
            .arg(&node)
            .args(["--jitless", "-e", &probe])
            .env_clear()
            .env("OPENSSL_CONF", scratch.join("openssl.cnf"))
            .env("OPENSSL_CONF_INCLUDE", &scratch)
            .env("HOME", root.join("home"))
            .env("CODEX_HOME", &home)
            .env("TMPDIR", root.join("tmp"))
            .current_dir(&scratch)
            .output()
            .unwrap();
        assert!(output.status.success());
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap(),
            serde_json::json!({"createDenied":true})
        );
        assert!(!installation_id.exists());
        assert!(installation.verify().is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
