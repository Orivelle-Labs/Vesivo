use super::*;
use std::{os::unix::io::AsRawFd, process::Stdio};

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
pub(super) fn run(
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
