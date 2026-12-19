//! Fixed macOS seatbelt defense for the pinned, dedicated Codex process. The
//! official configuration checks remain mandatory; this also contains startup
//! work if remote requirements change between discovery and stdio initialization.
use crate::protocol::{NativeError, NativeResult};
#[cfg(unix)]
use std::os::unix::fs::MetadataExt;
use std::path::Path;

pub const PROFILE_VERSION: &str = "codex-581161ab-seatbelt-4";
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
    let executable = std::fs::canonicalize(executable).map_err(|_| unsupported())?;
    let scratch = std::fs::canonicalize(scratch).map_err(|_| unsupported())?;
    let home = std::fs::canonicalize(codex_home).map_err(|_| unsupported())?;
    validate_history_roots(&home)?;
    let installation_path = home.join(crate::codex_installation::FILE_NAME);
    installation.verify_at(&installation_path)?;
    // Regex literals #"..." preserve regex escapes, so applying JSON quoting
    // there double-escapes them. Use the platform regex-quote with ordinary
    // strings, and [.] for the exact dot. This admits only direct .auth- files.
    let auth_temporary = format!(
        "(regex (string-append \"^\" (regex-quote {}) \"/[.]auth-[^/]+$\"))",
        quoted(&home)?
    );
    let mut history_reads = String::new();
    for name in HISTORY_DIRECTORIES {
        history_reads.push_str(&format!("  (subpath {})\n", quoted(&home.join(name))?));
    }
    for name in HISTORY_FILES {
        history_reads.push_str(&format!("  (literal {})\n", quoted(&home.join(name))?));
    }
    // Also deny a configuration introduced after preflight. The production
    // child environment does not inherit CODEX_EXEC_SERVER_URL.
    history_reads.push_str(&format!(
        "  (literal {})\n",
        quoted(&home.join("environments.toml"))?
    ));
    // Pinned state/src/sqlite.rs defines these DB families. Include earlier
    // numbered versions, sidecars and recovery copies without reading names.
    history_reads.push_str(&format!(
        "  (regex (string-append \"^\" (regex-quote {}) \"/(logs|goals|memories|queue|state|thread_history|memories_v2)_[0-9]+[.]sqlite([-./].*)?$\"))\n",
        quoted(&home)?
    ));
    // Pinned public source: arg0/src/lib.rs350..367; login/auth/storage.rs167,
    // 206; storage_commit.rs33..51; storage_file.rs62..66. Auth symlinks are
    // refused by preflight. No broad CODEX_HOME/plugin/cache write grant exists.
    Ok(format!(
        "(version 1)\n(allow default)\n(deny process-fork)\n(deny process-exec (require-not (literal {})))\n(deny file-write* (require-not (require-any\n  (subpath {})\n  (literal {})\n  (literal {})\n  (literal {})\n  (literal {})\n  {}\n  (literal {})\n  (subpath {})\n  (literal {})\n)))\n(deny file-write-create file-write-mode file-write-unlink (literal {}))\n(deny file-read* (require-any\n{}))\n",
        quoted(&executable)?,
        quoted(&scratch)?,
        quoted(&home)?,
        quoted(&home.join("auth.json"))?,
        quoted(&home.join("auth.lock"))?,
        quoted(&home.join("auth.json.lock"))?,
        auth_temporary,
        quoted(&home.join("tmp"))?,
        quoted(&home.join("tmp/arg0-macos"))?,
        quoted(&installation_path)?,
        quoted(&installation_path)?,
        history_reads,
    ))
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::{fs, process::Command};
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
        let script = root.join("guard.mjs");
        let payload = format!(
            r#"import fs from 'node:fs';
import {{spawnSync}} from 'node:child_process';
const root={},home={},own={};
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
const authorizedMetadataReadable=['config.toml','AGENTS.md','AGENTS.override.md','auth.json','models_cache.json'].every(n=>readable(home+'/'+n));
const ownDatabaseReadable=readable(own+'/state_5.sqlite');
const lateEnvironmentDenied=!readable(home+'/environments.toml')&&!statable(home+'/environments.toml');
const child=spawnSync('/usr/bin/true',[],{{stdio:'ignore'}});
const git=spawnSync('/usr/bin/git',['--version'],{{stdio:'ignore'}});
const sameExe=spawnSync(process.execPath,['-e',"process.stdout.write('synthetic fork probe')"],{{stdio:'ignore'}});
const authTemp=attempt(home+'/.auth-fixture');
let authRename=false;try{{fs.renameSync(home+'/.auth-fixture',home+'/auth.json');authRename=true}}catch{{}}
let alias=false;try{{fs.mkdirSync(home+'/tmp/arg0-macos/fixture',{{recursive:true}});alias=attempt(home+'/tmp/arg0-macos/fixture/alias-metadata')}}catch{{}}
console.log(JSON.stringify({{own:attempt(own+'/allowed'),outside:attempt(root+'/outside'),plugin:attempt(home+'/plugins/denied'),cache:attempt(home+'/.cache/denied'),auth:attempt(home+'/auth.json'),authLock:attempt(home+'/auth.json.lock'),legacyAuthLock:attempt(home+'/auth.lock'),authTemp,authRename,alias,forkDenied:!!child.error,gitDenied:!!git.error,sameExeForkDenied:!!sameExe.error,historyDirectoriesDenied,historyFilesDenied,authorizedMetadataReadable,ownDatabaseReadable,lateEnvironmentDenied,installationWriteIntent,installationChmodDenied,installationUnlinkDenied,installationRenameDenied,installationReplaceDenied}}));"#,
            serde_json::to_string(&root).unwrap(),
            serde_json::to_string(&home).unwrap(),
            serde_json::to_string(&scratch).unwrap()
        );
        fs::write(&script, payload).unwrap();
        let guarded_profile = profile(&node, &scratch, &home, &installation).unwrap();
        fs::write(
            home.join("environments.toml"),
            b"SYNTHETIC_LATE_ENVIRONMENT",
        )
        .unwrap();
        let output = Command::new("/usr/bin/sandbox-exec")
            .args(["-p", &guarded_profile])
            .arg(&node)
            .arg(&script)
            .env_clear()
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "OS fixture failed (no credentials): {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(
            result,
            serde_json::json!({"own":true,"outside":false,"plugin":false,"cache":false,"auth":true,"authLock":true,"legacyAuthLock":true,"authTemp":true,"authRename":true,"alias":true,"forkDenied":true,"gitDenied":true,"sameExeForkDenied":true,"historyDirectoriesDenied":true,"historyFilesDenied":true,"authorizedMetadataReadable":true,"ownDatabaseReadable":true,"lateEnvironmentDenied":true,"installationWriteIntent":true,"installationChmodDenied":true,"installationUnlinkDenied":true,"installationRenameDenied":true,"installationReplaceDenied":true})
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
            .args(["-e", &probe])
            .env_clear()
            .output()
            .unwrap();
        assert!(output.status.success());
        let alias_result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(
            alias_result,
            serde_json::json!({"readable":false,"statable":false})
        );
        let profile = profile(Path::new("/bin/sh"), &scratch, &home, &installation).unwrap();
        let output = Command::new("/usr/bin/sandbox-exec")
            .args(["-p", &profile, "/bin/sh", "-c", "exec /usr/bin/true"])
            .env_clear()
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
            .args(["-e", &probe])
            .env_clear()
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
