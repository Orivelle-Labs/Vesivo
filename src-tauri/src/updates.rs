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

pub(crate) const BRIDGE_REQUIRED: &str =
    "请先安装并打开 Vesivo 1.1.0，完成数据接管后再安装当前版本。";
const BRIDGE_PAGE: &str = "https://github.com/Orivelle-Labs/Vesivo/releases/tag/v1.1.0";
const RELEASES: &str = "https://api.github.com/repos/Orivelle-Labs/Vesivo/releases";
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

// A blocked migration has no worker and cannot use the ordinary update IPC.
// The renderer can only open the pinned transition release or quit locally.
#[tauri::command]
pub(crate) async fn vesivo_transition(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    action: String,
) -> Result<(), ()> {
    let state = app.state::<HostState>();
    if !window
        .url()
        .is_ok_and(|url| crate::trusted_product_origin(window.label(), &url))
        || state.services.is_some()
        || state.quit.exiting()
        || !state
            .boot_error
            .as_ref()
            .is_some_and(|err| err.kind == "unsupported" && err.message == BRIDGE_REQUIRED)
    {
        return Err(());
    }
    match action.as_str() {
        "open" => tauri::async_runtime::spawn_blocking(|| {
            std::process::Command::new("/usr/bin/open")
                .arg(BRIDGE_PAGE)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
                .then_some(())
                .ok_or(())
        })
        .await
        .map_err(|_| ())?,
        "quit" => {
            crate::graceful_quit(app.clone());
            Ok(())
        }
        _ => Err(()),
    }
}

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
    valid(
        config["version"] == CURRENT
            && config["distribution"] == "self-signed-dmg"
            && config["resourceProtocolVersion"] == 5
            && version(CURRENT)? >= [1, 2, 0],
    )?;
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
    advertised: Option<Fingerprint>,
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
        valid(
            doc["platforms"].as_object().is_some_and(|p| p.len() == 1) && platform["url"] == url,
        )?;
        let sig = signature(platform["signature"].as_str().unwrap_or(""), target)?;
        Ok(Some(Self {
            version: target.into(),
            url,
            sig,
            advertised: None,
            digest: None,
        }))
    }
    fn verify(&self, key: &PublicKey, bytes: &[u8]) -> NativeResult<[u8; 32]> {
        valid(!bytes.is_empty() && bytes.len() as u64 <= LIMIT)?;
        key.verify(bytes, &self.sig, false)
            .map_err(|_| error(INVALID))?;
        let digest: [u8; 32] = Sha256::digest(bytes).into();
        valid(
            self.digest.is_none_or(|d| d == digest)
                && self
                    .advertised
                    .as_ref()
                    .is_none_or(|a| a.matches(bytes.len(), digest)),
        )?;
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

const PAGE_SIZE: usize = 100;
const MAX_PAGES: usize = 100;
const PAGE_LIMIT: u64 = 16 * 1024 * 1024;
const MANIFEST_LIMIT: u64 = 65536;
type Version = [u64; 3];

#[derive(serde::Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    #[serde(default)]
    assets: Vec<PublishedAsset>,
}

#[derive(serde::Deserialize)]
struct PublishedAsset {
    name: String,
    state: String,
    size: u64,
    digest: Option<String>,
    browser_download_url: String,
}

struct Fingerprint {
    bytes: u64,
    sha256: [u8; 32],
}

impl Fingerprint {
    fn matches(&self, len: usize, digest: [u8; 32]) -> bool {
        self.bytes == len as u64 && self.sha256 == digest
    }
}

impl Release {
    fn fingerprint(&self, name: &str, max: u64) -> NativeResult<Fingerprint> {
        let mut matches = self.assets.iter().filter(|a| a.name == name);
        let hit = matches.next().ok_or_else(|| error(INVALID))?;
        valid(
            matches.next().is_none()
                && hit.state == "uploaded"
                && hit.browser_download_url
                    == format!("https://github.com{ASSETS}{}/{name}", self.tag_name)
                && (1..=max).contains(&hit.size),
        )?;
        let hex = hit
            .digest
            .as_deref()
            .and_then(|s| s.strip_prefix("sha256:"))
            .ok_or_else(|| error(INVALID))?;
        valid(hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()))?;
        let mut sha256 = [0; 32];
        for (i, byte) in sha256.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).map_err(|_| error(INVALID))?;
        }
        Ok(Fingerprint {
            bytes: hit.size,
            sha256,
        })
    }
}

struct Fetched {
    bytes: Vec<u8>,
    more: bool,
}

fn manifest_name(target: Version) -> &'static str {
    if target >= [1, 2, 0] {
        "release.json"
    } else {
        "latest.json"
    }
}

// Never trust pagination links, release redirects or asset names as destinations.
// A short page with a next link, an interrupted traversal or a missing hop is a
// failed check, not evidence that the local installation is up to date.
async fn discover<F, Fut>(current: &str, mut fetch: F) -> NativeResult<Option<Candidate>>
where
    F: FnMut(String, u64) -> Fut,
    Fut: std::future::Future<Output = NativeResult<Fetched>>,
{
    let here = version(current)?;
    let mut releases = std::collections::BTreeMap::new();
    let mut expected_next = false;
    for page in 1..=MAX_PAGES {
        let url = format!("{RELEASES}?per_page={PAGE_SIZE}&page={page}");
        let result = fetch(url, PAGE_LIMIT).await?;
        let entries: Vec<Release> =
            serde_json::from_slice(&result.bytes).map_err(|_| error(NETWORK))?;
        let count = entries.len();
        if count > PAGE_SIZE
            || (expected_next && count == 0)
            || (count < PAGE_SIZE && result.more)
            || (count == PAGE_SIZE && page == MAX_PAGES)
        {
            return Err(error(NETWORK));
        }
        for release in entries {
            if release.draft || release.prerelease {
                continue;
            }
            let Some(target) = release
                .tag_name
                .strip_prefix('v')
                .and_then(|v| version(v).ok())
            else {
                continue;
            };
            if releases.insert(target, release).is_some() {
                return Err(error(NETWORK));
            }
        }
        if count < PAGE_SIZE {
            break;
        }
        expected_next = result.more;
    }
    if !releases.contains_key(&here) {
        return Err(error(NETWORK));
    }
    let selected = [here[1], here[1] + 1].into_iter().find_map(|minor| {
        releases
            .iter()
            .rev()
            .find(|&(&v, _)| v > here && v[0] == here[0] && v[1] == minor)
    });
    let Some((&target, release)) = selected else {
        if releases.keys().any(|&v| v > here) {
            return Err(error(NETWORK));
        }
        return Ok(None);
    };
    let name = manifest_name(target);
    let tag = &release.tag_name;
    let manifest = release.fingerprint(name, MANIFEST_LIMIT)?;
    let archive = release.fingerprint(&format!("Vesivo-{tag}-macos-arm64.app.tar.gz"), LIMIT)?;
    let result = fetch(
        format!("https://github.com{ASSETS}{tag}/{name}"),
        MANIFEST_LIMIT,
    )
    .await?;
    valid(
        !result.more && manifest.matches(result.bytes.len(), Sha256::digest(&result.bytes).into()),
    )?;
    let mut candidate = Candidate::parse(&result.bytes, current)?.ok_or_else(|| error(INVALID))?;
    valid(candidate.version == tag[1..])?;
    candidate.advertised = Some(archive);
    Ok(Some(candidate))
}

fn allowed_redirect(from: &Url, to: &Url) -> bool {
    let Some((tag, name)) = from
        .as_str()
        .strip_prefix("https://github.com")
        .and_then(|s| s.strip_prefix(ASSETS))
        .and_then(|s| s.split_once('/'))
    else {
        return false;
    };
    let Some(target) = tag.strip_prefix('v').and_then(|v| version(v).ok()) else {
        return false;
    };
    (name == manifest_name(target) || name == format!("Vesivo-{tag}-macos-arm64.app.tar.gz"))
        && to.scheme() == "https"
        && to.port().is_none()
        && to.username().is_empty()
        && to.password().is_none()
        && to.fragment().is_none()
        && matches!(
            to.host_str(),
            Some("release-assets.githubusercontent.com" | "objects.githubusercontent.com")
        )
        && (to.path().starts_with("/github-production-release-asset/")
            || to
                .path()
                .starts_with("/github-production-release-asset-2e65be/"))
}

async fn get(
    url: &str,
    limit: u64,
    seconds: u64,
    mut progress: impl FnMut(u64, Option<u64>),
) -> NativeResult<Fetched> {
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
    let more = response
        .headers()
        .get_all(reqwest::header::LINK)
        .iter()
        .any(|v| {
            v.to_str().map_or(true, |s| {
                s.contains("rel=\"next\"") || s.contains("rel=next")
            })
        });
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
    Ok(Fetched { bytes: data, more })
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
        crate::takeover::registered(&services.data_dir, CURRENT)?;
        let root = services.data_dir.join("updates");
        private_dir(&root)?;
        if r.method == "update.check" {
            *slot = None;
            let lookup = discover(CURRENT, |url, limit| async move {
                get(&url, limit, 20, |_, _| {}).await
            });
            let Some(mut candidate) = tokio::time::timeout(Duration::from_secs(40), lookup)
                .await
                .map_err(|_| error(NETWORK))??
            else {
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
            c.save(&root, &key, &result?.bytes)?;
            return Ok(view("verified", Some(&c.version)));
        }
        valid(r.method == "update.install" && c.digest.is_some())?;
        let bytes = c.cached(&root, &key)?;
        let target = c.version.clone();
        let staged =
            tauri::async_runtime::spawn_blocking(move || install::stage(root, bytes, &target))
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
        crate::takeover::registered(&services.data_dir, CURRENT)?;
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
            .and_then(|_| staged.activate(&services.data_dir));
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
        let start = Url::parse(RELEASES).unwrap();
        let global = Url::parse(
            "https://github.com/Orivelle-Labs/Vesivo/releases/latest/download/latest.json",
        )
        .unwrap();
        let json = Url::parse(&format!("https://github.com{ASSETS}v2.3.4/latest.json")).unwrap();
        let asset = Url::parse("https://release-assets.githubusercontent.com/github-production-release-asset/123/456?test=1").unwrap();
        let bridge = Url::parse(&format!("https://github.com{ASSETS}v1.1.5/latest.json")).unwrap();
        let next = Url::parse(&format!("https://github.com{ASSETS}v2.3.4/release.json")).unwrap();
        let archive = Url::parse(&url).unwrap();
        assert!(!allowed_redirect(&start, &json) && !allowed_redirect(&global, &json));
        assert!(!allowed_redirect(&json, &asset) && !allowed_redirect(&start, &asset));
        assert!(allowed_redirect(&next, &asset) && allowed_redirect(&bridge, &asset));
        assert!(allowed_redirect(&archive, &asset) && !allowed_redirect(&archive, &bridge));
        for invalid in [
            "http://github.com/Orivelle-Labs/Vesivo/releases/download/v2.3.4/latest.json",
            "https://github.com/Other/Vesivo/releases/download/v2.3.4/latest.json",
            "https://release-assets.githubusercontent.com.example.org/github-production-release-asset/1",
            "https://objects.githubusercontent.com/other/1",
        ] {
            assert!(!allowed_redirect(&start, &Url::parse(invalid).unwrap()));
            assert!(!allowed_redirect(&next, &Url::parse(invalid).unwrap()));
        }
    }
    fn published(tag: &str) -> Value {
        let (sample, doc) = fixture();
        let manifest = serde_json::to_vec(&doc).unwrap();
        let body = sample["body"].as_str().unwrap().as_bytes();
        let asset = |name: &str, bytes: &[u8]| {
            json!({
                "name": name, "state":"uploaded", "size":bytes.len(),
                "digest":format!("sha256:{:x}",Sha256::digest(bytes)),
                "browser_download_url":format!("https://github.com{ASSETS}{tag}/{name}")
            })
        };
        let name = if tag.starts_with("v1.1.") {
            "latest.json"
        } else {
            "release.json"
        };
        json!({"tag_name":tag,"draft":false,"prerelease":false,"assets":[
            asset(name,&manifest),asset(&format!("Vesivo-{tag}-macos-arm64.app.tar.gz"),body)
        ]})
    }
    fn page(entries: Value, more: bool) -> NativeResult<Fetched> {
        Ok(Fetched {
            bytes: serde_json::to_vec(&entries).unwrap(),
            more,
        })
    }
    async fn simulate(
        current: &str,
        pages: Vec<NativeResult<Fetched>>,
    ) -> (NativeResult<Option<Candidate>>, Vec<String>) {
        let mut requests = Vec::new();
        let mut entries = pages.into_iter();
        let result = discover(current, |url, limit| {
            if url.starts_with(RELEASES) {
                assert_eq!(
                    url,
                    format!("{RELEASES}?per_page=100&page={}", requests.len() + 1)
                );
                assert_eq!(limit, PAGE_LIMIT);
            } else {
                assert!(url.starts_with(&format!("https://github.com{ASSETS}v")));
                assert_eq!(limit, MANIFEST_LIMIT);
            }
            requests.push(url);
            std::future::ready(entries.next().expect("unexpected network attempt"))
        })
        .await;
        (result, requests)
    }
    #[tokio::test]
    async fn complete_stable_history_precedes_manifest_and_archive_digest_checks() {
        let (sample, doc) = fixture();
        let mut pages = vec![
            json!({"tag_name":"v2.4.0","draft":false,"prerelease":false}),
            published("v2.3.1"),
            published("v2.3.3"),
            json!({"tag_name":"v2.3.5","draft":true,"prerelease":false}),
            json!({"tag_name":"v2.3.6","draft":false,"prerelease":true}),
        ];
        pages.resize(
            PAGE_SIZE,
            json!({"tag_name":"v2.03.7","draft":false,"prerelease":false}),
        );
        let (result, calls) = simulate(
            "2.3.1",
            vec![
                page(json!(pages), true),
                page(json!([published("v2.3.4")]), false),
                page(doc.clone(), false),
            ],
        )
        .await;
        let c = result.unwrap().unwrap();
        assert_eq!(c.version, "2.3.4");
        assert_eq!(calls.len(), 3);
        assert_eq!(
            calls[2],
            format!("https://github.com{ASSETS}v2.3.4/release.json")
        );
        c.verify(
            &public_key(sample["publicKey"].as_str().unwrap()).unwrap(),
            sample["body"].as_str().unwrap().as_bytes(),
        )
        .unwrap();
        // A larger numeric patch wins even if listed first. It must not be
        // replaced by the older signed fixture served from that tag.
        for (current, tags, want) in [
            (
                "1.1.0",
                vec!["v1.2.0", "v1.1.9", "v1.1.11"],
                "v1.1.11/latest.json",
            ),
            (
                "1.1.1",
                vec!["v1.3.0", "v1.2.4", "v1.2.0"],
                "v1.2.4/release.json",
            ),
            ("1.1.0", vec!["v1.0.0", "v1.2.0"], "v1.2.0/release.json"),
            ("1.2.0", vec!["v1.1.0", "v1.2.1"], "v1.2.1/release.json"),
            ("1.9.4", vec!["v1.10.0", "v1.9.3"], "v1.10.0/release.json"),
        ] {
            let mut tags = tags.into_iter().map(published).collect::<Vec<_>>();
            tags.push(published(&format!("v{current}")));
            let (result, calls) = simulate(
                current,
                vec![page(json!(tags), false), page(doc.clone(), false)],
            )
            .await;
            assert!(result.is_err());
            assert_eq!(calls[1], format!("https://github.com{ASSETS}{want}"));
        }
    }

    #[tokio::test]
    async fn discovery_rejects_unavailable_incomplete_or_unverified_releases() {
        let target = published("v2.3.4");
        let current = published("v2.2.0");
        let (sample, doc) = fixture();
        let (result, calls) = simulate("2.3.4", vec![page(json!([current, target]), false)]).await;
        assert!(result.unwrap().is_none());
        assert_eq!(calls.len(), 1);
        for entries in [
            vec![Err(error(NETWORK))],
            vec![page(json!({"message":"API rate limit exceeded"}), false)],
            vec![page(json!([current]), true)],
            vec![page(json!([target]), false)],
            vec![page(json!([current, current, target]), false)],
            vec![page(json!([current, published("v2.4.0")]), false)],
            vec![
                page(json!([current, target]), false),
                page(json!({"changed":true}), false),
            ],
            vec![
                page(
                    json!(vec![
                        json!({"draft":true,"tag_name":"test","prerelease":false});
                        PAGE_SIZE
                    ]),
                    true,
                ),
                Err(error(NETWORK)),
            ],
            vec![
                page(
                    json!(vec![
                        json!({"draft":true,"tag_name":"test","prerelease":false});
                        PAGE_SIZE
                    ]),
                    true,
                ),
                page(json!([]), false),
            ],
        ] {
            assert!(simulate("2.2.0", entries).await.0.is_err());
        }
        for (field, bad) in [
            ("state", json!("failed")),
            ("digest", json!(null)),
            ("size", json!(LIMIT + 1)),
            (
                "browser_download_url",
                json!("https://github.com/untrusted/archive"),
            ),
        ] {
            let mut bad_target = target.clone();
            bad_target["assets"][1][field] = bad;
            let (result, calls) =
                simulate("2.2.0", vec![page(json!([current, bad_target]), false)]).await;
            assert!(result.is_err());
            assert_eq!(calls.len(), 1);
        }
        let mut changed = target;
        changed["assets"][1]["digest"] = json!(format!("sha256:{}", "00".repeat(32)));
        let c = simulate(
            "2.2.0",
            vec![page(json!([current, changed]), false), page(doc, false)],
        )
        .await
        .0
        .unwrap()
        .unwrap();
        assert!(
            c.verify(
                &public_key(sample["publicKey"].as_str().unwrap()).unwrap(),
                sample["body"].as_str().unwrap().as_bytes()
            )
            .is_err()
        );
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
        assert!(!valid("update.check", json!({"url":RELEASES})));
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
