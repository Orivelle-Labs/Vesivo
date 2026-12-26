//! Windows-owned storage grants access to the process user and SYSTEM.
//! File creation supplies the DACL atomically; no unprotected temporary file.
use super::{File, invalid, io};
use std::{
    ffi::c_void,
    os::windows::io::AsRawHandle,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, LocalFree},
    Security::{Authorization::*, *},
    System::Threading::{GetCurrentProcess, OpenProcessToken},
};

struct Allocation(*mut c_void);
impl Drop for Allocation {
    fn drop(&mut self) {
        unsafe {
            LocalFree(self.0);
        }
    }
}

fn sid_string(sid: PSID) -> io::Result<String> {
    let mut ptr = null_mut();
    if sid.is_null()
        || unsafe { IsValidSid(sid) } == 0
        || unsafe { ConvertSidToStringSidW(sid, &mut ptr) } == 0
    {
        return Err(invalid());
    }
    let _allocation = Allocation(ptr.cast());
    let mut len = 0;
    while len < 256 && unsafe { *ptr.add(len) } != 0 {
        len += 1;
    }
    if len == 256 {
        return Err(invalid());
    }
    String::from_utf16(unsafe { std::slice::from_raw_parts(ptr, len) }).map_err(|_| invalid())
}

fn principal(class: TOKEN_INFORMATION_CLASS) -> io::Result<String> {
    struct Token(HANDLE);
    impl Drop for Token {
        fn drop(&mut self) {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
    let mut token = null_mut();
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let token = Token(token);
    let mut len = 0;
    unsafe {
        GetTokenInformation(token.0, class, null_mut(), 0, &mut len);
    }
    if !(size_of::<usize>()..=65536).contains(&(len as usize)) {
        return Err(invalid());
    }
    let mut bytes = vec![0usize; (len as usize).div_ceil(size_of::<usize>())];
    if unsafe { GetTokenInformation(token.0, class, bytes.as_mut_ptr().cast(), len, &mut len) } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let sid = if class == TokenUser {
        unsafe { (*bytes.as_ptr().cast::<TOKEN_USER>()).User.Sid }
    } else if class == TokenOwner {
        unsafe { (*bytes.as_ptr().cast::<TOKEN_OWNER>()).Owner }
    } else {
        return Err(invalid());
    };
    sid_string(sid)
}

/// SID of the actual process token. No environment or account-name lookup.
pub fn current_sid() -> io::Result<String> {
    principal(TokenUser)
}

pub(super) fn check(file: &File, private: bool) -> io::Result<()> {
    let (mut owner, mut acl, mut descriptor) = (null_mut(), null_mut(), null_mut());
    let status = unsafe {
        GetSecurityInfo(
            file.as_raw_handle(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            &mut owner,
            null_mut(),
            &mut acl,
            null_mut(),
            &mut descriptor,
        )
    };
    if status != 0 {
        return Err(io::Error::from_raw_os_error(status as i32));
    }
    let _allocation = Allocation(descriptor);
    let user = current_sid()?;
    let owner = sid_string(owner)?;
    // SQLite-created sidecars can have the token's default group owner on an
    // elevated CI runner. Ordinary accounts cannot claim that exception.
    if owner != user && !(owner == "S-1-5-32-544" && principal(TokenOwner)? == owner) {
        return Err(invalid());
    }
    if !private {
        return Ok(());
    }
    if acl.is_null() || unsafe { IsValidAcl(acl) } == 0 {
        return Err(invalid());
    }
    let mut user_access = false;
    for i in 0..unsafe { (*acl).AceCount } {
        let mut raw = null_mut();
        if unsafe { GetAce(acl, u32::from(i), &mut raw) } == 0 || raw.is_null() {
            return Err(invalid());
        }
        let header = unsafe { &*raw.cast::<ACE_HEADER>() };
        // Only conventional allow ACEs are accepted; deny ACEs grant nothing.
        if header.AceType == 1 {
            continue;
        }
        if header.AceType != 0 || (header.AceSize as usize) < size_of::<ACCESS_ALLOWED_ACE>() {
            return Err(invalid());
        }
        let ace = unsafe { &*raw.cast::<ACCESS_ALLOWED_ACE>() };
        let sid = sid_string((&ace.SidStart as *const u32).cast_mut().cast())?;
        if sid == user {
            user_access = true;
        } else if sid != "S-1-5-18" {
            return Err(invalid());
        }
    }
    if !user_access {
        return Err(invalid());
    }
    Ok(())
}

fn descriptor(directory: bool) -> io::Result<Allocation> {
    let sid = current_sid()?;
    let flags = if directory { "OICI" } else { "" };
    let text = format!("O:{sid}D:P(A;{flags};FA;;;SY)(A;{flags};FA;;;{sid})");
    let sddl = text.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
    let mut ptr = null_mut();
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut ptr,
            null_mut(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(Allocation(ptr))
}

pub(super) fn create<T>(
    directory: bool,
    f: impl FnOnce(&SECURITY_ATTRIBUTES) -> io::Result<T>,
) -> io::Result<T> {
    let sd = descriptor(directory)?;
    f(&SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: sd.0,
        bInheritHandle: 0,
    })
}

pub(super) fn restrict(file: &File, directory: bool) -> io::Result<()> {
    check(file, false)?;
    let sd = descriptor(directory)?;
    let (mut present, mut defaulted, mut acl) = (0, 0, null_mut());
    if unsafe { GetSecurityDescriptorDacl(sd.0, &mut present, &mut acl, &mut defaulted) } == 0
        || present == 0
        || acl.is_null()
    {
        return Err(invalid());
    }
    let status = unsafe {
        SetSecurityInfo(
            file.as_raw_handle(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            acl,
            null(),
        )
    };
    if status != 0 {
        return Err(io::Error::from_raw_os_error(status as i32));
    }
    check(file, true)
}
