//! Native-only, read-only access-token adapter. The SDK never receives the host
//! home, auth file, refresh token, ID token, configuration or instruction roots.
use crate::protocol::{NativeError, NativeResult};
use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
#[cfg(unix)]
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use zeroize::Zeroizing;

const MAX_AUTH: usize = 65536;
pub(crate) fn unavailable() -> NativeError {
    NativeError::new(
        "auth",
        "本机 Codex 鉴权不可用或已改变，请在原应用核对后重新检查。",
    )
}
pub(crate) fn marker() -> Value {
    json!({"kind":"local-codex-auth","readOnly":true})
}
#[derive(Default)]
struct Secret(Zeroizing<String>);
impl<'de> Deserialize<'de> for Secret {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        String::deserialize(d).map(|v| Self(Zeroizing::new(v)))
    }
}
#[derive(Deserialize)]
struct Record {
    auth_mode: Option<String>,
    #[serde(rename = "OPENAI_API_KEY")]
    api_key: Option<serde::de::IgnoredAny>,
    tokens: Option<TokenRecord>,
    agent_identity: Option<serde::de::IgnoredAny>,
    personal_access_token: Option<serde::de::IgnoredAny>,
    bedrock_api_key: Option<serde::de::IgnoredAny>,
    bedrock_access_keys: Option<serde::de::IgnoredAny>,
}
#[derive(Deserialize)]
struct TokenRecord {
    access_token: Secret,
    account_id: Secret,
    // Other fields, including refresh_token and id_token, are skipped by serde.
}
#[derive(Deserialize)]
struct Claims {
    exp: u64,
    #[serde(rename = "https://api.openai.com/auth")]
    auth: AuthClaims,
}
#[derive(Deserialize)]
struct AuthClaims {
    chatgpt_user_id: Option<Secret>,
    user_id: Option<Secret>,
    chatgpt_account_id: Secret,
}
pub(crate) struct AccessTokens {
    access: Secret,
    person: Secret,
    account: Secret,
    expires: u64,
}
fn identifier(s: &str) -> bool {
    !s.is_empty() && s.len() <= 256 && s.trim() == s && !s.chars().any(char::is_control)
}
fn decode_url(s: &str) -> NativeResult<Zeroizing<Vec<u8>>> {
    if s.is_empty() || s.len() > 44000 || s.len() % 4 == 1 {
        return Err(unavailable());
    }
    let mut out = Zeroizing::new(Vec::with_capacity(s.len() * 3 / 4));
    let (mut bits, mut count) = (0u32, 0u32);
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'-' => 62,
            b'_' => 63,
            _ => return Err(unavailable()),
        };
        bits = (bits << 6) | v as u32;
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
            bits &= (1 << count) - 1;
        }
    }
    if bits != 0 {
        return Err(unavailable());
    }
    Ok(out)
}
impl AccessTokens {
    fn parse(bytes: &[u8]) -> NativeResult<Self> {
        let record: Record = serde_json::from_slice(bytes).map_err(|_| unavailable())?;
        if record.auth_mode.as_deref().is_some_and(|m| m != "chatgpt")
            || record.api_key.is_some()
            || record.agent_identity.is_some()
            || record.personal_access_token.is_some()
            || record.bedrock_api_key.is_some()
            || record.bedrock_access_keys.is_some()
        {
            return Err(unavailable());
        }
        let token = record.tokens.ok_or_else(unavailable)?;
        if token.access_token.0.len() > 32768 {
            return Err(unavailable());
        }
        let parts: Vec<_> = token.access_token.0.split('.').collect();
        if parts.len() != 3 || parts.iter().any(|p| p.is_empty()) {
            return Err(unavailable());
        }
        let payload = decode_url(parts[1])?;
        let claims: Claims = serde_json::from_slice(&payload).map_err(|_| unavailable())?;
        // Fixed ad9 token_data.rs: primary claim wins; only None falls back.
        let person = claims
            .auth
            .chatgpt_user_id
            .or(claims.auth.user_id)
            .ok_or_else(unavailable)?;
        if !identifier(&person.0)
            || !identifier(&token.account_id.0)
            || claims.auth.chatgpt_account_id.0.as_str() != token.account_id.0.as_str()
        {
            return Err(unavailable());
        }
        let tokens = Self {
            access: token.access_token,
            person,
            account: token.account_id,
            expires: claims.exp,
        };
        tokens.current()?;
        Ok(tokens)
    }
    fn current(&self) -> NativeResult<()> {
        self.valid_for(Duration::ZERO)
    }
    fn valid_for(&self, remaining: Duration) -> NativeResult<()> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| unavailable())?
            .as_secs();
        let needed = remaining
            .as_secs()
            .saturating_add(u64::from(remaining.subsec_nanos() > 0));
        if self.expires <= now.saturating_add(needed) {
            Err(unavailable())
        } else {
            Ok(())
        }
    }
    fn same_owner(&self, other: &Self) -> bool {
        self.person.0.as_str() == other.person.0.as_str()
            && self.account.0.as_str() == other.account.0.as_str()
    }
    fn payload(&self, login: bool) -> Value {
        let mut v = json!({"accessToken":self.access.0.as_str(),"chatgptAccountId":self.account.0.as_str(),"chatgptPlanType":null});
        if login {
            v["type"] = json!("chatgptAuthTokens");
        }
        v
    }
}
pub(crate) trait TokenSource: Send + Sync {
    fn load(&self) -> NativeResult<AccessTokens>;
}
pub(crate) struct LocalSource;
impl TokenSource for LocalSource {
    fn load(&self) -> NativeResult<AccessTokens> {
        let path = local_auth_path()?;
        AccessTokens::parse(&read_auth(&path)?)
    }
}
fn local_auth_path() -> NativeResult<PathBuf> {
    // OS account directory, never HOME/CODEX_HOME supplied by the renderer or SDK.
    #[cfg(unix)]
    {
        let mut pwd: libc::passwd = unsafe { std::mem::zeroed() };
        let mut result = std::ptr::null_mut();
        let mut buf = Zeroizing::new(vec![0u8; 16384]);
        if unsafe {
            libc::getpwuid_r(
                libc::geteuid(),
                &mut pwd,
                buf.as_mut_ptr().cast(),
                buf.len(),
                &mut result,
            )
        } != 0
            || result.is_null()
            || pwd.pw_dir.is_null()
        {
            return Err(unavailable());
        }
        use std::os::unix::ffi::OsStrExt;
        let home = unsafe { std::ffi::CStr::from_ptr(pwd.pw_dir) }.to_bytes();
        let path = PathBuf::from(std::ffi::OsStr::from_bytes(home));
        if !path.is_absolute() {
            return Err(unavailable());
        }
        Ok(path.join(".codex/auth.json"))
    }
    #[cfg(not(unix))]
    Err(unavailable())
}
#[cfg(unix)]
fn stamp(m: &fs::Metadata) -> (u64, u64, u64, u32, u32, u64, i64, i64, i64, i64) {
    (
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
fn read_auth(path: &Path) -> NativeResult<Zeroizing<Vec<u8>>> {
    let parent = path.parent().ok_or_else(unavailable)?;
    let parent_meta = fs::symlink_metadata(parent).map_err(|_| unavailable())?;
    let before = fs::symlink_metadata(path).map_err(|_| unavailable())?;
    if fs::canonicalize(path).map_err(|_| unavailable())? != path
        || !parent_meta.is_dir()
        || parent_meta.file_type().is_symlink()
        || !before.is_file()
        || before.file_type().is_symlink()
        || before.len() > MAX_AUTH as u64
    {
        return Err(unavailable());
    }
    #[cfg(unix)]
    if parent_meta.uid() != unsafe { libc::geteuid() }
        || parent_meta.mode() & 0o022 != 0
        || before.uid() != unsafe { libc::geteuid() }
        || before.mode() & 0o777 != 0o600
        || before.nlink() != 1
    {
        return Err(unavailable());
    }
    let mut opts = fs::OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    opts.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    let mut file = opts.open(path).map_err(|_| unavailable())?;
    let opened = file.metadata().map_err(|_| unavailable())?;
    #[cfg(unix)]
    if stamp(&before) != stamp(&opened) {
        return Err(unavailable());
    }
    let mut bytes = Zeroizing::new(Vec::new());
    Read::by_ref(&mut file)
        .take(MAX_AUTH as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| unavailable())?;
    let after = file.metadata().map_err(|_| unavailable())?;
    let path_after = fs::symlink_metadata(path).map_err(|_| unavailable())?;
    if bytes.len() > MAX_AUTH
        || bytes.len() as u64 != opened.len()
        || fs::canonicalize(path).map_err(|_| unavailable())? != path
    {
        return Err(unavailable());
    }
    #[cfg(unix)]
    if stamp(&opened) != stamp(&after) || stamp(&opened) != stamp(&path_after) {
        return Err(unavailable());
    }
    Ok(bytes)
}
pub(crate) struct Session {
    source: Arc<dyn TokenSource>,
    tokens: AccessTokens,
    refresh_attempted: bool,
}
impl Session {
    pub(crate) fn open(source: Arc<dyn TokenSource>) -> NativeResult<Self> {
        let tokens = source.load()?;
        Ok(Self {
            source,
            tokens,
            refresh_attempted: false,
        })
    }
    pub(crate) fn login_payload(&self) -> NativeResult<Value> {
        self.tokens.current()?;
        Ok(self.tokens.payload(true))
    }
    pub(crate) fn valid_for(&self, remaining: Duration) -> NativeResult<()> {
        self.tokens.valid_for(remaining)
    }
    pub(crate) fn recheck(&self) -> NativeResult<()> {
        self.tokens.current()?;
        if !self.tokens.same_owner(&self.source.load()?) {
            return Err(unavailable());
        }
        Ok(())
    }
    pub(crate) fn bind_account(&self, account: &Value) -> NativeResult<String> {
        self.tokens.current()?;
        #[cfg(test)] crate::codex::readonly_inspection_trace::binding(
            account["account"]["type"]=="chatgpt",account["userId"].as_str().is_some(),
            account["userId"].as_str()==Some(self.tokens.person.0.as_str()),
            account["workspaceRouting"]["chatgptAccountId"].as_str().is_some(),
            account["workspaceRouting"]["chatgptAccountId"].as_str()==Some(self.tokens.account.0.as_str()));
        if account["account"]["type"] != "chatgpt"
            || account["userId"].as_str() != Some(self.tokens.person.0.as_str())
            || account["workspaceRouting"]["chatgptAccountId"].as_str()
                != Some(self.tokens.account.0.as_str())
        {
            #[cfg(test)] crate::codex::readonly_inspection_trace::reject(crate::codex::readonly_inspection_trace::AuthRejection::AccountIdentityBinding);
            return Err(unavailable());
        }
        // Claims are parsed, not locally verified JWTs; the successful SDK
        // account/model calls are still required before any inspection proof.
        Ok(format!(
            "{:x}",
            Sha256::digest(
                serde_json::to_vec(&(
                    self.tokens.person.0.as_str(),
                    self.tokens.account.0.as_str()
                ))
                .map_err(|_| unavailable())?
            )
        ))
    }
    pub(crate) fn refresh(&mut self, params: Value, remaining: Duration) -> NativeResult<Value> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct Refresh {
            reason: String,
            previous_account_id: String,
        }
        let request: Refresh = serde_json::from_value(params).map_err(|_| unavailable())?;
        if self.refresh_attempted
            || request.reason != "unauthorized"
            || request.previous_account_id != self.tokens.account.0.as_str()
        {
            return Err(unavailable());
        }
        self.refresh_attempted = true;
        let new = self.source.load()?;
        new.valid_for(remaining)?;
        if !self.tokens.same_owner(&new) || self.tokens.access.0.as_str() == new.access.0.as_str() {
            return Err(unavailable());
        }
        self.tokens = new;
        Ok(self.tokens.payload(false))
    }
}

#[cfg(test)]
pub(crate) mod fixtures {
    use super::*;
    pub(super) fn encode(bytes: &[u8]) -> String {
        const ABC: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
        let (mut bits, mut count) = (0u32, 0u32);
        let mut out = String::new();
        for b in bytes {
            bits = (bits << 8) | *b as u32;
            count += 8;
            while count >= 6 {
                count -= 6;
                out.push(ABC[((bits >> count) & 63) as usize] as char);
                bits &= (1 << count) - 1;
            }
        }
        if count > 0 {
            out.push(ABC[(bits << (6 - count)) as usize] as char);
        }
        out
    }
    pub(crate) fn bytes(person: &str, account: &str, nonce: &str, expired: bool) -> Vec<u8> {
        let payload = json!({"exp":if expired {1} else {4102444800u64},"https://api.openai.com/auth":{"chatgpt_user_id":person,"chatgpt_account_id":account}});
        serde_json::to_vec(&json!({"auth_mode":"chatgpt","tokens":{"access_token":format!("e30.{}.{}",encode(&serde_json::to_vec(&payload).unwrap()),nonce),"account_id":account,"refresh_token":"synthetic-refresh-must-never-leave-source","id_token":"synthetic-id-token-must-never-leave-source"}})).unwrap()
    }
    pub(crate) struct Source {
        pub bytes: std::sync::Mutex<Vec<u8>>,
        pub reads: std::sync::atomic::AtomicUsize,
        pub next: std::sync::Mutex<Option<Vec<u8>>>,
    }
    impl TokenSource for Source {
        fn load(&self) -> NativeResult<AccessTokens> {
            self.reads.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let mut bytes = self.bytes.lock().unwrap();
            let tokens = AccessTokens::parse(&bytes)?;
            if let Some(next) = self.next.lock().unwrap().take() {
                *bytes = next;
            }
            Ok(tokens)
        }
    }
    pub(crate) fn source() -> Arc<Source> {
        Arc::new(Source {
            bytes: std::sync::Mutex::new(bytes("fixture-user", "workspace_fixture", "sig", false)),
            reads: std::sync::atomic::AtomicUsize::new(0),
            next: std::sync::Mutex::new(None),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    struct Root(PathBuf);
    impl Drop for Root {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }
    #[test]
    fn local_access_file_is_bounded_read_only_and_binds_future_person_workspace() {
        let mut root = Root(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../.local/codex-auth-unit")
                .join(uuid::Uuid::new_v4().to_string()),
        );
        fs::create_dir_all(&root.0).unwrap();
        root.0 = fs::canonicalize(&root.0).unwrap();
        fs::set_permissions(&root.0, fs::Permissions::from_mode(0o700)).unwrap();
        let path = root.0.join("auth.json");
        let bytes = fixtures::bytes("fixture-user", "workspace_fixture", "sig", false);
        fs::write(&path, &bytes).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        let stamp_before = stamp(&fs::metadata(&path).unwrap());
        let loaded = read_auth(&path).unwrap();
        let tokens = AccessTokens::parse(&loaded).unwrap();
        assert_eq!(tokens.person.0.as_str(), "fixture-user");
        assert_eq!(stamp_before, stamp(&fs::metadata(&path).unwrap()));
        assert_eq!(fs::read(&path).unwrap(), bytes);
        let aliases = |primary: Value, fallback: Value| {
            let mut record: Value = serde_json::from_slice(&bytes).unwrap();
            let access = record["tokens"]["access_token"].as_str().unwrap();
            let mut claims: Value =
                serde_json::from_slice(&decode_url(access.split('.').nth(1).unwrap()).unwrap())
                    .unwrap();
            claims["https://api.openai.com/auth"]["chatgpt_user_id"] = primary;
            claims["https://api.openai.com/auth"]["user_id"] = fallback;
            record["tokens"]["access_token"] = json!(format!(
                "e30.{}.sig",
                fixtures::encode(&serde_json::to_vec(&claims).unwrap())
            ));
            serde_json::to_vec(&record).unwrap()
        };
        let different_aliases = aliases(json!("fixture-user"), json!("different-fallback"));
        let selected = AccessTokens::parse(&different_aliases).unwrap();
        assert_eq!(selected.person.0.as_str(), "fixture-user");
        assert!(tokens.same_owner(&selected));
        let source = fixtures::source();
        *source.bytes.lock().unwrap() = different_aliases;
        let session = Session::open(source.clone()).unwrap();
        *source.bytes.lock().unwrap() = aliases(json!("changed-primary"), json!("fixture-user"));
        assert!(session.recheck().is_err()); // same workspace cannot inherit another person
        assert_eq!(
            AccessTokens::parse(&aliases(Value::Null, json!("fixture-user")))
                .unwrap()
                .person
                .0
                .as_str(),
            "fixture-user"
        );
        assert!(AccessTokens::parse(&aliases(json!(""), json!("fixture-user"))).is_err());
        assert!(AccessTokens::parse(&aliases(json!(false), json!("fixture-user"))).is_err());
        for broken in [
            fixtures::bytes("", "workspace_fixture", "sig", false),
            fixtures::bytes("fixture-user", "workspace_fixture", "sig", true),
            b"{\"tokens\":null,\"tokens\":null}".to_vec(),
        ] {
            assert!(AccessTokens::parse(&broken).is_err());
        }
        let mut wrong: Value = serde_json::from_slice(&bytes).unwrap();
        wrong["tokens"]["account_id"] = json!("another-workspace");
        assert!(AccessTokens::parse(&serde_json::to_vec(&wrong).unwrap()).is_err());
        for mode in [0o644, 0o660] {
            fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
            assert!(read_auth(&path).is_err());
        }
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        let link = root.0.join("alias");
        std::os::unix::fs::symlink(&path, &link).unwrap();
        assert!(read_auth(&link).is_err());
        let parent_alias = root.0.join("parent-alias");
        std::os::unix::fs::symlink(&root.0, &parent_alias).unwrap();
        assert!(read_auth(&parent_alias.join("auth.json")).is_err());
        let hard = root.0.join("hard");
        fs::hard_link(&path, &hard).unwrap();
        assert!(read_auth(&path).is_err());
        fs::remove_file(hard).unwrap();
        fs::write(&path, vec![b' '; MAX_AUTH + 1]).unwrap();
        assert!(read_auth(&path).is_err());
    }
    #[test]
    fn external_refresh_is_one_same_source_new_access_only_and_never_rotates_host_tokens() {
        let source = fixtures::source();
        let mut session = Session::open(source.clone()).unwrap();
        let payload = session.login_payload().unwrap();
        let wire = serde_json::to_string(&payload).unwrap();
        assert_eq!(payload.as_object().unwrap().len(), 4);
        assert!(!wire.contains("synthetic-refresh") && !wire.contains("synthetic-id-token"));
        let request = json!({"reason":"unauthorized","previousAccountId":"workspace_fixture"});
        assert!(session.refresh(request.clone(), Duration::ZERO).is_err());
        assert_eq!(source.reads.load(std::sync::atomic::Ordering::SeqCst), 2);
        *source.bytes.lock().unwrap() =
            fixtures::bytes("fixture-user", "workspace_fixture", "new-signature", false);
        assert!(session.refresh(request.clone(), Duration::ZERO).is_err()); // first attempt was consumed
        let mut session = Session::open(source.clone()).unwrap();
        *source.bytes.lock().unwrap() = fixtures::bytes(
            "fixture-user",
            "workspace_fixture",
            "newer-signature",
            false,
        );
        let response = session.refresh(request.clone(), Duration::ZERO).unwrap();
        assert_eq!(response.as_object().unwrap().len(), 3);
        assert!(response.get("refreshToken").is_none());
        assert!(session.refresh(request, Duration::ZERO).is_err());
        for params in [
            json!({"reason":"unauthorized"}),
            json!({"reason":"unauthorized","previousAccountId":"other"}),
            json!({"reason":"forced","previousAccountId":"workspace_fixture"}),
            json!({"reason":"unauthorized","previousAccountId":"workspace_fixture","extra":true}),
        ] {
            let mut session = Session::open(source.clone()).unwrap();
            let n = source.reads.load(std::sync::atomic::Ordering::SeqCst);
            assert!(session.refresh(params, Duration::ZERO).is_err());
            assert_eq!(n, source.reads.load(std::sync::atomic::Ordering::SeqCst));
        }
        *source.bytes.lock().unwrap() =
            fixtures::bytes("other-user", "workspace_fixture", "other-person", false);
        assert!(session.recheck().is_err());
        assert!(session.bind_account(&json!({"account":{"type":"chatgpt"},"userId":"other-user","workspaceRouting":{"chatgptAccountId":"workspace_fixture"}})).is_err());
    }
}
