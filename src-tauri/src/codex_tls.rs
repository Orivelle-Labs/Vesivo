//! Fixed Mozilla public roots from pinned Node 24.18.0 tls.rootCertificates.
//! No host trust settings, user certificate, signing identity or private key.
use crate::protocol::{NativeError, NativeResult};
use sha2::{Digest, Sha256};
#[cfg(unix)]
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::{
    fs,
    io::{Read, Write},
    path::{Component, Path, PathBuf},
};
pub(crate) const SHA256: &str = "30b7a0242d363aa77faa2b2bb71f802c7890765e3350f8a566c4fccf4b7ad4f2";
const ROOTS: &[u8] = include_bytes!("../certificates/codex-public-roots.pem");
const LENGTH: usize = 179722;
fn blocked() -> NativeError {
    NativeError::new(
        "unsupported",
        "独立 Codex 公有 TLS 根证书未通过完整性检查，请重新核对。",
    )
}
fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn cache(home: &Path) -> NativeResult<PathBuf> {
    let root = home.parent().ok_or_else(blocked)?;
    if !root.is_absolute() {
        return Err(blocked());
    }
    let mut normalized = PathBuf::new();
    for c in root.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            _ => normalized.push(c.as_os_str()),
        }
    }
    if fs::canonicalize(root).map_err(|_| blocked())? != normalized {
        return Err(blocked());
    }
    let cache = normalized.join("cache");
    let m = fs::symlink_metadata(&cache).map_err(|_| blocked())?;
    if !m.is_dir()
        || m.file_type().is_symlink()
        || fs::canonicalize(&cache).map_err(|_| blocked())? != cache
    {
        return Err(blocked());
    }
    #[cfg(unix)]
    if m.uid() != unsafe { libc::geteuid() } || m.mode() & 0o777 != 0o700 {
        return Err(blocked());
    }
    Ok(cache)
}
fn path(home: &Path) -> NativeResult<PathBuf> {
    Ok(cache(home)?.join(format!("public-roots-{SHA256}.pem")))
}
#[cfg(unix)]
#[derive(PartialEq, Eq)]
struct Stamp(u64, u64, u64, u32, u32, u64, i64, i64, i64, i64);
#[cfg(unix)]
fn stamp(m: &fs::Metadata) -> Stamp {
    Stamp(
        m.dev(),
        m.ino(),
        m.len(),
        m.mode(),
        m.uid(),
        m.nlink(),
        m.mtime(),
        m.mtime_nsec(),
        m.ctime(),
        m.ctime_nsec(),
    )
}
pub(crate) struct Guard {
    home: PathBuf,
    path: PathBuf,
    #[cfg(unix)]
    stamp: Stamp,
}
impl Guard {
    pub(crate) fn acquire(home: &Path) -> NativeResult<Self> {
        let path = path(home)?;
        let before = fs::symlink_metadata(&path).map_err(|_| blocked())?;
        if !before.is_file()
            || before.file_type().is_symlink()
            || before.len() != LENGTH as u64
            || fs::canonicalize(&path).map_err(|_| blocked())? != path
        {
            return Err(blocked());
        }
        #[cfg(unix)]
        if before.uid() != unsafe { libc::geteuid() }
            || before.mode() & 0o777 != 0o400
            || before.nlink() != 1
        {
            return Err(blocked());
        }
        let mut options = fs::OpenOptions::new();
        options.read(true);
        #[cfg(unix)]
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC);
        let mut file = options.open(&path).map_err(|_| blocked())?;
        let opened = file.metadata().map_err(|_| blocked())?;
        #[cfg(unix)]
        if stamp(&before) != stamp(&opened) {
            return Err(blocked());
        }
        let mut bytes = Vec::with_capacity(LENGTH);
        Read::by_ref(&mut file)
            .take(LENGTH as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| blocked())?;
        let after = file.metadata().map_err(|_| blocked())?;
        let current = fs::symlink_metadata(&path).map_err(|_| blocked())?;
        if bytes.len() != LENGTH
            || hash(&bytes) != SHA256
            || fs::canonicalize(&path).map_err(|_| blocked())? != path
        {
            return Err(blocked());
        }
        #[cfg(unix)]
        if stamp(&opened) != stamp(&after) || stamp(&opened) != stamp(&current) {
            return Err(blocked());
        }
        Ok(Self {
            home: home.into(),
            path,
            #[cfg(unix)]
            stamp: stamp(&current),
        })
    }
    pub(crate) fn verify(&self) -> NativeResult<()> {
        let current = Self::acquire(&self.home)?;
        #[cfg(unix)]
        if current.stamp != self.stamp {
            return Err(blocked());
        }
        Ok(())
    }
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }
}
pub(crate) fn prepare(home: &Path) -> NativeResult<()> {
    if ROOTS.len() != LENGTH || hash(ROOTS) != SHA256 {
        return Err(blocked());
    }
    let path = path(home)?;
    match fs::symlink_metadata(&path) {
        Ok(_) => return Guard::acquire(home).map(|_| ()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return Err(blocked()),
    }
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        opts.mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC);
    }
    match opts.open(&path) {
        Ok(mut file) => {
            file.write_all(ROOTS)
                .and_then(|()| file.sync_all())
                .map_err(|_| blocked())?;
            #[cfg(unix)]
            file.set_permissions(fs::Permissions::from_mode(0o400))
                .map_err(|_| blocked())?;
            file.sync_all().map_err(|_| blocked())?;
        }
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(_) => return Err(blocked()),
    }
    Guard::acquire(home).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn public_roots_reject_tampering_aliases_and_replacement_without_repair() {
        let raw = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../.local/codex-tls-unit")
            .join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(&raw).unwrap();
        let root = fs::canonicalize(&raw).unwrap();
        let home = root.join("codex-home");
        crate::codex_owned::prepare(&home).unwrap();
        let guard = Guard::acquire(&home).unwrap();
        let pem = guard.path().to_path_buf();
        assert_eq!(fs::read(&pem).unwrap(), ROOTS);
        assert_eq!(hash(ROOTS), SHA256);
        let begin = b"-----BEGIN CERTIFICATE-----";
        assert_eq!(
            ROOTS.windows(begin.len()).filter(|w| *w == begin).count(),
            120
        );
        assert!(!ROOTS.windows(11).any(|w| w == b"PRIVATE KEY"));
        assert_eq!(fs::metadata(&pem).unwrap().mode() & 0o777, 0o400);
        fs::set_permissions(&pem, fs::Permissions::from_mode(0o600)).unwrap();
        assert!(Guard::acquire(&home).is_err());
        fs::write(&pem, b"changed public roots").unwrap();
        fs::set_permissions(&pem, fs::Permissions::from_mode(0o400)).unwrap();
        assert!(prepare(&home).is_err());
        assert_eq!(fs::read(&pem).unwrap(), b"changed public roots");
        fs::remove_file(&pem).unwrap();
        prepare(&home).unwrap();
        assert!(guard.verify().is_err());
        let hard = root.join("hard");
        fs::hard_link(&pem, &hard).unwrap();
        assert!(Guard::acquire(&home).is_err());
        fs::remove_file(hard).unwrap();
        let original = root.join("original.pem");
        fs::rename(&pem, &original).unwrap();
        std::os::unix::fs::symlink(&original, &pem).unwrap();
        assert!(prepare(&home).is_err());
        fs::remove_file(&pem).unwrap();
        fs::rename(&original, &pem).unwrap();
        let cache_dir = root.join("cache");
        let moved = root.join("cache-old");
        fs::rename(&cache_dir, &moved).unwrap();
        std::os::unix::fs::symlink(&moved, &cache_dir).unwrap();
        assert!(Guard::acquire(&home).is_err());
        fs::remove_file(&cache_dir).unwrap();
        fs::rename(moved, cache_dir).unwrap();
        Guard::acquire(&home).unwrap();
        fs::remove_dir_all(root).unwrap();
    }
}
