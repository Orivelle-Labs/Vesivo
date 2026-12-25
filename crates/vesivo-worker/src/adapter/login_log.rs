//! A private log directory for one --device-code process. A shared daily
//! file (or just a timestamp) cannot distinguish simultaneous authorizations.
use super::*;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::PathBuf;

const MAX: u64 = 256 * 1024;

pub(super) struct Attempt {
    dir: PathBuf,
    command: String,
}

impl Attempt {
    pub(super) fn start(cmd: &mut Command, logs: &Path) -> Option<Self> {
        let command = format!("{} auth login ...", cmd.get_program().to_str()?);
        if !private_dir(logs) || command.contains(['\n', '\r']) {
            return None;
        }
        let dir = logs.join(format!("exchange-{}", uuid::Uuid::new_v4()));
        fs::DirBuilder::new().mode(0o700).create(&dir).ok()?;
        cmd.env("LARKSUITE_CLI_LOG_DIR", &dir);
        Some(Self { dir, command })
    }

    pub(super) fn attach(&self, result: &mut V) {
        // A timeout, cancellation or parse error may only have pending polls.
        if ((result["kind"] == "auth"
            && result["subtype"] == "dpop_required"
            && result["reason"] == "bearer_issued")
            || (result["ok"] == true && result["type"] == "complete"))
            && let Some(id) = self.read_id()
        {
            result["feishuLogId"] = json!(id);
        }
    }

    fn read_id(&self) -> Option<String> {
        if !private_dir(&self.dir) {
            return None;
        }
        // CLI 1.0.100 initializes a single daily logger per process.
        let mut entries = fs::read_dir(&self.dir).ok()?;
        let path = entries.next()?.ok()?.path();
        let date = path
            .file_name()?
            .to_str()?
            .strip_prefix("auth-")?
            .strip_suffix(".log")?;
        if entries.next().is_some()
            || date.len() != 10
            || chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").is_err()
        {
            return None;
        }
        let file = fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path)
            .ok()?;
        let m = file.metadata().ok()?;
        if !m.is_file()
            || m.nlink() != 1
            || m.uid() != unsafe { libc::geteuid() }
            || m.mode() & 0o077 != 0
            || m.len() > MAX
        {
            return None;
        }
        let mut data = Zeroizing::new(String::new());
        file.take(MAX + 1).read_to_string(&mut data).ok()?;
        if data.len() as u64 > MAX || !data.ends_with('\n') {
            return None;
        }
        // Inspect the terminal token response, never fall back to an earlier
        // poll when its ID is missing or its format is unrecognized.
        for line in data.lines().rev() {
            if line.starts_with("[lark-cli] auth-error: ") {
                continue;
            }
            let text = line.strip_prefix("[lark-cli] auth-response: time=")?;
            let (prefix, cmd) = text.split_once(" cmdline=")?;
            if cmd != self.command {
                return None;
            }
            let (time, response) = prefix.split_once(" path=")?;
            DateTime::parse_from_rfc3339(time).ok()?;
            let (path, status) = response.split_once(" status=")?;
            if path != "/oauth/v3/token" {
                continue;
            }
            let id = status.strip_prefix("200 x-tt-logid=")?;
            return vesivo_core::valid_feishu_log_id(id).then(|| id.to_owned());
        }
        None
    }
}

impl Drop for Attempt {
    fn drop(&mut self) {
        remove_attempt(&self.dir);
    }
}

fn remove_attempt(path: &Path) {
    if private_dir(path) {
        let _ = fs::remove_dir_all(path);
    }
}

pub(super) fn cleanup(logs: &Path) {
    if !private_dir(logs) {
        return;
    }
    for entry in fs::read_dir(logs).into_iter().flatten().flatten() {
        if entry
            .file_name()
            .to_str()
            .and_then(|n| n.strip_prefix("exchange-"))
            .is_some_and(|id| uuid::Uuid::parse_str(id).is_ok_and(|v| v.to_string() == id))
        {
            remove_attempt(&entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};

    const CLI: &str = "/Application Support/青雀/cli/lark-cli";
    const FILE: &str = "auth-2026-12-25.log";
    const ID: &str = "20261225121839AABBCCDD0011223344";
    const PREVIOUS: &str = "20261225121818FFDDCCBB8877665544";

    struct Logs(PathBuf);
    impl Drop for Logs {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn logs() -> Logs {
        let root = std::env::temp_dir().join(format!("log-test-{}", uuid::Uuid::new_v4()));
        fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
        Logs(root)
    }
    fn line(status: &str, id: &str) -> String {
        format!(
            "[lark-cli] auth-response: time=2026-12-25T12:18:39.350+08:00 path=/oauth/v3/token status={status} x-tt-logid={id} cmdline={CLI} auth login ...\n"
        )
    }
    fn write(path: &Path, data: &str) {
        fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(path)
            .unwrap()
            .write_all(data.as_bytes())
            .unwrap();
    }

    #[test]
    fn only_this_exchange_and_its_terminal_token_response_can_supply_an_id() {
        let root = logs();
        let mut cmd = Command::new(CLI);
        let a = Attempt::start(&mut cmd, &root.0).unwrap();
        let b = Attempt::start(&mut cmd, &root.0).unwrap();
        assert_ne!(a.dir, b.dir);
        assert!(
            cmd.get_envs()
                .any(|(k, v)| k == "LARKSUITE_CLI_LOG_DIR" && v == Some(b.dir.as_os_str()))
        );
        write(&root.0.join(FILE), &line("200", PREVIOUS));
        write(&a.dir.join(FILE), &line("200", PREVIOUS));
        assert!(b.read_id().is_none());
        let file = b.dir.join(FILE);
        write(
            &file,
            &(line("400", PREVIOUS) + &line("200", ID) + "[lark-cli] auth-error: time=private\n"),
        );
        let mut result =
            json!({"ok":false,"kind":"auth","subtype":"dpop_required","reason":"bearer_issued"});
        b.attach(&mut result);
        assert_eq!(result["feishuLogId"], ID);
        assert!(!result.to_string().contains("private"));
        for mut unrelated in [
            json!({"kind":"expired"}),
            json!({"kind":"auth","subtype":"dpop_required"}),
            json!({"ok":true,"type":"pending"}),
        ] {
            b.attach(&mut unrelated);
            assert!(unrelated.get("feishuLogId").is_none());
        }
        for last in [
            line("400", ID),
            line("200", ""),
            line("200", "user_code=secret"),
            line("200", ID).replace(CLI, "/different/lark-cli"),
            line("200", ID).replace("time=", "bad="),
            line("200", ID).trim_end().to_string(),
            line("200", "20261225121839ABC123_PRIVATE"),
        ] {
            write(&file, &(line("200", PREVIOUS) + &last));
            assert!(b.read_id().is_none());
        }
        drop(b);
        assert!(!file.exists() && a.dir.exists() && root.0.join(FILE).exists());
        cleanup(&root.0);
        assert!(!a.dir.exists() && root.0.join(FILE).exists());
    }

    #[test]
    fn refuses_links_multiple_files_public_permissions_and_unbounded_logs() {
        let root = logs();
        let a = Attempt::start(&mut Command::new(CLI), &root.0).unwrap();
        let source = root.0.join(FILE);
        let file = a.dir.join(FILE);
        write(&source, &line("200", ID));
        symlink(&source, &file).unwrap();
        assert!(a.read_id().is_none());
        fs::remove_file(&file).unwrap();
        fs::hard_link(&source, &file).unwrap();
        assert!(a.read_id().is_none());
        fs::remove_file(&file).unwrap();
        write(&file, &line("200", ID));
        fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(a.read_id().is_none());
        fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(a.read_id().as_deref(), Some(ID));
        write(&file, &("x".repeat(MAX as usize) + "\n" + &line("200", ID)));
        assert!(a.read_id().is_none());
        write(&file, &line("200", ID));
        write(&a.dir.join("auth-2026-12-26.log"), &line("200", PREVIOUS));
        assert!(a.read_id().is_none());
    }
}
