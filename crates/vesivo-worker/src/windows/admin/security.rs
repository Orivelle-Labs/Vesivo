//! Native ACL checks for the installer. No process launch, account creation,
//! privilege enablement, ownership takeover or traversal of private profiles.
use super::{Identity, denied, wide};
use std::{
    collections::BTreeSet,
    ffi::c_void,
    fs::{File, OpenOptions},
    io,
    mem::{size_of, size_of_val},
    os::windows::{
        ffi::OsStrExt,
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::Path,
    ptr::{null, null_mut},
};
use vesivo_core::platform;
use windows_sys::Win32::{
    Foundation::{
        GENERIC_ALL, GENERIC_EXECUTE, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE,
        LocalFree,
    },
    Security::{Authorization::*, *},
    Storage::FileSystem::*,
    System::{
        Services::*,
        Threading::{GetCurrentProcess, OpenProcessToken},
    },
};

const SYSTEM: &str = "S-1-5-18";
const ADMIN: &str = "S-1-5-32-544";
const INSTALLER: &str = "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464";
const ADMIN_DIR: &str = "O:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)";
const LIST: u32 = 0x1200a1;
const PROFILE_PARENT: u32 = 0x1200ef;
const DESKTOP: u32 = SERVICE_QUERY_CONFIG | SERVICE_QUERY_STATUS | SERVICE_START;

pub(super) fn path_wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain(Some(0)).collect()
}

struct Allocation(*mut c_void);
impl Drop for Allocation {
    fn drop(&mut self) {
        unsafe {
            LocalFree(self.0);
        }
    }
}
fn sid(value: &str) -> io::Result<Allocation> {
    let mut ptr = null_mut();
    if unsafe { ConvertStringSidToSidW(wide(value).as_ptr(), &mut ptr) } == 0 {
        return Err(denied());
    }
    Ok(Allocation(ptr))
}
fn sid_text(ptr: PSID) -> io::Result<String> {
    let mut text = null_mut();
    // SAFETY: the caller keeps a validated descriptor or SID buffer alive.
    unsafe {
        if ptr.is_null() || IsValidSid(ptr) == 0 || ConvertSidToStringSidW(ptr, &mut text) == 0 {
            return Err(denied());
        }
        let _free = Allocation(text.cast());
        let end = (0..256).find(|&i| *text.add(i) == 0).ok_or_else(denied)?;
        String::from_utf16(std::slice::from_raw_parts(text, end)).map_err(|_| denied())
    }
}
pub(super) fn elevated() -> io::Result<()> {
    let mut token = null_mut();
    let mut size = 0;
    let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
    let mut member = 0;
    let admins = sid(ADMIN)?;
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err(denied());
        }
        let _token = OwnedHandle::from_raw_handle(token);
        if GetTokenInformation(
            token,
            TokenElevation,
            (&raw mut elevation).cast(),
            size_of_val(&elevation) as u32,
            &mut size,
        ) == 0
            || elevation.TokenIsElevated == 0
            || CheckTokenMembership(null_mut(), admins.0, &mut member) == 0
            || member == 0
        {
            return Err(denied());
        }
    }
    Ok(())
}

pub(super) fn desktop(id: &Identity) -> io::Result<()> {
    // The installer supplies the original desktop SID explicitly. The
    // elevated token can be a completely different account after UAC.
    let user = sid(&id.owner)?;
    let (mut name, mut domain) = ([0; 512], [0; 512]);
    let (mut n, mut d, mut kind) = (name.len() as u32, domain.len() as u32, 0);
    if unsafe {
        LookupAccountSidW(
            null(),
            user.0,
            name.as_mut_ptr(),
            &mut n,
            domain.as_mut_ptr(),
            &mut d,
            &mut kind,
        )
    } == 0
        || kind != SidTypeUser
        || n == 0
    {
        return Err(denied());
    }
    Ok(())
}

pub(super) fn service_sid(id: &Identity) -> io::Result<String> {
    let mut bytes = [0u32; 32];
    let mut domain = [0; 256];
    let (mut n, mut d, mut kind) = (size_of_val(&bytes) as u32, domain.len() as u32, 0);
    if unsafe {
        LookupAccountNameW(
            null(),
            wide(&id.account()).as_ptr(),
            bytes.as_mut_ptr().cast(),
            &mut n,
            domain.as_mut_ptr(),
            &mut d,
            &mut kind,
        )
    } == 0
    {
        return Err(denied());
    }
    let value = sid_text(bytes.as_mut_ptr().cast())?;
    if !valid_service_sid(&value) {
        return Err(denied());
    }
    Ok(value)
}

pub(super) fn valid_service_sid(value: &str) -> bool {
    value.strip_prefix("S-1-5-80-").is_some_and(|tail| {
        tail.split('-').count() == 5
            && tail
                .split('-')
                .all(|s| s.parse::<u32>().is_ok_and(|v| v.to_string() == s))
    })
}

fn descriptor(sddl: &str) -> io::Result<Allocation> {
    let mut ptr = null_mut();
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            wide(sddl).as_ptr(),
            SDDL_REVISION_1,
            &mut ptr,
            null_mut(),
        )
    } == 0
    {
        return Err(denied());
    }
    Ok(Allocation(ptr))
}

#[derive(Clone, Copy)]
enum Scope<'a> {
    MachineRoot,
    CommonPrograms,
    Image,
    Admin,
    Base(Option<&'a BTreeSet<String>>, bool),
    Parent(&'a str),
    Service(&'a str),
}

// A system-managed Start menu can grant DELETE and FILE_DELETE_CHILD
// without granting creation rights. Require *all* non-machine principals to
// lack creation and modification rights, including through other groups.
// The installed link itself and every program image remain strictly RX.
fn public_access(scope: Scope<'_>, mask: u32) -> bool {
    let rx = FILE_GENERIC_READ | FILE_GENERIC_EXECUTE | GENERIC_READ | GENERIC_EXECUTE;
    let allowed = match scope {
        Scope::Image => rx,
        Scope::CommonPrograms => rx | DELETE | FILE_DELETE_CHILD,
        _ => return false,
    };
    mask & !allowed == 0
}

fn check(handle: HANDLE, scope: Scope<'_>) -> io::Result<()> {
    let service = matches!(scope, Scope::Service(_));
    let object = if service { SE_SERVICE } else { SE_FILE_OBJECT };
    let (mut owner, mut acl, mut sd) = (null_mut(), null_mut(), null_mut());
    // SAFETY: the object handle stays open throughout the call. The SID and
    // ACL pointers are valid until the descriptor is released below.
    unsafe {
        if GetSecurityInfo(
            handle,
            object,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            &mut owner,
            null_mut(),
            &mut acl,
            null_mut(),
            &mut sd,
        ) != 0
        {
            return Err(denied());
        }
        let _free = Allocation(sd);
        let owner = sid_text(owner)?;
        if !(matches!(owner.as_str(), ADMIN | SYSTEM)
            || (matches!(
                scope,
                Scope::Image | Scope::MachineRoot | Scope::CommonPrograms
            ) && owner == INSTALLER))
            || acl.is_null()
            || IsValidAcl(acl) == 0
        {
            return Err(denied());
        }
        let (mut control, mut revision) = (0, 0);
        if matches!(scope, Scope::Base(..) | Scope::Parent(_))
            && (GetSecurityDescriptorControl(sd, &mut control, &mut revision) == 0
                || control & SE_DACL_PROTECTED == 0)
        {
            return Err(denied());
        }
        let mut full = 0;
        let mut seen = BTreeSet::new();
        for i in 0..u32::from((*acl).AceCount) {
            let mut ptr = null_mut();
            if GetAce(acl, i, &mut ptr) == 0 || ptr.is_null() {
                return Err(denied());
            }
            let header = &*ptr.cast::<ACE_HEADER>();
            if matches!(scope, Scope::MachineRoot | Scope::CommonPrograms)
                && (header.AceType == 1 || u32::from(header.AceFlags) & INHERIT_ONLY_ACE != 0)
            {
                continue;
            }
            if header.AceType != 0 || (header.AceSize as usize) < size_of::<ACCESS_ALLOWED_ACE>() {
                return Err(denied());
            }
            let ace = &*ptr.cast::<ACCESS_ALLOWED_ACE>();
            let who = sid_text((&raw const ace.SidStart).cast_mut().cast())?;
            let mask = ace.Mask;
            if matches!(scope, Scope::MachineRoot) {
                // ProgramData normally permits creating new directories.
                // It must not permit replacing a protected existing child.
                let replacement =
                    DELETE | FILE_DELETE_CHILD | WRITE_DAC | WRITE_OWNER | GENERIC_ALL;
                if !matches!(who.as_str(), ADMIN | SYSTEM | INSTALLER) && mask & replacement != 0 {
                    return Err(denied());
                }
                continue;
            }
            if matches!(scope, Scope::Image | Scope::CommonPrograms) {
                if !matches!(who.as_str(), ADMIN | SYSTEM | INSTALLER)
                    && !public_access(scope, mask)
                {
                    return Err(denied());
                }
                continue;
            }
            if matches!(who.as_str(), ADMIN | SYSTEM) {
                let expected = if service {
                    SERVICE_ALL_ACCESS
                } else {
                    FILE_ALL_ACCESS
                };
                if (mask == expected || mask == GENERIC_ALL)
                    && u32::from(header.AceFlags) & INHERIT_ONLY_ACE == 0
                {
                    full |= if who == ADMIN { 1 } else { 2 };
                }
                continue;
            }
            // Neither a desktop nor a service gets inheritable access to
            // the private subtree. The service creates its own profile.
            if header.AceFlags != 0 || !seen.insert(who.clone()) {
                return Err(denied());
            }
            match scope {
                Scope::Base(allowed, _)
                    if mask == LIST
                        && valid_service_sid(&who)
                        && allowed.is_none_or(|sids| sids.contains(&who)) => {}
                Scope::Parent(sid) if who == sid && mask == PROFILE_PARENT => {}
                Scope::Service(sid) if who == sid && mask == DESKTOP => {}
                _ => return Err(denied()),
            }
        }
        if !matches!(
            scope,
            Scope::Image | Scope::MachineRoot | Scope::CommonPrograms
        ) && full != 3
            || matches!(scope, Scope::Base(Some(sids), true) if sids != &seen)
            || matches!(scope, Scope::Parent(_) | Scope::Service(_)) && seen.len() != 1
        {
            return Err(denied());
        }
    }
    Ok(())
}

// path_id rejects reparse points throughout the path, alternate streams
// and multiply-linked files. Recheck the descriptor on this same object.
fn open(path: &Path, dir: bool, extra: u32) -> io::Result<File> {
    let id = platform::path_id(path)?;
    let file = OpenOptions::new()
        .access_mode(READ_CONTROL | FILE_READ_ATTRIBUTES | extra)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)?;
    if platform::file_id(&file)? != id || file.metadata()?.is_dir() != dir {
        return Err(denied());
    }
    Ok(file)
}

pub(super) fn check_image(path: &Path, directory: bool) -> io::Result<()> {
    check(open(path, directory, 0)?.as_raw_handle(), Scope::Image)
}

/// The common Start menu's inherited permissions vary between systems. Create
/// the new link with a protected DACL before writing a single byte. Never
/// replace an existing entry or take ownership of a pre-existing file.
pub(super) fn create_shortcut(path: &Path) -> io::Result<File> {
    let desc = descriptor("O:BAD:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x1200a9;;;AU)")?;
    let attrs = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: desc.0,
        bInheritHandle: 0,
    };
    // SAFETY: CreateFileW borrows both buffers only for this call. On success
    // the returned, exclusively held handle is transferred to File.
    let raw = unsafe {
        CreateFileW(
            path_wide(path).as_ptr(),
            GENERIC_WRITE | READ_CONTROL | DELETE,
            0,
            &attrs,
            CREATE_NEW,
            FILE_FLAG_OPEN_REPARSE_POINT,
            null_mut(),
        )
    };
    if raw == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    let file = unsafe { File::from_raw_handle(raw) };
    if let Err(error) = check(file.as_raw_handle(), Scope::Image) {
        // Do not reopen a path whose descriptor we could not verify. Only
        // retire the empty file that CREATE_NEW returned to this invocation.
        let disposition = FILE_DISPOSITION_INFO { DeleteFile: true };
        unsafe {
            SetFileInformationByHandle(
                file.as_raw_handle(),
                FileDispositionInfo,
                (&raw const disposition).cast(),
                size_of_val(&disposition) as u32,
            );
        }
        return Err(error);
    }
    Ok(file)
}

/// Keep the system directory open without delete sharing while publishing.
pub(super) fn hold_programs(path: &Path) -> io::Result<File> {
    let file = open(path, true, FILE_LIST_DIRECTORY)?;
    check(file.as_raw_handle(), Scope::CommonPrograms)?;
    Ok(file)
}

pub(super) fn check_machine_root(path: &Path) -> io::Result<()> {
    check(open(path, true, 0)?.as_raw_handle(), Scope::MachineRoot)
}

pub(super) fn check_admin(path: &Path, directory: bool) -> io::Result<()> {
    check(open(path, directory, 0)?.as_raw_handle(), Scope::Admin)
}

fn create(path: &Path, sddl: &str) -> io::Result<()> {
    let desc = descriptor(sddl)?;
    let attrs = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: desc.0,
        bInheritHandle: 0,
    };
    if unsafe { CreateDirectoryW(path_wide(path).as_ptr(), &attrs) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

pub(super) fn create_admin_dir(path: &Path) -> io::Result<()> {
    create(path, ADMIN_DIR)?;
    check_admin(path, true)
}

pub(super) fn machine(base: &Path, setup: &Path) -> io::Result<File> {
    if !base.try_exists()? {
        create_admin_dir(base)?;
    }
    check(
        open(base, true, 0)?.as_raw_handle(),
        Scope::Base(None, false),
    )?;
    if !setup.try_exists()? {
        create_admin_dir(setup)?;
    }
    check_admin(setup, true)?;
    let path = setup.join("machine.lock");
    if path.try_exists()? {
        check_admin(&path, false)?;
    }
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(&path)?;
    // No file I/O on this lock. Its exclusive handle survives until setup
    // is done and a crashed installer releases it without any lock stealing.
    check(file.as_raw_handle(), Scope::Admin)?;
    Ok(file)
}

pub(super) fn check_base(path: &Path, allowed: &BTreeSet<String>) -> io::Result<()> {
    check(
        open(path, true, 0)?.as_raw_handle(),
        Scope::Base(Some(allowed), false),
    )
}

pub(super) fn set_base(path: &Path, allowed: &BTreeSet<String>) -> io::Result<()> {
    let mut sddl = ADMIN_DIR.to_string();
    for sid in allowed {
        if !valid_service_sid(sid) {
            return Err(denied());
        }
        sddl.push_str(&format!("(A;;0x{LIST:x};;;{sid})"));
    }
    let file = open(path, true, WRITE_DAC)?;
    check(file.as_raw_handle(), Scope::Base(None, false))?;
    let desc = descriptor(&sddl)?;
    let (mut present, mut acl, mut defaulted) = (0, null_mut(), 0);
    unsafe {
        if GetSecurityDescriptorDacl(desc.0, &mut present, &mut acl, &mut defaulted) == 0
            || present == 0
            || acl.is_null()
            || SetSecurityInfo(
                file.as_raw_handle(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                null_mut(),
                null_mut(),
                acl,
                null(),
            ) != 0
        {
            return Err(denied());
        }
    }
    check(file.as_raw_handle(), Scope::Base(Some(allowed), true))
}

pub(super) fn parent(path: &Path, service: &str, provision: bool) -> io::Result<()> {
    if !valid_service_sid(service) {
        return Err(denied());
    }
    if provision && !path.try_exists()? {
        create(
            path,
            &format!("{ADMIN_DIR}(A;;0x{PROFILE_PARENT:x};;;{service})"),
        )?;
    }
    check(open(path, true, 0)?.as_raw_handle(), Scope::Parent(service))
}

pub(super) fn check_service(handle: SC_HANDLE, id: &Identity) -> io::Result<()> {
    check(handle, Scope::Service(&id.owner))
}

pub(super) fn set_service(handle: SC_HANDLE, id: &Identity) -> io::Result<()> {
    let dacl = descriptor(&format!(
        "D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;CCLCRP;;;{})",
        id.owner
    ))?;
    if unsafe { SetServiceObjectSecurity(handle, DACL_SECURITY_INFORMATION, dacl.0) } == 0 {
        return Err(io::Error::last_os_error());
    }
    check_service(handle, id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn common_programs_only_tolerates_removal_without_creation() {
        let cleanup = DELETE | FILE_DELETE_CHILD;
        assert!(public_access(Scope::CommonPrograms, cleanup));
        assert!(public_access(
            Scope::CommonPrograms,
            cleanup | FILE_GENERIC_READ
        ));
        assert!(!public_access(Scope::Image, cleanup));
        assert!(!public_access(Scope::Image, DELETE));
        for right in [
            FILE_ADD_FILE,
            FILE_ADD_SUBDIRECTORY,
            FILE_WRITE_ATTRIBUTES,
            FILE_WRITE_EA,
            WRITE_OWNER,
            WRITE_DAC,
            GENERIC_WRITE,
            GENERIC_ALL,
        ] {
            assert!(!public_access(Scope::CommonPrograms, cleanup | right));
            assert!(!public_access(Scope::Image, right));
        }
    }
}
