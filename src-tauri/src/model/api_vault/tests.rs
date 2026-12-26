use super::*;
use crate::{
    model::{ModelStore, service_base},
    protocol::ModelSave,
};
use rusqlite::params;
#[cfg(unix)]
use std::os::unix::fs::{PermissionsExt, symlink};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};
use vesivo_core::platform;

const URL: &str = "https://fixture.invalid/v1";
const SECRET: &str = "synthetic-api-key-never-in-metadata";
const OLD: &str = "api-key-00000000-0000-4000-a000-000000000001";

#[derive(Default)]
struct Legacy {
    reads: AtomicUsize,
    deletes: AtomicUsize,
    locked: AtomicBool,
}

impl Vault for Legacy {
    fn get(&self, _: &str) -> NativeResult<Vec<u8>> {
        panic!("unexpected interactive read")
    }
    fn set(&self, _: &str, _: &[u8]) -> NativeResult<()> {
        panic!("unexpected system write")
    }
    fn get_for_refresh(&self, account: &str) -> NativeResult<Vec<u8>> {
        assert_eq!(account, OLD);
        self.reads.fetch_add(1, Ordering::SeqCst);
        if self.locked.load(Ordering::SeqCst) {
            return Err(unavailable());
        }
        Ok(SECRET.as_bytes().to_vec())
    }
    fn delete(&self, account: &str) -> NativeResult<()> {
        assert_eq!(account, OLD);
        self.deletes.fetch_add(1, Ordering::SeqCst);
        if self.locked.load(Ordering::SeqCst) {
            return Err(storage());
        }
        Ok(())
    }
}

struct Fixture {
    dir: PathBuf,
    local: Arc<ApiVault>,
    legacy: Arc<Legacy>,
}
impl Fixture {
    fn new() -> Self {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../.local/native-unit")
            .join(uuid::Uuid::new_v4().to_string());
        platform::create_private_dir_all(&dir).unwrap();
        Self {
            local: Arc::new(ApiVault(dir.join(DIRECTORY))),
            legacy: Default::default(),
            dir,
        }
    }
    fn open(&self) -> Arc<ModelStore> {
        Arc::new(
            ModelStore::open_with_vaults(
                &self.dir.join("native.sqlite"),
                self.legacy.clone(),
                self.local.clone(),
            )
            .unwrap(),
        )
    }
    fn seed(&self, protocol: &str) {
        let store = self.open();
        let db = store.db.lock().unwrap();
        db.execute(
            "INSERT INTO model_config VALUES(1,?,'fixture',?)",
            params![URL, OLD],
        )
        .unwrap();
        db.execute("INSERT INTO model_credentials VALUES(?,'current')", [OLD])
            .unwrap();
        db.execute("UPDATE active_model SET protocol=?", [protocol])
            .unwrap();
        db.execute("INSERT INTO key_protocol VALUES(1,?)", [protocol])
            .unwrap();
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.dir).unwrap();
    }
}

fn config(key: Option<&str>) -> ModelSave {
    ModelSave {
        endpoint: URL.into(),
        model: "fixture".into(),
        api_key: key.map(str::to_owned),
        protocol: "openai-responses".into(),
        models: Default::default(),
    }
}
fn read(store: &ModelStore) -> NativeResult<Zeroizing<Vec<u8>>> {
    store
        .inference_secret(&store.fingerprint()?.unwrap(), &Default::default(), || {
            Ok(())
        })
        .map(|(_, key)| key)
}

#[tokio::test]
async fn api_key_is_private_encrypted_reusable_and_rotated_without_system_access() {
    let f = Fixture::new();
    let store = f.open();
    assert_eq!(store.active_protocol().unwrap(), "openai-responses");
    store.save(config(Some(SECRET))).unwrap();
    let before = store.metadata().unwrap();
    assert!(!before.to_string().contains(SECRET));
    let account = store.saved().unwrap().unwrap().account;
    #[cfg(unix)]
    let files = {
        let (key, sealed) = f.local.paths(&account).unwrap();
        assert_eq!(f.local.0.metadata().unwrap().mode() & 0o777, 0o700);
        [key, sealed]
    };
    #[cfg(windows)]
    let files = [f.local.0.join(format!("{account}.dpapi"))];
    platform::check_private_dir(&f.local.0).unwrap();
    let db = f.dir.join("native.sqlite");
    for path in files.iter().chain([&db]) {
        platform::check_private_file(path).unwrap();
        #[cfg(unix)]
        assert_eq!(path.metadata().unwrap().mode() & 0o777, 0o600);
        assert!(
            !fs::read(path)
                .unwrap()
                .windows(SECRET.len())
                .any(|w| w == SECRET.as_bytes())
        );
    }
    drop(store);
    let store = f.open();
    assert_eq!(store.metadata().unwrap(), before);
    let fp = store.fingerprint().unwrap().unwrap();
    for background in [false, true] {
        let (_, bytes) = store
            .read_catalog_key(&fp, Some(service_base(URL).unwrap()), background)
            .await
            .unwrap();
        assert_eq!(bytes.as_slice(), SECRET.as_bytes());
    }
    assert_eq!(read(&store).unwrap().as_slice(), SECRET.as_bytes());
    store.save(config(None)).unwrap();
    assert_eq!(store.saved().unwrap().unwrap().account, account);
    store.save(config(Some("new-synthetic"))).unwrap();
    assert!(files.iter().all(|path| !path.exists()));
    assert_eq!(read(&store).unwrap().as_slice(), b"new-synthetic");
    store.delete().unwrap();
    assert!(store.metadata().unwrap().is_null());
    assert_eq!(fs::read_dir(&f.local.0).unwrap().count(), 0);
    assert_eq!(f.legacy.reads.load(Ordering::SeqCst), 0);
    assert_eq!(f.legacy.deletes.load(Ordering::SeqCst), 0);
}

#[test]
fn unavailable_or_tampered_records_never_fall_back_or_create_new_keys() {
    let f = Fixture::new();
    let store = f.open();
    store.save(config(Some(SECRET))).unwrap();
    let account = store.saved().unwrap().unwrap().account;
    #[cfg(unix)]
    let (key, sealed) = f.local.paths(&account).unwrap();
    #[cfg(windows)]
    let sealed = f.local.0.join(format!("{account}.dpapi"));
    let original = fs::read(&sealed).unwrap();
    let mut tampered = original.clone();
    *tampered.last_mut().unwrap() ^= 1;
    fs::write(&sealed, tampered).unwrap();
    assert_eq!(read(&store).unwrap_err().message, READ_ERROR);
    fs::write(&sealed, original).unwrap();
    let extra = f.dir.join("linked");
    fs::hard_link(&sealed, &extra).unwrap();
    assert!(read(&store).is_err());
    fs::remove_file(&extra).unwrap();
    #[cfg(unix)]
    {
        fs::set_permissions(&key, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(read(&store).is_err());
        fs::set_permissions(&key, fs::Permissions::from_mode(0o600)).unwrap();
        fs::rename(&key, &extra).unwrap();
        assert!(read(&store).is_err());
        assert!(!key.exists());
        symlink(&extra, &key).unwrap();
        assert!(read(&store).is_err());
    }
    #[cfg(windows)]
    {
        fs::rename(&sealed, &extra).unwrap();
        assert!(read(&store).is_err());
        assert!(!sealed.exists());
    }
    assert!(f.local.delete("api-v1-../linked").is_err());
    store.delete().unwrap();
    assert!(extra.exists());
    assert_eq!(f.legacy.reads.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn silent_migration_is_lazy_bound_to_the_saved_endpoint_and_durable() {
    let f = Fixture::new();
    f.seed("openai-responses");
    let store = f.open();
    let before = store.metadata().unwrap();
    let fp = store.fingerprint().unwrap().unwrap();
    let other = service_base("https://other.invalid/v1").unwrap();
    assert!(
        store
            .read_catalog_key(&fp, Some(other), false)
            .await
            .is_err()
    );
    assert_eq!(f.legacy.reads.load(Ordering::SeqCst), 0);
    assert!(!f.local.0.exists());
    let (account, bytes) = store
        .read_catalog_key(&fp, Some(service_base(URL).unwrap()), true)
        .await
        .unwrap();
    assert!(account.starts_with(PREFIX));
    assert_eq!(bytes.as_slice(), SECRET.as_bytes());
    assert_eq!(f.legacy.deletes.load(Ordering::SeqCst), 1);
    drop(store);
    let store = f.open();
    assert_eq!(store.metadata().unwrap(), before);
    assert_eq!(read(&store).unwrap().as_slice(), SECRET.as_bytes());
    assert_eq!(f.legacy.reads.load(Ordering::SeqCst), 1);
    store.delete_all_local_secrets().unwrap();
    assert_eq!(fs::read_dir(&f.local.0).unwrap().count(), 0);
}

#[test]
fn a_blocked_legacy_key_can_be_replaced_without_interactive_access() {
    let f = Fixture::new();
    f.seed("openai-responses");
    f.legacy.locked.store(true, Ordering::SeqCst);
    let store = f.open();
    assert_eq!(read(&store).unwrap_err().message, READ_ERROR);
    assert_eq!(store.saved().unwrap().unwrap().account, OLD);
    assert!(!f.local.0.exists());
    store.save(config(Some("replacement"))).unwrap();
    assert_eq!(read(&store).unwrap().as_slice(), b"replacement");
    assert_eq!(f.legacy.reads.load(Ordering::SeqCst), 1);
    assert_eq!(f.legacy.deletes.load(Ordering::SeqCst), 1);
    assert!(store.delete().unwrap());
    assert_eq!(fs::read_dir(&f.local.0).unwrap().count(), 0);
    assert!(store.metadata().unwrap().is_null());
    assert!(store.delete_all_local_secrets().is_err());
    f.legacy.locked.store(false, Ordering::SeqCst);
    store.delete_all_local_secrets().unwrap();
    assert_eq!(f.legacy.deletes.load(Ordering::SeqCst), 4);
}

#[test]
fn failed_database_switch_preserves_legacy_key_and_retired_protocol_is_inactive() {
    let f = Fixture::new();
    f.seed("openai-chat-completions");
    let store = f.open();
    let before = store.metadata().unwrap();
    assert_eq!(before["ready"], false);
    assert!(read(&store).is_err());
    let mut obsolete = config(Some("replacement"));
    obsolete.protocol = "openai-chat-completions".into();
    assert!(store.save(obsolete).is_err());
    assert_eq!(f.legacy.reads.load(Ordering::SeqCst), 0);
    store.db.lock().unwrap().execute_batch("CREATE TRIGGER stop_change BEFORE UPDATE ON model_config BEGIN SELECT RAISE(ABORT,'test'); END;").unwrap();
    assert!(store.save(config(None)).is_err());
    assert_eq!(store.metadata().unwrap(), before);
    assert_eq!(store.saved().unwrap().unwrap().account, OLD);
    assert_eq!(f.legacy.deletes.load(Ordering::SeqCst), 0);
    assert_eq!(fs::read_dir(&f.local.0).unwrap().count(), 0);
    store
        .db
        .lock()
        .unwrap()
        .execute_batch("DROP TRIGGER stop_change;")
        .unwrap();
    store.save(config(None)).unwrap();
    assert_eq!(store.metadata().unwrap()["ready"], true);
    assert_eq!(store.active_protocol().unwrap(), "openai-responses");
    assert_ne!(
        store.metadata().unwrap()["fingerprint"],
        before["fingerprint"]
    );
    assert_eq!(read(&store).unwrap().as_slice(), SECRET.as_bytes());
}
