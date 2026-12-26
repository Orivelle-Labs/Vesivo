//! Process checks for local owner records. Access failures never imply a
//! stale PID. A reused PID cannot impersonate an already exited parent.
use super::{invalid, io};
use windows_sys::Win32::{
    Foundation::{
        CloseHandle, ERROR_INVALID_PARAMETER, FILETIME, HANDLE, INVALID_HANDLE_VALUE,
        WAIT_OBJECT_0, WAIT_TIMEOUT,
    },
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        },
        Threading::{
            GetCurrentProcess, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
            PROCESS_SYNCHRONIZE, WaitForSingleObject,
        },
    },
};

struct Owned(HANDLE);
impl Drop for Owned {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

fn live(pid: i32) -> io::Result<Option<Owned>> {
    if pid <= 0 {
        return Err(invalid());
    }
    let raw = unsafe {
        OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
            0,
            pid as u32,
        )
    };
    if raw.is_null() {
        let err = io::Error::last_os_error();
        return if err.raw_os_error() == Some(ERROR_INVALID_PARAMETER as i32) {
            Ok(None)
        } else {
            Err(err)
        };
    }
    let process = Owned(raw);
    match unsafe { WaitForSingleObject(process.0, 0) } {
        WAIT_TIMEOUT => Ok(Some(process)),
        WAIT_OBJECT_0 => Ok(None),
        _ => Err(io::Error::last_os_error()),
    }
}

pub(crate) fn process_alive(pid: i32) -> io::Result<bool> {
    Ok(live(pid)?.is_some())
}

fn created(handle: HANDLE) -> io::Result<u64> {
    let [mut birth, mut end, mut kernel, mut user] = [FILETIME::default(); 4];
    if unsafe { GetProcessTimes(handle, &mut birth, &mut end, &mut kernel, &mut user) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((u64::from(birth.dwHighDateTime) << 32) | u64::from(birth.dwLowDateTime))
}

pub(crate) fn parent_is(pid: i32) -> bool {
    let Ok(Some(parent)) = live(pid) else {
        return false;
    };
    let (Ok(before), Ok(after)) = (created(parent.0), created(unsafe { GetCurrentProcess() }))
    else {
        return false;
    };
    if pid <= 1 || before > after {
        return false;
    }
    let raw = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if raw == INVALID_HANDLE_VALUE {
        return false;
    }
    let snapshot = Owned(raw);
    let mut row = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut more = unsafe { Process32FirstW(snapshot.0, &mut row) };
    while more != 0 {
        if row.th32ProcessID == std::process::id() {
            return row.th32ParentProcessID == pid as u32
                && unsafe { WaitForSingleObject(parent.0, 0) } == WAIT_TIMEOUT;
        }
        more = unsafe { Process32NextW(snapshot.0, &mut row) };
    }
    false
}
