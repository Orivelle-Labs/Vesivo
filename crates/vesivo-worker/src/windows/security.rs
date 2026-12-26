//! The service can check the desktop worker's image and lifetime. It never
//! needs read access to the desktop user's files, process memory or tokens.
use super::*;
use std::{ffi::c_void, os::windows::ffi::OsStringExt};
use windows_sys::Win32::{
    Foundation::{INVALID_HANDLE_VALUE, LocalFree, WAIT_TIMEOUT},
    Security::{Authorization::*, *},
    Storage::FileSystem::{
        CreateFileW, FILE_FLAG_OVERLAPPED, FILE_READ_ATTRIBUTES, FILE_READ_DATA,
        FILE_WRITE_ATTRIBUTES, FILE_WRITE_DATA, OPEN_EXISTING, SECURITY_IDENTIFICATION,
        SECURITY_SQOS_PRESENT, SYNCHRONIZE,
    },
    System::{
        Pipes::{GetNamedPipeClientProcessId, GetNamedPipeServerProcessId},
        Threading::{
            GetCurrentProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
            QueryFullProcessImageNameW, WaitForSingleObject,
        },
    },
};

struct Local(*mut c_void);
impl Drop for Local {
    fn drop(&mut self) {
        unsafe {
            LocalFree(self.0);
        }
    }
}

fn service_sid(identity: &Identity) -> io::Result<Vec<u32>> {
    let mut bytes = vec![0; 32];
    let mut size = (bytes.len() * size_of::<u32>()) as u32;
    let mut domain = [0; 256];
    let mut len = domain.len() as u32;
    let mut kind = 0;
    unsafe {
        if LookupAccountNameW(
            null(),
            wide(&identity.account()).as_ptr(),
            bytes.as_mut_ptr().cast(),
            &mut size,
            domain.as_mut_ptr(),
            &mut len,
            &mut kind,
        ) == 0
            || IsValidSid(bytes.as_ptr().cast_mut().cast()) == 0
        {
            return Err(denied());
        }
    }
    Ok(bytes)
}

pub(super) fn verify_service(identity: &Identity) -> io::Result<String> {
    let sid = vesivo_core::platform::current_sid()?;
    if !sid.starts_with("S-1-5-80-") {
        return Err(denied());
    }
    let mut token = null_mut();
    let mut expected = service_sid(identity)?;
    unsafe {
        if ConvertStringSidToSidW(wide(&sid).as_ptr(), &mut token) == 0 {
            return Err(denied());
        }
        let _free = Local(token);
        if EqualSid(token, expected.as_mut_ptr().cast()) == 0 {
            return Err(denied());
        }
    }
    Ok(sid)
}

const INSPECT: u32 = SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION;

/// Grant only QUERY_LIMITED_INFORMATION and SYNCHRONIZE on the calling
/// worker, preserving the existing DACL. The ACE dies with this process.
pub(super) fn authorize_inspection(identity: &Identity) -> io::Result<()> {
    let mut sid = service_sid(identity)?;
    unsafe {
        let process = GetCurrentProcess();
        let mut acl = null_mut();
        let mut desc = null_mut();
        if GetSecurityInfo(
            process,
            SE_KERNEL_OBJECT,
            DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            &mut acl,
            null_mut(),
            &mut desc,
        ) != 0
        {
            return Err(denied());
        }
        let _desc = Local(desc);
        if acl.is_null() {
            return Err(denied());
        }
        let mut entry = EXPLICIT_ACCESS_W {
            grfAccessPermissions: INSPECT,
            grfAccessMode: GRANT_ACCESS,
            ..Default::default()
        };
        BuildTrusteeWithSidW(&mut entry.Trustee, sid.as_mut_ptr().cast());
        let mut updated = null_mut();
        if SetEntriesInAclW(1, &entry, acl, &mut updated) != 0 {
            return Err(denied());
        }
        let _acl = Local(updated.cast());
        if updated.is_null()
            || SetSecurityInfo(
                process,
                SE_KERNEL_OBJECT,
                DACL_SECURITY_INFORMATION,
                null_mut(),
                null_mut(),
                updated,
                null(),
            ) != 0
        {
            return Err(denied());
        }
    }
    Ok(())
}

pub(super) struct Peer {
    pub(super) pid: u32,
    process: OwnedHandle,
}
impl Peer {
    pub(super) fn inspect(pipe: &NamedPipeServer) -> io::Result<Self> {
        let mut pid = 0;
        unsafe {
            if GetNamedPipeClientProcessId(pipe.as_raw_handle(), &mut pid) == 0 || pid == 0 {
                return Err(denied());
            }
            let process = OpenProcess(INSPECT, 0, pid);
            if process.is_null() {
                return Err(denied());
            }
            let peer = Self {
                pid,
                process: OwnedHandle::from_raw_handle(process),
            };
            let mut buf = vec![0; 32768];
            let mut size = buf.len() as u32;
            if QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &mut size) == 0 {
                return Err(denied());
            }
            let path = PathBuf::from(std::ffi::OsString::from_wide(&buf[..size as usize]));
            if path.canonicalize()? != env::current_exe()?.canonicalize()? || !peer.running() {
                return Err(denied());
            }
            Ok(peer)
        }
    }
    pub(super) fn running(&self) -> bool {
        unsafe { WaitForSingleObject(self.process.as_raw_handle(), 0) == WAIT_TIMEOUT }
    }
}

// FILE_GENERIC_WRITE includes FILE_CREATE_PIPE_INSTANCE. A client must
// never be able to create a server instance under the service's pipe name.
const PIPE_ACCESS: u32 =
    FILE_READ_DATA | FILE_WRITE_DATA | FILE_READ_ATTRIBUTES | FILE_WRITE_ATTRIBUTES | SYNCHRONIZE;
pub(super) fn listen(
    identity: &Identity,
    service: &str,
    first: bool,
) -> io::Result<NamedPipeServer> {
    let sddl = format!(
        "D:P(A;;GA;;;SY)(A;;GA;;;{service})(A;;0x{PIPE_ACCESS:x};;;{})",
        identity.owner
    );
    let mut desc = null_mut();
    unsafe {
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            wide(&sddl).as_ptr(),
            1,
            &mut desc,
            null_mut(),
        ) == 0
        {
            return Err(denied());
        }
        let _desc = Local(desc);
        let mut attrs = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: desc,
            bInheritHandle: 0,
        };
        ServerOptions::new()
            .first_pipe_instance(first)
            .max_instances(8)
            .reject_remote_clients(true)
            .create_with_security_attributes_raw(identity.pipe(), (&raw mut attrs).cast())
    }
}

pub(super) fn connect(identity: &Identity, server: u32) -> io::Result<NamedPipeClient> {
    let mut pid = 0;
    unsafe {
        let raw = CreateFileW(
            wide(&identity.pipe()).as_ptr(),
            PIPE_ACCESS,
            0,
            null(),
            OPEN_EXISTING,
            FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
            null_mut(),
        );
        if raw == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        let file = OwnedHandle::from_raw_handle(raw);
        if GetNamedPipeServerProcessId(raw, &mut pid) == 0 || pid == 0 || pid != server {
            return Err(denied());
        }
        NamedPipeClient::from_raw_handle(file.into_raw_handle())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn desktop_cannot_allocate_an_instance_or_modify_security() {
        assert_eq!(super::PIPE_ACCESS & (0x4 | 0x40000 | 0x80000), 0);
        assert_eq!(super::INSPECT, 0x101000);
    }
}
