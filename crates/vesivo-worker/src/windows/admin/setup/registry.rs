//! Windows Settings registration for the fixed 64-bit installation.
use crate::windows::{denied, wide};
use std::{
    io,
    path::Path,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS},
    System::Registry::*,
};

const PRODUCT: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Vesivo";

fn check(result: u32) -> io::Result<()> {
    if result == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(result as i32))
    }
}

struct Key(HKEY);
impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: this key was successfully created by RegCreateKeyExW.
        unsafe {
            RegCloseKey(self.0);
        }
    }
}
impl Key {
    fn set(&self, name: &str, kind: u32, bytes: &[u8]) -> io::Result<()> {
        // SAFETY: RegSetValueExW copies the supplied bytes before returning.
        check(unsafe {
            RegSetValueExW(
                self.0,
                wide(name).as_ptr(),
                0,
                kind,
                bytes.as_ptr(),
                bytes.len() as u32,
            )
        })
    }
    fn string(&self, name: &str, data: &str) -> io::Result<()> {
        let bytes = wide(data)
            .into_iter()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>();
        self.set(name, REG_SZ, &bytes)
    }
}
pub(super) fn preflight(root: &Path, managed: bool) -> io::Result<()> {
    let name = wide(PRODUCT);
    let mut key = null_mut();
    // SAFETY: this fixed key is in HKLM and the helper is native x64.
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            name.as_ptr(),
            0,
            KEY_QUERY_VALUE | KEY_WOW64_64KEY,
            &mut key,
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    check(status)?;
    let key = Key(key);
    if !managed {
        return Err(denied());
    }
    let mut target = vec![0u16; 32768];
    let mut bytes = (target.len() * 2) as u32;
    let status = unsafe {
        RegGetValueW(
            key.0,
            null(),
            wide("InstallLocation").as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            target.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        // A known transaction may have stopped between creating the key
        // and writing its first value. Never claim a populated foreign key.
        let (mut children, mut values) = (0, 0);
        check(unsafe {
            RegQueryInfoKeyW(
                key.0,
                null_mut(),
                null_mut(),
                null(),
                &mut children,
                null_mut(),
                null_mut(),
                &mut values,
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
            )
        })?;
        if children == 0 && values == 0 {
            return Ok(());
        }
        return Err(denied());
    }
    check(status)?;
    let path = wide(root.to_str().ok_or_else(denied)?);
    if bytes as usize != path.len() * 2 || !target.starts_with(&path) {
        return Err(denied());
    }
    Ok(())
}

pub(super) fn update(root: &Path, version: Option<&str>) -> io::Result<()> {
    preflight(root, true)?;
    let name = wide(PRODUCT);
    let Some(version) = version else {
        // RegDeleteKeyExW rejects unexpected nested keys. Never recurse.
        let result =
            unsafe { RegDeleteKeyExW(HKEY_LOCAL_MACHINE, name.as_ptr(), KEY_WOW64_64KEY, 0) };
        return if result == ERROR_FILE_NOT_FOUND {
            Ok(())
        } else {
            check(result)
        };
    };
    let directory = root.to_str().ok_or_else(denied)?;
    let mut key = null_mut();
    check(unsafe {
        RegCreateKeyExW(
            HKEY_LOCAL_MACHINE,
            name.as_ptr(),
            0,
            null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE | KEY_WOW64_64KEY,
            null(),
            &mut key,
            null_mut(),
        )
    })?;
    let key = Key(key);
    key.string("InstallLocation", directory)?;
    key.string("DisplayVersion", version)?;
    key.string("DisplayIcon", &format!(r#""{directory}\Vesivo.exe",0"#))?;
    key.string("Publisher", "Orivelle Labs")?;
    let uninstall = format!(r#""{directory}\Uninstall.exe""#);
    key.string("UninstallString", &uninstall)?;
    key.string("QuietUninstallString", &format!("{uninstall} /S"))?;
    for name in ["NoModify", "NoRepair"] {
        key.set(name, REG_DWORD, &1u32.to_le_bytes())?;
    }
    key.string("DisplayName", "Vesivo (Engineering)")?;
    preflight(root, true)
}
