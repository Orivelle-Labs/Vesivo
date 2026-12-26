use super::*;
use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PIPE_BUSY};

static IDENTITY: OnceLock<Identity> = OnceLock::new();
const REQUEST_TOO_LARGE: &str = "request_too_large";

async fn open(id: &Identity) -> io::Result<NamedPipeClient> {
    let service = scm::Service::open(id)?;
    let mut wait = Instant::now();
    let mut requested = false;
    // Creating the first virtual-account profile can block StartServiceW
    // longer than the readiness interval. Always inspect the resulting state.
    while wait.elapsed() < Duration::from_secs(20) {
        let status = service.state()?;
        match status.dwCurrentState {
            SERVICE_STOPPED if !requested => {
                let started = service.start();
                wait = Instant::now();
                requested = true;
                if let Err(error) = started {
                    // SCM may time out while the new service is entering
                    // ServiceMain. Only follow the already requested process.
                    if error.raw_os_error()
                        != Some(
                            windows_sys::Win32::Foundation::ERROR_SERVICE_REQUEST_TIMEOUT as i32,
                        )
                        || !matches!(
                            service.state()?.dwCurrentState,
                            SERVICE_START_PENDING | SERVICE_RUNNING
                        )
                    {
                        return Err(error);
                    }
                }
            }
            SERVICE_START_PENDING | SERVICE_STOP_PENDING => (),
            SERVICE_RUNNING if status.dwProcessId != 0 => {
                match security::connect(id, status.dwProcessId) {
                    Ok(pipe) => {
                        let live = service.state()?;
                        if live.dwCurrentState == SERVICE_RUNNING
                            && live.dwProcessId == status.dwProcessId
                        {
                            return Ok(pipe);
                        }
                    }
                    Err(e)
                        if e.raw_os_error().is_some_and(|n| {
                            matches!(n as u32, ERROR_FILE_NOT_FOUND | ERROR_PIPE_BUSY)
                        }) =>
                    {
                        ()
                    }
                    Err(e) => return Err(e),
                }
            }
            _ => return Err(denied()),
        }
        sleep(Duration::from_millis(50)).await;
    }
    Err(io::ErrorKind::TimedOut.into())
}

async fn exchange(
    mut pipe: NamedPipeClient,
    request: &Request,
    cancelled: &dyn Fn() -> bool,
) -> io::Result<Reply> {
    let data = match encode_frame(request, MAX_REQUEST) {
        Err(error) if error.kind() == io::ErrorKind::FileTooLarge => {
            return Ok(Err(REQUEST_TOO_LARGE.into()));
        }
        result => result?,
    };
    send_frame(&mut pipe, &data).await?;
    drop(data);
    let mut response = Box::pin(receive(&mut pipe, request.reply_limit()));
    let reply = loop {
        tokio::select! {
            result=&mut response => break result?,
            _=sleep(Duration::from_millis(25)) => {
                if cancelled() {
                    drop(response);
                    let _=pipe.write_u8(CANCEL).await;
                    return Err(io::ErrorKind::Interrupted.into());
                }
            }
        }
    };
    drop(response);
    // The server retains the pipe until all bytes have been consumed.
    let _ = pipe.write_u8(ACK).await;
    Ok(reply)
}

fn oversized_reply(uncertain: bool) -> Result<V> {
    if uncertain {
        return Ok(
            json!({"ok":false,"kind":"unknown","resultUnknown":true,"reason":REPLY_TOO_LARGE}),
        );
    }
    Err(vesivo_core::Error::new(
        "protocol",
        "独立连接返回的数据超过本机传输上限，已停止读取。",
    ))
}

pub(crate) fn available() -> bool {
    IDENTITY.get().is_some()
}

async fn ready(id: &Identity) -> Result<bool> {
    let request = Request {
        kind: READY.into(),
        params: V::Null,
    };
    let pipe = open(id).await.map_err(|_| safe_error("unsupported"))?;
    Ok(matches!(
        timeout(Duration::from_secs(5), exchange(pipe, &request, &|| false)).await,
        Ok(Ok(Ok(V::Bool(true))))
    ))
}

pub(crate) fn live() -> bool {
    let Some(id) = IDENTITY.get() else {
        return false;
    };
    let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        return false;
    };
    runtime.block_on(ready(id)).unwrap_or(false)
}

pub(crate) fn initialize() -> Result<()> {
    let id = Identity::new(vesivo_core::platform::current_sid()?)?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    security::authorize_inspection(&id).map_err(|_| safe_error("permission"))?;
    runtime.block_on(async {
        let start = Instant::now();
        // Retry only this read-only readiness handshake while the previous
        // instance exits. No business request is ever retried by transport.
        while start.elapsed() < Duration::from_secs(55) {
            if ready(&id).await? {
                return Ok(());
            }
            sleep(Duration::from_millis(125)).await;
        }
        Err(safe_error("process"))
    })?;
    IDENTITY.set(id).map_err(|_| safe_error("conflict"))
}

pub(crate) fn call(kind: &str, params: V, cancelled: &dyn Fn() -> bool) -> Result<V> {
    let id = IDENTITY.get().ok_or_else(|| safe_error("unsupported"))?;
    if !operation(kind) || !params.is_object() {
        return Err(safe_error("validation"));
    }
    if cancelled() {
        return Err(safe_error("process"));
    }
    let uncertain = kind == "cli" && adapter::writes(&params);
    let seconds = if kind == "cli" && params["name"] == "completeLogin" {
        690
    } else {
        90
    };
    let request = Request {
        kind: kind.to_owned(),
        params,
    };
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let pipe = open(id).await.map_err(|_| safe_error("process"))?;
            if cancelled() {
                return Err(safe_error("process"));
            }
            match timeout(
                Duration::from_secs(seconds),
                exchange(pipe, &request, cancelled),
            )
            .await
            {
                Ok(Ok(Ok(reply))) => Ok(reply),
                Ok(Ok(Err(stage))) if stage == REPLY_TOO_LARGE => oversized_reply(uncertain),
                Ok(Ok(Err(stage))) if stage == REQUEST_TOO_LARGE => Err(vesivo_core::Error::new(
                    "validation",
                    "独立连接请求超过本机传输上限，尚未发送。",
                )),
                #[cfg(feature = "windows-acceptance")]
                Ok(Ok(Err(stage))) if kind == "acceptance" && stage.starts_with("fixture_") => {
                    Err(vesivo_core::Error::new(&stage, "离线验收失败。"))
                }
                Ok(Ok(Err(kind))) => Err(safe_error(&kind)),
                _ if uncertain => Ok(json!({"ok":false,"kind":"unknown","resultUnknown":true})),
                Ok(Err(e)) if e.kind() == io::ErrorKind::InvalidData => Err(safe_error("protocol")),
                _ => Err(safe_error("process")),
            }
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn oversized_write_result_is_unknown_without_replay() {
        let read = oversized_reply(false).unwrap_err();
        assert_eq!(read.kind, "protocol");
        assert!(read.message.contains("上限"));
        let write = oversized_reply(true).unwrap();
        assert_eq!(
            write,
            json!({"ok":false,"kind":"unknown","resultUnknown":true,"reason":"reply_too_large"})
        );
    }
}
