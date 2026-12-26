use super::*;
use crate::model::{CredentialRequest, ModelStore};

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../.local/native-unit")
            .join(Uuid::new_v4().to_string());
        platform::create_private_dir_all(&path).unwrap();
        Self(path.canonicalize().unwrap())
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn current_user_records_support_large_grants_reopen_rotation_and_interrupted_cleanup() {
    let root = Scratch::new();
    let account = format!("chatgpt-{}", Uuid::new_v4());
    let first = vec![b'x'; 80 * 1024];
    let second = vec![b'y'; 48 * 1024];
    let vault = SystemVault::for_directory(&root.0);
    assert_eq!(vault.get_optional(&account).unwrap(), None);
    vault.set(&account, &first).unwrap();
    let (path, stage) = Record::new(&vault.directory, &account, false)
        .unwrap()
        .paths();
    platform::check_private_file(&path).unwrap();
    let sealed = fs::read(&path).unwrap();
    assert!(!sealed.windows(128).any(|v| v == &first[..128]));
    drop(vault);
    let reopened = SystemVault::for_directory(&root.0);
    assert!(reopened.get_for_inference(&account).unwrap() == first);
    fs::write(&stage, b"synthetic interrupted write").unwrap();
    assert!(reopened.get_for_refresh(&account).unwrap() == first);
    reopened.set(&account, &second).unwrap();
    assert!(reopened.get(&account).unwrap() == second);
    assert_ne!(fs::read(&path).unwrap(), sealed);
    assert!(!stage.exists());
    assert!(reopened.set(&account, &vec![0; MAX_GRANT + 1]).is_err());
    assert!(reopened.get(&account).unwrap() == second);
    fs::write(&stage, b"synthetic interrupted cleanup").unwrap();
    reopened.delete(&account).unwrap();
    reopened.delete(&account).unwrap();
    assert!(!stage.exists() && !path.exists());
    assert!(reopened.get_optional(&account).unwrap().is_none());
}

#[test]
fn dpapi_rejects_records_relabelled_between_purposes_accounts_or_installations() {
    let root = Scratch::new();
    let other = Scratch::new();
    let id = Uuid::new_v4();
    let api = ApiVault(root.0.join(api_vault::DIRECTORY));
    let sys = SystemVault::for_directory(&root.0);
    let reference = format!("api-v1-{id}");
    let grant = format!("chatgpt-{id}");
    let another = format!("api-v1-{}", Uuid::new_v4());
    api.set(&reference, &vec![b'k'; api_vault::MAX_KEY_BYTES])
        .unwrap();
    assert!(api.set(&reference, b"immutable").is_err());
    let source = api.0.join(format!("{reference}.dpapi"));
    let bytes = fs::read(&source).unwrap();
    fs::write(api.0.join(format!("{grant}.dpapi")), &bytes).unwrap();
    fs::write(api.0.join(format!("{another}.dpapi")), &bytes).unwrap();
    assert!(sys.get(&grant).is_err());
    assert!(api.get(&another).is_err());
    assert!(sys.get(&reference).is_err());
    assert!(api.get(&grant).is_err());
    let foreign = ApiVault(other.0.join(api_vault::DIRECTORY));
    platform::create_private_dir(&foreign.0).unwrap();
    fs::write(foreign.0.join(format!("{reference}.dpapi")), &bytes).unwrap();
    assert!(foreign.get(&reference).is_err());
    for invalid in [
        "api-v1-../outside",
        "chatgpt-../outside",
        "api-key-../outside",
        "chatgpt-00000000-0000-0000-0000-000000000000",
        "feishu-pending-invalid",
    ] {
        assert!(sys.set(invalid, b"synthetic").is_err());
        assert!(sys.delete(invalid).is_err());
        assert!(api.delete(invalid).is_err());
    }
    assert_eq!(api.get(&reference).unwrap().len(), api_vault::MAX_KEY_BYTES);
}

#[test]
fn desktop_never_persists_service_registration_material() {
    let root = Scratch::new();
    let store = ModelStore::open(&root.0).unwrap();
    let id = Uuid::new_v4().to_string();
    let request = CredentialRequest {
        event: "credential".into(),
        request_id: Uuid::new_v4().to_string(),
        operation: "set".into(),
        attempt_id: id.clone(),
        value: Some("synthetic-pending".into()),
    };
    assert!(store.credential(request, || true).is_err());
    assert_eq!(
        store
            .db
            .lock()
            .unwrap()
            .query_row("SELECT count(*) FROM pending_credentials", [], |row| row
                .get::<_, i64>(0))
            .unwrap(),
        0
    );
    let vault = SystemVault::for_directory(&root.0);
    assert!(
        vault
            .set(&format!("feishu-pending-{id}"), b"synthetic-pending")
            .is_err()
    );
    assert!(!vault.directory.exists());
}
