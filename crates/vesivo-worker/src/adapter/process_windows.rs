use super::*;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use vesivo_core::windows_job::JobChild;

fn drain(mut pipe: fs::File, room: &AtomicUsize, failed: &AtomicBool) -> Zeroizing<Vec<u8>> {
    let mut result = Zeroizing::new(Vec::new());
    let mut buffer = Zeroizing::new([0; 16384]);
    loop {
        match pipe.read(&mut *buffer) {
            Ok(0) => break,
            Ok(n)
                if room
                    .fetch_update(SeqCst, SeqCst, |r| r.checked_sub(n))
                    .is_ok() =>
            {
                result.extend_from_slice(&buffer[..n])
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            _ => {
                failed.store(true, SeqCst);
                break;
            }
        }
    }
    result
}

pub(super) fn run(
    mut cmd: Command,
    plan: &Plan,
    cancelled: &dyn Fn() -> bool,
) -> std::result::Result<Output, Fault> {
    if cancelled() {
        return Err(Fault::Spawn);
    }
    cmd.args(&plan.args);
    let room = AtomicUsize::new(plan.cap);
    let failed = AtomicBool::new(false);
    std::thread::scope(|scope| {
        // Drop closes the job before the scoped pipe threads join, including
        // all early returns. The sole process cannot leave inherited writers.
        let mut child = JobChild::spawn(&cmd, 1).map_err(|_| Fault::Spawn)?;
        let mut input = child.stdin.take().ok_or(Fault::Interrupted)?;
        let stdout = child.stdout.take().ok_or(Fault::Interrupted)?;
        let stderr = child.stderr.take().ok_or(Fault::Interrupted)?;
        let start = Instant::now();
        let send = scope.spawn(move || input.write_all(&plan.input));
        let out = scope.spawn(|| drain(stdout, &room, &failed));
        let err = scope.spawn(|| drain(stderr, &room, &failed));
        let status = loop {
            if failed.load(SeqCst) || start.elapsed() >= plan.timeout || cancelled() {
                let _ = child.kill();
                return Err(Fault::Interrupted);
            }
            if let Some(status) = child.try_wait().map_err(|_| Fault::Interrupted)? {
                break status;
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        let stdout = out.join().map_err(|_| Fault::Interrupted)?;
        let stderr = err.join().map_err(|_| Fault::Interrupted)?;
        if failed.load(SeqCst)
            || send
                .join()
                .map_err(|_| Fault::Interrupted)?
                .is_err_and(|e| e.kind() != std::io::ErrorKind::BrokenPipe)
        {
            return Err(Fault::Interrupted);
        }
        Ok(Output {
            stdout,
            stderr,
            exit: status.code(),
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fixture() {
        match std::env::var("VESIVO_PIPE_FIXTURE").as_deref() {
            Ok("sleep") => std::thread::sleep(Duration::from_secs(8)),
            Ok("echo") => {
                assert!(std::env::var_os("USERPROFILE").is_none());
                std::io::copy(&mut std::io::stdin(), &mut std::io::stderr()).unwrap();
            }
            _ => (),
        }
    }
    fn command(op: &str) -> Command {
        let mut cmd = Command::new(std::env::current_exe().unwrap());
        vesivo_core::windows_job::environment(&mut cmd).unwrap();
        cmd.current_dir(std::env::current_dir().unwrap())
            .env("VESIVO_PIPE_FIXTURE", op);
        cmd
    }
    #[test]
    fn pipes_share_a_budget_and_close_on_timeout_and_cancel() {
        let mut plan =
            Plan::simple(&["--exact", "adapter::process::tests::fixture", "--nocapture"]);
        plan.input = Zeroizing::new("中文🙂\n$() --as bot".repeat(5000).into_bytes());
        let result = run(command("echo"), &plan, &|| false).ok().unwrap();
        assert_eq!(result.exit, Some(0));
        assert_eq!(result.stderr, plan.input);
        plan.cap = plan.input.len();
        assert!(matches!(
            run(command("echo"), &plan, &|| false),
            Err(Fault::Interrupted)
        ));
        for timeout in [true, false] {
            plan.timeout = if timeout {
                Duration::from_millis(80)
            } else {
                Duration::from_secs(8)
            };
            let start = Instant::now();
            assert!(matches!(
                run(command("sleep"), &plan, &|| !timeout
                    && start.elapsed() > Duration::from_millis(80)),
                Err(Fault::Interrupted)
            ));
            assert!(start.elapsed() < Duration::from_secs(3));
        }
        assert!(matches!(
            run(command("echo"), &plan, &|| true),
            Err(Fault::Spawn)
        ));
    }
}
