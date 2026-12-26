//! Ownership receipts for lark-cli 1.0.100. Enumerate only names, never
//! registry value data, private keys or desktop-user hives. An item's format
//! alone never constitutes permission to remove it (see ledger.rs).
use super::*;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use std::{
    ffi::c_void,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{Foundation::*, Security::Cryptography::*, System::Registry::*};

const KEYCHAIN: *const u16 = windows_sys::core::w!("Software\\LarkCli\\keychain\\lark-cli");
const MAX_NAMES: u32 = 4096;

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, serde::Serialize, serde::Deserialize)]
pub(super) enum Item {
    Registry(String),
    Platform(String),
    Software(String),
}

impl Item {
    pub(super) fn unlock() -> Self {
        Self::Registry(URL_SAFE_NO_PAD.encode("dpop:software:unlock:v1"))
    }
    pub(super) fn app(id: &str) -> Self {
        Self::Registry(URL_SAFE_NO_PAD.encode(format!("appsecret:{id}")))
    }
    pub(super) fn valid_for(&self, app: &str) -> bool {
        match self {
            Self::Registry(value) => {
                let Ok(bytes) = URL_SAFE_NO_PAD.decode(value) else {
                    return false;
                };
                let Ok(name) = std::str::from_utf8(&bytes) else {
                    return false;
                };
                let has_suffix =
                    |prefix: &str| name.strip_prefix(prefix).is_some_and(|t| token(t, 1, 256));
                name == format!("appsecret:{app}")
                    || has_suffix(&format!("{app}:ou_"))
                    || has_suffix("dpop:key:v1:")
                    || has_suffix("dpop:probe:v1:")
                    || name == format!("tat:v1:{}", vesivo_core::sha256(app))
            }
            Self::Platform(name) | Self::Software(name) => native_key_name(name),
        }
    }
}

fn native_key_name(name: &str) -> bool {
    name.strip_prefix("keysigner-")
        .is_some_and(|suffix| URL_SAFE_NO_PAD.decode(suffix).is_ok_and(|v| v.len() == 32))
}

struct Registry(HKEY);
impl Drop for Registry {
    fn drop(&mut self) {
        unsafe { RegCloseKey(self.0) };
    }
}
fn registry(rights: REG_SAM_FLAGS) -> Result<Option<Registry>> {
    let mut handle = null_mut();
    match unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, KEYCHAIN, 0, rights, &mut handle) } {
        ERROR_SUCCESS => Ok(Some(Registry(handle))),
        ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(None),
        _ => Err(storage()),
    }
}

fn registry_names(names: &mut BTreeSet<Item>) -> Result<()> {
    let Some(key) = registry(KEY_QUERY_VALUE)? else {
        return Ok(());
    };
    for index in 0..MAX_NAMES {
        let mut buf = [0u16; 1024];
        let mut length = buf.len() as u32;
        // SAFETY: the length is the number of writable UTF-16 characters.
        // Supplying null data and size retrieves the value name only.
        let status = unsafe {
            RegEnumValueW(
                key.0,
                index,
                buf.as_mut_ptr(),
                &mut length,
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
            )
        };
        match status {
            ERROR_NO_MORE_ITEMS => return Ok(()),
            ERROR_SUCCESS if (length as usize) < buf.len() => {
                let name = String::from_utf16(&buf[..length as usize]).map_err(|_| storage())?;
                if !token(&name, 1, 1023) || !names.insert(Item::Registry(name)) {
                    return Err(storage());
                }
            }
            _ => return Err(storage()),
        }
    }
    Err(storage())
}

struct Provider(NCRYPT_PROV_HANDLE);
impl Drop for Provider {
    fn drop(&mut self) {
        unsafe { NCryptFreeObject(self.0) };
    }
}

struct Buffer(*mut c_void);
impl Drop for Buffer {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { NCryptFreeBuffer(self.0) };
        }
    }
}

fn provider(platform: bool) -> std::result::Result<Provider, i32> {
    let name = if platform {
        MS_PLATFORM_CRYPTO_PROVIDER
    } else {
        MS_KEY_STORAGE_PROVIDER
    };
    let mut handle = 0;
    let status = unsafe { NCryptOpenStorageProvider(&mut handle, name, 0) };
    if status == 0 {
        Ok(Provider(handle))
    } else {
        Err(status)
    }
}

fn keys(platform: bool) -> std::result::Result<BTreeSet<Item>, i32> {
    let provider = provider(platform)?;
    let mut state = Buffer(null_mut());
    let mut result = BTreeSet::new();
    for _ in 0..MAX_NAMES {
        let mut entry = null_mut();
        // No NCRYPT_MACHINE_KEY_FLAG: restrict enumeration to the service user.
        let status = unsafe {
            NCryptEnumKeys(
                provider.0,
                null(),
                &mut entry,
                &mut state.0,
                NCRYPT_SILENT_FLAG,
            )
        };
        if status == NTE_NO_MORE_ITEMS {
            return Ok(result);
        }
        if status != 0 || entry.is_null() {
            return Err(status);
        }
        let _entry = Buffer(entry.cast());
        // SAFETY: NCryptEnumKeys owns a NUL-terminated name in this entry.
        let raw = unsafe { (*entry).pszName };
        if raw.is_null() {
            return Err(NTE_FAIL);
        }
        let len = (0..=1024)
            .find(|&i| unsafe { *raw.add(i) == 0 })
            .ok_or(NTE_FAIL)?;
        let name = String::from_utf16(unsafe { std::slice::from_raw_parts(raw, len) })
            .map_err(|_| NTE_FAIL)?;
        if native_key_name(&name) {
            result.insert(if platform {
                Item::Platform(name)
            } else {
                Item::Software(name)
            });
        }
    }
    Err(NTE_FAIL)
}

pub(super) fn inventory(expect_platform: bool) -> Result<BTreeSet<Item>> {
    let mut all = keys(false).map_err(|_| storage())?;
    match keys(true) {
        Ok(names) => all.extend(names),
        // A runner without a TPM can use the software provider. If this
        // service previously recorded a TPM key, unavailable is not empty.
        Err(
            NTE_NOT_SUPPORTED
            | NTE_DEVICE_NOT_READY
            | TBS_E_TPM_NOT_FOUND
            | TPM_E_PCP_DEVICE_NOT_READY,
        ) if !expect_platform => (),
        Err(_) => return Err(storage()),
    }
    registry_names(&mut all)?;
    Ok(all)
}

fn wide(name: &str) -> Vec<u16> {
    name.encode_utf16().chain(Some(0)).collect()
}

pub(super) fn delete(item: &Item) -> Result<()> {
    match item {
        Item::Registry(name) => {
            let Some(key) = registry(KEY_SET_VALUE)? else {
                return Ok(());
            };
            let code = unsafe { RegDeleteValueW(key.0, wide(name).as_ptr()) };
            if !matches!(code, ERROR_SUCCESS | ERROR_FILE_NOT_FOUND) {
                return Err(storage());
            }
        }
        Item::Platform(name) | Item::Software(name) => {
            let p = provider(matches!(item, Item::Platform(_))).map_err(|_| storage())?;
            let mut key = 0;
            match unsafe {
                NCryptOpenKey(p.0, &mut key, wide(name).as_ptr(), 0, NCRYPT_SILENT_FLAG)
            } {
                NTE_NOT_FOUND | NTE_BAD_KEYSET => return Ok(()),
                0 => (),
                _ => return Err(storage()),
            }
            // Like the pinned CLI, use zero flags for Platform KSP deletion.
            // Success consumes the handle, failure leaves it with the caller.
            if unsafe { NCryptDeleteKey(key, 0) } != 0 {
                unsafe { NCryptFreeObject(key) };
                return Err(storage());
            }
        }
    }
    Ok(())
}
