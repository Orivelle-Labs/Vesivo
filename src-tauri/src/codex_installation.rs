//! Lock only a safe installation ID in Vesivo's independent profile. The SDK opens it read/write
//! even on its read-only fast path. A shared lock blocks its exclusive repair
//! path; it does not prevent an unrelated same-UID process renaming the inode.
//! Pinned SDK: runtime-agent-instance/src/installation_id.rs, 581161ab.
use crate::protocol::{NativeError, NativeResult};
use serde::Serialize;
use sha2::{Digest, Sha256};
#[cfg(unix)]
use std::os::unix::fs::{FileExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::{
    fs::{self, File, OpenOptions},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

pub(crate) const FILE_NAME: &str = "installation_id";
fn unsupported() -> NativeError {
    NativeError::new(
        "unsupported",
        "Vesivo 独立 Codex 安装标识尚未建立或无法安全核对，请重新连接或使用 API。",
    )
}
fn changed() -> NativeError {
    NativeError::new("conflict", "本机 Codex 安装标识已改变，请重新核对。")
}
#[derive(Clone, PartialEq, Eq, Serialize)]
struct MetadataStamp {
    dev: u64,
    ino: u64,
    uid: u32,
    mode: u32,
    links: u64,
    len: u64,
    modified: i64,
    modified_ns: i64,
    changed: i64,
    changed_ns: i64,
}
#[derive(Clone, PartialEq, Eq, Serialize)]
struct Stamp {
    metadata: MetadataStamp,
    contents_sha256: String,
}

#[cfg(unix)]
fn metadata_stamp(metadata: &fs::Metadata) -> NativeResult<MetadataStamp> {
    if !metadata.is_file()
        || metadata.file_type().is_symlink()
        || metadata.uid() != unsafe { libc::geteuid() }
        || metadata.permissions().mode() & 0o7777 != 0o644
        || metadata.nlink() != 1
        || metadata.len() == 0
        || metadata.len() > 128
    {
        return Err(unsupported());
    }
    Ok(MetadataStamp {
        dev: metadata.dev(),
        ino: metadata.ino(),
        uid: metadata.uid(),
        mode: metadata.permissions().mode() & 0o7777,
        links: metadata.nlink(),
        len: metadata.len(),
        modified: metadata.mtime(),
        modified_ns: metadata.mtime_nsec(),
        changed: metadata.ctime(),
        changed_ns: metadata.ctime_nsec(),
    })
}
#[cfg(unix)]
fn snapshot(file: &File) -> NativeResult<Stamp> {
    let before = metadata_stamp(&file.metadata().map_err(|_| unsupported())?)?;
    let mut bytes = [0u8; 129];
    let mut length = 0;
    while length < bytes.len() {
        let count = file
            .read_at(&mut bytes[length..], length as u64)
            .map_err(|_| unsupported())?;
        if count == 0 {
            break;
        }
        length += count;
    }
    if length == 0 || length > 128 || length as u64 != before.len {
        return Err(unsupported());
    }
    let text = std::str::from_utf8(&bytes[..length]).map_err(|_| unsupported())?;
    uuid::Uuid::parse_str(text.trim()).map_err(|_| unsupported())?;
    let after = metadata_stamp(&file.metadata().map_err(|_| unsupported())?)?;
    if before != after {
        return Err(unsupported());
    }
    Ok(Stamp {
        metadata: after,
        contents_sha256: format!("{:x}", Sha256::digest(&bytes[..length])),
    })
}

pub(crate) struct InstallationGuard {
    file: Option<File>,
    path: PathBuf,
    stamp: Stamp,
    fingerprint: String,
    live_uses: AtomicUsize,
}
impl InstallationGuard {
    #[cfg(unix)]
    pub(crate) fn acquire(codex_home: &Path) -> NativeResult<Arc<Self>> {
        let path = codex_home.join(FILE_NAME);
        // This preliminary metadata check prevents opening a known special
        // file. The authoritative fd snapshot is taken only after locking.
        metadata_stamp(&fs::symlink_metadata(&path).map_err(|_| unsupported())?)?;
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK)
            .open(&path)
            .map_err(|_| unsupported())?;
        file.try_lock_shared().map_err(|_| unsupported())?;
        let stamp = snapshot(&file)?;
        if metadata_stamp(&fs::symlink_metadata(&path).map_err(|_| unsupported())?)?
            != stamp.metadata
        {
            return Err(unsupported());
        }
        let fingerprint = format!(
            "{:x}",
            Sha256::digest(serde_json::to_vec(&stamp).map_err(|_| unsupported())?)
        );
        Ok(Arc::new(Self {
            file: Some(file),
            path,
            stamp,
            fingerprint,
            live_uses: AtomicUsize::new(0),
        }))
    }
    #[cfg(not(unix))]
    pub(crate) fn acquire(_: &Path) -> NativeResult<Arc<Self>> {
        Err(unsupported())
    }
    pub(crate) fn fingerprint(&self) -> &str {
        &self.fingerprint
    }
    pub(crate) fn home(&self) -> &Path {
        self.path.parent().expect("installation path has parent")
    }
    #[cfg(unix)]
    pub(crate) fn verify(&self) -> NativeResult<()> {
        let current = snapshot(self.file.as_ref().ok_or_else(changed)?).map_err(|_| changed())?;
        let path = metadata_stamp(&fs::symlink_metadata(&self.path).map_err(|_| changed())?)
            .map_err(|_| changed())?;
        if current != self.stamp || path != self.stamp.metadata {
            return Err(changed());
        }
        Ok(())
    }
    #[cfg(not(unix))]
    pub(crate) fn verify(&self) -> NativeResult<()> {
        Err(unsupported())
    }
    #[cfg(unix)]
    pub(crate) fn verify_at(&self, path: &Path) -> NativeResult<()> {
        self.verify()?;
        if metadata_stamp(&fs::symlink_metadata(path).map_err(|_| changed())?)
            .map_err(|_| changed())?
            != self.stamp.metadata
        {
            return Err(changed());
        }
        Ok(())
    }
    #[cfg(not(unix))]
    pub(crate) fn verify_at(&self, _: &Path) -> NativeResult<()> {
        Err(unsupported())
    }
    pub(crate) fn begin_use(self: &Arc<Self>) -> InstallationUse {
        self.live_uses.fetch_add(1, Ordering::SeqCst);
        InstallationUse {
            guard: Arc::clone(self),
            confirmed: false,
        }
    }
}
impl Drop for InstallationGuard {
    fn drop(&mut self) {
        if self.live_uses.load(Ordering::SeqCst) != 0 {
            // An unconfirmed SDK might still be waiting for its exclusive repair
            // lock. Keep this shared OS descriptor until native process exit.
            // Never unlock merely because cancellation/finish returned an error.
            if let Some(file) = self.file.take() {
                std::mem::forget(file);
            }
        } else if let Some(file) = &self.file {
            // A concurrent spawn can retain a copy until exec. Closing our
            // descriptor alone would then leave the confirmed lease locked.
            let _ = file.unlock();
        }
    }
}
pub(crate) struct InstallationUse {
    guard: Arc<InstallationGuard>,
    confirmed: bool,
}
impl InstallationUse {
    pub(crate) fn confirm_reaped_and_drained(&mut self) {
        if !self.confirmed {
            self.guard.live_uses.fetch_sub(1, Ordering::SeqCst);
            self.confirmed = true;
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    const ID: &str = "00000000-0000-4000-8000-000000000000";
    fn fixture() -> PathBuf {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../.local/codex-installation-unit")
            .join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(&root).unwrap();
        seed(&root);
        root
    }
    fn seed(root: &Path) {
        fs::write(root.join(FILE_NAME), ID).unwrap();
        fs::set_permissions(root.join(FILE_NAME), fs::Permissions::from_mode(0o644)).unwrap();
    }
    #[test]
    fn shared_installation_guard_allows_sdk_shared_fast_path_but_blocks_exclusive_repair() {
        let root = fixture();
        let guard = InstallationGuard::acquire(&root).unwrap();
        let sdk = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .mode(0o644)
            .open(root.join(FILE_NAME))
            .unwrap();
        sdk.try_lock_shared().unwrap();
        drop(sdk);
        let exclusive = OpenOptions::new()
            .read(true)
            .write(true)
            .open(root.join(FILE_NAME))
            .unwrap();
        assert!(exclusive.try_lock().is_err());
        guard.verify().unwrap();
        let mut lease = guard.begin_use();
        drop(guard);
        assert!(exclusive.try_lock().is_err());
        lease.confirm_reaped_and_drained();
        drop(lease);
        exclusive.try_lock().unwrap();
        exclusive.unlock().unwrap();
        assert_eq!(fs::read_to_string(root.join(FILE_NAME)).unwrap(), ID);
        assert_eq!(
            fs::metadata(root.join(FILE_NAME))
                .unwrap()
                .permissions()
                .mode()
                & 0o7777,
            0o644
        );
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn confirmed_installation_lease_releases_only_its_lock_with_a_duplicated_fd() {
        let root = fixture();
        let guard = InstallationGuard::acquire(&root).unwrap();
        let other = InstallationGuard::acquire(&root).unwrap();
        // Model an unrelated concurrent spawn, before close-on-exec runs.
        let inherited = guard.file.as_ref().unwrap().try_clone().unwrap();
        let mut lease = guard.begin_use();
        let exclusive = OpenOptions::new()
            .read(true)
            .write(true)
            .open(root.join(FILE_NAME))
            .unwrap();
        drop(guard);
        assert!(exclusive.try_lock().is_err());
        lease.confirm_reaped_and_drained();
        drop(lease);
        assert!(
            exclusive.try_lock().is_err(),
            "another guard is still active"
        );
        drop(other);
        exclusive.try_lock().unwrap();
        exclusive.unlock().unwrap();
        drop(inherited);
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn installation_lease_survives_owner_drop_until_process_reap_and_reader_drain() {
        let profile = fixture();
        let root = profile.join("codex-home");
        crate::codex_owned::prepare(&root).unwrap();
        seed(&root);
        let guard = InstallationGuard::acquire(&root).unwrap();
        let exclusive = OpenOptions::new()
            .read(true)
            .write(true)
            .open(root.join(FILE_NAME))
            .unwrap();
        let node = Path::new(env!("CARGO_MANIFEST_DIR")).join("../.local/test-v4/runtime/node");
        let mut process = crate::codex_process::Process::spawn(
            &node,
            &["-e".into(), "setInterval(()=>{},1000)".into()],
            &root,
            Arc::new(std::sync::atomic::AtomicBool::new(false)),
            std::time::Instant::now() + std::time::Duration::from_secs(5),
            None,
            Arc::clone(&guard),
            Arc::new(crate::codex_process::RuntimeFence::default()),
        )
        .unwrap();
        drop(guard);
        assert!(exclusive.try_lock().is_err());
        process.finish().unwrap();
        drop(process);
        exclusive.try_lock().unwrap();
        exclusive.unlock().unwrap();
        assert_eq!(fs::read_to_string(root.join(FILE_NAME)).unwrap(), ID);
        fs::remove_dir_all(profile).unwrap();
    }
    #[test]
    fn installation_guard_refuses_missing_invalid_mode_and_aliases_without_repair() {
        let root = fixture();
        let path = root.join(FILE_NAME);
        fs::remove_file(&path).unwrap();
        assert!(InstallationGuard::acquire(&root).is_err());
        assert!(!path.exists());
        for body in ["", "not-a-uuid", &"x".repeat(129)] {
            fs::write(&path, body).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
            assert!(InstallationGuard::acquire(&root).is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), body);
        }
        seed(&root);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        assert!(InstallationGuard::acquire(&root).is_err());
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o7777,
            0o600
        );
        fs::remove_file(&path).unwrap();
        let target = root.join("synthetic-other");
        fs::write(&target, ID).unwrap();
        std::os::unix::fs::symlink(&target, &path).unwrap();
        assert!(InstallationGuard::acquire(&root).is_err());
        fs::remove_file(&path).unwrap();
        fs::hard_link(&target, &path).unwrap();
        assert!(InstallationGuard::acquire(&root).is_err());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn installation_guard_rejects_same_content_inode_replacement_and_content_change() {
        let root = fixture();
        let guard = InstallationGuard::acquire(&root).unwrap();
        fs::rename(root.join(FILE_NAME), root.join("synthetic-old")).unwrap();
        seed(&root);
        assert_eq!(guard.verify().err().unwrap().kind, "conflict");
        drop(guard);
        let guard = InstallationGuard::acquire(&root).unwrap();
        fs::write(root.join(FILE_NAME), "00000000-0000-4000-8000-000000000001").unwrap();
        assert!(guard.verify().is_err());
        drop(guard);
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn unconfirmed_installation_use_keeps_shared_lock_until_native_exit() {
        let root = fixture();
        let guard = InstallationGuard::acquire(&root).unwrap();
        let lease = guard.begin_use();
        drop(guard);
        drop(lease);
        let exclusive = OpenOptions::new()
            .read(true)
            .write(true)
            .open(root.join(FILE_NAME))
            .unwrap();
        assert!(exclusive.try_lock().is_err());
        // Exactly one synthetic descriptor intentionally remains locked until
        // this test process exits, exercising the production failure invariant.
        fs::remove_dir_all(root).unwrap();
    }
}
