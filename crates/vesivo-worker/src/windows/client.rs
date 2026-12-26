use super::*;
use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PIPE_BUSY};

static IDENTITY: OnceLock<Identity> = OnceLock::new();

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
) -> io::Result<std::result::Result<V, String>> {
    write_frame(&mut pipe, request, MAX_REQUEST).await?;
    let mut response = Box::pin(receive(&mut pipe, MAX_REPLY));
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

pub(crate) fn available() -> bool {
    IDENTITY.get().is_some()
}

pub(crate) fn initialize() -> Result<()> {
    let id = Identity::new(vesivo_core::platform::current_sid()?)?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    security::authorize_inspection(&id).map_err(|_| safe_error("permission"))?;
    let ready = Request {
        kind: READY.into(),
        params: V::Null,
    };
    runtime.block_on(async {
        let start = Instant::now();
        // Retry only this read-only readiness handshake while the previous
        // instance exits. No business request is ever retried by transport.
        while start.elapsed() < Duration::from_secs(55) {
            let pipe = open(&id).await.map_err(|_| safe_error("unsupported"))?;
            if matches!(
                timeout(Duration::from_secs(5), exchange(pipe, &ready, &|| false)).await,
                Ok(Ok(Ok(V::Bool(true))))
            ) {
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
                #[cfg(feature = "windows-acceptance")]
                Ok(Ok(Err(stage))) if kind == "acceptance" && stage.starts_with("fixture_") => {
                    Err(vesivo_core::Error::new(&stage, "离线验收失败。"))
                }
                Ok(Ok(Err(kind))) => Err(safe_error(&kind)),
                _ if uncertain => Ok(json!({"ok":false,"kind":"unknown","resultUnknown":true})),
                _ => Err(safe_error("process")),
            }
        })
}
