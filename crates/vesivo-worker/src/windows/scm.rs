use super::*;
use std::ffi::c_void;
use windows_sys::Win32::Foundation::{
    ERROR_CALL_NOT_IMPLEMENTED, ERROR_SERVICE_ALREADY_RUNNING, ERROR_SERVICE_SPECIFIC_ERROR,
};

pub(super) struct Sc(pub(super) SC_HANDLE);
impl Drop for Sc {
    fn drop(&mut self) {
        unsafe {
            CloseServiceHandle(self.0);
        }
    }
}

pub(super) struct Service(pub(super) Sc);
impl Service {
    pub(super) fn open(identity: &Identity) -> io::Result<Self> {
        unsafe {
            let manager = OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT);
            if manager.is_null() {
                return Err(io::Error::last_os_error());
            }
            let manager = Sc(manager);
            let raw = OpenServiceW(
                manager.0,
                wide(&identity.name).as_ptr(),
                SERVICE_QUERY_CONFIG | SERVICE_QUERY_STATUS | SERVICE_START,
            );
            if raw.is_null() {
                return Err(io::Error::last_os_error());
            }
            let service = Self(Sc(raw));
            if service.configuration(identity, &identity.app()?)? != SERVICE_DEMAND_START {
                return Err(denied());
            }
            Ok(service)
        }
    }
    pub(super) fn configuration(&self, identity: &Identity, command: &str) -> io::Result<u32> {
        // QueryServiceConfigW is bounded by the SCM at 8 KiB. The pointers
        // returned for both strings reference this live aligned buffer.
        let mut buf = [0usize; 8192 / size_of::<usize>()];
        let size = size_of_val(&buf) as u32;
        let mut needed = 0;
        let config = buf.as_mut_ptr().cast::<QUERY_SERVICE_CONFIGW>();
        let binary = wide(command);
        let user = wide(&identity.account());
        unsafe {
            if QueryServiceConfigW(self.0.0, config, size, &mut needed) == 0 {
                return Err(io::Error::last_os_error());
            }
            let matches = |ptr: *mut u16, expected: &[u16]| {
                let start = ptr as usize;
                let range = buf.as_ptr_range();
                if start < range.start as usize
                    || !ptr.is_aligned()
                    || start
                        .checked_add(size_of_val(expected))
                        .is_none_or(|end| end > range.end as usize)
                {
                    return false;
                }
                std::slice::from_raw_parts(ptr, expected.len()) == expected
            };
            let config = &*config;
            if config.dwServiceType != SERVICE_WIN32_OWN_PROCESS
                || !matches!(config.dwStartType, SERVICE_DEMAND_START | SERVICE_DISABLED)
                || !matches(config.lpBinaryPathName, &binary)
                || !matches(config.lpServiceStartName, &user)
            {
                return Err(denied());
            }
            Ok(config.dwStartType)
        }
    }
    pub(super) fn state(&self) -> io::Result<SERVICE_STATUS_PROCESS> {
        let mut status = SERVICE_STATUS_PROCESS::default();
        let mut needed = 0;
        if unsafe {
            QueryServiceStatusEx(
                self.0.0,
                SC_STATUS_PROCESS_INFO,
                (&raw mut status).cast(),
                size_of_val(&status) as u32,
                &mut needed,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(status)
    }
    pub(super) fn start(&self) -> io::Result<()> {
        if unsafe { StartServiceW(self.0.0, 0, null()) } == 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() != Some(ERROR_SERVICE_ALREADY_RUNNING as i32) {
                return Err(error);
            }
        }
        Ok(())
    }
}

static IDENTITY: OnceLock<Identity> = OnceLock::new();
pub(in crate::windows) static STOPPING: AtomicBool = AtomicBool::new(false);

pub(crate) fn service(owner: String) -> Result<()> {
    let identity = Identity::new(owner)?;
    let mut name = wide(&identity.name);
    IDENTITY.set(identity).map_err(|_| safe_error("conflict"))?;
    let table = [
        SERVICE_TABLE_ENTRYW {
            lpServiceName: name.as_mut_ptr(),
            lpServiceProc: Some(entry),
        },
        SERVICE_TABLE_ENTRYW::default(),
    ];
    if unsafe { StartServiceCtrlDispatcherW(table.as_ptr()) } == 0 {
        return Err(safe_error("unsupported"));
    }
    Ok(())
}

unsafe extern "system" fn control(code: u32, _: u32, _: *mut c_void, _: *mut c_void) -> u32 {
    match code {
        SERVICE_CONTROL_STOP | SERVICE_CONTROL_SHUTDOWN => {
            STOPPING.store(true, Ordering::Release);
            0
        }
        SERVICE_CONTROL_INTERROGATE => 0,
        _ => ERROR_CALL_NOT_IMPLEMENTED,
    }
}

fn report(handle: SERVICE_STATUS_HANDLE, state: u32, failed: bool) -> io::Result<()> {
    let pending = matches!(state, SERVICE_START_PENDING | SERVICE_STOP_PENDING);
    let status = SERVICE_STATUS {
        dwServiceType: SERVICE_WIN32_OWN_PROCESS,
        dwCurrentState: state,
        dwControlsAccepted: if state == SERVICE_RUNNING {
            SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_SHUTDOWN
        } else {
            0
        },
        dwWin32ExitCode: if failed {
            ERROR_SERVICE_SPECIFIC_ERROR
        } else {
            0
        },
        dwServiceSpecificExitCode: u32::from(failed),
        dwCheckPoint: u32::from(pending),
        dwWaitHint: if pending { 20_000 } else { 0 },
    };
    if unsafe { SetServiceStatus(handle, &status) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

unsafe extern "system" fn entry(argc: u32, _: *mut *mut u16) {
    let Some(id) = IDENTITY.get() else { return };
    let handle =
        unsafe { RegisterServiceCtrlHandlerExW(wide(&id.name).as_ptr(), Some(control), null()) };
    if handle.is_null() {
        return;
    }
    // No dynamic StartService arguments. Never do key-store work on the
    // service control thread; all profile and CLI work runs on owned jobs.
    let outcome = std::panic::catch_unwind(|| -> io::Result<()> {
        report(handle, SERVICE_START_PENDING, false)?;
        if argc != 1 {
            return Err(denied());
        }
        let sid = security::verify_service(id)?;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        runtime.block_on(async {
            let pipe = security::listen(id, &sid, true)?;
            let profile = server::prepare(id)?;
            report(handle, SERVICE_RUNNING, false)?;
            let result = server::serve(id, &sid, profile, pipe).await;
            let _ = report(handle, SERVICE_STOP_PENDING, false);
            result
        })
    });
    let _ = report(handle, SERVICE_STOPPED, !matches!(outcome, Ok(Ok(()))));
}
