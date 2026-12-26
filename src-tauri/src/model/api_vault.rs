//! API credentials only. SQLite publishes an immutable reference after
//! verifying the encrypted record. Unix keeps the existing key/sealed pair.
//! On Windows the desktop uses current-user DPAPI in windows_vault.
#[cfg(test)]
mod tests;
#[cfg(any(unix, test))]
use super::Vault;
#[cfg(unix)]
use super::valid_key;
use crate::protocol::NativeError;
#[cfg(any(unix, test))]
use crate::protocol::NativeResult;
#[cfg(unix)]
use ring::{
    aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey},
    rand::{SecureRandom, SystemRandom},
};
use std::path::PathBuf;
#[cfg(any(unix, test))]
use std::{fs, path::Path};
#[cfg(unix)]
use std::{
    fs::{File, OpenOptions},
    io::{ErrorKind, Read, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
};
#[cfg(any(unix, test))]
use zeroize::Zeroizing;

pub(crate) use crate::external_runtime::MODEL_KEYS_DIRECTORY as DIRECTORY;
pub(super) const PREFIX: &str = "api-v1-";
#[cfg(unix)]
const KEY_LEN: usize = 32;
pub(super) const MAX_KEY_BYTES: usize = 8192;
pub(crate) const READ_ERROR: &str = "无法读取本机密钥，请重新输入 API Key 并保存。";

pub(super) struct ApiVault(pub(super) PathBuf);

pub(super) fn unavailable() -> NativeError {
    NativeError::new("auth", READ_ERROR)
}

pub(super) fn storage() -> NativeError {
    NativeError::new(
        "storage",
        "无法更新本机加密密钥，请检查应用数据目录及权限。",
    )
}

#[cfg(unix)]
fn private(meta: &fs::Metadata) -> bool {
    meta.uid() == unsafe { libc::geteuid() } && meta.mode() & 0o077 == 0
}

#[cfg(unix)]
fn write_new(path: &Path, bytes: &[u8]) -> NativeResult<()> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .map_err(|_| storage())?;
    file.write_all(bytes)
        .and_then(|_| file.sync_all())
        .map_err(|_| storage())
}

#[cfg(unix)]
fn read_private(path: &Path, max: usize) -> NativeResult<Zeroizing<Vec<u8>>> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .map_err(|_| unavailable())?;
    let meta = file.metadata().map_err(|_| unavailable())?;
    if !meta.is_file() || !private(&meta) || meta.nlink() != 1 || meta.len() > max as u64 {
        return Err(unavailable());
    }
    let mut bytes = Zeroizing::new(Vec::with_capacity(max + 1));
    file.take(max as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| unavailable())?;
    if bytes.len() > max {
        return Err(unavailable());
    }
    Ok(bytes)
}

#[cfg(unix)]
fn cipher(key: &[u8]) -> NativeResult<LessSafeKey> {
    UnboundKey::new(&AES_256_GCM, key)
        .map(LessSafeKey::new)
        .map_err(|_| unavailable())
}

#[cfg(unix)]
impl ApiVault {
    fn paths(&self, account: &str) -> NativeResult<(PathBuf, PathBuf)> {
        let id = account.strip_prefix(PREFIX).ok_or_else(storage)?;
        if !uuid::Uuid::parse_str(id).is_ok_and(|v| v.to_string() == id) {
            return Err(storage());
        }
        Ok((
            self.0.join(format!("{id}.key")),
            self.0.join(format!("{id}.sealed")),
        ))
    }

    fn directory(&self) -> NativeResult<bool> {
        match self.0.symlink_metadata() {
            Ok(m) if m.is_dir() && private(&m) => Ok(true),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
            _ => Err(storage()),
        }
    }
}

#[cfg(unix)]
impl Vault for ApiVault {
    fn set(&self, account: &str, bytes: &[u8]) -> NativeResult<()> {
        let (key_path, sealed_path) = self.paths(account)?;
        if !valid_key(bytes) {
            return Err(storage());
        }
        if !self.directory()? {
            fs::DirBuilder::new()
                .mode(0o700)
                .create(&self.0)
                .map_err(|_| storage())?;
            File::open(self.0.parent().ok_or_else(storage)?)
                .and_then(|f| f.sync_all())
                .map_err(|_| storage())?;
        }
        let rng = SystemRandom::new();
        let mut key = Zeroizing::new([0; KEY_LEN]);
        let mut nonce = [0; NONCE_LEN];
        rng.fill(&mut *key).map_err(|_| storage())?;
        rng.fill(&mut nonce).map_err(|_| storage())?;
        let mut sealed = Zeroizing::new(Vec::with_capacity(bytes.len() + AES_256_GCM.tag_len()));
        sealed.extend_from_slice(bytes);
        cipher(key.as_slice())?
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(account.as_bytes()),
                &mut *sealed,
            )
            .map_err(|_| storage())?;
        write_new(&key_path, key.as_slice())?;
        write_new(
            &sealed_path,
            &[nonce.as_slice(), sealed.as_slice()].concat(),
        )?;
        File::open(&self.0)
            .and_then(|f| f.sync_all())
            .map_err(|_| storage())?;
        if Zeroizing::new(self.get(account)?).as_slice() != bytes {
            return Err(storage());
        }
        Ok(())
    }

    fn get(&self, account: &str) -> NativeResult<Vec<u8>> {
        let (key_path, sealed_path) = self.paths(account)?;
        if !self.directory().map_err(|_| unavailable())? {
            return Err(unavailable());
        }
        let key = read_private(&key_path, KEY_LEN)?;
        let mut record = read_private(
            &sealed_path,
            NONCE_LEN + MAX_KEY_BYTES + AES_256_GCM.tag_len(),
        )?;
        let (nonce, sealed) = record
            .split_at_mut_checked(NONCE_LEN)
            .ok_or_else(unavailable)?;
        let nonce = Nonce::try_assume_unique_for_key(nonce).map_err(|_| unavailable())?;
        let bytes = cipher(&key)?
            .open_in_place(nonce, Aad::from(account.as_bytes()), sealed)
            .map_err(|_| unavailable())?;
        if !valid_key(bytes) {
            return Err(unavailable());
        }
        Ok(bytes.to_vec())
    }

    fn get_for_refresh(&self, account: &str) -> NativeResult<Vec<u8>> {
        self.get(account)
    }

    fn delete(&self, account: &str) -> NativeResult<()> {
        let (key, sealed) = self.paths(account)?;
        if !self.directory()? {
            return Ok(());
        }
        for path in [key, sealed] {
            match fs::remove_file(path) {
                Ok(()) => (),
                Err(e) if e.kind() == ErrorKind::NotFound => (),
                Err(_) => return Err(storage()),
            }
        }
        File::open(&self.0)
            .and_then(|f| f.sync_all())
            .map_err(|_| storage())
    }
}
