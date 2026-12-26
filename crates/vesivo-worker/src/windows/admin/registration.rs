//! All verbs operate on exact service identities from the machine inventory.
//! Enumeration only detects conflicts. It cannot authorize an operation.
use super::{Identity, denied, security, wide};
use crate::windows::scm::{Sc, Service};
use std::{
    collections::BTreeSet,
    io,
    mem::{size_of, size_of_val},
    path::Path,
    ptr::{null, null_mut},
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{
        ERROR_MORE_DATA, ERROR_SERVICE_CANNOT_ACCEPT_CTRL, ERROR_SERVICE_DOES_NOT_EXIST,
        ERROR_SERVICE_MARKED_FOR_DELETE, ERROR_SERVICE_NOT_ACTIVE,
    },
    Storage::FileSystem::{DELETE, READ_CONTROL, WRITE_DAC},
    System::Services::*,
};

const ACCESS: u32 = READ_CONTROL
    | WRITE_DAC
    | DELETE
    | SERVICE_QUERY_CONFIG
    | SERVICE_QUERY_STATUS
    | SERVICE_CHANGE_CONFIG
    | SERVICE_STOP;

pub(super) struct Registry {
    manager: Sc,
    worker: std::path::PathBuf,
}

fn wait(start: Instant) -> io::Result<()> {
    if start.elapsed() >= Duration::from_secs(45) {
        return Err(io::ErrorKind::TimedOut.into());
    }
    thread::sleep(Duration::from_millis(150));
    Ok(())
}

impl Registry {
    pub(super) fn open(root: &Path) -> io::Result<Self> {
        let access = SC_MANAGER_CONNECT | SC_MANAGER_CREATE_SERVICE | SC_MANAGER_ENUMERATE_SERVICE;
        let manager = unsafe { OpenSCManagerW(null(), null(), access) };
        if manager.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self {
            manager: Sc(manager),
            worker: root
                .join("resources")
                .join("worker")
                .join("vesivo-worker.exe"),
        })
    }

    pub(super) fn reject_untracked(&self, expected: &BTreeSet<String>) -> io::Result<()> {
        let mut buf = vec![0usize; 256 * 1024 / size_of::<usize>()];
        let mut resume = 0;
        loop {
            let (mut needed, mut count) = (0, 0);
            let previous = resume;
            // SAFETY: the SCM returns an array of entries and their strings
            // within one aligned buffer. Both are consumed before reuse.
            let ok = unsafe {
                EnumServicesStatusExW(
                    self.manager.0,
                    SC_ENUM_PROCESS_INFO,
                    SERVICE_WIN32,
                    SERVICE_STATE_ALL,
                    buf.as_mut_ptr().cast(),
                    size_of_val(buf.as_slice()) as u32,
                    &mut needed,
                    &mut count,
                    &mut resume,
                    null(),
                )
            };
            if ok == 0 {
                let error = io::Error::last_os_error();
                if error.raw_os_error() != Some(ERROR_MORE_DATA as i32)
                    || resume == previous
                    || count == 0
                {
                    return Err(error);
                }
            }
            if count as usize
                > size_of_val(buf.as_slice()) / size_of::<ENUM_SERVICE_STATUS_PROCESSW>()
            {
                return Err(denied());
            }
            let entries = unsafe {
                std::slice::from_raw_parts(
                    buf.as_ptr().cast::<ENUM_SERVICE_STATUS_PROCESSW>(),
                    count as usize,
                )
            };
            for entry in entries {
                let storage = buffer_tail(&buf, entry.lpServiceName)?;
                let len = storage.iter().position(|&c| c == 0).ok_or_else(denied)?;
                let name = String::from_utf16_lossy(&storage[..len]);
                if name.to_ascii_lowercase().starts_with("vesivofeishu-")
                    && !expected.contains(&name)
                {
                    return Err(denied());
                }
            }
            if ok != 0 {
                return Ok(());
            }
        }
    }

    pub(super) fn find(&self, id: &Identity) -> io::Result<Option<Service>> {
        let start = Instant::now();
        loop {
            let handle = unsafe { OpenServiceW(self.manager.0, wide(&id.name).as_ptr(), ACCESS) };
            if !handle.is_null() {
                return Ok(Some(Service(Sc(handle))));
            }
            let error = io::Error::last_os_error();
            match error.raw_os_error().map(|n| n as u32) {
                Some(ERROR_SERVICE_DOES_NOT_EXIST) => return Ok(None),
                Some(ERROR_SERVICE_MARKED_FOR_DELETE) => wait(start)?,
                _ => return Err(error),
            }
        }
    }

    pub(super) fn create(&self, id: &Identity) -> io::Result<Service> {
        let command = id.command(&self.worker)?;
        // Start disabled. Neither an interrupted ACL update nor a partially
        // installed payload can be started by a normal desktop user.
        let handle = unsafe {
            CreateServiceW(
                self.manager.0,
                wide(&id.name).as_ptr(),
                null(),
                ACCESS,
                SERVICE_WIN32_OWN_PROCESS,
                SERVICE_DISABLED,
                SERVICE_ERROR_NORMAL,
                wide(&command).as_ptr(),
                null(),
                null_mut(),
                null(),
                wide(&id.account()).as_ptr(),
                null(),
            )
        };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Service(Sc(handle)))
    }

    pub(super) fn inspect(
        &self,
        service: &Service,
        id: &Identity,
        partial: bool,
    ) -> io::Result<u32> {
        let start = service.configuration(id, &id.command(&self.worker)?)?;
        if partial {
            // Recovery only for the precise name reserved before CreateServiceW.
            // An incomplete service must still be disabled and stopped.
            if start != SERVICE_DISABLED || service.state()?.dwCurrentState != SERVICE_STOPPED {
                return Err(denied());
            }
        } else {
            security::check_service(service.0.0, id)?;
            let mut buf = [0usize; 8192 / size_of::<usize>()];
            let mut needed = 0;
            if unsafe {
                QueryServiceConfig2W(
                    service.0.0,
                    SERVICE_CONFIG_REQUIRED_PRIVILEGES_INFO,
                    buf.as_mut_ptr().cast(),
                    size_of_val(&buf) as u32,
                    &mut needed,
                )
            } == 0
            {
                return Err(io::Error::last_os_error());
            }
            let privileges = unsafe { &*buf.as_ptr().cast::<SERVICE_REQUIRED_PRIVILEGES_INFOW>() };
            let names = buffer_tail(&buf, privileges.pmszRequiredPrivileges)?;
            if !names.starts_with(&wide("SeChangeNotifyPrivilege\0")) {
                return Err(denied());
            }
        }
        Ok(start)
    }

    pub(super) fn configure(&self, service: &Service, id: &Identity) -> io::Result<()> {
        self.inspect(service, id, true)?;
        let mut names = wide("SeChangeNotifyPrivilege\0");
        let required = SERVICE_REQUIRED_PRIVILEGES_INFOW {
            pmszRequiredPrivileges: names.as_mut_ptr(),
        };
        if unsafe {
            ChangeServiceConfig2W(
                service.0.0,
                SERVICE_CONFIG_REQUIRED_PRIVILEGES_INFO,
                (&raw const required).cast(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        security::set_service(service.0.0, id)?;
        self.inspect(service, id, false)?;
        Ok(())
    }

    pub(super) fn remove(&self, service: Service, id: &Identity) -> io::Result<()> {
        if service.state()?.dwCurrentState != SERVICE_STOPPED {
            return Err(denied());
        }
        if unsafe { DeleteService(service.0.0) } == 0 {
            return Err(io::Error::last_os_error());
        }
        drop(service);
        // DeleteService only marks it for deletion. Wait for all foreign
        // handles to close too, without ever deleting a replacement.
        if self.find(id)?.is_some() {
            return Err(denied());
        }
        Ok(())
    }
}

fn buffer_tail(buf: &[usize], ptr: *const u16) -> io::Result<&[u16]> {
    let range = buf.as_ptr_range();
    let end = range.end as usize;
    let p = ptr as usize;
    if !ptr.is_aligned() || p < range.start as usize || p >= end {
        return Err(denied());
    }
    // SAFETY: the SCM writes only inside this initialized buffer.
    Ok(unsafe { std::slice::from_raw_parts(ptr, (end - p) / 2) })
}

pub(super) fn start_type(service: &Service, start: u32) -> io::Result<()> {
    if unsafe {
        ChangeServiceConfigW(
            service.0.0,
            SERVICE_NO_CHANGE,
            start,
            SERVICE_NO_CHANGE,
            null(),
            null(),
            null_mut(),
            null(),
            null(),
            null(),
            null(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

pub(super) fn stop(service: &Service) -> io::Result<()> {
    let start = Instant::now();
    let mut sent = false;
    loop {
        match service.state()?.dwCurrentState {
            SERVICE_STOPPED => return Ok(()),
            SERVICE_START_PENDING | SERVICE_STOP_PENDING => {}
            SERVICE_RUNNING if !sent => {
                let mut status = SERVICE_STATUS::default();
                if unsafe { ControlService(service.0.0, SERVICE_CONTROL_STOP, &mut status) } != 0 {
                    sent = true;
                } else {
                    let error = io::Error::last_os_error();
                    if !matches!(
                        error.raw_os_error().map(|n| n as u32),
                        Some(ERROR_SERVICE_NOT_ACTIVE | ERROR_SERVICE_CANNOT_ACCEPT_CTRL)
                    ) {
                        return Err(error);
                    }
                }
            }
            SERVICE_RUNNING => {}
            _ => return Err(denied()),
        }
        wait(start)?;
    }
}
