//! Read the machine-wide installer contract without creating, repairing or
//! following a shortcut. A development copy must not borrow an installed ID.
use super::APP_ID;
use ::windows::{
    Win32::{
        Storage::EnhancedStorage::PKEY_AppUserModel_ID,
        System::Com::{
            CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, IPersistFile, STGM_READ,
            StructuredStorage::{PropVariantClear, PropVariantToString},
        },
        UI::Shell::{
            FOLDERID_CommonPrograms, FOLDERID_ProgramFiles, IShellLinkW, KF_FLAG_DEFAULT,
            PropertiesSystem::IPropertyStore, SHGetKnownFolderPath, SLGP_RAWPATH, ShellLink,
        },
    },
    core::{GUID, Interface, PCWSTR},
};
use std::{os::windows::ffi::OsStrExt, path::PathBuf, ptr};
use vesivo_core::platform::path_id;

fn folder(id: &GUID) -> Option<PathBuf> {
    // SAFETY: a successful call returns an owned NUL-terminated path.
    // Free it even if the path cannot be represented as UTF-8.
    unsafe {
        let path = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let result = path.to_string();
        CoTaskMemFree(Some(path.0.cast()));
        result.ok().map(PathBuf::from)
    }
}

fn text(buffer: &[u16]) -> Option<String> {
    let end = buffer.iter().position(|&unit| unit == 0)?;
    String::from_utf16(&buffer[..end]).ok()
}

fn valid(expected: &str, target: &str, arguments: &str, id: &str) -> bool {
    let target = target.strip_prefix(r"\\?\").unwrap_or(target);
    target.eq_ignore_ascii_case(expected) && arguments.is_empty() && id == APP_ID
}

pub(super) fn matches() -> bool {
    check().is_some()
}

fn check() -> Option<()> {
    let expected = folder(&FOLDERID_ProgramFiles)?
        .join("Vesivo")
        .join("Vesivo.exe");
    let installed = path_id(&expected).ok()?;
    if installed != path_id(std::env::current_exe().ok()?).ok()? {
        return None;
    }
    let shortcut = folder(&FOLDERID_CommonPrograms)?.join("Vesivo.lnk");
    path_id(&shortcut).ok()?;
    let path: Vec<_> = shortcut.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut target = vec![0; 32768];
    let mut args = [0; 260];
    let mut app_id = [0; 129];
    // SAFETY: the caller initialized COM on this thread. All buffers live
    // through their calls. Load is read-only, and we never call Resolve.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let file: IPersistFile = link.cast().ok()?;
        file.Load(PCWSTR(path.as_ptr()), STGM_READ).ok()?;
        link.GetPath(&mut target, ptr::null_mut(), SLGP_RAWPATH.0 as u32)
            .ok()?;
        link.GetArguments(&mut args).ok()?;
        let properties: IPropertyStore = link.cast().ok()?;
        let mut value = properties.GetValue(&PKEY_AppUserModel_ID).ok()?;
        let converted = PropVariantToString(&value, &mut app_id);
        PropVariantClear(&mut value).ok()?;
        converted.ok()?;
    }
    let target = text(&target)?;
    valid(expected.to_str()?, &target, &text(&args)?, &text(&app_id)?).then_some(())?;
    // File identity remains authoritative even inside a directory explicitly
    // configured for case-sensitive lookup.
    (path_id(target).ok()? == installed).then_some(())
}

#[cfg(test)]
#[test]
fn only_the_installed_desktop_shortcut_is_eligible() {
    let expected = r"C:\Program Files\Vesivo\Vesivo.exe";
    assert!(valid(
        expected,
        r"c:\Program Files\Vesivo\vesivo.exe",
        "",
        APP_ID
    ));
    assert!(valid(
        expected,
        r"\\?\C:\Program Files\Vesivo\Vesivo.exe",
        "",
        APP_ID
    ));
    assert!(!valid(expected, r"C:\dev\Vesivo.exe", "", APP_ID));
    assert!(!valid(expected, "", "", APP_ID));
    assert!(!valid(expected, expected, "--other", APP_ID));
    assert!(!valid(expected, expected, "", "app.other.client"));
}
