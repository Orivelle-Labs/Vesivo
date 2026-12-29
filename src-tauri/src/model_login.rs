//! First-party, interactive public-client sign-in. No host profile, CLI identity
//! or token enters the renderer. A completed attempt is a draft until saved.
mod page;

use self::page::Page;
use crate::{
    model::ModelStore,
    protocol::{ModelSave, NativeError, NativeResult, PlanSave},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use ring::signature;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::timeout,
};
use url::Url;
use uuid::Uuid;
use zeroize::{Zeroize, Zeroizing};

pub(crate) const RESOURCE: &str = "https://api.openai.com/v1";
const ISSUER: &str = "https://auth.openai.com";
const AUTHORIZE: &str = "https://auth.openai.com/api/accounts/authorize";
const TOKEN: &str = "https://auth.openai.com/api/accounts/oauth/token";
const JWKS: &str = "https://auth.openai.com/.well-known/jwks.json";
const FIRST: &str = "dynamic_agent_client";
const SCOPE: &str = "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";
const TTL: u64 = 600;
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn auth() -> NativeError {
    NativeError::new("auth", "登录信息无效或已过期，请重新登录。")
}
fn denied() -> NativeError {
    NativeError::new("permission", "未获准使用 ChatGPT 套餐，请检查账号授权。")
}
fn network() -> NativeError {
    NativeError::new("network", "无法连接授权服务，请重试。")
}
fn expired() -> NativeError {
    NativeError::new("conflict", "登录或模型列表已过期，请刷新。")
}
fn invalid() -> NativeError {
    NativeError::new("validation", "请检查模型设置。")
}
fn uuid() -> String {
    Uuid::new_v4().to_string()
}
fn random() -> String {
    format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple())
}

pub(crate) fn http() -> NativeResult<reqwest::Client> {
    reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(16))
        .connect_timeout(Duration::from_secs(6))
        .build()
        .map_err(|_| network())
}
pub(crate) async fn bounded(
    mut reply: reqwest::Response,
    limit: usize,
) -> NativeResult<Zeroizing<Vec<u8>>> {
    let mut bytes = Zeroizing::new(Vec::new());
    while let Some(chunk) = reply.chunk().await.map_err(|_| network())? {
        if bytes.len() + chunk.len() > limit {
            return Err(NativeError::new("protocol", "服务响应过大。"));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

#[derive(Serialize, Deserialize)]
struct Grant {
    client_id: String,
    subject: String,
    access_token: String,
    refresh_token: String,
    expires: u64,
    scope: String,
}
impl Drop for Grant {
    fn drop(&mut self) {
        self.access_token.zeroize();
        self.refresh_token.zeroize();
    }
}
impl Grant {
    fn bytes(&self) -> NativeResult<Zeroizing<Vec<u8>>> {
        serde_json::to_vec(self)
            .map(Zeroizing::new)
            .map_err(|_| auth())
    }
    fn verify(&self) -> NativeResult<()> {
        if !self
            .scope
            .split_ascii_whitespace()
            .any(|s| s == "chatgpt.tokens.use.direct")
        {
            return Err(denied());
        }
        if !client_id(&self.client_id)
            || self.subject.is_empty()
            || self.access_token.is_empty()
            || self.refresh_token.is_empty()
            || self.expires <= now()
        {
            return Err(auth());
        }
        Ok(())
    }
}
#[derive(Deserialize)]
struct Exchange {
    access_token: String,
    refresh_token: Option<String>,
    id_token: Option<String>,
    scope: Option<String>,
    expires_in: u64,
}
async fn exchange(fields: &[(&str, &str)]) -> NativeResult<Exchange> {
    let reply = http()?
        .post(TOKEN)
        .form(fields)
        .send()
        .await
        .map_err(|_| network())?;
    if !reply.status().is_success() {
        return Err(if reply.status().is_client_error() {
            auth()
        } else {
            network()
        });
    }
    serde_json::from_slice(&bounded(reply, 65536).await?).map_err(|_| auth())
}
fn client_id(id: &str) -> bool {
    id != FIRST
        && !id.is_empty()
        && id.len() <= 256
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}
fn decode_json(part: &str) -> NativeResult<Value> {
    serde_json::from_slice(&B64.decode(part).map_err(|_| auth())?).map_err(|_| auth())
}
fn verify_identity(encoded: &str, keys: &Value, client: &str, nonce: &str) -> NativeResult<String> {
    let (signed, sig) = encoded.rsplit_once('.').ok_or_else(auth)?;
    let (header, claims) = signed.split_once('.').ok_or_else(auth)?;
    let header = decode_json(header)?;
    let kid = header["kid"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(auth)?;
    if header["alg"] != "RS256" || header.get("crit").is_some() {
        return Err(auth());
    }
    let key = keys["keys"]
        .as_array()
        .ok_or_else(auth)?
        .iter()
        .find(|k| {
            k["kid"] == kid
                && k["kty"] == "RSA"
                && (k["use"].is_null() || k["use"] == "sig")
                && (k["alg"].is_null() || k["alg"] == "RS256")
        })
        .ok_or_else(auth)?;
    let decode = |v: &Value| B64.decode(v.as_str().ok_or_else(auth)?).map_err(|_| auth());
    signature::RsaPublicKeyComponents {
        n: decode(&key["n"])?,
        e: decode(&key["e"])?,
    }
    .verify(
        &signature::RSA_PKCS1_2048_8192_SHA256,
        signed.as_bytes(),
        &B64.decode(sig).map_err(|_| auth())?,
    )
    .map_err(|_| auth())?;
    let c = decode_json(claims)?;
    let aud = &c["aud"];
    let valid_aud = aud == client
        || aud
            .as_array()
            .is_some_and(|a| a.contains(&json!(client)) && (a.len() == 1 || c["azp"] == client));
    if c["iss"] != ISSUER
        || !valid_aud
        || c["nonce"] != nonce
        || c["exp"].as_u64().unwrap_or_default() <= now()
        || c["nbf"].as_u64().is_some_and(|n| n > now() + 30)
        || c["iat"].as_u64().is_some_and(|n| n > now() + 30)
        || c.get("azp").is_some_and(|a| a != client)
    {
        return Err(auth());
    }
    c["sub"]
        .as_str()
        .filter(|v| !v.is_empty() && v.len() <= 512)
        .map(str::to_owned)
        .ok_or_else(auth)
}
struct Challenge {
    state: String,
    nonce: String,
    verifier: Zeroizing<String>,
    redirect: String,
    existing: Option<(String, String)>,
}
impl Challenge {
    fn new(port: u16, existing: Option<(String, String)>) -> Self {
        Self {
            state: random(),
            nonce: random(),
            verifier: Zeroizing::new(random()),
            redirect: format!("http://127.0.0.1:{port}/auth/callback"),
            existing,
        }
    }
    fn url(&self, host: &str) -> NativeResult<Url> {
        let mut url = Url::parse(AUTHORIZE).map_err(|_| auth())?;
        let challenge = B64.encode(Sha256::digest(self.verifier.as_bytes()));
        let id = self.existing.as_ref().map_or(FIRST, |v| v.0.as_str());
        url.query_pairs_mut().extend_pairs([
            ("client_id", id),
            ("response_type", "code"),
            ("ext_agent_host_id", host),
            ("redirect_uri", &self.redirect),
            ("scope", SCOPE),
            ("resource", RESOURCE),
            ("state", &self.state),
            ("nonce", &self.nonce),
            ("code_challenge_method", "S256"),
            ("code_challenge", &challenge),
        ]);
        if self.existing.is_none() {
            url.query_pairs_mut()
                .append_pair("agent_name_hint", "Vesivo");
        }
        Ok(url)
    }
    // Ignore unrelated local requests, including browser probes. A denial
    // belongs to this attempt only after the state has matched exactly once.
    fn parse(&self, request: &str) -> Option<NativeResult<(String, Zeroizing<String>)>> {
        let mut lines = request.split("\r\n");
        let target = lines
            .next()?
            .strip_prefix("GET ")?
            .strip_suffix(" HTTP/1.1")?;
        let query = target.strip_prefix("/auth/callback?")?;
        let hosts: Vec<_> = lines
            .filter_map(|l| l.split_once(':'))
            .filter(|(k, _)| k.eq_ignore_ascii_case("host"))
            .map(|(_, v)| v.trim())
            .collect();
        if hosts != [self.redirect.strip_prefix("http://")?.split('/').next()?]
            || query.contains('#')
        {
            return None;
        }
        let params: Vec<_> = url::form_urlencoded::parse(query.as_bytes()).collect();
        let get = |k: &str| {
            let mut matches = params.iter().filter(|(name, _)| name == k);
            let value = matches.next()?.1.as_ref();
            matches.next().is_none().then_some(value)
        };
        if get("state")? != self.state {
            return None;
        }
        if params.iter().any(|(n, _)| n == "error") {
            return Some(Err(denied()));
        }
        let id = match (&self.existing, get("client_id")) {
            (None, Some(issued)) if client_id(issued) => issued,
            (Some((old, _)), Some(issued)) if old == issued => issued,
            (Some((old, _)), None) if !params.iter().any(|(n, _)| n == "client_id") => old,
            _ => return Some(Err(auth())),
        };
        let Some(code) = get("code").filter(|v| !v.is_empty() && v.len() <= 4096) else {
            return Some(Err(auth()));
        };
        Some(Ok((id.to_owned(), Zeroizing::new(code.to_owned()))))
    }
    async fn redeem(&self, id: String, code: &str) -> NativeResult<Grant> {
        let token = exchange(&[
            ("grant_type", "authorization_code"),
            ("client_id", &id),
            ("code", code),
            ("code_verifier", &self.verifier),
            ("redirect_uri", &self.redirect),
            ("resource", RESOURCE),
        ])
        .await?;
        let reply = http()?.get(JWKS).send().await.map_err(|_| network())?;
        if !reply.status().is_success() {
            return Err(network());
        }
        let keys = serde_json::from_slice(&bounded(reply, 262144).await?).map_err(|_| auth())?;
        let subject = verify_identity(
            token.id_token.as_deref().ok_or_else(auth)?,
            &keys,
            &id,
            &self.nonce,
        )?;
        if self
            .existing
            .as_ref()
            .is_some_and(|(_, old)| old != &subject)
        {
            return Err(auth());
        }
        let grant = Grant {
            client_id: id,
            subject,
            access_token: token.access_token,
            refresh_token: token.refresh_token.ok_or_else(auth)?,
            expires: now().checked_add(token.expires_in).ok_or_else(auth)?,
            scope: token.scope.unwrap_or_default(),
        };
        grant.verify()?;
        Ok(grant)
    }
}
async fn receive(socket: &mut TcpStream) -> Option<Zeroizing<String>> {
    let mut request = Zeroizing::new(Vec::new());
    loop {
        let mut buf = [0; 1024];
        let n = socket.read(&mut buf).await.ok()?;
        if n == 0 || request.len() + n > 16384 {
            return None;
        }
        request.extend_from_slice(&buf[..n]);
        if request.windows(4).any(|v| v == b"\r\n\r\n") {
            break;
        }
    }
    Some(Zeroizing::new(
        std::str::from_utf8(&request).ok()?.to_owned(),
    ))
}
async fn answer(socket: &mut TcpStream, page: Page) {
    let wire = page.response();
    let _ = timeout(Duration::from_secs(1), socket.write_all(wire.as_bytes())).await;
}
async fn accept_callback(
    listener: TcpListener,
    c: &Challenge,
) -> NativeResult<(TcpStream, NativeResult<(String, Zeroizing<String>)>)> {
    loop {
        let (mut socket, peer) = listener.accept().await.map_err(|_| network())?;
        if !peer.ip().is_loopback() {
            continue;
        }
        let parsed = timeout(Duration::from_secs(2), receive(&mut socket))
            .await
            .ok()
            .flatten()
            .and_then(|r| c.parse(&r));
        let Some(result) = parsed else {
            answer(&mut socket, Page::Invalid).await;
            continue;
        };
        return Ok((socket, result));
    }
}
async fn listen(listener: TcpListener, c: Challenge) -> NativeResult<Grant> {
    let (mut socket, result) = accept_callback(listener, &c).await?;
    let grant = match result {
        Ok((id, code)) => c.redeem(id, &code).await,
        Err(e) => Err(e),
    };
    let page = if grant.is_ok() {
        Page::Success
    } else {
        Page::Incomplete
    };
    answer(&mut socket, page).await;
    grant
}

// Only the internally generated first-party authorization URL can be sent
// to either system browser. The return address belongs to the live listener.
fn browser_target(url: &Url) -> bool {
    if url.origin().ascii_serialization() != ISSUER
        || url.path() != "/api/accounts/authorize"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return false;
    }
    let mut callbacks = url.query_pairs().filter(|(name, _)| name == "redirect_uri");
    let Some((_, callback)) = callbacks.next() else {
        return false;
    };
    let Ok(redirect) = Url::parse(&callback) else {
        return false;
    };
    callbacks.next().is_none()
        && redirect.port().is_some_and(|port| {
            port > 0 && callback == format!("http://127.0.0.1:{port}/auth/callback")
        })
}

fn open_browser(url: &Url) -> NativeResult<()> {
    let failed = || NativeError::new("process", "无法打开浏览器，请重新登录。");
    if !browser_target(url) {
        return Err(failed());
    }
    #[cfg(target_os = "macos")]
    {
        use objc2_app_kit::NSWorkspace;
        use objc2_foundation::{NSString, NSURL};
        if let Some(target) = NSURL::URLWithString(&NSString::from_str(url.as_str()))
            && NSWorkspace::sharedWorkspace().openURL(&target)
        {
            return Ok(());
        }
    }
    #[cfg(windows)]
    {
        use std::ptr::{null, null_mut};
        use windows_sys::{
            Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
            core::w,
        };
        let target = url
            .as_str()
            .encode_utf16()
            .chain(Some(0))
            .collect::<Vec<_>>();
        // Pass a URI to the registered handler, never to a command shell.
        let result = unsafe {
            ShellExecuteW(
                null_mut(),
                w!("open"),
                target.as_ptr(),
                null(),
                null(),
                SW_SHOWNORMAL,
            )
        };
        if result as isize > 32 {
            return Ok(());
        }
    }
    Err(failed())
}

struct Attempt {
    id: String,
    expires: u64,
    url: Option<Url>,
    status: &'static str,
    reason: Option<&'static str>,
    task: Option<tokio::task::AbortHandle>,
    grant: Option<Grant>,
}
impl Attempt {
    fn snapshot(&self) -> Value {
        json!({"attemptId":self.id,"expiresAtMs":self.expires*1000,"status":self.status,"canOpen":self.url.is_some(),"reason":self.reason})
    }
    fn stop(&mut self, status: &'static str) {
        if let Some(task) = self.task.take() {
            task.abort()
        }
        self.status = status;
        self.url = None;
        self.grant = None;
    }
}
impl Drop for Attempt {
    fn drop(&mut self) {
        self.stop("canceled");
    }
}
struct Catalog {
    id: String,
    expires: u64,
    models: std::collections::BTreeMap<String, String>,
    attempt: Option<String>,
    fingerprint: Option<String>,
}
#[derive(Default)]
struct State {
    attempt: Option<Attempt>,
    catalog: Option<Catalog>,
}
#[derive(Default)]
pub(crate) struct Login(Arc<Mutex<State>>);
impl Login {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub(crate) fn clear(&self) {
        *self.lock() = State::default()
    }
    pub(crate) fn pending(&self) -> bool {
        self.lock()
            .attempt
            .as_ref()
            .is_some_and(|a| a.status == "waiting" && a.expires > now())
    }
    pub(crate) fn cancel_waiting(&self) {
        if let Some(a) = self
            .lock()
            .attempt
            .as_mut()
            .filter(|a| a.status == "waiting")
        {
            a.stop("canceled");
        }
    }
    async fn start(&self, host: String, existing: Option<(String, String)>) -> NativeResult<Value> {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|_| NativeError::new("network", "无法打开本地回调端口。"))?;
        let c = Challenge::new(
            listener.local_addr().map_err(|_| network())?.port(),
            existing,
        );
        let url = c.url(&host)?;
        let id = uuid();
        let mut state = self.lock();
        if state
            .attempt
            .as_ref()
            .is_some_and(|a| a.status == "waiting" && a.expires > now())
        {
            return Err(NativeError::new("conflict", "已有登录进行中。"));
        }
        let mut a = Attempt {
            id: id.clone(),
            expires: now() + TTL,
            url: Some(url),
            status: "waiting",
            reason: None,
            task: None,
            grant: None,
        };
        let weak = Arc::downgrade(&self.0);
        let cleanup = weak.clone();
        let cleanup_id = id.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(TTL * 2)).await;
            if let Some(state) = cleanup.upgrade() {
                let mut state = state.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(a) = state
                    .attempt
                    .as_mut()
                    .filter(|a| a.id == cleanup_id && a.expires <= now())
                {
                    a.stop("expired");
                }
            }
        });
        a.task = Some(
            tokio::spawn(async move {
                let result = timeout(Duration::from_secs(TTL), listen(listener, c)).await;
                let Some(state) = weak.upgrade() else { return };
                let mut state = state.lock().unwrap_or_else(|e| e.into_inner());
                let Some(a) = state
                    .attempt
                    .as_mut()
                    .filter(|a| a.id == id && a.status == "waiting")
                else {
                    return;
                };
                a.task = None;
                a.url = None;
                match result {
                    Ok(Ok(g)) if now() < a.expires => {
                        a.status = "complete";
                        a.expires = now() + TTL;
                        a.grant = Some(g);
                    }
                    Ok(Err(e)) => {
                        a.status = "failed";
                        a.reason = Some(e.message);
                    }
                    _ => a.status = "expired",
                }
            })
            .abort_handle(),
        );
        let result = a.snapshot();
        state.catalog = None;
        state.attempt = Some(a);
        Ok(result)
    }
    fn status(&self, method: &str, id: &str) -> NativeResult<Value> {
        let mut state = self.lock();
        if method == "model.login.cancel" && !state.attempt.as_ref().is_some_and(|a| a.id == id) {
            return Ok(
                json!({"status":"canceled","attemptId":id,"reason":null,"canOpen":false,"expiresAtMs":now()*1000}),
            );
        }
        let a = state
            .attempt
            .as_mut()
            .filter(|a| a.id == id)
            .ok_or_else(expired)?;
        if a.expires <= now() {
            a.stop("expired")
        }
        if method == "model.login.cancel" {
            a.stop("canceled");
        } else if method == "model.login.open"
            && let Some(url) = &a.url
        {
            open_browser(url)?;
        }
        Ok(a.snapshot())
    }
    pub(crate) fn draft_token(&self, id: &str) -> NativeResult<Zeroizing<Vec<u8>>> {
        let state = self.lock();
        let grant = state
            .attempt
            .as_ref()
            .filter(|a| a.id == id && a.expires > now())
            .and_then(|a| a.grant.as_ref())
            .ok_or_else(expired)?;
        grant.verify()?;
        Ok(Zeroizing::new(grant.access_token.as_bytes().to_owned()))
    }
    pub(crate) fn proof(
        &self,
        attempt: Option<String>,
        fingerprint: Option<String>,
        models: std::collections::BTreeMap<String, String>,
    ) -> NativeResult<String> {
        let mut state = self.lock();
        if let Some(id) = &attempt
            && !state
                .attempt
                .as_ref()
                .is_some_and(|a| a.id == *id && a.grant.is_some() && a.expires > now())
        {
            return Err(expired());
        }
        let id = uuid();
        state.catalog = Some(Catalog {
            id: id.clone(),
            expires: now() + TTL,
            models,
            attempt,
            fingerprint,
        });
        Ok(id)
    }
}

impl ModelStore {
    pub(crate) async fn connection_action(
        self: &Arc<Self>,
        method: &str,
        params: Value,
    ) -> NativeResult<Value> {
        match method {
            "model.login.start" => {
                let p: crate::protocol::LoginStart =
                    serde_json::from_value(params).map_err(|_| invalid())?;
                if !p.confirm_independent_login {
                    return Err(invalid());
                }
                let existing = if !p.new_account && self.active_protocol()? == "chatgpt" {
                    let fp = self.fingerprint()?.ok_or_else(expired)?;
                    let (_, bytes) = self.read_catalog_key(&fp, None, false).await?;
                    let old: Grant = serde_json::from_slice(&bytes).map_err(|_| auth())?;
                    if !client_id(&old.client_id) {
                        return Err(auth());
                    }
                    Some((old.client_id.clone(), old.subject.clone()))
                } else {
                    None
                };
                self.login.start(self.host_id()?, existing).await
            }
            "model.login.status" | "model.login.cancel" | "model.login.open" => {
                let p: crate::protocol::LoginAttempt =
                    serde_json::from_value(params).map_err(|_| invalid())?;
                self.login.status(method, &p.attempt_id)
            }
            "model.list" => {
                self.list_models(serde_json::from_value(params).map_err(|_| invalid())?)
                    .await
            }
            _ => Err(invalid()),
        }
    }
    pub(crate) fn save_chatgpt(&self, p: PlanSave) -> NativeResult<()> {
        let (bytes, fp, names) = {
            let mut state = self.login.lock();
            let catalog = state
                .catalog
                .as_ref()
                .filter(|c| c.id == p.catalog_id && c.expires > now())
                .ok_or_else(expired)?;
            if !std::iter::once(p.model.as_str())
                .chain(p.models.iter())
                .all(|m| catalog.models.contains_key(m))
            {
                return Err(invalid());
            }
            let bytes = if let Some(id) = &catalog.attempt {
                let g = state
                    .attempt
                    .as_ref()
                    .filter(|a| a.id == *id && a.expires > now())
                    .and_then(|a| a.grant.as_ref())
                    .ok_or_else(expired)?;
                g.verify()?;
                Some(g.bytes()?)
            } else if catalog.fingerprint.is_some() {
                None
            } else {
                return Err(expired());
            };
            let fp = catalog.fingerprint.clone();
            let names = state.catalog.take().unwrap().models;
            (bytes, fp, names)
        };
        self.persist(
            ModelSave {
                model: p.model,
                models: p.models,
                endpoint: RESOURCE.into(),
                protocol: "chatgpt".into(),
                api_key: None,
            },
            bytes,
            fp.as_deref(),
            Some(names),
        )?;
        self.login.clear();
        Ok(())
    }
    // The caller holds refresh_gate across the vault read and token rotation.
    pub(crate) async fn plan_token(
        self: &Arc<Self>,
        fp: &str,
        account: &str,
        bytes: &[u8],
    ) -> NativeResult<Zeroizing<Vec<u8>>> {
        let mut g: Grant = serde_json::from_slice(bytes).map_err(|_| auth())?;
        if !client_id(&g.client_id)
            || g.refresh_token.is_empty()
            || !account.starts_with("chatgpt-")
        {
            return Err(auth());
        }
        if !g
            .scope
            .split_ascii_whitespace()
            .any(|s| s == "chatgpt.tokens.use.direct")
        {
            return Err(denied());
        }
        if g.expires <= now() + 60 {
            let token = exchange(&[
                ("grant_type", "refresh_token"),
                ("client_id", &g.client_id),
                ("refresh_token", &g.refresh_token),
                ("resource", RESOURCE),
            ])
            .await?;
            g = self.commit_refresh(fp, account, g, token).await?;
        }
        g.verify()?;
        Ok(Zeroizing::new(g.access_token.as_bytes().to_vec()))
    }

    async fn commit_refresh(
        self: &Arc<Self>,
        fp: &str,
        account: &str,
        mut g: Grant,
        token: Exchange,
    ) -> NativeResult<Grant> {
        g.access_token.zeroize();
        g.access_token = token.access_token;
        if let Some(refresh) = token.refresh_token {
            g.refresh_token.zeroize();
            g.refresh_token = refresh;
        }
        if let Some(scope) = token.scope {
            g.scope = scope;
        }
        g.expires = now().checked_add(token.expires_in).ok_or_else(auth)?;
        // An HTTP success can still contain an unusable grant. Validate the
        // merged fields before replacing the last saved credential.
        g.verify()?;
        let (store, id, fp, updated) =
            (self.clone(), account.to_owned(), fp.to_owned(), g.bytes()?);
        tokio::task::spawn_blocking(move || store.update_grant(&fp, &id, &updated))
            .await
            .map_err(|_| auth())??;
        Ok(g)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn refresh_validates_before_rotation_and_rejects_a_stale_configuration() {
        use crate::model::Vault;
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../.local/native-unit")
            .join(uuid());
        vesivo_core::platform::create_private_dir_all(&dir).unwrap();
        // Exercise DPAPI on Windows without touching the macOS keychain.
        #[cfg(windows)]
        let vault = Arc::new(crate::model::SystemVault::for_directory(&dir));
        #[cfg(not(windows))]
        let vault = Arc::new(crate::model::tests::MemoryVault::default());
        let open = || {
            Arc::new(
                ModelStore::open_with_vault(&dir.join("native.sqlite"), vault.clone()).unwrap(),
            )
        };
        let store = open();
        let config = |model: &str| ModelSave {
            model: model.into(),
            models: Default::default(),
            protocol: "chatgpt".into(),
            endpoint: RESOURCE.into(),
            api_key: None,
        };
        let original = Grant {
            client_id: "issued-app".into(),
            subject: "fixture-user".into(),
            access_token: "fixture-access".into(),
            refresh_token: "fixture-refresh".into(),
            expires: now() + 30,
            scope: SCOPE.into(),
        };
        store
            .persist(config("first"), Some(original.bytes().unwrap()), None, None)
            .unwrap();
        let fp = store.fingerprint().unwrap().unwrap();
        let (account, bytes) = store.read_catalog_key(&fp, None, false).await.unwrap();
        let saved = || Zeroizing::new(vault.get(&account).unwrap());
        let response = || Exchange {
            access_token: "fixture-new".into(),
            refresh_token: None,
            scope: None,
            id_token: None,
            expires_in: 3600,
        };
        for invalid in [
            Exchange {
                expires_in: 0,
                ..response()
            },
            Exchange {
                access_token: String::new(),
                ..response()
            },
            Exchange {
                refresh_token: Some(String::new()),
                ..response()
            },
            Exchange {
                scope: Some("openid".into()),
                ..response()
            },
        ] {
            let old = serde_json::from_slice(&bytes).unwrap();
            assert!(
                store
                    .commit_refresh(&fp, &account, old, invalid)
                    .await
                    .is_err()
            );
            assert!(saved().as_slice() == bytes.as_slice());
        }

        let retained = store
            .commit_refresh(&fp, &account, original, response())
            .await
            .unwrap();
        assert!(retained.refresh_token == "fixture-refresh" && retained.scope == SCOPE);
        assert!(retained.access_token == "fixture-new" && retained.expires > now() + 60);
        assert!(saved().as_slice() == retained.bytes().unwrap().as_slice());
        let rotation = Exchange {
            access_token: "fixture-rotated".into(),
            refresh_token: Some("fixture-renewed".into()),
            scope: Some("chatgpt.tokens.use.direct".into()),
            ..response()
        };
        store
            .commit_refresh(&fp, &account, retained, rotation)
            .await
            .unwrap();
        drop(store);
        let store = open();
        let (reopened, updated) = store.read_catalog_key(&fp, None, false).await.unwrap();
        assert_eq!(reopened, account);
        let grant: Grant = serde_json::from_slice(&updated).unwrap();
        assert!(
            grant.access_token == "fixture-rotated" && grant.refresh_token == "fixture-renewed"
        );
        assert_eq!(grant.scope, "chatgpt.tokens.use.direct");

        // Selecting another model keeps the account but changes its fingerprint.
        store
            .persist(config("second"), None, Some(&fp), None)
            .unwrap();
        let current = store.fingerprint().unwrap().unwrap();
        assert_ne!(current, fp);
        assert_eq!(
            store
                .read_catalog_key(&current, None, false)
                .await
                .unwrap()
                .0,
            account
        );
        assert!(matches!(
            store.commit_refresh(&fp, &account, grant, response()).await,
            Err(e) if e.kind == "conflict"
        ));
        assert!(saved().as_slice() == updated.as_slice());
        store
            .persist(config("first"), None, Some(&current), None)
            .unwrap();
        let restored = store.fingerprint().unwrap().unwrap();
        assert_ne!(restored, fp);
        assert!(matches!(
            store.persist(config("first"), None, Some(&fp), None),
            Err(e) if e.kind == "conflict"
        ));
        // A fresh authorization must rotate the binding even for the same user.
        store
            .persist(config("first"), Some(updated), None, None)
            .unwrap();
        assert_ne!(store.fingerprint().unwrap().unwrap(), restored);
        let rebound = store.saved().unwrap().unwrap().account;
        assert_ne!(rebound, account);
        store.delete().unwrap();
        assert!(vault.get(&account).is_err());
        assert!(vault.get(&rebound).is_err());
        drop(store);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn plan_requires_scope_and_explicit_catalog_save_and_cannot_be_reused_as_an_api_key() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../.local/native-unit")
            .join(uuid());
        vesivo_core::platform::create_private_dir_all(&dir).unwrap();
        let db = dir.join("native.sqlite");
        let vault = Arc::new(crate::model::tests::MemoryVault::default());
        let store = Arc::new(ModelStore::open_with_vault(&db, vault.clone()).unwrap());
        let mut grant = Grant {
            client_id: "issued-app".into(),
            subject: "fixture-user".into(),
            access_token: "fixture-access".into(),
            refresh_token: "fixture-renewal".into(),
            scope: "openid".into(),
            expires: now() + 3600,
        };
        assert!(grant.verify().is_err());
        grant.scope = SCOPE.into();
        let attempt = uuid();
        store.login.lock().attempt = Some(Attempt {
            id: attempt.clone(),
            expires: now() + TTL,
            url: None,
            status: "complete",
            reason: None,
            task: None,
            grant: Some(grant),
        });
        let proof = store
            .login
            .proof(
                Some(attempt.clone()),
                None,
                [
                    ("base".into(), "主模型".into()),
                    ("learning".into(), "学习模型".into()),
                ]
                .into(),
            )
            .unwrap();
        let plan = |model: &str| PlanSave {
            model: "base".into(),
            models: serde_json::from_value(json!({"learning":model})).unwrap(),
            catalog_id: proof.clone(),
        };
        assert!(store.save_chatgpt(plan("unlisted")).is_err());
        assert!(store.metadata().unwrap().is_null());
        store.save_chatgpt(plan("learning")).unwrap();
        assert!(store.save_chatgpt(plan("learning")).is_err());
        let meta = store.metadata().unwrap();
        assert_eq!(meta["protocol"], "chatgpt");
        assert_eq!(
            meta["displayNames"],
            json!({"base":"主模型","learning":"学习模型"})
        );
        assert_eq!(meta["keyConfigured"], false);
        assert_eq!(meta["hardOutputTokenLimit"], false);
        assert!(!meta.to_string().contains("fixture-"));
        assert!(!String::from_utf8_lossy(&std::fs::read(&db).unwrap()).contains("fixture-"));
        drop(store);
        let store = Arc::new(ModelStore::open_with_vault(&db, vault.clone()).unwrap());
        assert_eq!(meta, store.metadata().unwrap());
        let fp = meta["fingerprint"].as_str().unwrap();
        assert!(
            store
                .read_catalog_key(fp, Some(Url::parse(RESOURCE).unwrap()), false)
                .await
                .is_err()
        );
        assert!(
            store
                .save(ModelSave {
                    endpoint: RESOURCE.into(),
                    protocol: "openai-responses".into(),
                    model: "base".into(),
                    models: Default::default(),
                    api_key: None
                })
                .is_err()
        );
        let (account, bytes) = store.read_catalog_key(fp, None, false).await.unwrap();
        let token = store.plan_token(fp, &account, &bytes).await.unwrap();
        assert_eq!(&**token, b"fixture-access");
        let catalog_id = store
            .login
            .proof(
                None,
                Some(fp.into()),
                [
                    ("base".into(), "新名称".into()),
                    ("learning".into(), "学习模型".into()),
                ]
                .into(),
            )
            .unwrap();
        store
            .save_chatgpt(PlanSave {
                catalog_id,
                ..plan("learning")
            })
            .unwrap();
        let repeated = store.metadata().unwrap();
        assert_eq!(repeated["displayNames"]["base"], "新名称");
        store.delete().unwrap();
        assert!(store.metadata().unwrap().is_null());
        assert!(crate::model::Vault::get(&*vault, &account).is_err());
        drop(store);
        std::fs::remove_dir_all(dir).unwrap();
        assert_eq!(repeated["fingerprint"], fp);
    }
    #[test]
    fn only_the_internal_authorization_url_and_one_exact_loopback_target_can_open() {
        let original = Challenge::new(54321, None).url(&uuid()).unwrap();
        assert!(browser_target(&original));
        let mut duplicate = original.clone();
        duplicate
            .query_pairs_mut()
            .append_pair("redirect_uri", "http://127.0.0.1:54321/auth/callback");
        assert!(!browser_target(&duplicate));
        for (needle, bad) in [
            ("https://", "http://"),
            ("auth.openai.com", "auth.openai.com.invalid"),
            ("auth.openai.com", "other@auth.openai.com"),
            ("/api/accounts/authorize", "/api/accounts/authorize/extra"),
            ("127.0.0.1", "localhost"),
            ("127.0.0.1", "127.0.0.2"),
            ("54321", "0"),
            ("callback", "another-path"),
        ] {
            let changed = Url::parse(&original.as_str().replace(needle, bad)).unwrap();
            assert!(!browser_target(&changed), "accepted unexpected {needle}");
        }
        let mut fragment = original;
        fragment.set_fragment(Some("untrusted"));
        assert!(!browser_target(&fragment));
    }

    #[test]
    fn login_is_bound_to_app_host_nonce_authorization_code_and_redirect() {
        let host = Uuid::new_v4().urn().to_string();
        let c = Challenge::new(54321, None);
        let url = c.url(&host).unwrap();
        let query = url
            .query_pairs()
            .collect::<std::collections::HashMap<_, _>>();
        assert_eq!(query["client_id"], FIRST);
        assert_eq!(query["agent_name_hint"], "Vesivo");
        assert_eq!(
            query["redirect_uri"],
            "http://127.0.0.1:54321/auth/callback"
        );
        assert_eq!(query["ext_agent_host_id"], host);
        assert_eq!(query["response_type"], "code");
        assert_eq!(
            query["code_challenge"],
            B64.encode(Sha256::digest(c.verifier.as_bytes()))
        );
        assert_eq!(query["code_challenge_method"], "S256");
        assert!(!url.as_str().contains(c.verifier.as_str()));
        let old = Challenge::new(54322, Some(("issued".into(), "test".into())));
        assert_ne!(c.state, old.state);
        assert_ne!(c.nonce, old.nonce);
        let url = old.url(&host).unwrap();
        assert!(!url.as_str().contains("agent_name_hint"));
        let req = |tail: &str| {
            format!(
                "GET /auth/callback?state={}&code=c{tail} HTTP/1.1\r\nHost: 127.0.0.1:54322\r\n\r\n",
                old.state
            )
        };
        assert_eq!(old.parse(&req("")).unwrap().unwrap().0, "issued");
        assert!(old.parse(&req("&client_id=other")).unwrap().is_err());
        assert!(old.parse(&req("&code=second")).unwrap().is_err());
        assert!(old.parse(&req("&state=other")).is_none());
        assert!(old.parse(&req("&error=access_denied")).unwrap().is_err());
        assert!(
            old.parse(&req("").replace("127.0.0.1", "evil.invalid"))
                .is_none()
        );
        assert!(
            old.parse(&req("").replace("/auth/callback", "/callback"))
                .is_none()
        );
    }
    #[tokio::test]
    async fn loopback_ignores_foreign_requests_and_consumes_only_the_current_code() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let c = Challenge::new(addr.port(), None);
        let state = c.state.clone();
        let relay = tokio::spawn(async move { accept_callback(listener, &c).await });
        for id in ["foreign", &state] {
            let mut socket = TcpStream::connect(addr).await.unwrap();
            let request = format!(
                "GET /auth/callback?state={id}&client_id=issued&code=fixture-code HTTP/1.1\r\nHost: {addr}\r\n\r\n"
            );
            socket.write_all(request.as_bytes()).await.unwrap();
            if id == "foreign" {
                let mut text = String::new();
                socket.read_to_string(&mut text).await.unwrap();
                assert!(text.starts_with("HTTP/1.1 400") && !text.contains("fixture-code"));
            }
        }
        let (_, grant) = timeout(Duration::from_secs(3), relay)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        let (id, code) = grant.unwrap();
        assert_eq!(id, "issued");
        assert_eq!(*code, "fixture-code");
        assert!(TcpStream::connect(addr).await.is_err());
    }
    #[tokio::test]
    async fn denial_and_cancellation_never_open_or_authorize_another_attempt() {
        let login = Login::default();
        let start = login
            .start(Uuid::new_v4().urn().to_string(), None)
            .await
            .unwrap();
        assert!(!start.to_string().contains("http"));
        let id = start["attemptId"].as_str().unwrap();
        let url = login.lock().attempt.as_ref().unwrap().url.clone().unwrap();
        let p = url
            .query_pairs()
            .collect::<std::collections::HashMap<_, _>>();
        let response = http()
            .unwrap()
            .get(format!(
                "{}?state={}&error=access_denied",
                p["redirect_uri"], p["state"]
            ))
            .send()
            .await
            .unwrap();
        assert!(response.status().is_success());
        let body = response.text().await.unwrap();
        assert!(body.contains("授权未完成"));
        assert!(!body.contains("授权成功") && !body.contains(&*p["state"]));
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert_eq!(
            login.status("model.login.status", id).unwrap()["status"],
            "failed"
        );
        let next = login
            .start(Uuid::new_v4().urn().to_string(), None)
            .await
            .unwrap();
        let n = next["attemptId"].as_str().unwrap();
        login.status("model.login.cancel", id).unwrap();
        assert_eq!(
            login.status("model.login.status", n).unwrap()["status"],
            "waiting"
        );
        assert_eq!(
            login.status("model.login.cancel", n).unwrap()["status"],
            "canceled"
        );
        assert!(login.draft_token(n).is_err());
    }
}

#[test]
fn synthetic_rsa_identity_requires_valid_signature_audience_and_nonce() {
    // One-off synthetic public test vector. The signing key was discarded.
    let jwt = "eyJraWQiOiJmaXh0dXJlIiwiYWxnIjoiUlMyNTYifQ.eyJpc3MiOiJodHRwczovL2F1dGgub3BlbmFpLmNvbSIsImF1ZCI6ImZpeHR1cmUtY2xpZW50Iiwibm9uY2UiOiJmaXh0dXJlLW5vbmNlIiwic3ViIjoiZml4dHVyZS1zdWJqZWN0IiwiZXhwIjo0MTAyNDQ0ODAwfQ.PC2U2WTZAOwGCawLNBxQ29nx4qYmQmEzIYYZD0HJ8JaH-4Jq8b8ZAztdIe7LB4kpovCuNqWg9z5taFROtpCklxcBgoCx6laie8OSQ6DB0Ok9NSZbQL5W0_d-v43GBrARBnQBBT0GXamZlIqDa4fdZf-vNMWsL6TGwcohLTpdOvFwTPzi-to3onOccn_TTqWjQHNrcy_Ujm115KB0LS6LEWb6OhzEgyaLNETQGJK9RnxWumEUk_s89h78HXKuMZ1OEjq9wH2wuA3sK_pR_BUL8DCmaljZfUD5VE0VcV7uQxxUnd5Vc1xjOU_BW-eJb111PeIxxo63fol0eQnBrI-sWw";
    let keys:Value=serde_json::from_str(r#"{"keys":[{"kty":"RSA","n":"kdG6J1huAZnrqQVYakPWFQG0VNuWxsEZ03teUyX4mDpB1TFVaCheqhIJupx8L6Fk3U3gWvdyvvOOdx11Lpw24UpgT5sQaZv56I_2opOid1m-om-chpsjylEJQBCP3i9awbeCeFXTiwmTJ6una305fn3CzhXCBlHIbPimLX3QEcJDm2MSxjdc93LGvi7MQX_yyRfpemxwPn6RLqu6HEX5tM7xrod3WaQN2P15RD56ML3THkICFfop8tyuVFNS7gMoHP2kPeHz33_dp3pZwQIFwZeUM3UB-XQS7rkfH7wxNGb9tgSSn3hpyKvP_D7npgAU-pn9BJWI4UCBVFMUfOBQfw","e":"AQAB","kid":"fixture","alg":"RS256"}]}"#).unwrap();
    assert_eq!(
        verify_identity(jwt, &keys, "fixture-client", "fixture-nonce").unwrap(),
        "fixture-subject"
    );
    assert!(verify_identity(jwt, &keys, "another-client", "fixture-nonce").is_err());
    assert!(verify_identity(jwt, &keys, "fixture-client", "another-nonce").is_err());
    assert!(
        verify_identity(
            &jwt[..jwt.len() - 2],
            &keys,
            "fixture-client",
            "fixture-nonce"
        )
        .is_err()
    );
}
