//! Machine shortcut used by the standard user's taskbar and WinRT toasts.
//! Check both the target and the product identity before updating or deleting.
use super::security::{create_shortcut, hold_programs, path_wide};
use super::{denied, exists, rename, security::check_image};
use ::windows::{
    Win32::{
        Foundation::E_FAIL,
        Storage::EnhancedStorage::PKEY_AppUserModel_ID,
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            CoUninitialize, IPersistFile, IPersistStream, STGM_READ, STREAM_SEEK_END,
            STREAM_SEEK_SET,
            StructuredStorage::{PROPVARIANT, PropVariantClear, PropVariantToString},
        },
        UI::Shell::{
            IShellLinkW, PropertiesSystem::IPropertyStore, SHCreateMemStream, SLGP_RAWPATH,
            ShellLink,
        },
    },
    core::{Error as WinError, Interface, PCWSTR, Result as WinResult},
};
use std::{
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    ptr,
};
use vesivo_core::platform;
use windows_sys::Win32::UI::Shell::FOLDERID_CommonPrograms;

const ID: &str = "app.vesivo.client";

fn with_link<T>(run: impl FnOnce(&IShellLinkW, &IPropertyStore) -> WinResult<T>) -> WinResult<T> {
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
        let props: IPropertyStore = link.cast()?;
        run(&link, &props)
    }
}

fn encode(exe: &Path) -> WinResult<Vec<u8>> {
    let target = path_wide(exe);
    // SAFETY: the shell produces the entire link in memory. Read only the
    // reported, bounded length and check the actual count before publication.
    with_link(|link, props| unsafe {
        link.SetPath(PCWSTR(target.as_ptr()))?;
        let value = PROPVARIANT::from(ID);
        props.SetValue(&PKEY_AppUserModel_ID, &value)?;
        props.Commit()?;
        let persist: IPersistStream = link.cast()?;
        let stream = SHCreateMemStream(None).ok_or_else(|| WinError::from_hresult(E_FAIL))?;
        persist.Save(&stream, true)?;
        let mut len = 0;
        stream.Seek(0, STREAM_SEEK_END, Some(&mut len))?;
        if !(1..=1024 * 1024).contains(&len) {
            return Err(WinError::from_hresult(E_FAIL));
        }
        stream.Seek(0, STREAM_SEEK_SET, None)?;
        let mut data = vec![0u8; len as usize];
        let mut read = 0;
        stream
            .Read(data.as_mut_ptr().cast(), len as u32, Some(&mut read))
            .ok()?;
        if read != len as u32 {
            return Err(WinError::from_hresult(E_FAIL));
        }
        Ok(data)
    })
}

fn matches_link(file: &Path, exe: &Path) -> WinResult<bool> {
    let path = path_wide(file);
    // SAFETY: the validated link is read without resolving its target. All
    // buffers live until the last call, including the property conversion.
    with_link(|link, props| unsafe {
        let persist: IPersistFile = link.cast()?;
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
    })
}

fn checked_link(root: &Path, managed: bool) -> io::Result<(PathBuf, File)> {
    let folder = platform::known_folder(&FOLDERID_CommonPrograms)?;
    let guard = hold_programs(&folder)?;
    let file = folder.join("Vesivo.lnk");
    if exists(&file)? {
        if !managed {
            return Err(denied());
        }
        check_image(&file, false)?;
        if !matches_link(&file, &root.join("Vesivo.exe")).map_err(|_| denied())? {
            return Err(denied());
        }
    }
    Ok((file, guard))
}

pub(super) fn preflight(root: &Path, managed: bool) -> io::Result<()> {
    checked_link(root, managed).map(drop)
}

pub(super) fn update(root: &Path, install: bool) -> io::Result<()> {
    let (file, _guard) = checked_link(root, true)?;
    if !install {
        if exists(&file)? {
            fs::remove_file(file)?;
        }
        return Ok(());
    }
    let stage = file.with_file_name(format!("Vesivo.{}.lnk", uuid::Uuid::new_v4()));
    let exe = root.join("Vesivo.exe");
    super::phase(56);
    let bytes = encode(&exe).map_err(|_| denied())?;
    super::phase(57);
    let mut output = create_shortcut(&stage)?;
    let result = (|| {
        output.write_all(&bytes)?;
        output.sync_all()?;
        drop(output);
        super::phase(59);
        check_image(&stage, false)?;
        super::phase(58);
        if !matches_link(&stage, &exe).map_err(|_| denied())? {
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
