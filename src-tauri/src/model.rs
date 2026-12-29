pub(crate) mod api_vault;
mod catalog;
#[cfg(windows)]
mod windows_vault;
use crate::protocol::{ModelSave, NativeError, NativeResult};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::{
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};
use url::Url;
use zeroize::Zeroizing;

pub trait Vault: Send + Sync {
    // The macOS keychain and the isolated in-memory test stores can also
    // serve pending Feishu registrations. Windows desktop vaults cannot.
    fn accepts_registration(&self) -> bool {
        true
    }
    fn set(&self, account: &str, key: &[u8]) -> NativeResult<()>;
    fn get(&self, account: &str) -> NativeResult<Vec<u8>>;
    // Never fall back to the interactive read for a background refresh.
    fn get_for_refresh(&self, _: &str) -> NativeResult<Vec<u8>> {
        Err(refresh_unavailable())
    }
    fn get_for_inference(&self, account: &str) -> NativeResult<Vec<u8>> {
        self.get(account)
    }
    fn get_optional(&self, account: &str) -> NativeResult<Option<Vec<u8>>> {
        self.get(account).map(Some)
    }
    fn delete(&self, account: &str) -> NativeResult<()>;
}
fn refresh_unavailable() -> NativeError {
    NativeError::new("auth", "已保留上次获取的模型列表。")
}

pub struct SystemVault {
    #[cfg(not(windows))]
    service: String,
    #[cfg(windows)]
    directory: std::path::PathBuf,
}
impl SystemVault {
    pub fn for_directory(path: &Path) -> Self {
        Self {
            #[cfg(windows)]
            directory: path.join(api_vault::DIRECTORY),
            #[cfg(not(windows))]
            service: format!(
                "app.vesivo.client.{}",
                &format!("{:x}", Sha256::digest(path.as_os_str().as_encoded_bytes()))[..24]
            ),
        }
    }
}
#[cfg(target_os = "macos")]
static VAULT_UI: std::sync::RwLock<()> = std::sync::RwLock::new(());

#[cfg(target_os = "macos")]
impl SystemVault {
    fn quiet<T>(&self, operation: impl FnOnce() -> NativeResult<T>) -> NativeResult<T> {
        // Legacy API reads and cleanup must never show a password prompt.
        // Scope the UI guard to one synchronous call, never across an await.
        use security_framework::os::macos::keychain::SecKeychain;
        let _access = VAULT_UI.try_write().map_err(|_| refresh_unavailable())?;
        let _quiet =
            if SecKeychain::user_interaction_allowed().map_err(|_| refresh_unavailable())? {
                Some(SecKeychain::disable_user_interaction().map_err(|_| refresh_unavailable())?)
            } else {
                None
            };
        operation()
    }
    fn remove(&self, account: &str) -> NativeResult<()> {
        match security_framework::passwords::delete_generic_password(&self.service, account) {
            Ok(()) => Ok(()),
            Err(e) if e.code() == -25300 => Ok(()),
            Err(_) => Err(NativeError::new(
                "storage",
                "钥匙串未允许删除本应用凭据，相关模型或恢复记录已保留。请检查系统授权后重试。",
            )),
        }
    }
}
#[cfg(target_os = "macos")]
impl Vault for SystemVault {
    fn get_for_refresh(&self, account: &str) -> NativeResult<Vec<u8>> {
        self.quiet(|| {
            security_framework::passwords::get_generic_password(&self.service, account)
                .map_err(|_| refresh_unavailable())
        })
    }
    fn set(&self, account: &str, key: &[u8]) -> NativeResult<()> {
        let _access = VAULT_UI.read().unwrap_or_else(|e| e.into_inner());
        security_framework::passwords::set_generic_password(&self.service, account, key).map_err(
            |_| {
                NativeError::new(
                    "storage",
                    "无法将本应用凭据保存到本机钥匙串。请检查系统授权后重试。",
                )
            },
        )
    }
    fn get(&self, account: &str) -> NativeResult<Vec<u8>> {
        let _access = VAULT_UI.read().unwrap_or_else(|e| e.into_inner());
        security_framework::passwords::get_generic_password(&self.service, account).map_err(|_| {
            NativeError::new(
                "auth",
                "暂时无法访问已保存的模型密钥。请检查钥匙串授权，或在设置中重新保存密钥。",
            )
        })
    }
    fn get_for_inference(&self, account: &str) -> NativeResult<Vec<u8>> {
        let _access = VAULT_UI.read().unwrap_or_else(|e| e.into_inner());
        security_framework::passwords::get_generic_password(&self.service, account)
            .map_err(|error| crate::agent_model::credential_security_error(error.code()))
    }
    fn get_optional(&self, account: &str) -> NativeResult<Option<Vec<u8>>> {
        let _access = VAULT_UI.read().unwrap_or_else(|e| e.into_inner());
        match security_framework::passwords::get_generic_password(&self.service, account) {
            Ok(v) => Ok(Some(v)),
            Err(e) if e.code() == -25300 => Ok(None),
            Err(_) => Err(NativeError::new(
                "storage",
                "无法访问本机连接恢复凭据。请检查钥匙串授权。",
            )),
        }
    }
    fn delete(&self, account: &str) -> NativeResult<()> {
        if account.starts_with("api-key-") {
            return self.quiet(|| self.remove(account));
        }
        let _access = VAULT_UI.read().unwrap_or_else(|e| e.into_inner());
        self.remove(account)
    }
}
#[cfg(not(any(windows, target_os = "macos")))]
impl Vault for SystemVault {
    fn set(&self, _: &str, _: &[u8]) -> NativeResult<()> {
        Err(NativeError::new(
            "unsupported",
            "当前设备不支持 macOS 钥匙串。",
        ))
    }
    fn get(&self, _: &str) -> NativeResult<Vec<u8>> {
        Err(NativeError::new(
            "unsupported",
            "当前设备不支持 macOS 钥匙串。",
        ))
    }
    fn delete(&self, _: &str) -> NativeResult<()> {
        Err(NativeError::new(
            "unsupported",
            "当前设备不支持 macOS 钥匙串。",
        ))
    }
}

pub struct ModelStore {
    db: Mutex<Connection>,
    vault: Arc<dyn Vault>,
    api_vault: Arc<dyn Vault>,
    secret_gate: Mutex<()>,
    catalog_names: Mutex<catalog::NameCache>,
    pub(crate) calls: crate::agent_model::ModelCalls,
    pub(crate) login: crate::model_login::Login,
    pub(crate) refresh_gate: tokio::sync::Mutex<()>,
    #[cfg(not(windows))]
    data_dir: std::path::PathBuf,
    #[cfg(all(test, not(windows)))]
    pub(crate) codex: Arc<crate::codex::CodexRuntime>,
}
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CredentialRequest {
    pub event: String,
    pub request_id: String,
    pub operation: String,
    pub attempt_id: String,
    pub value: Option<String>,
}
#[derive(Clone)]
pub(crate) struct Saved {
    pub(crate) endpoint: String,
    pub(crate) model: String,
    pub(crate) account: String,
}
fn storage() -> NativeError {
    NativeError::new("storage", "无法保存本机模型配置，现有数据已保留。")
}
impl ModelStore {
    pub fn open(data_dir: &Path) -> NativeResult<Self> {
        Self::open_with_vaults(
            &data_dir.join("native.sqlite"),
            Arc::new(SystemVault::for_directory(data_dir)),
            Arc::new(api_vault::ApiVault(data_dir.join(api_vault::DIRECTORY))),
        )
    }
    #[cfg(any(test, not(windows)))]
    pub(crate) fn open_with_vault(db_path: &Path, vault: Arc<dyn Vault>) -> NativeResult<Self> {
        Self::open_with_vaults(db_path, vault.clone(), vault)
    }
    fn open_with_vaults(
        db_path: &Path,
        vault: Arc<dyn Vault>,
        api_vault: Arc<dyn Vault>,
    ) -> NativeResult<Self> {
        #[cfg(windows)]
        {
            use vesivo_core::platform;
            let parent = db_path.parent().ok_or_else(storage)?;
            platform::check_private_dir(parent).map_err(|_| storage())?;
            for suffix in ["", "-journal", "-wal", "-shm"] {
                let mut name = db_path.as_os_str().to_os_string();
                name.push(suffix);
                match platform::check_private_file(Path::new(&name)) {
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                    checked => checked.map_err(|_| storage())?,
                }
            }
        }
        if std::fs::symlink_metadata(db_path).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(storage());
        }
        let mut db = Connection::open_with_flags(
            db_path,
            rusqlite::OpenFlags::default() | rusqlite::OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
        .map_err(|_| storage())?;
        db.busy_timeout(Duration::from_secs(3))
            .map_err(|_| storage())?;
        let version: u32 = db
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .map_err(|_| storage())?;
        if version > 6 {
            return Err(NativeError::new(
                "storage",
                "本机模型数据来自较新的 Vesivo，请使用对应版本打开。",
            ));
        }
        #[cfg(unix)]
        std::fs::set_permissions(db_path, std::fs::Permissions::from_mode(0o600))
            .map_err(|_| storage())?;
        #[cfg(windows)]
        vesivo_core::platform::check_private_file(db_path).map_err(|_| storage())?;
        db.execute_batch("PRAGMA secure_delete=ON;")
            .map_err(|_| storage())?;
        let tx = db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|_| storage())?;
        tx.execute_batch("CREATE TABLE IF NOT EXISTS model_config(id INTEGER PRIMARY KEY CHECK(id=1), endpoint TEXT NOT NULL, model TEXT NOT NULL, key_account TEXT NOT NULL); CREATE TABLE IF NOT EXISTS model_credentials(account TEXT PRIMARY KEY, state TEXT NOT NULL CHECK(state IN ('pending','current','orphan'))); CREATE TABLE IF NOT EXISTS native_receipts(request_id TEXT PRIMARY KEY, method TEXT NOT NULL, status TEXT NOT NULL CHECK(status IN ('started','completed','failed'))); CREATE TABLE IF NOT EXISTS pending_credentials(attempt_id TEXT PRIMARY KEY); CREATE TABLE IF NOT EXISTS model_generation(id INTEGER PRIMARY KEY CHECK(id=1), generation TEXT NOT NULL); CREATE TABLE IF NOT EXISTS active_model(id INTEGER PRIMARY KEY CHECK(id=1),protocol TEXT NOT NULL CHECK(protocol IN ('openai-chat-completions','codex-app-server'))); INSERT OR IGNORE INTO active_model(id,protocol) SELECT 1,'openai-chat-completions' WHERE EXISTS(SELECT 1 FROM model_config); CREATE TABLE IF NOT EXISTS codex_config(id INTEGER PRIMARY KEY CHECK(id=1),configuration TEXT NOT NULL);").map_err(|_|storage())?;
        if version < 5 {
            // Retain the active slot even when retiring an old login. Never
            // fall back to a previously saved key or infer from an old profile.
            tx.execute_batch("CREATE TABLE active_v5(id INTEGER PRIMARY KEY CHECK(id=1), protocol TEXT NOT NULL CHECK(protocol IN ('openai-chat-completions','codex-app-server','codex-cli')));
                INSERT INTO active_v5 SELECT id,protocol FROM active_model;
                DROP TABLE active_model;
                ALTER TABLE active_v5 RENAME TO active_model;
                CREATE TABLE IF NOT EXISTS model_routes(id INTEGER PRIMARY KEY CHECK(id=1), models TEXT NOT NULL);
                CREATE TABLE IF NOT EXISTS key_protocol(id INTEGER PRIMARY KEY CHECK(id=1),protocol TEXT NOT NULL);
                INSERT OR IGNORE INTO key_protocol SELECT id,'openai-chat-completions' FROM model_config;
                DELETE FROM codex_config;
                PRAGMA user_version=5;").map_err(|_|storage())?;
        }
        if version < 6 {
            // Never reinterpret a previous CLI login or silently enable a stored API key.
            tx.execute_batch("CREATE TABLE active_v6(id INTEGER PRIMARY KEY CHECK(id=1), protocol TEXT NOT NULL CHECK(protocol IN ('openai-chat-completions','openai-responses','chatgpt','codex-cli','codex-app-server')));
                INSERT INTO active_v6 SELECT id,protocol FROM active_model;
                DROP TABLE active_model;
                ALTER TABLE active_v6 RENAME TO active_model;
                DELETE FROM codex_config;
                CREATE TABLE IF NOT EXISTS login_host(id INTEGER PRIMARY KEY CHECK(id=1), host_id TEXT NOT NULL);
                PRAGMA user_version=6;").map_err(|_|storage())?;
        }
        tx.execute_batch("INSERT OR IGNORE INTO active_model(id,protocol) VALUES(1,'openai-responses');
            CREATE TABLE IF NOT EXISTS model_display_names(model TEXT PRIMARY KEY, name TEXT NOT NULL);")
            .map_err(|_| storage())?;
        tx.execute(
            "INSERT OR IGNORE INTO model_generation(id,generation) VALUES(1,?)",
            [uuid::Uuid::new_v4().to_string()],
        )
        .map_err(|_| storage())?;
        tx.commit().map_err(|_| storage())?;
        #[cfg(not(windows))]
        let data_dir = db_path.parent().ok_or_else(storage)?.to_path_buf();
        Ok(Self {
            db: Mutex::new(db),
            vault,
            api_vault,
            secret_gate: Mutex::new(()),
            catalog_names: Default::default(),
            calls: Default::default(),
            #[cfg(all(test, not(windows)))]
            codex: Arc::new(crate::codex::CodexRuntime::new(data_dir.clone())),
            #[cfg(not(windows))]
            data_dir,
            login: Default::default(),
            refresh_gate: Default::default(),
        })
    }
    pub(crate) fn saved(&self) -> NativeResult<Option<Saved>> {
        self.db
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .query_row(
                "SELECT endpoint,model,key_account FROM model_config WHERE id=1",
                [],
                |r| {
                    Ok(Saved {
                        endpoint: r.get(0)?,
                        model: r.get(1)?,
                        account: r.get(2)?,
                    })
                },
            )
            .optional()
            .map_err(|_| storage())
    }
    pub(crate) fn routes(&self) -> NativeResult<crate::protocol::ModelRoutes> {
        let raw: Option<String> = self
            .db
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .query_row("SELECT models FROM model_routes WHERE id=1", [], |r| {
                r.get(0)
            })
            .optional()
            .map_err(|_| storage())?;
        let routes: crate::protocol::ModelRoutes =
            serde_json::from_str(raw.as_deref().unwrap_or("{}")).map_err(|_| storage())?;
        if !routes.valid() {
            return Err(storage());
        }
        Ok(routes)
    }
    fn save_routes(
        tx: &rusqlite::Transaction<'_>,
        models: &crate::protocol::ModelRoutes,
    ) -> NativeResult<()> {
        tx.execute(
            "INSERT OR REPLACE INTO model_routes(id,models) VALUES(1,?)",
            [serde_json::to_string(models).map_err(|_| storage())?],
        )
        .map_err(|_| storage())?;
        Ok(())
    }
    pub(crate) fn clear_contexts(&self) -> NativeResult<()> {
        self.login.clear();
        #[cfg(all(test, not(windows)))]
        self.codex.clear_contexts()?;
        Ok(())
    }
    pub(crate) fn host_id(&self) -> NativeResult<String> {
        let db = self.db.lock().unwrap_or_else(|e| e.into_inner());
        db.execute(
            "INSERT OR IGNORE INTO login_host VALUES (1,?)",
            [uuid::Uuid::new_v4().urn().to_string()],
        )
        .map_err(|_| storage())?;
        let host: String = db
            .query_row("SELECT host_id FROM login_host WHERE id=1", [], |r| {
                r.get(0)
            })
            .map_err(|_| storage())?;
        if !host.starts_with("urn:uuid:") || uuid::Uuid::parse_str(&host).is_err() {
            return Err(storage());
        }
        Ok(host)
    }
    pub fn metadata(&self) -> NativeResult<Value> {
        let fingerprint = self.fingerprint()?;
        let protocol = self.active_protocol()?;
        let models = self.routes()?;
        if protocol == "codex-app-server" {
            #[cfg(any(not(test), windows))]
            return Ok(Value::Null);
            #[cfg(all(test, not(windows)))]
            let ready = self.codex_ready(fingerprint.as_deref());
            #[cfg(all(test, not(windows)))]
            return Ok(self.saved_codex()?.map(|s|json!({"protocol":protocol,"installationId":s.installation_id,"executablePath":s.executable_path,"version":s.version,"model":s.model,"models":models,"profile":if crate::codex::has_current_profile(&s) {crate::codex_owned::PROFILE} else {"reconnect-required"},"instructionSources":if crate::codex::has_current_profile(&s) {s.instruction_sources.clone()} else {vec![]},"authState":if ready {"chatgpt"} else {"needs_check"},"ready":ready,"fingerprint":fingerprint,"hardOutputTokenLimit":false,"requiresReportedUsage":true})).unwrap_or(Value::Null));
        }
        let plan = protocol == "chatgpt";
        let ready = matches!(protocol.as_str(), "openai-responses" | "chatgpt");
        let names = self.display_names()?;
        Ok(self.saved()?.map(|s|json!({"protocol":protocol,"endpoint":s.endpoint,"model":s.model,"models":models,"displayNames":names,"keyConfigured":!plan,"keyHint":if plan {None} else {Some("已安全保存")},"ready":ready,"hardOutputTokenLimit":false,"requiresReportedUsage":plan,"fingerprint":fingerprint})).unwrap_or(Value::Null))
    }
    pub fn internal_metadata(&self) -> NativeResult<Value> {
        let m = self.metadata()?;
        if m.is_null() {
            return Ok(Value::Null);
        }
        Ok(
            json!({"fingerprint":m["fingerprint"],"ready":m["ready"],"protocol":m["protocol"],"hardOutputTokenLimit":m["hardOutputTokenLimit"],"requiresReportedUsage":m["requiresReportedUsage"]}),
        )
    }
    pub(crate) fn active_protocol(&self) -> NativeResult<String> {
        self.db
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .query_row("SELECT protocol FROM active_model WHERE id=1", [], |r| {
                r.get(0)
            })
            .map_err(|_| storage())
    }
    #[cfg(all(test, not(windows)))]
    fn codex_ready(&self, fingerprint: Option<&str>) -> bool {
        self.codex
            .accept(|| {
                Ok(self.codex.healthy()
                    && self
                        .saved_codex()?
                        .as_ref()
                        .is_some_and(crate::codex::has_current_profile)
                    && fingerprint.is_some()
                    && self
                        .codex
                        .ready
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .as_deref()
                        == fingerprint)
            })
            .unwrap_or(false)
    }
    #[cfg(all(test, not(windows)))]
    pub(crate) fn saved_codex(&self) -> NativeResult<Option<crate::codex::SavedCodex>> {
        let text: Option<String> = self
            .db
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .query_row(
                "SELECT configuration FROM codex_config WHERE id=1",
                [],
                |r| r.get(0),
            )
            .optional()
            .map_err(|_| storage())?;
        text.map(|s| serde_json::from_str(&s).map_err(|_| storage()))
            .transpose()
    }
    #[cfg(all(test, not(windows)))]
    pub fn inspect_codex(&self, p: crate::protocol::CodexInspect) -> NativeResult<Value> {
        if !p.confirm_local_access || !crate::codex::known_installation(&p.installation_id) {
            return Err(NativeError::new("validation", "请先确认核对独立登录。"));
        }
        let result = self.codex.inspect(&p.installation_id);
        if self.active_protocol()? == "codex-app-server" {
            let saved = self.saved_codex()?;
            let drift = match (&saved, &result) {
                (Some(old), Ok(public)) => {
                    let proof = public["inspectionId"].as_str().and_then(|id| {
                        self.codex
                            .proofs
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .get(id)
                            .cloned()
                    });
                    proof.is_none_or(|p| {
                        p.saved.binary_digest != old.binary_digest
                            || p.saved.config_digest != old.config_digest
                            || p.saved.subject_digest != old.subject_digest
                    })
                }
                (_, Err(e)) => ["conflict", "auth", "unsupported"].contains(&e.kind),
                _ => true,
            };
            if drift {
                self.invalidate_codex_configuration()?;
            }
        }
        result
    }
    #[cfg(all(test, not(windows)))]
    pub fn save_codex(&self, p: crate::protocol::CodexSave) -> NativeResult<()> {
        if !p.accept_local_instructions || !p.models.valid() || !crate::codex::valid_model(&p.model)
        {
            return Err(NativeError::new(
                "validation",
                "请明确接受 Vesivo 独立规则并选择已列出的模型。",
            ));
        }
        let saved = self
            .codex
            .take_routed_proof(&p.inspection_id, &p.model, &p.models)?;
        // Saving does not infer. Recheck the existing login through Codex itself;
        // a proof cannot silently survive an account/workspace switch.
        self.codex.verify_setup(&saved)?;
        self.cancel_all();
        let _gate = self.secret_gate.lock().unwrap_or_else(|e| e.into_inner());
        let text = serde_json::to_string(&saved).map_err(|_| storage())?;
        self.codex.accept(|| {
        {
            let mut db = self.db.lock().unwrap_or_else(|e| e.into_inner());
            let tx = db.transaction().map_err(|_| storage())?;
            // Readiness is process-local. After a fresh proof and verify_setup,
            // preserve the current generation only for an identical active binding.
            // A previous invalidation has already rotated it and stays effective.
            let unchanged: bool = tx
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM codex_config c JOIN active_model a ON a.id=c.id
                     WHERE c.id=1 AND a.protocol='codex-app-server' AND c.configuration=?)",
                    [&text],
                    |row| row.get(0),
                )
                .map_err(|_| storage())?;
            let old_models: Option<String> = tx.query_row("SELECT models FROM model_routes WHERE id=1", [], |r|r.get(0)).optional().map_err(|_| storage())?;
            if !unchanged || old_models.as_deref().unwrap_or("{}") != serde_json::to_string(&p.models).map_err(|_| storage())? {
                Self::save_routes(&tx, &p.models)?;
                tx.execute(
                    "INSERT INTO codex_config VALUES(1,?) ON CONFLICT(id) DO UPDATE SET configuration=excluded.configuration",
                    [text],
                )
                .map_err(|_| storage())?;
                tx.execute(
                    "UPDATE active_model SET protocol='codex-app-server' WHERE id=1",
                    [],
                )
                .map_err(|_| storage())?;
                tx.execute(
                    "UPDATE model_generation SET generation=? WHERE id=1",
                    [uuid::Uuid::new_v4().to_string()],
                )
                .map_err(|_| storage())?;
            }
            tx.commit().map_err(|_| storage())?;
        }
        let fingerprint = self.fingerprint()?;
        *self.codex.ready.lock().unwrap_or_else(|e| e.into_inner()) = fingerprint;
        Ok(())
        })
    }
    #[cfg(all(test, not(windows)))]
    pub(crate) fn invalidate_codex_configuration(&self) -> NativeResult<()> {
        if self.active_protocol()? == "codex-app-server"
            && self
                .codex
                .ready
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take()
                .is_some()
        {
            self.cancel_all();
            self.db
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .execute(
                    "UPDATE model_generation SET generation=? WHERE id=1",
                    [uuid::Uuid::new_v4().to_string()],
                )
                .map_err(|_| storage())?;
        }
        Ok(())
    }
    pub fn fingerprint(&self) -> NativeResult<Option<String>> {
        let codex = self.active_protocol()? == "codex-app-server";
        let configuration = if codex {
            #[cfg(any(not(test), windows))]
            return Ok(None);
            #[cfg(all(test, not(windows)))]
            self.saved_codex()?
                .map(|s| serde_json::to_value(s).map_err(|_| storage()))
                .transpose()?
        } else {
            self.saved()?
                .map(|s| json!({"endpoint":s.endpoint,"model":s.model}))
        };
        let Some(configuration) = configuration else {
            return Ok(None);
        };
        let generation: String = self
            .db
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .query_row(
                "SELECT generation FROM model_generation WHERE id=1",
                [],
                |r| r.get(0),
            )
            .map_err(|_| storage())?;
        let mut bytes = if codex {
            #[cfg(any(not(test), windows))]
            return Ok(None);
            #[cfg(all(test, not(windows)))]
            serde_json::to_vec(&(
                crate::codex_sandbox::PROFILE_VERSION,
                crate::codex::INSTRUCTION_ID,
                crate::codex::instruction_fingerprint(),
                configuration,
                generation,
            ))
        } else {
            serde_json::to_vec(&(
                configuration["endpoint"].as_str().unwrap_or_default(),
                configuration["model"].as_str().unwrap_or_default(),
                generation,
            ))
        }
        .map_err(|_| storage())?;
        let routes = self.routes()?;
        let protocol = self.active_protocol()?;
        bytes.extend(serde_json::to_vec(&(protocol, routes, "direct-v1")).map_err(|_| storage())?);
        Ok(Some(format!("{:x}", Sha256::digest(bytes))))
    }
    fn model_vault(&self, account: &str) -> &dyn Vault {
        if account.starts_with(api_vault::PREFIX) {
            self.api_vault.as_ref()
        } else {
            self.vault.as_ref()
        }
    }

    // All callers hold secret_gate. A crash before commit leaves a pending
    // reference for cleanup, never a partially written active credential.
    fn stage_credential(&self, account: &str, key: &[u8]) -> NativeResult<()> {
        self.db
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .execute(
                "INSERT INTO model_credentials(account,state) VALUES(?,'pending')",
                [account],
            )
            .map_err(|_| storage())?;
        if let Err(error) = self.model_vault(account).set(account, key) {
            let _ = self.remove_inactive(account);
            return Err(error);
        }
        Ok(())
    }

    fn remove_inactive(&self, account: &str) -> NativeResult<()> {
        self.model_vault(account).delete(account)?;
        self.db
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .execute(
                "DELETE FROM model_credentials WHERE account=? AND state!='current'",
                [account],
            )
            .map_err(|_| storage())?;
        Ok(())
    }

    // Migrate a pre-v1 API key only after verifying the endpoint / fingerprint.
    // Never prompt, never rotate policy consent, and never fall back to Keychain
    // for a missing or damaged local record. No credential access on open.
    fn ensure_local_api(&self, saved: &mut Saved) -> NativeResult<()> {
        if saved.account.starts_with(api_vault::PREFIX) {
            return Ok(());
        }
        if !saved.account.starts_with("api-key-") {
            return Err(api_vault::unavailable());
        }
        let bytes = Zeroizing::new(
            self.vault
                .get_for_refresh(&saved.account)
                .map_err(|_| api_vault::unavailable())?,
        );
        if !valid_key(&bytes) {
            return Err(api_vault::unavailable());
        }
        let account = format!("{}{}", api_vault::PREFIX, uuid::Uuid::new_v4());
        self.stage_credential(&account, &bytes)?;
        let result = (|| -> NativeResult<()> {
            let mut db = self.db.lock().unwrap_or_else(|e| e.into_inner());
            let tx = db.transaction().map_err(|_| storage())?;
            if tx.execute(
                "UPDATE model_config SET key_account=? WHERE id=1 AND key_account=? AND endpoint=?",
                params![account, saved.account, saved.endpoint],
            ).map_err(|_| storage())? != 1 {
                return Err(changed());
            }
            tx.execute(
                "UPDATE model_credentials SET state='orphan' WHERE account=?",
                [&saved.account],
            )
            .map_err(|_| storage())?;
            tx.execute(
                "UPDATE model_credentials SET state='current' WHERE account=?",
                [&account],
            )
            .map_err(|_| storage())?;
            tx.commit().map_err(|_| storage())
        })();
        if let Err(error) = result {
            let _ = self.remove_inactive(&account);
            return Err(error);
        }
        // A denied silent cleanup leaves an orphan for explicit deletion.
        let _ = self.remove_inactive(&saved.account);
        saved.account = account;
        Ok(())
    }

    pub(crate) fn update_grant(
        &self,
        fingerprint: &str,
        account: &str,
        bytes: &[u8],
    ) -> NativeResult<()> {
        let _gate = self.secret_gate.lock().unwrap_or_else(|e| e.into_inner());
        if !account.starts_with("chatgpt-")
            || self.active_protocol()? != "chatgpt"
            || self.fingerprint()?.as_deref() != Some(fingerprint)
            || self.saved()?.is_none_or(|s| s.account != account)
        {
            return Err(changed());
        }
        self.vault.set(account, bytes)
    }
    pub(crate) fn inference_secret(
        &self,
        fingerprint: &str,
        progress: &crate::agent_model::CredentialProgress,
        check: impl Fn() -> NativeResult<()>,
    ) -> NativeResult<(Saved, Zeroizing<Vec<u8>>)> {
        use crate::agent_model::CredentialStage;
        progress.set(CredentialStage::GateWait);
        let _gate = self.secret_gate.lock().unwrap_or_else(|e| e.into_inner());
        progress.set(CredentialStage::MetadataCheck);
        // A cancelled/expired operation may have waited behind another Vault
        // call. Recheck after acquiring the gate, before touching credentials.
        check()?;
        let protocol = self.active_protocol()?;
        if !matches!(protocol.as_str(), "openai-responses" | "chatgpt") {
            return Err(NativeError::new(
                "unsupported",
                "当前接入模式不使用 API 密钥。",
            ));
        }
        if self.fingerprint()?.as_deref() != Some(fingerprint) {
            return Err(NativeError::new(
                "conflict",
                "模型配置已改变，请重新审阅当前策略。",
            ));
        }
        let mut saved = self
            .saved()?
            .ok_or_else(|| NativeError::new("validation", "请先保存模型配置。"))?;
        if (protocol == "chatgpt") != saved.account.starts_with("chatgpt-") {
            return Err(storage());
        }
        check()?;
        progress.set(CredentialStage::VaultCall);
        if protocol == "openai-responses" {
            self.ensure_local_api(&mut saved)?;
            check()?;
        }
        let key = Zeroizing::new(
            self.model_vault(&saved.account)
                .get_for_inference(&saved.account)
                .map_err(crate::agent_model::credential_vault_error)?,
        );
        progress.set(CredentialStage::ResultFence);
        check()?;
        Ok((saved, key))
    }
    pub fn claim(&self, request_id: &str, method: &str) -> NativeResult<()> {
        let db = self.db.lock().unwrap_or_else(|e| e.into_inner());
        let exists: bool = db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM native_receipts WHERE request_id=?)",
                [request_id],
                |r| r.get(0),
            )
            .map_err(|_| storage())?;
        if exists {
            return Err(NativeError::new(
                "conflict",
                "此操作已有持久记录。请刷新当前状态后重新发起，原请求不会重复执行。",
            ));
        }
        db.execute(
            "INSERT INTO native_receipts(request_id,method,status) VALUES(?,?,'started')",
            params![request_id, method],
        )
        .map_err(|_| storage())?;
        Ok(())
    }
    pub fn finish(&self, id: &str, success: bool) -> NativeResult<()> {
        self.db
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .execute(
                "UPDATE native_receipts SET status=? WHERE request_id=?",
                params![if success { "completed" } else { "failed" }, id],
            )
            .map_err(|_| storage())?;
        Ok(())
    }
    pub fn save(&self, mut p: ModelSave) -> NativeResult<()> {
        if p.protocol != "openai-responses" {
            return Err(NativeError::new("validation", "请重新配置 API 连接。"));
        }
        let key = p.api_key.take().map(|v| Zeroizing::new(v.into_bytes()));
        if key.as_ref().is_some_and(|k| !valid_key(k)) {
            return Err(NativeError::new("validation", "请检查 API Key。"));
        }
        self.login.clear();
        self.persist(p, key, None, None)
    }
    pub(crate) fn persist(
        &self,
        p: ModelSave,
        key: Option<Zeroizing<Vec<u8>>>,
        expected: Option<&str>,
        plan_names: Option<catalog::Names>,
    ) -> NativeResult<()> {
        self.cancel_all();
        let _gate = self.secret_gate.lock().unwrap_or_else(|e| e.into_inner());
        let endpoint = service_base(&p.endpoint)?;
        let plan = p.protocol == "chatgpt";
        if (!plan && p.protocol != "openai-responses")
            || (plan && endpoint.as_str() != crate::model_login::RESOURCE)
            || !valid_model(&p.model)
            || !p.models.valid()
        {
            return Err(NativeError::new(
                "validation",
                "请检查 API 地址和模型名称。",
            ));
        }
        if expected.is_some() && self.fingerprint()?.as_deref() != expected {
            return Err(changed());
        }
        let mut old = self.saved()?;
        let same_binding = if key.is_none() {
            let previous: Option<String> = self
                .db
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .query_row("SELECT protocol FROM key_protocol WHERE id=1", [], |r| {
                    r.get(0)
                })
                .optional()
                .map_err(|_| storage())?;
            let Some(s) = old.as_mut() else {
                return Err(changed());
            };
            if plan != s.account.starts_with("chatgpt-")
                || service_base(&s.endpoint)? != endpoint
                || !matches!(
                    (plan, previous.as_deref()),
                    (true, Some("chatgpt"))
                        | (
                            false,
                            Some("openai-responses" | "openai-chat-completions" | "codex-cli")
                        )
                )
            {
                return Err(NativeError::new(
                    "validation",
                    "更换 API 地址后请重新输入密钥。",
                ));
            }
            if !plan {
                self.ensure_local_api(s)?;
            }
            // The saved credential and normalized endpoint were checked above.
            // An explicit key or a fresh login always starts a new binding.
            previous.as_deref() == Some(p.protocol.as_str())
                && self.active_protocol()? == p.protocol
                && s.model == p.model
                && self.routes()? == p.models
        } else {
            false
        };
        let prefix = if plan { "chatgpt-" } else { api_vault::PREFIX };
        let new_account = key
            .as_ref()
            .map(|_| format!("{prefix}{}", uuid::Uuid::new_v4()));
        let account = new_account
            .as_ref()
            .or_else(|| old.as_ref().map(|s| &s.account))
            .ok_or_else(storage)?
            .clone();
        let (names, catalog) = self.selected_names(
            &p,
            &endpoint,
            &account,
            key.as_deref().map(Vec::as_slice),
            plan_names,
        )?;
        if let Some(key) = key.as_ref() {
            self.stage_credential(&account, key)?;
        }
        let result = (|| -> NativeResult<()> {
            let mut db = self.db.lock().unwrap_or_else(|e| e.into_inner());
            let tx = db.transaction().map_err(|_| storage())?;
            if !same_binding {
                tx.execute(
                    "INSERT OR REPLACE INTO key_protocol VALUES(1,?)",
                    [&p.protocol],
                )
                .map_err(|_| storage())?;
                tx.execute("INSERT INTO model_config(id,endpoint,model,key_account) VALUES(1,?,?,?) ON CONFLICT(id) DO UPDATE SET endpoint=excluded.endpoint,model=excluded.model,key_account=excluded.key_account",params![endpoint.as_str().trim_end_matches('/'),p.model.trim(),account]).map_err(|_|storage())?;
                Self::save_routes(&tx, &p.models)?;
                tx.execute(
                    "UPDATE active_model SET protocol=? WHERE id=1",
                    [&p.protocol],
                )
                .map_err(|_| storage())?;
                tx.execute("UPDATE model_credentials SET state=CASE WHEN account=? THEN 'current' ELSE 'orphan' END",[&account]).map_err(|_|storage())?;
                tx.execute(
                    "UPDATE model_generation SET generation=? WHERE id=1",
                    [uuid::Uuid::new_v4().to_string()],
                )
                .map_err(|_| storage())?;
            }
            Self::write_names(&tx, &names)?;
            tx.commit().map_err(|_| storage())?;
            Ok(())
        })();
        if result.is_ok() {
            let mut cache = self.catalog_names.lock().unwrap_or_else(|e| e.into_inner());
            cache.saved = Some((account.clone(), catalog));
            cache.draft = None;
        }
        if result.is_err() {
            if new_account.is_some() {
                let _ = self.remove_inactive(&account);
            }
            return result;
        }
        #[cfg(all(test, not(windows)))]
        self.codex.invalidate();
        if let Some(old) = old.filter(|s| s.account != account) {
            if self.remove_inactive(&old.account).is_err() && !old.account.starts_with("api-key-") {
                return Err(NativeError::new(
                    "storage",
                    "模型已保存，但旧凭据清理未完成。你可以在删除模型配置时再次清理。",
                ));
            }
        }
        Ok(())
    }
    /// True means an old system credential could not be removed silently.
    pub fn delete(&self) -> NativeResult<bool> {
        self.cancel_all();
        let _gate = self.secret_gate.lock().unwrap_or_else(|e| e.into_inner());
        self.delete_unlocked(false)
    }
    pub fn delete_all_local_secrets(&self) -> NativeResult<()> {
        self.cancel_all();
        let _gate = self.secret_gate.lock().unwrap_or_else(|e| e.into_inner());
        self.delete_unlocked(true).map(|_| ())
    }
    fn delete_unlocked(&self, include_pending: bool) -> NativeResult<bool> {
        *self.catalog_names.lock().unwrap_or_else(|e| e.into_inner()) = Default::default();
        #[cfg(all(test, not(windows)))]
        self.codex.invalidate();
        self.clear_contexts()?;
        if include_pending {
            #[cfg(all(test, not(windows)))]
            if self.codex.fixture.is_some() {
                self.codex.clear_owned_profile()?;
            }
            // No Windows release used this retired, isolated CLI profile.
            #[cfg(not(windows))]
            {
                let dir = crate::external_runtime::owned_root(
                    &self.data_dir,
                    crate::external_runtime::RuntimeKind::Codex,
                )?;
                std::fs::remove_dir_all(dir).map_err(|_| storage())?;
            }
            self.db
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .execute("DELETE FROM login_host", [])
                .map_err(|_| storage())?;
        }
        let accounts = {
            let db = self.db.lock().unwrap_or_else(|e| e.into_inner());
            let mut stmt = db
                .prepare("SELECT account FROM model_credentials")
                .map_err(|_| storage())?;
            stmt.query_map([], |r| r.get::<_, String>(0))
                .map_err(|_| storage())?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|_| storage())?
        };
        let mut retained = Vec::new();
        for account in accounts {
            if let Err(error) = self.model_vault(&account).delete(&account) {
                // A locked legacy item must not block removal of local API files.
                // Full data erasure still requires every credential to be gone.
                if !include_pending && account.starts_with("api-key-") {
                    retained.push(account);
                } else {
                    return Err(error);
                }
            }
        }
        if include_pending {
            let attempts = {
                let db = self.db.lock().unwrap_or_else(|e| e.into_inner());
                let mut stmt = db
                    .prepare("SELECT attempt_id FROM pending_credentials")
                    .map_err(|_| storage())?;
                stmt.query_map([], |r| r.get::<_, String>(0))
                    .map_err(|_| storage())?
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|_| storage())?
            };
            for attempt in attempts {
                self.vault.delete(&format!("feishu-pending-{attempt}"))?;
            }
            self.db
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .execute("DELETE FROM pending_credentials", [])
                .map_err(|_| storage())?;
        }
        let mut db = self.db.lock().unwrap_or_else(|e| e.into_inner());
        let tx = db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|_| storage())?;
        tx.execute_batch(
            "DELETE FROM model_config; DELETE FROM model_routes;
            DELETE FROM model_display_names; DELETE FROM key_protocol;
            DELETE FROM model_credentials; DELETE FROM codex_config;
            UPDATE active_model SET protocol='openai-responses' WHERE id=1;",
        )
        .map_err(|_| storage())?;
        for account in &retained {
            tx.execute(
                "INSERT INTO model_credentials VALUES(?,'orphan')",
                [account],
            )
            .map_err(|_| storage())?;
        }
        tx.commit().map_err(|_| storage())?;
        db.execute_batch("VACUUM").map_err(|_| storage())?;
        Ok(!retained.is_empty())
    }
    pub fn credential(
        &self,
        p: CredentialRequest,
        is_current: impl FnOnce() -> bool,
    ) -> NativeResult<Option<String>> {
        let _gate = self.secret_gate.lock().unwrap_or_else(|e| e.into_inner());
        if !self.vault.accepts_registration() {
            return Err(NativeError::new(
                "unsupported",
                "飞书连接恢复由独立服务管理。",
            ));
        }
        if p.event != "credential"
            || uuid::Uuid::parse_str(&p.request_id).is_err()
            || uuid::Uuid::parse_str(&p.attempt_id).is_err()
            || !["get", "set", "delete"].contains(&p.operation.as_str())
            || p.value.as_ref().is_some_and(|v| v.len() > 32768)
            || p.operation == "set" && p.value.is_none()
            || p.operation != "set" && p.value.is_some()
        {
            return Err(NativeError::new(
                "validation",
                "连接凭据请求不符合内部协议。",
            ));
        }
        if p.operation != "delete" && !is_current() {
            return Err(NativeError::new("conflict", "旧连接流程不能更改当前凭据。"));
        }
        let account = format!("feishu-pending-{}", p.attempt_id);
        match p.operation.as_str() {
            "set" => {
                self.db
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .execute(
                        "INSERT OR IGNORE INTO pending_credentials(attempt_id) VALUES(?)",
                        [&p.attempt_id],
                    )
                    .map_err(|_| storage())?;
                let value = Zeroizing::new(p.value.unwrap_or_default());
                self.vault.set(&account, value.as_bytes())?;
                Ok(None)
            }
            "get" => {
                let known: bool = self
                    .db
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM pending_credentials WHERE attempt_id=?)",
                        [&p.attempt_id],
                        |r| r.get(0),
                    )
                    .map_err(|_| storage())?;
                if !known {
                    return Ok(None);
                }
                let value = self.vault.get_optional(&account)?;
                value
                    .map(|v| {
                        String::from_utf8(v)
                            .map_err(|_| NativeError::new("storage", "连接恢复凭据格式不可用。"))
                    })
                    .transpose()
            }
            "delete" => {
                let known: bool = self
                    .db
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM pending_credentials WHERE attempt_id=?)",
                        [&p.attempt_id],
                        |r| r.get(0),
                    )
                    .map_err(|_| storage())?;
                if known {
                    self.vault.delete(&account)?;
                    self.db
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .execute(
                            "DELETE FROM pending_credentials WHERE attempt_id=?",
                            [&p.attempt_id],
                        )
                        .map_err(|_| storage())?;
                }
                Ok(None)
            }
            _ => Err(NativeError::new("unsupported", "连接凭据操作不受支持。")),
        }
    }
    pub async fn test(self: &Arc<Self>) -> NativeResult<Value> {
        let fingerprint = self.fingerprint()?.ok_or_else(storage)?;
        let request = crate::agent_model::ModelRequest {
            images: vec![],
            call_id: uuid::Uuid::new_v4().to_string(),
            task_id: "model-test".into(),
            account_key: "0".repeat(64),
            chat_id: "oc_fixed_model_test".into(),
            policy_id: "fixed-model-test".into(),
            policy_version: 1,
            model_fingerprint: fingerprint,
            messages: vec![crate::agent_model::Message {
                role: "user".into(),
                content: Some("Reply OK.".into()),
                tool_calls: vec![],
                tool_call_id: None,
            }],
            tools: vec![],
            timeout_ms: 45000,
        };
        let result = self.infer_fixed_test(request).await?;
        if result["message"]["content"]
            .as_str()
            .is_none_or(|s| s.trim().is_empty())
            || result["message"]["toolCalls"]
                .as_array()
                .is_some_and(|a| !a.is_empty())
        {
            return Err(NativeError::new("protocol", "模型未完成测试。"));
        }
        Ok(json!({"status":"success","message":"模型测试通过。"}))
    }
}

fn changed() -> NativeError {
    NativeError::new("conflict", "模型配置已变化，请刷新后重试。")
}
pub(crate) fn valid_key(k: &[u8]) -> bool {
    !k.is_empty() && k.len() <= api_vault::MAX_KEY_BYTES && k.iter().all(u8::is_ascii_graphic)
}
pub(crate) fn valid_model(v: &str) -> bool {
    !v.is_empty()
        && v.len() <= 256
        && v.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-:/+@".contains(&b))
}
pub(crate) fn service_base(input: &str) -> NativeResult<Url> {
    let mut url = validate_endpoint(input)?;
    let path = url.path().trim_end_matches('/');
    // Accept pasted resource URLs as base addresses only. Inference always uses Responses.
    let path = ["/chat/completions", "/responses", "/models"]
        .iter()
        .find_map(|suffix| path.strip_suffix(suffix))
        .unwrap_or(path)
        .to_owned();
    url.set_path(&path);
    Ok(url)
}
pub(crate) fn resource(base: &str, suffix: &str) -> NativeResult<Url> {
    let mut url = service_base(base)?;
    let path = format!("{}/{}", url.path().trim_end_matches('/'), suffix);
    url.set_path(&path);
    Ok(url)
}
pub fn validate_endpoint(input: &str) -> NativeResult<Url> {
    let url = Url::parse(input.trim())
        .map_err(|_| NativeError::new("validation", "请输入完整的模型 API 地址。"))?;
    let loopback = matches!(
        url.host_str(),
        Some("localhost" | "127.0.0.1" | "[::1]" | "::1")
    );
    if !(url.scheme() == "https" || url.scheme() == "http" && loopback)
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(NativeError::new(
            "validation",
            "模型 API 须使用 HTTPS；本机测试服务可使用回环 HTTP。地址中不能包含凭据、查询参数或片段。",
        ));
    }
    Ok(url)
}
#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::{
        collections::HashMap,
        io::{Read, Write},
        net::TcpListener,
    };
    #[derive(Default)]
    pub(crate) struct MemoryVault(Mutex<HashMap<String, Vec<u8>>>);
    impl Vault for MemoryVault {
        fn set(&self, a: &str, k: &[u8]) -> NativeResult<()> {
            self.0.lock().unwrap().insert(a.into(), k.to_vec());
            Ok(())
        }
        fn get(&self, a: &str) -> NativeResult<Vec<u8>> {
            self.0
                .lock()
                .unwrap()
                .get(a)
                .cloned()
                .ok_or_else(|| NativeError::new("auth", "test unavailable"))
        }
        fn get_optional(&self, a: &str) -> NativeResult<Option<Vec<u8>>> {
            Ok(self.0.lock().unwrap().get(a).cloned())
        }
        fn delete(&self, a: &str) -> NativeResult<()> {
            self.0.lock().unwrap().remove(a);
            Ok(())
        }
    }
    fn store() -> (std::path::PathBuf, ModelStore, Arc<MemoryVault>) {
        let p = std::env::current_dir()
            .unwrap()
            .join("../.local/native-unit")
            .join(uuid::Uuid::new_v4().to_string());
        vesivo_core::platform::create_private_dir_all(&p).unwrap();
        let vault = Arc::new(MemoryVault::default());
        let s = ModelStore::open_with_vault(&p.join("native.sqlite"), vault.clone()).unwrap();
        (p, s, vault)
    }
    fn config(endpoint: &str, key: Option<&str>) -> ModelSave {
        ModelSave {
            models: Default::default(),
            protocol: "openai-responses".into(),
            endpoint: endpoint.into(),
            model: "test-model".into(),
            api_key: key.map(str::to_owned),
        }
    }
    #[tokio::test]
    async fn catalog_reads_only_the_same_base_and_never_saves_a_draft() {
        let (dir, store, vault) = store();
        let store = Arc::new(store);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}/v1", listener.local_addr().unwrap());
        let job = std::thread::spawn(move || {
            for (status, data) in [
                (
                    "200 OK",
                    r#"{"data":[{"id":"vendor/a:1","name":"乙"},{"id":"test-model","display_name":"甲"}]}"#,
                ),
                ("404 Not Found", ""),
                ("401 Unauthorized", "synthetic-error"),
                ("302 Found", ""),
            ] {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(4)))
                    .unwrap();
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap();
                let headers = std::str::from_utf8(&buf[..n]).unwrap();
                assert!(headers.starts_with("GET /v1/models HTTP/1.1"));
                assert!(
                    headers
                        .to_ascii_lowercase()
                        .contains("authorization: bearer fake-key")
                );
                write!(stream,"HTTP/1.1 {status}\r\nContent-Type: application/json\r\nLocation: /never\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{data}",data.len()).unwrap();
            }
        });
        let list = |v: Value| store.list_models(serde_json::from_value(v).unwrap());
        let data = list(json!({"endpoint":format!("{endpoint}/responses"),"apiKey":"fake-key"}))
            .await
            .unwrap();
        assert_eq!(data["models"][0]["id"], "vendor/a:1");
        assert!(store.metadata().unwrap().is_null());
        assert!(vault.0.lock().unwrap().is_empty());
        store.save(config(&endpoint, Some("fake-key"))).unwrap();
        let fp = store.fingerprint().unwrap().unwrap();
        let saved = json!({"endpoint":endpoint,"modelFingerprint":fp});
        assert_eq!(
            store.metadata().unwrap()["displayNames"],
            json!({"test-model":"甲"})
        );
        let reopened =
            ModelStore::open_with_vault(&dir.join("native.sqlite"), vault.clone()).unwrap();
        assert_eq!(
            reopened.metadata().unwrap()["displayNames"],
            json!({"test-model":"甲"})
        );
        assert_eq!(reopened.fingerprint().unwrap().as_ref(), Some(&fp));
        drop(reopened);
        // This vault supports interactive access only. A silent refresh must
        // stop before HTTP, leaving all four expected requests unchanged.
        let mut quiet = saved.clone();
        quiet["background"] = json!(true);
        assert_eq!(
            list(quiet).await.unwrap_err().message,
            refresh_unavailable().message
        );
        assert!(
            list(json!({"endpoint":format!("{endpoint}/another"),"modelFingerprint":fp}))
                .await
                .is_err()
        );
        assert!(list(json!({"modelFingerprint":fp})).await.is_err());
        assert_eq!(list(saved.clone()).await.unwrap()["manual"], true);
        assert_eq!(list(saved.clone()).await.unwrap_err().kind, "auth");
        assert!(list(saved).await.is_err());
        assert_eq!(store.fingerprint().unwrap().as_deref(), Some(fp.as_str()));
        job.join().unwrap();
        let mut next = config(&endpoint, None);
        next.model = "vendor/a:1".into();
        store.save(next).unwrap();
        assert_eq!(
            store.metadata().unwrap()["displayNames"],
            json!({"vendor/a:1":"乙"})
        );
        assert!(store.remember_saved_names(&fp, Default::default()).is_err());
        store.save(config(&endpoint, Some("new-fake-key"))).unwrap();
        assert_eq!(store.metadata().unwrap()["displayNames"], json!({}));
        let before = store.fingerprint().unwrap().unwrap();
        let fresh = [("test-model".to_owned(), "新名称".to_owned())].into();
        store
            .remember_saved_names(&before, Arc::new(fresh))
            .unwrap();
        assert_eq!(
            store.metadata().unwrap()["displayNames"],
            json!({"test-model":"新名称"})
        );
        assert_eq!(store.fingerprint().unwrap(), Some(before));
        store.delete().unwrap();
        assert!(store.display_names().unwrap().is_empty());
        drop(store);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn v5_key_does_not_activate_responses_until_explicit_save() {
        let (dir, store, vault) = store();
        let db = dir.join("native.sqlite");
        let endpoint = "https://fixture.invalid/v1";
        store.save(config(endpoint, Some("fake-key"))).unwrap();
        store.db.lock().unwrap().execute_batch("UPDATE active_model SET protocol='codex-cli'; UPDATE key_protocol SET protocol='codex-cli'; DROP TABLE login_host; PRAGMA user_version=5;").unwrap();
        drop(store);
        let upgraded = ModelStore::open_with_vault(&db, vault.clone()).unwrap();
        assert_eq!(upgraded.metadata().unwrap()["ready"], false);
        let host = upgraded.host_id().unwrap();
        let mut input = config(endpoint, None);
        input.protocol = "openai-responses".into();
        upgraded.save(input).unwrap();
        assert_eq!(upgraded.metadata().unwrap()["ready"], true);
        assert_eq!(upgraded.metadata().unwrap()["protocol"], "openai-responses");
        let fp = upgraded.fingerprint().unwrap();
        drop(upgraded);
        let reopened = ModelStore::open_with_vault(&db, vault).unwrap();
        assert_eq!(reopened.host_id().unwrap(), host);
        assert_eq!(reopened.fingerprint().unwrap(), fp);
        drop(reopened);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn v4_upgrade_retires_old_login_without_activating_an_inactive_api() {
        let (p, s, v) = store();
        s.save(config("https://fixture.invalid/v1", Some("fixture-only")))
            .unwrap();
        s.db.lock()
            .unwrap()
            .execute_batch(
                "UPDATE active_model SET protocol='codex-app-server';
          INSERT INTO codex_config VALUES(1,'{}'); DROP TABLE model_routes; DROP TABLE key_protocol;
          PRAGMA user_version=4;",
            )
            .unwrap();
        drop(s);
        for _ in 0..2 {
            let upgraded =
                ModelStore::open_with_vault(&p.join("native.sqlite"), v.clone()).unwrap();
            assert!(upgraded.metadata().unwrap().is_null());
            assert!(upgraded.fingerprint().unwrap().is_none());
            assert!(upgraded.saved().unwrap().is_some());
            #[cfg(not(windows))]
            assert!(upgraded.saved_codex().unwrap().is_none());
            #[cfg(windows)]
            assert_eq!(
                upgraded
                    .db
                    .lock()
                    .unwrap()
                    .query_row("SELECT count(*) FROM codex_config", [], |row| row
                        .get::<_, i64>(0))
                    .unwrap(),
                0
            );
        }
        std::fs::remove_dir_all(p).unwrap();
    }
    #[test]
    fn direct_responses_routes_persist_without_a_secret_in_metadata_or_sqlite() {
        use crate::protocol::ModelPurpose::*;
        let (p, s, v) = store();
        let endpoint = "https://fixture.invalid/v1/responses";
        let secret = "fixture-only-cli-secret";
        let mut cli = config(endpoint, Some(secret));
        cli.protocol = "openai-responses".into();
        cli.models =
            serde_json::from_value(json!({"reply":"draft","task":"work","learning":"notes"}))
                .unwrap();
        s.save(cli).unwrap();
        let before = s.metadata().unwrap();
        assert_eq!(before["protocol"], "openai-responses");
        assert_eq!(before["endpoint"], "https://fixture.invalid/v1");
        assert_eq!(before["hardOutputTokenLimit"], false);
        assert_eq!(
            s.internal_metadata().unwrap()["hardOutputTokenLimit"],
            false
        );
        assert_eq!(
            s.internal_metadata().unwrap()["protocol"],
            "openai-responses"
        );
        assert_eq!(
            s.internal_metadata().unwrap()["requiresReportedUsage"],
            false
        );
        assert!(!before.to_string().contains(secret));
        drop(s);
        let db = p.join("native.sqlite");
        assert!(!String::from_utf8_lossy(&std::fs::read(&db).unwrap()).contains(secret));
        let s = ModelStore::open_with_vault(&db, v).unwrap();
        assert_eq!(before, s.metadata().unwrap());
        assert_eq!(s.routes().unwrap().select(Reply).as_deref(), Some("draft"));
        assert_eq!(s.routes().unwrap().select(Review), None);
        assert!(
            s.save(config("https://fixture.invalid/other", None))
                .is_err()
        );
        let mut update = config(endpoint, None);
        update.protocol = "openai-responses".into();
        update.models.review = Some("second".into());
        s.save(update).unwrap();
        assert_ne!(s.metadata().unwrap()["fingerprint"], before["fingerprint"]);
        s.delete().unwrap();
        assert!(s.metadata().unwrap().is_null());
        assert!(s.routes().unwrap().iter().next().is_none());
        drop(s);
        std::fs::remove_dir_all(p).unwrap();
    }
    #[test]
    fn repeated_api_save_preserves_only_an_identical_binding() {
        let (dir, store, _) = store();
        let routes = json!({"reply":"draft","task":"work","review":"check","learning":"notes"});
        let binding = |key| ModelSave {
            models: serde_json::from_value(routes.clone()).unwrap(),
            ..config("https://fixture.invalid/v1/responses", key)
        };
        let fingerprint = || store.fingerprint().unwrap().unwrap();
        store.save(binding(Some("fixture-key"))).unwrap();
        let original = fingerprint();
        let mut same = binding(None);
        same.endpoint = "https://fixture.invalid/v1/".into();
        store.save(same).unwrap();
        let repeated = fingerprint();

        // Returning to an old routing choice must never revive its consent.
        for purpose in ["reply", "task", "review", "learning"] {
            let before = fingerprint();
            let mut changed = routes.clone();
            changed[purpose] = json!("other");
            store
                .save(ModelSave {
                    models: serde_json::from_value(changed).unwrap(),
                    ..binding(None)
                })
                .unwrap();
            assert_ne!(fingerprint(), before);
            store.save(binding(None)).unwrap();
            assert_ne!(fingerprint(), before);
        }
        let before = fingerprint();
        store.save(binding(Some("fixture-key"))).unwrap();
        assert_ne!(fingerprint(), before);

        // Re-enabling an inactive connection must not reuse the prior grant.
        let before = fingerprint();
        store
            .db
            .lock()
            .unwrap()
            .execute(
                "UPDATE active_model SET protocol='openai-chat-completions' WHERE id=1",
                [],
            )
            .unwrap();
        store.save(binding(None)).unwrap();
        assert_eq!(store.active_protocol().unwrap(), "openai-responses");
        assert_ne!(fingerprint(), before);
        drop(store);
        std::fs::remove_dir_all(dir).unwrap();
        assert_eq!(repeated, original);
    }
    #[test]
    fn metadata_and_sqlite_never_contain_key_and_receipts_prevent_repetition() {
        let (p, s, v) = store();
        let secret = "fixture-secret-never-returned";
        s.claim("id1", "model.save").unwrap();
        s.save(config("https://models.example/v1", Some(secret)))
            .unwrap();
        s.finish("id1", true).unwrap();
        let before_restart = s.metadata().unwrap();
        drop(s);
        let s = ModelStore::open_with_vault(&p.join("native.sqlite"), v.clone()).unwrap();
        assert_eq!(s.metadata().unwrap(), before_restart);
        assert!(s.claim("id1", "model.save").is_err());
        assert!(!s.metadata().unwrap().to_string().contains(secret));
        assert!(
            !std::fs::read(p.join("native.sqlite"))
                .unwrap()
                .windows(secret.len())
                .any(|b| b == secret.as_bytes())
        );
        assert_eq!(v.0.lock().unwrap().len(), 1);
        s.delete().unwrap();
        assert_eq!(s.metadata().unwrap(), Value::Null);
        assert!(v.0.lock().unwrap().is_empty());
        drop(s);
        std::fs::remove_dir_all(p).unwrap();
    }
    #[test]
    fn endpoint_origin_change_requires_new_key_and_plaintext_remote_is_denied() {
        let (p, s, _) = store();
        s.save(config("https://a.example/v1", Some("test-key")))
            .unwrap();
        assert!(s.save(config("https://b.example/v1", None)).is_err());
        assert!(s.save(config("https://a.example/v1", None)).is_ok());
        for u in [
            "http://remote.example/v1",
            "file:///etc/passwd",
            "https://user:pass@a.example/v1",
            "https://a.example/v1?key=test",
        ] {
            assert!(validate_endpoint(u).is_err());
        }
        drop(s);
        std::fs::remove_dir_all(p).unwrap();
    }
    #[test]
    fn schema_two_upgrade_preserves_configuration_secrets_and_nonreplay_receipts() {
        let (p, s, v) = store();
        s.save(config(
            "https://models.example/v1",
            Some("migration-private-key"),
        ))
        .unwrap();
        s.claim("previous-started-operation", "model.save").unwrap();
        drop(s);
        let db = Connection::open(p.join("native.sqlite")).unwrap();
        // Version 2 predates Responses. Preserve the old selection as inactive.
        db.execute_batch("UPDATE active_model SET protocol='openai-chat-completions'; DROP TABLE key_protocol; DROP TABLE model_generation; PRAGMA user_version=2;")
            .unwrap();
        drop(db);
        let s = ModelStore::open_with_vault(&p.join("native.sqlite"), v.clone()).unwrap();
        assert_eq!(s.metadata().unwrap()["model"], "test-model");
        assert_eq!(s.metadata().unwrap()["ready"], false);
        assert!(s.claim("previous-started-operation", "model.save").is_err());
        assert_eq!(v.0.lock().unwrap().len(), 1);
        let fingerprint = s.fingerprint().unwrap().unwrap();
        drop(s);
        let s = ModelStore::open_with_vault(&p.join("native.sqlite"), v).unwrap();
        assert_eq!(
            s.fingerprint().unwrap().as_deref(),
            Some(fingerprint.as_str())
        );
        assert_eq!(
            s.db.lock()
                .unwrap()
                .pragma_query_value(None, "user_version", |r| r.get::<_, u32>(0))
                .unwrap(),
            6
        );
        drop(s);
        let db = Connection::open(p.join("native.sqlite")).unwrap();
        db.execute_batch("PRAGMA user_version=7").unwrap();
        drop(db);
        assert!(
            ModelStore::open_with_vault(&p.join("native.sqlite"), Arc::new(MemoryVault::default()))
                .is_err()
        );
        std::fs::remove_dir_all(p).unwrap();
    }
    #[test]
    fn native_migration_failure_rolls_back_schema_version_and_existing_metadata() {
        for malformed in ["model_generation", "active_model"] {
            let p = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../.local/phase4-test")
                .join(format!("native-migration-{}", uuid::Uuid::new_v4()));
            vesivo_core::platform::create_private_dir_all(&p).unwrap();
            let path = p.join("native.sqlite");
            let db = Connection::open(&path).unwrap();
            // A malformed old table forces failure after the new tables are created.
            // Schema version and all those creations must be rolled back together.
            db.execute_batch("CREATE TABLE model_config(id INTEGER PRIMARY KEY CHECK(id=1), endpoint TEXT NOT NULL, model TEXT NOT NULL, key_account TEXT NOT NULL); INSERT INTO model_config VALUES(1,'https://models.example/v1','previous-model','previous-key-account'); CREATE TABLE native_receipts(request_id TEXT PRIMARY KEY, method TEXT NOT NULL, status TEXT NOT NULL); INSERT INTO native_receipts VALUES('previous-request','model.save','started'); PRAGMA user_version=2;").unwrap();
            db.execute_batch(&format!(
                "CREATE TABLE {malformed}(id INTEGER PRIMARY KEY, invalid_column TEXT NOT NULL);"
            ))
            .unwrap();
            drop(db);
            let vault = Arc::new(MemoryVault::default());
            vault
                .set("previous-key-account", b"synthetic-memory-only-key")
                .unwrap();
            assert!(ModelStore::open_with_vault(&path, vault.clone()).is_err());
            let db = Connection::open(&path).unwrap();
            assert_eq!(
                db.pragma_query_value(None, "user_version", |r| r.get::<_, u32>(0))
                    .unwrap(),
                2
            );
            assert_eq!(
                db.query_row(
                    "SELECT model,key_account FROM model_config WHERE id=1",
                    [],
                    |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                )
                .unwrap(),
                ("previous-model".into(), "previous-key-account".into())
            );
            assert_eq!(
                db.query_row(
                    "SELECT status FROM native_receipts WHERE request_id='previous-request'",
                    [],
                    |r| r.get::<_, String>(0)
                )
                .unwrap(),
                "started"
            );
            for table in [
                "active_model",
                "codex_config",
                "model_credentials",
                "pending_credentials",
            ] {
                assert_eq!(
                    db.query_row(
                        "SELECT count(*) FROM sqlite_master WHERE type='table' AND name=?",
                        [table],
                        |r| r.get::<_, u32>(0)
                    )
                    .unwrap(),
                    if table == malformed { 1 } else { 0 },
                    "partially migrated {table}"
                );
            }
            assert_eq!(
                vault.get("previous-key-account").unwrap(),
                b"synthetic-memory-only-key"
            );
            // Repair only this synthetic old schema, then verify a repeated open is stable.
            db.execute_batch(&format!("DROP TABLE {malformed}"))
                .unwrap();
            drop(db);
            let store = ModelStore::open_with_vault(&path, vault.clone()).unwrap();
            let fingerprint = store.fingerprint().unwrap();
            assert!(store.claim("previous-request", "model.save").is_err());
            drop(store);
            let store = ModelStore::open_with_vault(&path, vault).unwrap();
            assert_eq!(store.fingerprint().unwrap(), fingerprint);
            drop(store);
            std::fs::remove_dir_all(p).unwrap();
        }
    }
    #[test]
    fn unsupported_future_native_schema_preserves_bytes_and_permissions() {
        let p = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../.local/phase4-test")
            .join(format!("native-future-{}", uuid::Uuid::new_v4()));
        vesivo_core::platform::create_private_dir_all(&p).unwrap();
        let path = p.join("native.sqlite");
        let db = Connection::open(&path).unwrap();
        db.execute_batch("CREATE TABLE future_metadata(value TEXT); INSERT INTO future_metadata VALUES('retained'); PRAGMA user_version=7;").unwrap();
        drop(db);
        #[cfg(unix)]
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o640)).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert!(ModelStore::open_with_vault(&path, Arc::new(MemoryVault::default())).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        #[cfg(unix)]
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o640
        );
        std::fs::remove_dir_all(p).unwrap();
    }
    #[test]
    fn pending_registration_is_durable_outside_sqlite_and_late_attempt_is_rejected() {
        let (p, s, v) = store();
        let attempt = uuid::Uuid::new_v4().to_string();
        let make = |op: &str, value: Option<&str>| CredentialRequest {
            event: "credential".into(),
            request_id: uuid::Uuid::new_v4().to_string(),
            operation: op.into(),
            attempt_id: attempt.clone(),
            value: value.map(str::to_owned),
        };
        assert!(
            s.credential(make("set", Some("private-registration-secret")), || false)
                .is_err()
        );
        assert!(v.0.lock().unwrap().is_empty());
        s.credential(make("set", Some("private-registration-secret")), || true)
            .unwrap();
        drop(s);
        let s = ModelStore::open_with_vault(&p.join("native.sqlite"), v.clone()).unwrap();
        assert_eq!(
            s.credential(make("get", None), || true).unwrap().as_deref(),
            Some("private-registration-secret")
        );
        assert!(
            !std::fs::read(p.join("native.sqlite"))
                .unwrap()
                .windows(27)
                .any(|b| b == b"private-registration-secret")
        );
        s.claim("erase-id", "data.eraseAll").unwrap();
        s.delete_all_local_secrets().unwrap();
        assert!(v.0.lock().unwrap().is_empty());
        assert!(s.claim("erase-id", "data.eraseAll").is_err());
        assert_eq!(s.credential(make("get", None), || true).unwrap(), None);
        drop(s);
        std::fs::remove_dir_all(p).unwrap();
    }
    async fn fixture(status: &str, body: &str, extra: &str) -> (NativeResult<Value>, String) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}/v1", listener.local_addr().unwrap());
        let status = status.to_owned();
        let body = body.to_owned();
        let extra = extra.to_owned();
        let thread = std::thread::spawn(move || {
            let (mut c, _) = listener.accept().unwrap();
            c.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
            let mut data = Vec::new();
            let mut b = [0; 8192];
            loop {
                let n = c.read(&mut b).unwrap();
                data.extend_from_slice(&b[..n]);
                if let Some(i) = data.windows(4).position(|x| x == b"\r\n\r\n") {
                    let headers = String::from_utf8_lossy(&data[..i]);
                    let length = headers
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .and_then(|s| s.trim().parse::<usize>().ok())
                        })
                        .unwrap_or(0);
                    if data.len() >= i + 4 + length {
                        break;
                    }
                }
            }
            write!(c,"HTTP/1.1 {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{}Connection: close\r\n\r\n{}",status,body.len(),extra,body).unwrap();
            String::from_utf8(data).unwrap()
        });
        let (dir, store, _) = store();
        store.save(config(&endpoint, Some("fixture-key"))).unwrap();
        let r = Arc::new(store).test().await;
        std::fs::remove_dir_all(dir).unwrap();
        (r, thread.join().unwrap())
    }
    #[tokio::test]
    async fn actual_http_fixed_minimum_protocol_no_chat_and_no_redirect_follow() {
        let (r, request) = fixture(
            "200 OK",
            r#"{"status":"completed","output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":"OK"}]}]}"#,
            "",
        )
        .await;
        assert!(r.is_ok());
        assert!(request.starts_with("POST /v1/responses "));
        let body: Value = serde_json::from_str(request.split_once("\r\n\r\n").unwrap().1).unwrap();
        assert_eq!(
            body,
            json!({"model":"test-model","input":[{"role":"user","content":"Reply OK."}],"stream":true,"store":false})
        );
        let (r, _) = fixture("302 Found", "{}", "Location: http://127.0.0.1:1/steal\r\n").await;
        assert_eq!(r.unwrap_err().kind, "unsupported");
        let (r, _) = fixture("401 Unauthorized", "{}", "").await;
        assert_eq!(r.unwrap_err().kind, "auth");
    }
}
