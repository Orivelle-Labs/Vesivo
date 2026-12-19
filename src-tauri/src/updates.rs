// Only the release builder may put trust material into the compiled config.
// The renderer never supplies a URL, a key, a filename or an installer command.
use crate::{
    HostState, Services,
    protocol::{NativeError, NativeResult, ProductRequest},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use minisign_verify::{PublicKey, Signature};
use reqwest::{Client, Url, redirect::Policy};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::{Mutex, atomic::Ordering},
    time::Duration,
};
use tauri::{Emitter, Manager};
use tokio::sync::watch;

#[path = "update_install.rs"]
mod install;
pub(crate) use install::Activation;

const CHANNEL: &str =
    "https://github.com/Orivelle-Labs/Vesivo/releases/latest/download/latest.json";
const ASSETS: &str = "/Orivelle-Labs/Vesivo/releases/download/";
const TARGET: &str = "darwin-aarch64";
const CURRENT: &str = env!("CARGO_PKG_VERSION");
const CONFIG: &str = include_str!("../../config/release.json");
const LIMIT: u64 = 512 * 1024 * 1024;
const INVALID: &str = "更新包、签名或版本校验失败，已停止更新。";
const BUSY: &str = "仍有活动或配置操作正在进行，请稍后再试。";
const NETWORK: &str = "无法连接更新服务，请稍后重试。";
const STORAGE: &str = "无法安全保存更新，请检查磁盘空间和应用目录权限。";
const CANCELLED: &str = "下载已取消。";

fn error(message: &'static str) -> NativeError {
    NativeError::new("process", message)
}
fn valid(b: bool) -> NativeResult<()> {
    if b { Ok(()) } else { Err(error(INVALID)) }
}
fn io<T>(r: std::io::Result<T>) -> NativeResult<T> {
    r.map_err(|_| error(STORAGE))
}
pub(crate) fn version(raw: &str) -> NativeResult<[u64; 3]> {
    let mut it = raw.split('.');
    let mut parts = [0; 3];
    for n in &mut parts {
        let s = it.next().ok_or_else(|| error(INVALID))?;
        valid(
            !s.is_empty()
                && s.len() <= 10
                && (s == "0" || !s.starts_with('0'))
                && s.bytes().all(|b| b.is_ascii_digit()),
        )?;
        *n = s.parse().map_err(|_| error(INVALID))?;
    }
    valid(it.next().is_none())?;
    Ok(parts)
}
fn public_key(raw: &str) -> NativeResult<PublicKey> {
    let data = STANDARD.decode(raw).map_err(|_| error(INVALID))?;
    PublicKey::decode(std::str::from_utf8(&data).map_err(|_| error(INVALID))?)
        .map_err(|_| error(INVALID))
}
fn trust() -> NativeResult<Option<PublicKey>> {
    if !cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        return Ok(None);
    }
    let config: Value = serde_json::from_str(CONFIG).map_err(|_| error(INVALID))?;
    if config["updateMode"] != "github" {
        return Ok(None);
    }
    valid(config["version"] == CURRENT && config["distribution"] == "self-signed-dmg")?;
    public_key(config["updaterPublicKey"].as_str().unwrap_or("")).map(Some)
}
fn signature(encoded: &str, expected: &str) -> NativeResult<Signature> {
    valid(encoded.len() <= 16384)?;
    let raw = STANDARD.decode(encoded).map_err(|_| error(INVALID))?;
    let text = std::str::from_utf8(&raw).map_err(|_| error(INVALID))?;
    let signature = Signature::decode(text).map_err(|_| error(INVALID))?;
    let fields = signature
        .trusted_comment()
        .split('\t')
        .filter_map(|s| s.strip_prefix("version:"))
        .collect::<Vec<_>>();
    valid(fields == [expected])?;
    Ok(signature)
}
struct Candidate {
    version: String,
    url: String,
    sig: Signature,
    digest: Option<[u8; 32]>,
}
impl Candidate {
    fn parse(bytes: &[u8], current: &str) -> NativeResult<Option<Self>> {
        let doc: Value = serde_json::from_slice(bytes).map_err(|_| error(INVALID))?;
        let target = doc["version"].as_str().ok_or_else(|| error(INVALID))?;
        if version(target)? <= version(current)? {
            return Ok(None);
        }
        let platform = &doc["platforms"][TARGET];
        let url =
            format!("https://github.com{ASSETS}v{target}/Vesivo-v{target}-macos-arm64.app.tar.gz");
        valid(platform["url"] == url)?;
        let sig = signature(platform["signature"].as_str().unwrap_or(""), target)?;
        Ok(Some(Self {
            version: target.into(),
            url,
            sig,
            digest: None,
        }))
    }
    fn verify(&self, key: &PublicKey, bytes: &[u8]) -> NativeResult<[u8; 32]> {
        valid(!bytes.is_empty() && bytes.len() as u64 <= LIMIT)?;
        key.verify(bytes, &self.sig, false)
            .map_err(|_| error(INVALID))?;
        let digest: [u8; 32] = Sha256::digest(bytes).into();
        valid(self.digest.is_none_or(|d| d == digest))?;
        Ok(digest)
    }
    fn cached(&self, dir: &Path, key: &PublicKey) -> NativeResult<Vec<u8>> {
        let file = io(fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(dir.join("update.tar.gz")))?;
        let meta = io(file.metadata())?;
        valid(meta.is_file() && meta.nlink() == 1 && meta.len() <= LIMIT)?;
        let mut bytes = Vec::new();
        io(file.take(LIMIT + 1).read_to_end(&mut bytes))?;
        self.verify(key, &bytes)?;
        Ok(bytes)
    }
    fn save(&mut self, root: &Path, key: &PublicKey, bytes: &[u8]) -> NativeResult<()> {
        let digest = self.verify(key, bytes)?;
        let tmp = root.join(uuid::Uuid::new_v4().to_string());
        let mut file = io(fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp))?;
        if file
            .write_all(bytes)
            .and_then(|_| file.sync_all())
            .and_then(|_| fs::rename(&tmp, root.join("update.tar.gz")))
            .is_err()
        {
            let _ = fs::remove_file(tmp);
            return Err(error(STORAGE));
        }
        self.digest = Some(digest);
        Ok(())
    }
}
fn private_dir(path: &Path) -> NativeResult<()> {
    if !io(path.try_exists())? {
        io(fs::DirBuilder::new().mode(0o700).create(path))?;
    }
    let meta = io(path.symlink_metadata())?;
    valid(
        meta.is_dir()
            && meta.mode() & 0o077 == 0
            && meta.uid() == unsafe { libc::geteuid() }
            && io(path.canonicalize())? == path,
    )
}

fn allowed_redirect(from: &Url, to: &Url) -> bool {
    if from.host_str() != Some("github.com")
        || to.scheme() != "https"
        || to.port().is_some()
        || !to.username().is_empty()
        || to.password().is_some()
        || to.fragment().is_some()
    {
        return false;
    }
    match to.host_str() {
        Some("github.com") if from.as_str() == CHANNEL && to.query().is_none() => to
            .path()
            .strip_prefix(ASSETS)
            .and_then(|p| p.strip_prefix('v'))
            .and_then(|p| p.strip_suffix("/latest.json"))
            .is_some_and(|v| version(v).is_ok()),
        Some("release-assets.githubusercontent.com" | "objects.githubusercontent.com") => {
            to.path().starts_with("/github-production-release-asset/")
                || to
                    .path()
                    .starts_with("/github-production-release-asset-2e65be/")
        }
        _ => false,
    }
}
async fn get(
    url: &str,
    limit: u64,
    seconds: u64,
    mut progress: impl FnMut(u64, Option<u64>),
) -> NativeResult<Vec<u8>> {
    let client = Client::builder()
        .https_only(true)
        .user_agent(concat!("Vesivo/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(seconds))
        .connect_timeout(Duration::from_secs(12))
        .redirect(Policy::custom(|a| {
            if a.previous().len() <= 3
                && a.previous()
                    .last()
                    .is_some_and(|from| allowed_redirect(from, a.url()))
            {
                a.follow()
            } else {
                a.stop()
            }
        }))
        .build()
        .map_err(|_| error(NETWORK))?;
    let mut response = client.get(url).send().await.map_err(|_| error(NETWORK))?;
    if response.status() != 200 {
        return Err(error(NETWORK));
    }
    let total = response.content_length();
    valid(total.is_none_or(|n| n <= limit))?;
    let mut data = Vec::new();
    let mut next = 0;
    while let Some(chunk) = response.chunk().await.map_err(|_| error(NETWORK))? {
        valid(data.len().saturating_add(chunk.len()) as u64 <= limit)?;
        data.extend_from_slice(&chunk);
        if data.len() >= next {
            progress(data.len() as u64, total);
            next = data.len() + 256 * 1024;
        }
    }
    valid(!data.is_empty() && total.is_none_or(|n| n == data.len() as u64))?;
    progress(data.len() as u64, total);
    Ok(data)
}

// A cancel IPC can be scheduled before its download enters the native handler.
// Keep a bounded list of those IDs, separate from other client operations.
#[derive(Default)]
struct Downloads {
    active: Option<(String, watch::Sender<bool>)>,
    cancelled: std::collections::VecDeque<String>,
}
impl Downloads {
    fn register(&mut self, id: &str) -> NativeResult<watch::Receiver<bool>> {
        if let Some(index) = self.cancelled.iter().position(|other| other == id) {
            self.cancelled.remove(index);
            return Err(error(CANCELLED));
        }
        let (tx, rx) = watch::channel(false);
        self.active = Some((id.to_owned(), tx));
        Ok(rx)
    }
    fn cancel(&mut self, id: &str) {
        if let Some((current, sender)) = &self.active
            && current == id
        {
            sender.send_replace(true);
        } else if !self.cancelled.iter().any(|other| other == id) {
            if self.cancelled.len() == 32 {
                self.cancelled.pop_front();
            }
            self.cancelled.push_back(id.to_owned());
        }
    }
}

#[derive(Default)]
pub(crate) struct Updates {
    candidate: tokio::sync::Mutex<Option<Candidate>>,
    downloads: Mutex<Downloads>,
}
fn view(status: &str, target: Option<&str>) -> Value {
    json!({"status":status,"currentVersion":CURRENT,"version":target})
}

impl Updates {
    pub(crate) async fn call(
        &self,
        app: &tauri::AppHandle,
        services: &Services,
        r: &ProductRequest,
    ) -> NativeResult<Value> {
        let Some(key) = trust()? else {
            return Ok(view("disabled", None));
        };
        let params = &r.params;
        if r.method == "update.cancel" {
            let id = params["downloadId"]
                .as_str()
                .ok_or_else(|| error(INVALID))?;
            self.downloads.lock().map_err(|_| error(BUSY))?.cancel(id);
            return Ok(view("cancelled", None));
        }
        let mut slot = self.candidate.try_lock().map_err(|_| error(BUSY))?;
        let root = services.data_dir.join("updates");
        private_dir(&root)?;
        if r.method == "update.check" {
            let manifest = get(CHANNEL, 65536, 20, |_, _| {}).await?;
            let Some(mut candidate) = Candidate::parse(&manifest, CURRENT)? else {
                *slot = None;
                return Ok(view("current", None));
            };
            if let Ok(bytes) = candidate.cached(&root, &key) {
                candidate.digest = Some(Sha256::digest(&bytes).into())
            }
            let response = view(
                if candidate.digest.is_some() {
                    "verified"
                } else {
                    "available"
                },
                Some(&candidate.version),
            );
            *slot = Some(candidate);
            return Ok(response);
        }
        let c = slot.as_mut().ok_or_else(|| error(INVALID))?;
        valid(
            params["version"] == c.version
                && params["confirm"] == true
                && version(&c.version)? > version(CURRENT)?,
        )?;
        if r.method == "update.download" {
            let mut rx = self
                .downloads
                .lock()
                .map_err(|_| error(BUSY))?
                .register(&r.request_id)?;
            let download = get(&c.url, LIMIT, 900, |done, total| {
                let _ = app.emit_to(
                    "main",
                    "vesivo://update-progress",
                    json!({"requestId":r.request_id,"downloaded":done,"total":total}),
                );
            });
            let result = tokio::select! {
                biased;
                _=rx.changed()=>Err(error(CANCELLED)),
                res=download=>res,
            };
            self.downloads
                .lock()
                .map_err(|_| error(BUSY))?
                .active
                .take();
            if *rx.borrow() {
                return Err(error(CANCELLED));
            }
            c.save(&root, &key, &result?)?;
            return Ok(view("verified", Some(&c.version)));
        }
        valid(r.method == "update.install" && c.digest.is_some())?;
        let bytes = c.cached(&root, &key)?;
        let target = c.version.clone();
        let staged = tauri::async_runtime::spawn_blocking(move || install::stage(bytes, &target))
            .await
            .map_err(|_| error(STORAGE))??;
        let state = app.state::<HostState>();
        let _activity = state.activity.try_write().map_err(|_| error(BUSY))?;
        let _gate = services.gate.try_lock().map_err(|_| error(BUSY))?;
        if services.sleeping.load(Ordering::SeqCst)
            || !services.model.idle_for_update()
            || services
                .feishu_window
                .lock()
                .map_err(|_| error(BUSY))?
                .is_some()
            || state.quit.exiting()
        {
            return Err(error(BUSY));
        }
        let reply = services
            .worker
            .internal("runtime.prepareUpdate", json!({}), None)?;
        if reply["ok"] != true {
            return Err(error(BUSY));
        }
        if !state.quit.begin() {
            return Err(error(BUSY));
        }
        let result = services
            .worker
            .stop()
            .and_then(|_| crate::lifecycle::close_all_isolated_auth(app))
            .and_then(|_| staged.activate(&root, &services.data_dir));
        if result.is_err() {
            state.quit.finish(false);
            return Err(error(
                "安装未完成。请退出并重新打开 Vesivo，原应用和数据已保留。",
            ));
        }
        state.quit.finish(true);
        app.restart()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::validate_request;

    fn fixture() -> (Value, Value) {
        let sample: Value =
            serde_json::from_str(include_str!("../../test/github/updater-wire.json")).unwrap();
        let v = sample["version"].as_str().unwrap();
        let doc = json!({"version":v,"platforms":{(TARGET):{
            "url":format!("https://github.com{ASSETS}v{v}/Vesivo-v{v}-macos-arm64.app.tar.gz"),
            "signature":sample["signature"]
        }}});
        (sample, doc)
    }
    pub(super) fn scratch() -> PathBuf {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../.local/updates-unit");
        fs::create_dir_all(&root).unwrap();
        let dir = root
            .canonicalize()
            .unwrap()
            .join(uuid::Uuid::new_v4().to_string());
        private_dir(&dir).unwrap();
        dir
    }
    #[test]
    fn locked_channel_version_and_redirects() {
        assert!(trust().unwrap().is_none());
        let (_, mut doc) = fixture();
        let parse =
            |v: &Value, current: &str| Candidate::parse(&serde_json::to_vec(v).unwrap(), current);
        assert!(parse(&doc, "2.3.4").unwrap().is_none());
        assert!(parse(&doc, "2.10.0").unwrap().is_none());
        let url = doc["platforms"][TARGET]["url"].as_str().unwrap().to_owned();
        for v in ["02.3.4", "2.3.4-beta.1", "2.3.4.0", "2..4", "2.3.5"] {
            doc["version"] = v.into();
            doc["platforms"][TARGET]["url"] = url.replace("2.3.4", v).into();
            assert!(parse(&doc, "2.3.0").is_err());
        }
        doc["version"] = "2.3.4".into();
        doc["platforms"][TARGET]["url"] = url.replace("Vesivo/", "Other/").into();
        assert!(parse(&doc, "2.3.0").is_err());
        let start = Url::parse(CHANNEL).unwrap();
        let json = Url::parse(&format!("https://github.com{ASSETS}v2.3.4/latest.json")).unwrap();
        let asset = Url::parse("https://release-assets.githubusercontent.com/github-production-release-asset/123/456?test=1").unwrap();
        assert!(allowed_redirect(&start, &json) && allowed_redirect(&json, &asset));
        for invalid in [
            "http://github.com/Orivelle-Labs/Vesivo/releases/download/v2.3.4/latest.json",
            "https://github.com/Other/Vesivo/releases/download/v2.3.4/latest.json",
            "https://release-assets.githubusercontent.com.example.org/github-production-release-asset/1",
            "https://objects.githubusercontent.com/other/1",
        ] {
            assert!(!allowed_redirect(&start, &Url::parse(invalid).unwrap()));
        }
    }
    #[test]
    fn cancellation_is_scoped_and_handles_reordered_requests() {
        let mut transfers = Downloads::default();
        transfers.cancel("early");
        assert!(transfers.register("early").is_err());
        let active = transfers.register("active").unwrap();
        for n in 0..50 {
            transfers.cancel(&n.to_string());
        }
        assert_eq!(transfers.cancelled.len(), 32);
        assert!(!*active.borrow());
        transfers.cancel("active");
        assert!(*active.borrow());
    }
    #[test]
    fn signed_tauri_payload_and_untrusted_cache() {
        let (f, doc) = fixture();
        let key = public_key(f["publicKey"].as_str().unwrap()).unwrap();
        let mut c = Candidate::parse(&serde_json::to_vec(&doc).unwrap(), "2.3.3")
            .unwrap()
            .unwrap();
        let bytes = f["body"].as_str().unwrap().as_bytes();
        let dir = scratch();
        assert!(c.save(&dir, &key, b"changed").is_err());
        c.save(&dir, &key, bytes).unwrap();
        assert_eq!(c.cached(&dir, &key).unwrap(), bytes);
        let path = dir.join("update.tar.gz");
        fs::write(&path, b"corrupt").unwrap();
        assert!(c.cached(&dir, &key).is_err());
        fs::write(dir.join("other"), bytes).unwrap();
        fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink(dir.join("other"), &path).unwrap();
        assert!(c.cached(&dir, &key).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn ipc_does_not_accept_unconfirmed_updates_or_arbitrary_sources() {
        let valid = |method: &str, params| {
            validate_request(&ProductRequest {
                request_id: uuid::Uuid::new_v4().to_string(),
                method: method.into(),
                params,
                expected_revision: None,
            })
            .is_ok()
        };
        assert!(valid("update.check", json!({})));
        assert!(!valid("update.check", json!({"url":CHANNEL})));
        for m in ["update.download", "update.install"] {
            assert!(valid(m, json!({"version":"1.0.1","confirm":true})));
            assert!(!valid(m, json!({"version":"1.0.1","confirm":false})));
            assert!(!valid(
                m,
                json!({"version":"1.0.1","confirm":true,"path":"file"})
            ));
            assert!(!valid(m, json!({"version":"1.0.01","confirm":true})));
        }
        assert!(!valid("runtime.prepareUpdate", json!({})));
    }
}
