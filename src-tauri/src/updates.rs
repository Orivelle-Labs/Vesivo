// Only the release builder may put trust material into the compiled config.
// The renderer never supplies a URL, a key, a filename or an installer command.
use crate::{
    HostState, Services,
    protocol::{NativeError, NativeResult, ProductRequest},
};
use minisign_verify::PublicKey;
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

#[path = "update_handoff.rs"]
mod handoff;
#[path = "update_install.rs"]
mod install;
pub(crate) use install::Activation;

pub(crate) const BRIDGE_REQUIRED: &str =
    "请先安装并打开 Vesivo 1.1.0，完成数据接管后再安装当前版本。";
const BRIDGE_PAGE: &str = "https://github.com/Orivelle-Labs/Vesivo/releases/tag/v1.1.0";
const CURRENT: &str = env!("CARGO_PKG_VERSION");
const CONFIG: &str = include_str!("../../config/release.json");
#[path = "update_manifest.rs"]
mod manifest;
#[cfg(test)]
use manifest::channel::{MANIFEST_LIMIT, PAGE_LIMIT, PAGE_SIZE, RELEASES};
pub(crate) use manifest::version;
use manifest::{
    INVALID,
    channel::{
        ASSETS, Candidate, Discovery, Fetched, LIMIT, Target, discover, manifest_name, online_hop,
        public_key,
    },
    error, valid,
};
#[cfg(test)]
const TARGET: &str = "darwin-aarch64";
const BUSY: &str = "另一项更新操作正在进行，请等待它结束。";
const STORAGE: &str = "无法安全保存更新，请检查磁盘空间和应用目录权限。";
const CANCELLED: &str = "下载已取消。";
const NETWORK: &str = "无法连接更新服务，请稍后重试。";

fn network_error() -> NativeError {
    NativeError::new("network", NETWORK)
}

async fn open_release_page(page: String) -> Result<(), ()> {
    tauri::async_runtime::spawn_blocking(move || {
        std::process::Command::new("/usr/bin/open")
            .arg(page)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
            .then_some(())
            .ok_or(())
    })
    .await
    .map_err(|_| ())?
}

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
        "open" => open_release_page(BRIDGE_PAGE.into()).await,
        "quit" => {
            crate::graceful_quit(app.clone());
            Ok(())
        }
        _ => Err(()),
    }
}

fn io<T>(r: std::io::Result<T>) -> NativeResult<T> {
    r.map_err(|_| error(STORAGE))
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
impl Candidate {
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
    (name == manifest_name(target) || name == Target::Mac.filename(tag))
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
    progress: impl FnMut(u64, Option<u64>),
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
        .map_err(|_| network_error())?;
    let response = client.get(url).send().await.map_err(|_| network_error())?;
    read_response(response, limit, progress).await
}

async fn read_response(
    mut response: reqwest::Response,
    limit: u64,
    mut progress: impl FnMut(u64, Option<u64>),
) -> NativeResult<Fetched> {
    if response.status() != 200 {
        return Err(network_error());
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
    while let Some(chunk) = response.chunk().await.map_err(|_| network_error())? {
        valid(data.len().saturating_add(chunk.len()) as u64 <= limit)?;
        data.extend_from_slice(&chunk);
        if data.len() >= next {
            progress(data.len() as u64, total);
            next = data.len() + 256 * 1024;
        }
    }
    let received = data.len() as u64;
    valid(received > 0 && total.is_none_or(|n| n == received))?;
    // At EOF the size is known even without a Content-Length header.
    progress(received, Some(received));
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
    discovery: tokio::sync::Mutex<Discovery>,
    downloads: Mutex<Downloads>,
}
fn view(status: &str, target: Option<&str>) -> Value {
    json!({"status":status,"currentVersion":CURRENT,"version":target})
}

impl Discovery {
    fn checked(&mut self, root: &Path, key: &PublicKey) -> Value {
        match self {
            Self::Current => view("current", None),
            Self::Major(target) => view("major", Some(target)),
            Self::Package(candidate) => {
                if let Ok(bytes) = candidate.cached(root, key) {
                    candidate.digest = Some(Sha256::digest(&bytes).into());
                }
                view(
                    if candidate.digest.is_some() {
                        "verified"
                    } else {
                        "available"
                    },
                    Some(&candidate.version),
                )
            }
        }
    }

    fn notes_page(&self, current: &str, params: &Value) -> NativeResult<String> {
        let Self::Major(target) = self else {
            return Err(error(INVALID));
        };
        valid(
            params["version"] == *target
                && params["confirm"] == true
                && version(target)?[0] == version(current)?[0] + 1,
        )?;
        Ok(format!(
            "https://github.com/Orivelle-Labs/Vesivo/releases/tag/v{target}"
        ))
    }

    fn package(&mut self, current: &str, params: &Value) -> NativeResult<&mut Candidate> {
        let Self::Package(candidate) = self else {
            return Err(error(INVALID));
        };
        valid(
            params["version"] == candidate.version
                && params["confirm"] == true
                && online_hop(version(current)?, version(&candidate.version)?),
        )?;
        Ok(candidate)
    }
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
        let mut slot = self.discovery.try_lock().map_err(|_| error(BUSY))?;
        // Invalidate any prior consent target even if rechecking fails.
        if r.method == "update.check" {
            *slot = Discovery::Current;
        }
        crate::takeover::registered(&services.data_dir, CURRENT)?;
        let root = services.data_dir.join("updates");
        private_dir(&root)?;
        if r.method == "update.check" {
            let lookup = discover(CURRENT, Target::Mac, |url, limit| async move {
                get(&url, limit, 20, |_, _| {}).await
            });
            *slot = tokio::time::timeout(Duration::from_secs(40), lookup)
                .await
                .map_err(|_| network_error())??;
            return Ok(slot.checked(&root, &key));
        }
        if r.method == "update.openNotes" {
            let page = slot.notes_page(CURRENT, params)?;
            open_release_page(page)
                .await
                .map_err(|_| error("无法打开官方升级说明，请稍后重试。"))?;
            return Ok(view("major", params["version"].as_str()));
        }
        let c = slot.package(CURRENT, params)?;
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
        handoff::install(app, services, &r.request_id, root, bytes, c.version.clone()).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::validate_request;

    #[tokio::test]
    async fn streamed_download_reports_a_total_only_at_eof() {
        let source = reqwest::Response::from(tauri::http::Response::new("test"));
        let body = reqwest::Body::wrap_stream(source.bytes_stream());
        let response = reqwest::Response::from(tauri::http::Response::new(body));
        assert_eq!(response.content_length(), None);
        let mut events = Vec::new();
        let fetched = read_response(response, 4, |n, total| events.push((n, total)))
            .await
            .unwrap();
        assert_eq!(fetched.bytes, b"test");
        assert_eq!(events, [(4, None), (4, Some(4))]);
    }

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
    ) -> (NativeResult<Discovery>, Vec<String>) {
        let mut requests = Vec::new();
        let mut entries = pages.into_iter();
        let result = discover(current, Target::Mac, |url, limit| {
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
        let Discovery::Package(c) = result.unwrap() else {
            panic!("expected signed package")
        };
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
                "1.0.0",
                vec!["v2.0.0", "v1.2.0", "v1.1.1", "v1.1.0"],
                "v1.1.0/latest.json",
            ),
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
            (
                "1.2.0",
                vec!["v1.1.0", "v1.2.1", "v1.3.5", "v2.0.0"],
                "v1.2.1/release.json",
            ),
            (
                "1.2.9",
                vec!["v1.3.2", "v2.0.1", "v1.3.10"],
                "v1.3.10/release.json",
            ),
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
        assert!(matches!(result.unwrap(), Discovery::Current));
        assert_eq!(calls.len(), 1);
        for entries in [
            vec![Err(network_error())],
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
                Err(network_error()),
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
        .unwrap();
        let Discovery::Package(c) = c else {
            panic!("expected signed package")
        };
        assert!(
            c.verify(
                &public_key(sample["publicKey"].as_str().unwrap()).unwrap(),
                sample["body"].as_str().unwrap().as_bytes()
            )
            .is_err()
        );
    }

    #[tokio::test]
    async fn major_notes_are_pinned_to_the_discovered_tag_and_never_become_a_package() {
        let here = "1.2.17";
        let mut first = vec![
            published("v3.0.1"),
            published("v2.1.9"),
            json!({"tag_name":"v2.1.11","draft":true,"prerelease":false}),
            json!({"tag_name":"v2.2.0","draft":false,"prerelease":true}),
            json!({"tag_name":"v2.3.5-rc.1","draft":false,"prerelease":false}),
        ];
        first.resize(
            PAGE_SIZE,
            json!({"tag_name":"v2.01.11","draft":false,"prerelease":false}),
        );
        let last = json!([published("v1.2.17"), {
            "tag_name":"v2.1.10","draft":false,"prerelease":false,
            "html_url":"https://example.invalid/never-use-release-links"
        }]);
        let (result, calls) =
            simulate(here, vec![page(json!(first), true), page(last, false)]).await;
        assert_eq!(calls.len(), 2);
        assert!(calls.iter().all(|url| url.starts_with(RELEASES)));
        let mut offer = result.unwrap();
        let (sample, doc) = fixture();
        let key = public_key(sample["publicKey"].as_str().unwrap()).unwrap();
        let dir = scratch();
        fs::write(dir.join("update.tar.gz"), sample["body"].as_str().unwrap()).unwrap();
        assert_eq!(offer.checked(&dir, &key), view("major", Some("2.1.10")));
        let params = json!({"version":"2.1.10","confirm":true});
        assert_eq!(
            offer.notes_page(here, &params).unwrap(),
            "https://github.com/Orivelle-Labs/Vesivo/releases/tag/v2.1.10"
        );
        assert!(offer.package(here, &params).is_err());
        assert!(
            offer
                .notes_page(here, &json!({"version":"2.1.9","confirm":true}))
                .is_err()
        );
        assert!(
            offer
                .notes_page(here, &json!({"version":"2.1.10","confirm":false}))
                .is_err()
        );
        assert!(offer.notes_page("2.0.0", &params).is_err());
        assert!(Discovery::Current.notes_page(here, &params).is_err());
        for target in ["2.1.10?query", "2.01.10", "3.0.0", "../2.1.10"] {
            let stale = Discovery::Major(target.to_owned());
            assert!(
                stale
                    .notes_page(here, &json!({"version":target,"confirm":true}))
                    .is_err()
            );
        }

        // Even a valid signature and a verified cache cannot authorize a
        // package from another major or across a missing intermediate minor.
        let candidate = Candidate::parse(&serde_json::to_vec(&doc).unwrap(), "2.3.3")
            .unwrap()
            .unwrap();
        let mut cached = Discovery::Package(Box::new(candidate));
        let consent = json!({"version":"2.3.4","confirm":true});
        assert_eq!(cached.checked(&dir, &key), view("verified", Some("2.3.4")));
        assert!(cached.notes_page(here, &consent).is_err());
        assert!(cached.package(here, &consent).is_err());
        assert!(cached.package("2.1.9", &consent).is_err());
        assert!(cached.package("2.2.0", &consent).is_ok());
        fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn missing_steps_are_distinct_from_current_and_transport_failure() {
        let here = published("v1.2.17");
        for (current, entries) in [
            (
                "1.0.0",
                json!([
                    published("v1.0.0"),
                    published("v1.1.1"),
                    published("v2.0.0")
                ]),
            ),
            ("1.1.0", json!([published("v1.1.0"), published("v2.0.0")])),
            (
                "1.2.17",
                json!([here, published("v1.4.1"), published("v2.0.0")]),
            ),
            ("1.2.17", json!([here, published("v3.0.0")])),
        ] {
            let (result, calls) = simulate(current, vec![page(entries, false)]).await;
            let e = result.err().unwrap();
            assert_eq!(
                (e.kind, e.message),
                ("unsupported", manifest::channel::MISSING_HOP)
            );
            assert_eq!(calls.len(), 1);
        }
        let only_preview = json!([here,
            {"tag_name":"v2.0.0","draft":false,"prerelease":true},
            {"tag_name":"v2.0.1","draft":true,"prerelease":false}
        ]);
        assert!(matches!(
            simulate("1.2.17", vec![page(only_preview, false)]).await.0,
            Ok(Discovery::Current)
        ));
        let incomplete = page(json!([published("v2.0.0")]), false);
        let (result, _) = simulate("1.2.17", vec![incomplete]).await;
        assert_eq!(result.err().unwrap().kind, "protocol");
        let (result, _) = simulate("1.2.17", vec![Err(network_error())]).await;
        let e = result.err().unwrap();
        assert_eq!((e.kind, e.message), ("network", NETWORK));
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
        for m in ["update.download", "update.install", "update.openNotes"] {
            assert!(valid(m, json!({"version":"1.0.1","confirm":true})));
            assert!(!valid(m, json!({"version":"1.0.1","confirm":false})));
            assert!(!valid(
                m,
                json!({"version":"1.0.1","confirm":true,"path":"file"})
            ));
            assert!(!valid(m, json!({"version":"1.0.01","confirm":true})));
            assert!(!valid(
                m,
                json!({"version":"2.0.0","confirm":true,"url":RELEASES})
            ));
            assert!(!valid(m, json!({"version":"2.0.0/../../x","confirm":true})));
        }
        assert!(!valid("runtime.prepareUpdate", json!({})));
        assert!(!valid(
            "runtime.cancelUpdate",
            json!({"prepareId":"native-first"})
        ));
    }
}
