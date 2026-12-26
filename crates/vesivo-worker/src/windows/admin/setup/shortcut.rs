//! Machine shortcut used by the standard user's taskbar and WinRT toasts.
//! Check both the target and the product identity before updating or deleting.
use super::security::path_wide;
use super::{denied, exists, rename, security::check_image};
use ::windows::{
    Win32::{
        Storage::EnhancedStorage::PKEY_AppUserModel_ID,
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            CoUninitialize, IPersistFile, STGM_READ,
            StructuredStorage::{PROPVARIANT, PropVariantClear, PropVariantToString},
        },
        UI::Shell::{IShellLinkW, PropertiesSystem::IPropertyStore, SLGP_RAWPATH, ShellLink},
    },
    core::{Interface, PCWSTR, Result as WinResult},
};
use std::{
    fs, io,
    path::{Path, PathBuf},
    ptr,
};
use vesivo_core::platform;
use windows_sys::Win32::UI::Shell::FOLDERID_CommonPrograms;

const ID: &str = "app.vesivo.client";

fn path() -> io::Result<PathBuf> {
    let folder = platform::known_folder(&FOLDERID_CommonPrograms)?;
    platform::path_id(&folder)?;
    Ok(folder.join("Vesivo.lnk"))
}

fn shell_link(file: &Path, exe: &Path, create: bool) -> WinResult<bool> {
    let path = path_wide(file);
    let target = path_wide(exe);
    // SAFETY: all shell interfaces are confined to this initialized thread,
    // paths live through the calls, and the link is never resolved or run.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        struct Apartment;
        impl Drop for Apartment {
            fn drop(&mut self) {
                unsafe { CoUninitialize() }
            }
        }
        let _apartment = Apartment;
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        let persist: IPersistFile = link.cast()?;
        let props: IPropertyStore = link.cast()?;
        if create {
            link.SetPath(PCWSTR(target.as_ptr()))?;
            let value = PROPVARIANT::from(ID);
            props.SetValue(&PKEY_AppUserModel_ID, &value)?;
            props.Commit()?;
            persist.Save(PCWSTR(path.as_ptr()), true)?;
            return Ok(true);
        }
        persist.Load(PCWSTR(path.as_ptr()), STGM_READ)?;
        let mut saved = vec![0; 32768];
        let mut args = [0; 260];
        let mut app = [0; 129];
        link.GetPath(&mut saved, ptr::null_mut(), SLGP_RAWPATH.0 as u32)?;
        link.GetArguments(&mut args)?;
        let mut id = props.GetValue(&PKEY_AppUserModel_ID)?;
        let result = PropVariantToString(&id, &mut app);
        PropVariantClear(&mut id)?;
        result?;
        let read = |buffer: &[u16]| {
            buffer
                .iter()
                .position(|&v| v == 0)
                .and_then(|n| String::from_utf16(&buffer[..n]).ok())
        };
        Ok(args[0] == 0
            && read(&app).as_deref() == Some(ID)
            && read(&saved)
                .is_some_and(|s| exe.to_str().is_some_and(|e| s.eq_ignore_ascii_case(e))))
    }
}

pub(super) fn preflight(root: &Path, managed: bool) -> io::Result<()> {
    let file = path()?;
    if exists(&file)? {
        if !managed {
            return Err(denied());
        }
        check_image(&file, false)?;
        if !shell_link(&file, &root.join("Vesivo.exe"), false).map_err(|_| denied())? {
            return Err(denied());
        }
    }
    Ok(())
}
pub(super) fn update(root: &Path, install: bool) -> io::Result<()> {
    preflight(root, true)?;
    let file = path()?;
    if !install {
        if exists(&file)? {
            fs::remove_file(file)?;
        }
        return Ok(());
    }
    let stage = file.with_file_name(format!("Vesivo.{}.lnk", uuid::Uuid::new_v4()));
    if exists(&stage)? {
        return Err(denied());
    }
    let result = (|| {
        let exe = root.join("Vesivo.exe");
        super::phase(56);
        shell_link(&stage, &exe, true).map_err(|_| denied())?;
        super::phase(57);
        check_image(&stage, false)?;
        super::phase(58);
        if !shell_link(&stage, &exe, false).map_err(|_| denied())? {
            return Err(denied());
        }
        super::phase(46);
        rename(&stage, &file, true)
    })();
    if result.is_err() && check_image(&stage, false).is_ok() {
        let _ = fs::remove_file(stage);
    }
    result
}
