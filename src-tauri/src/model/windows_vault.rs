//! The native desktop owns these records. DPAPI uses the current Windows
//! logon identity; it does not isolate other software running as that user.
//! SQLite keeps the same pending/current/orphan references as on macOS.
use super::{
    SystemVault, Vault,
    api_vault::{self, ApiVault, storage},
    refresh_unavailable, valid_key,
};
use crate::protocol::{NativeError, NativeResult};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
    ptr::{null, null_mut},
};
use uuid::Uuid;
use vesivo_core::platform;
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    },
};
use zeroize::{Zeroize, Zeroizing};

// The exchange reads bounded 64 KiB replies. Allow both a rotated access
// token and a retained refresh token plus their serialized metadata.
const MAX_GRANT: usize = 256 * 1024;
const MAX_RECORD: usize = MAX_GRANT + 64 * 1024;

fn inaccessible() -> NativeError {
    NativeError::new("auth", "无法读取本机登录凭据，请重新登录。")
}

struct Output(CRYPT_INTEGER_BLOB);
impl Drop for Output {
    fn drop(&mut self) {
        if !self.0.pbData.is_null() {
            // DPAPI allocates both types of result with LocalAlloc.
            unsafe {
                std::slice::from_raw_parts_mut(self.0.pbData, self.0.cbData as usize).zeroize();
                LocalFree(self.0.pbData.cast());
            }
        }
    }
}

fn transform(seal: bool, scope: &[u8; 32], input: &[u8]) -> NativeResult<Zeroizing<Vec<u8>>> {
    if input.is_empty() || input.len() > MAX_RECORD {
        return Err(inaccessible());
    }
    let blob = |data: &[u8]| CRYPT_INTEGER_BLOB {
        cbData: data.len() as u32,
        pbData: data.as_ptr().cast_mut(),
    };
    let mut out = Output(CRYPT_INTEGER_BLOB::default());
    // Both operations are synchronous. The API borrows the two input
    // buffers and returns a fresh output allocation. No prompt is allowed.
    let ok = unsafe {
        if seal {
            CryptProtectData(
                &blob(input),
                null(),
                &blob(scope),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out.0,
            )
        } else {
            CryptUnprotectData(
                &blob(input),
                null_mut(),
                &blob(scope),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out.0,
            )
        }
    };
    let len = out.0.cbData as usize;
    if ok == 0 || out.0.pbData.is_null() || !(1..=MAX_RECORD).contains(&len) {
        return Err(inaccessible());
    }
    let bytes = unsafe { std::slice::from_raw_parts(out.0.pbData, len) };
    Ok(Zeroizing::new(bytes.to_vec()))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Purpose {
    Api,
    LegacyApi,
    ChatGpt,
}

struct Record<'a> {
    dir: &'a Path,
    account: &'a str,
    purpose: Purpose,
}

impl<'a> Record<'a> {
    fn new(dir: &'a Path, account: &'a str, api: bool) -> NativeResult<Self> {
        let (purpose, id) = if api {
            (
                Purpose::Api,
                account
                    .strip_prefix(api_vault::PREFIX)
                    .ok_or_else(storage)?,
            )
        } else if let Some(id) = account.strip_prefix("chatgpt-") {
            (Purpose::ChatGpt, id)
        } else {
            (
                Purpose::LegacyApi,
                account.strip_prefix("api-key-").ok_or_else(storage)?,
            )
        };
        if !Uuid::parse_str(id).is_ok_and(|v| !v.is_nil() && v.to_string() == id) {
            return Err(storage());
        }
        Ok(Self {
            dir,
            account,
            purpose,
        })
    }

    fn paths(&self) -> (PathBuf, PathBuf) {
        // The account has already passed a fixed prefix and canonical UUID
        // check. A stable staging name lets an interrupted write be removed
        // from the same durable credential reference during explicit cleanup.
        (
            self.dir.join(format!("{}.dpapi", self.account)),
            self.dir.join(format!(".{}.pending", self.account)),
        )
    }

    fn scope(&self) -> NativeResult<[u8; 32]> {
        let root = self.dir.canonicalize().map_err(|_| storage())?;
        let mut hash = Sha256::new();
        hash.update(b"app.vesivo.client\0desktop-dpapi-v1\0");
        hash.update(root.as_os_str().as_encoded_bytes());
        hash.update([0]);
        // Each purpose has a distinct prefix; the UUID scopes a single record.
        hash.update(self.account.as_bytes());
        Ok(hash.finalize().into())
    }

    fn valid(&self, value: &[u8]) -> bool {
        match self.purpose {
            Purpose::Api | Purpose::LegacyApi => valid_key(value),
            Purpose::ChatGpt => !value.is_empty() && value.len() <= MAX_GRANT,
        }
    }

    fn directory(&self) -> NativeResult<bool> {
        platform::check_private_dir(self.dir.parent().ok_or_else(storage)?)
            .map_err(|_| storage())?;
        match platform::check_private_dir(self.dir) {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
            Err(_) => Err(storage()),
        }
    }

    fn read(&self, path: &Path) -> NativeResult<Option<Zeroizing<Vec<u8>>>> {
        let f = match platform::open_private_file(path) {
            Ok(f) => f,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(inaccessible()),
        };
        let mut ciphertext = Vec::new();
        f.take(MAX_RECORD as u64 + 1)
            .read_to_end(&mut ciphertext)
            .map_err(|_| inaccessible())?;
        let data = transform(false, &self.scope()?, &ciphertext)?;
        if !self.valid(&data) {
            return Err(inaccessible());
        }
        Ok(Some(data))
    }

    fn load(&self) -> NativeResult<Option<Vec<u8>>> {
        if !self.directory()? {
            return Ok(None);
        }
        Ok(self
            .read(&self.paths().0)?
            .map(|mut v| std::mem::take(&mut *v)))
    }

    fn save(&self, value: &[u8]) -> NativeResult<()> {
        if !self.valid(value) {
            return Err(storage());
        }
        if !self.directory()? {
            platform::create_private_dir(self.dir).map_err(|_| storage())?;
        }
        let (path, stage) = self.paths();
        let replace = match platform::check_private_file(&path) {
            Err(e) if e.kind() == ErrorKind::NotFound => false,
            Ok(()) if self.purpose == Purpose::ChatGpt => true,
            _ => return Err(storage()),
        };
        let encrypted = transform(true, &self.scope()?, value).map_err(|_| storage())?;
        // ModelStore serializes writers through secret_gate. Never publish a
        // stale stage left by an interrupted refresh, even if it decrypts.
        remove_private(&stage)?;
        let mut file = platform::create_private_file(&stage).map_err(|_| storage())?;
        let id = platform::file_id(&file).map_err(|_| storage())?;
        let result = (|| {
            file.write_all(&encrypted)
                .and_then(|_| file.sync_all())
                .map_err(|_| storage())?;
            drop(file);
            let verified = self.read(&stage)?.ok_or_else(storage)?;
            if verified.as_slice() != value
                || platform::path_id(&stage).map_err(|_| storage())? != id
            {
                return Err(storage());
            }
            if replace {
                platform::replace(&stage, &path)
            } else {
                platform::publish_new(&stage, &path)
            }
            .map_err(|_| storage())?;
            platform::sync_dir(self.dir).map_err(|_| storage())
        })();
        if result.is_err() && platform::path_id(&stage).is_ok_and(|v| v == id) {
            let _ = remove_private(&stage);
        }
        result
    }

    fn delete(&self) -> NativeResult<()> {
        if self.directory()? {
            let (record, stage) = self.paths();
            remove_private(&stage)?;
            remove_private(&record)?;
            platform::sync_dir(self.dir).map_err(|_| storage())?;
        }
        Ok(())
    }
}

fn remove_private(path: &Path) -> NativeResult<()> {
    match platform::check_private_file(path) {
        Ok(()) => fs::remove_file(path).map_err(|_| storage()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(_) => Err(storage()),
    }
}

impl Vault for ApiVault {
    fn accepts_registration(&self) -> bool {
        false
    }
    fn set(&self, account: &str, value: &[u8]) -> NativeResult<()> {
        Record::new(&self.0, account, true)?.save(value)
    }
    fn get(&self, account: &str) -> NativeResult<Vec<u8>> {
        Record::new(&self.0, account, true)
            .and_then(|r| r.load())
            .map_err(|_| api_vault::unavailable())?
            .ok_or_else(api_vault::unavailable)
    }
    fn get_for_refresh(&self, account: &str) -> NativeResult<Vec<u8>> {
        self.get(account)
    }
    fn delete(&self, account: &str) -> NativeResult<()> {
        Record::new(&self.0, account, true)?.delete()
    }
}

impl Vault for SystemVault {
    fn accepts_registration(&self) -> bool {
        false
    }
    fn set(&self, account: &str, value: &[u8]) -> NativeResult<()> {
        Record::new(&self.directory, account, false)?.save(value)
    }
    fn get_optional(&self, account: &str) -> NativeResult<Option<Vec<u8>>> {
        Record::new(&self.directory, account, false)?.load()
    }
    fn get(&self, account: &str) -> NativeResult<Vec<u8>> {
        self.get_optional(account)
            .map_err(|_| inaccessible())?
            .ok_or_else(inaccessible)
    }
    fn get_for_refresh(&self, account: &str) -> NativeResult<Vec<u8>> {
        self.get(account).map_err(|_| refresh_unavailable())
    }
    fn delete(&self, account: &str) -> NativeResult<()> {
        Record::new(&self.directory, account, false)?.delete()
    }
}

#[cfg(test)]
mod tests;
