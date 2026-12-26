use super::*;
use std::{
    fs::OpenOptions,
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, io::AsRawHandle},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::{Authorization::*, *},
    Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_GENERIC_WRITE, READ_CONTROL,
        WRITE_DAC,
    },
    System::{
        IO::DeviceIoControl, Ioctl::FSCTL_SET_REPARSE_POINT,
        SystemServices::IO_REPARSE_TAG_MOUNT_POINT,
    },
};

#[test]
fn private_files_reject_an_unrelated_read_grant() {
    let scratch = Scratch::new();
    let path = scratch.0.join("synthetic");
    drop(create_private_file(&path).unwrap());
    let file = OpenOptions::new()
        .access_mode(WRITE_DAC | READ_CONTROL)
        .open(&path)
        .unwrap();
    let text = format!("D:P(A;;FA;;;{})(A;;GR;;;WD)", current_sid().unwrap());
    let sddl = text.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
    let (mut descriptor, mut acl) = (null_mut(), null_mut());
    let (mut present, mut defaulted) = (0, 0);
    // Only the empty fixture is made readable. Re-applying the protected
    // descriptor must restore the exact same underlying file.
    unsafe {
        assert_ne!(
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl.as_ptr(),
                SDDL_REVISION_1,
                &mut descriptor,
                null_mut()
            ),
            0
        );
        assert_ne!(
            GetSecurityDescriptorDacl(descriptor, &mut present, &mut acl, &mut defaulted),
            0
        );
        assert_ne!(present, 0);
        let status = SetSecurityInfo(
            file.as_raw_handle(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            acl,
            null(),
        );
        LocalFree(descriptor);
        assert_eq!(status, 0);
    }
    assert!(open_private_file(&path).is_err());
    assert!(check_private_file(&path).is_err());
    let id = path_id(&path).unwrap();
    set_private_file(&path).unwrap();
    assert_eq!(file_id(&open_private_file(&path).unwrap()).unwrap(), id);
}

#[test]
fn directory_junction_is_rejected_as_a_leaf_and_as_an_ancestor() {
    let scratch = Scratch::new();
    let target = scratch.0.join("actual");
    let link = scratch.0.join("alias");
    create_private_dir(&target).unwrap();
    create_private_dir(&link).unwrap();
    drop(create_private_file(target.join("data")).unwrap());

    // A local directory junction needs no symbolic-link privilege or developer
    // mode. Both names in the mount-point buffer are UTF-16 byte offsets.
    let absolute = target.as_os_str().encode_wide().collect::<Vec<_>>();
    let display = absolute
        .strip_prefix(&[92, 92, 63, 92])
        .unwrap_or(&absolute);
    let name = r"\??\"
        .encode_utf16()
        .chain(display.iter().copied())
        .collect::<Vec<_>>();
    let len = |s: &[u16]| u16::try_from(s.len() * 2).unwrap();
    let mut data = IO_REPARSE_TAG_MOUNT_POINT.to_le_bytes().to_vec();
    for value in [
        12 + len(&name) + len(display),
        0,
        0,
        len(&name),
        len(&name) + 2,
        len(display),
    ] {
        data.extend_from_slice(&value.to_le_bytes());
    }
    for value in name
        .into_iter()
        .chain([0])
        .chain(display.iter().copied())
        .chain([0])
    {
        data.extend_from_slice(&value.to_le_bytes());
    }
    let dir = OpenOptions::new()
        .access_mode(FILE_GENERIC_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(&link)
        .unwrap();
    let mut returned = 0;
    let success = unsafe {
        DeviceIoControl(
            dir.as_raw_handle(),
            FSCTL_SET_REPARSE_POINT,
            data.as_ptr().cast(),
            data.len() as u32,
            null_mut(),
            0,
            &mut returned,
            null_mut(),
        )
    };
    assert_ne!(success, 0, "{}", io::Error::last_os_error());
    drop(dir);
    assert!(link.join("data").is_file());
    assert!(check_private_dir(&link).is_err());
    assert!(open_private_file(link.join("data")).is_err());
    assert!(create_private_dir_all(link.join("nested")).is_err());
    assert!(!target.join("nested").exists());
    fs::remove_dir(&link).unwrap();
    check_private_file(target.join("data")).unwrap();
}
