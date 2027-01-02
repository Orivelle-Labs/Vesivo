//! Shared validation for published release metadata. An engineering build
//! still validates the IPC version field while network updates are disabled.
use crate::protocol::{NativeError, NativeResult};

pub(super) const INVALID: &str = "更新包、签名或版本校验失败，已停止更新。";
pub(super) fn error(message: &'static str) -> NativeError {
    NativeError::new("process", message)
}
pub(super) fn valid(b: bool) -> NativeResult<()> {
    if b { Ok(()) } else { Err(error(INVALID)) }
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

// All URL construction, release selection and signature checks are independent
// of the transport. The Windows application only compiles the IPC version
// validator above. Its offline tests use this exact macOS reader.
#[cfg(any(not(windows), test))]
pub(super) mod channel {
    use super::{INVALID, NativeError, NativeResult, error, valid, version};
    use base64::{Engine, engine::general_purpose::STANDARD};
    use minisign_verify::{PublicKey, Signature};
    use serde::Deserialize;
    use sha2::{Digest, Sha256};

    pub(crate) const RELEASES: &str = "https://api.github.com/repos/Orivelle-Labs/Vesivo/releases";
    pub(crate) const ASSETS: &str = "/Orivelle-Labs/Vesivo/releases/download/";
    pub(crate) const LIMIT: u64 = 512 * 1024 * 1024;
    pub(crate) const MISSING_HOP: &str = "缺少升级所需的中间版本，无法跳过。请稍后重新检查。";

    fn incomplete_history() -> NativeError {
        NativeError::new("protocol", "无法核对完整的正式版本记录，请稍后重新检查。")
    }

    #[derive(Clone, Copy)]
    pub(crate) enum Target {
        Mac,
        Windows,
    }

    impl Target {
        pub(crate) fn filename(self, tag: &str) -> String {
            match self {
                Self::Mac => format!("Vesivo-{tag}-macos-arm64.app.tar.gz"),
                Self::Windows => format!("Vesivo-{tag}-windows-x86_64-setup.exe"),
            }
        }
    }

    pub(crate) fn public_key(raw: &str) -> NativeResult<PublicKey> {
        let data = STANDARD.decode(raw).map_err(|_| error(INVALID))?;
        PublicKey::decode(std::str::from_utf8(&data).map_err(|_| error(INVALID))?)
            .map_err(|_| error(INVALID))
    }

    // A shared version alone cannot distinguish two packages signed by the
    // same key. Bind each one to its own authenticated Tauri file comment.
    fn signature(encoded: &str, expected: &str, filename: Option<&str>) -> NativeResult<Signature> {
        valid(encoded.len() <= 16384)?;
        let raw = STANDARD.decode(encoded).map_err(|_| error(INVALID))?;
        let text = std::str::from_utf8(&raw).map_err(|_| error(INVALID))?;
        valid(text.lines().count() == 4)?;
        let sig = Signature::decode(text).map_err(|_| error(INVALID))?;
        let fields = sig.trusted_comment().split('\t');
        valid(
            fields
                .clone()
                .filter_map(|s| s.strip_prefix("version:"))
                .eq([expected]),
        )?;
        if let Some(name) = filename {
            valid(fields.filter_map(|s| s.strip_prefix("file:")).eq([name]))?;
        }
        Ok(sig)
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Manifest {
        version: String,
        platforms: Platforms,
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Platforms {
        #[serde(rename = "darwin-aarch64")]
        mac: Entry,
        #[serde(rename = "windows-x86_64")]
        windows: Option<Entry>,
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Entry {
        url: String,
        signature: String,
    }

    impl Entry {
        fn checked(self, target: Target, version: &str, shared: bool) -> NativeResult<Candidate> {
            let tag = format!("v{version}");
            let name = target.filename(&tag);
            valid(self.url == format!("https://github.com{ASSETS}{tag}/{name}"))?;
            let sig = signature(&self.signature, version, shared.then_some(name.as_str()))?;
            Ok(Candidate {
                version: version.into(),
                url: self.url,
                sig,
                advertised: None,
                digest: None,
            })
        }
    }

    pub(crate) struct Candidate {
        pub(crate) version: String,
        pub(crate) url: String,
        sig: Signature,
        advertised: Option<Fingerprint>,
        pub(crate) digest: Option<[u8; 32]>,
    }

    impl Candidate {
        #[cfg(test)]
        pub(crate) fn parse(bytes: &[u8], current: &str) -> NativeResult<Option<Self>> {
            Self::for_target(bytes, current, Target::Mac)
        }

        pub(super) fn for_target(
            bytes: &[u8],
            current: &str,
            platform: Target,
        ) -> NativeResult<Option<Self>> {
            valid(bytes.len() as u64 <= MANIFEST_LIMIT)?;
            // Derived structs reject duplicate and unknown fields, but also
            // accept positional arrays. Require actual JSON objects at every level.
            let shape: serde_json::Value =
                serde_json::from_slice(bytes).map_err(|_| error(INVALID))?;
            valid(
                shape["platforms"]
                    .as_object()
                    .is_some_and(|entries| entries.values().all(serde_json::Value::is_object)),
            )?;
            let doc: Manifest = serde_json::from_slice(bytes).map_err(|_| error(INVALID))?;
            let target = version(&doc.version)?;
            if target <= version(current)? {
                return Ok(None);
            }
            let shared = doc.platforms.windows.is_some();
            valid(!shared || manifest_name(target) == "release.json")?;
            let mac = doc
                .platforms
                .mac
                .checked(Target::Mac, &doc.version, shared)?;
            let windows = doc
                .platforms
                .windows
                .map(|p| p.checked(Target::Windows, &doc.version, true))
                .transpose()?;
            Ok(Some(match platform {
                Target::Mac => mac,
                Target::Windows => windows.ok_or_else(|| error(INVALID))?,
            }))
        }
        pub(crate) fn verify(&self, key: &PublicKey, bytes: &[u8]) -> NativeResult<[u8; 32]> {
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
    }

    pub(crate) const PAGE_SIZE: usize = 100;
    const MAX_PAGES: usize = 100;
    pub(crate) const PAGE_LIMIT: u64 = 16 * 1024 * 1024;
    pub(crate) const MANIFEST_LIMIT: u64 = 65536;
    type Version = [u64; 3];

    // The original installer always used the exact 1.1.0 bridge. Existing
    // transaction recovery must stay independent of today's online channel.
    pub(crate) fn valid_transition(from: Version, to: Version) -> bool {
        if from == [1, 0, 0] {
            return to == [1, 1, 0];
        }
        from >= [1, 1, 0] && to > from
    }

    pub(crate) fn online_hop(from: Version, to: Version) -> bool {
        valid_transition(from, to) && to[0] == from[0] && to[1] <= from[1] + 1
    }

    #[derive(Default)]
    pub(crate) enum Discovery {
        #[default]
        Current,
        // A release tag is enough to show the official notes. This variant
        // cannot hold a manifest, a cached package or an installable URL.
        Major(String),
        Package(Box<Candidate>),
    }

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
                *byte =
                    u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).map_err(|_| error(INVALID))?;
            }
            Ok(Fingerprint {
                bytes: hit.size,
                sha256,
            })
        }
    }

    pub(crate) struct Fetched {
        pub(crate) bytes: Vec<u8>,
        pub(crate) more: bool,
    }

    pub(crate) fn manifest_name(target: Version) -> &'static str {
        if target >= [1, 2, 0] {
            "release.json"
        } else {
            "latest.json"
        }
    }

    // Never trust pagination links, release redirects or asset names as destinations.
    // A short page with a next link, an interrupted traversal or a missing hop is a
    // failed check, not evidence that the local installation is up to date.
    pub(crate) async fn discover<F, Fut>(
        current: &str,
        platform: Target,
        mut fetch: F,
    ) -> NativeResult<Discovery>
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
            valid(result.bytes.len() as u64 <= PAGE_LIMIT)?;
            let entries: Vec<Release> =
                serde_json::from_slice(&result.bytes).map_err(|_| incomplete_history())?;
            let count = entries.len();
            if count > PAGE_SIZE
                || (expected_next && count == 0)
                || (count < PAGE_SIZE && result.more)
                || (count == PAGE_SIZE && page == MAX_PAGES)
            {
                return Err(incomplete_history());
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
                    return Err(incomplete_history());
                }
            }
            if count < PAGE_SIZE {
                break;
            }
            expected_next = result.more;
        }
        if !releases.contains_key(&here) {
            return Err(incomplete_history());
        }
        let selected = [here[1], here[1] + 1].into_iter().find_map(|minor| {
            releases
                .iter()
                .rev()
                .find(|&(&v, _)| v[1] == minor && online_hop(here, v))
        });
        let Some((&target, release)) = selected else {
            let mut newer =
                releases.range((std::ops::Bound::Excluded(here), std::ops::Bound::Unbounded));
            let Some((&first, release)) = newer.next() else {
                return Ok(Discovery::Current);
            };
            // Never hide a missing intermediate minor behind a newer major.
            // Even for notes, do not skip an entire major or the old handover.
            if here < [1, 2, 0] || first[0] != here[0] + 1 {
                return Err(NativeError::new("unsupported", MISSING_HOP));
            }
            let latest = newer
                .take_while(|(v, _)| v[0] == first[0])
                .last()
                .map_or(release, |(_, r)| r);
            return Ok(Discovery::Major(latest.tag_name[1..].to_owned()));
        };
        let name = manifest_name(target);
        let tag = &release.tag_name;
        let manifest = release.fingerprint(name, MANIFEST_LIMIT)?;
        let archive = release.fingerprint(&platform.filename(tag), LIMIT)?;
        let result = fetch(
            format!("https://github.com{ASSETS}{tag}/{name}"),
            MANIFEST_LIMIT,
        )
        .await?;
        valid(
            !result.more
                && manifest.matches(result.bytes.len(), Sha256::digest(&result.bytes).into()),
        )?;
        let mut candidate = Candidate::for_target(&result.bytes, current, platform)?
            .ok_or_else(|| error(INVALID))?;
        valid(candidate.version == tag[1..])?;
        candidate.advertised = Some(archive);
        Ok(Discovery::Package(Box::new(candidate)))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_three_canonical_numbers_are_versions() {
        assert_eq!(super::version("1.2.10").unwrap(), [1, 2, 10]);
        for raw in [
            "",
            "1.02.3",
            "1.2",
            "1.2.0.0",
            "1.-3.0",
            "v1.2.3",
            "1.2.3-rc.1",
            "1.2.12345678901",
        ] {
            assert!(super::version(raw).is_err());
        }
    }

    use super::{
        NativeResult,
        channel::{
            ASSETS, Candidate, Discovery, Fetched, MANIFEST_LIMIT, PAGE_LIMIT, RELEASES, Target,
            discover, public_key,
        },
    };
    use base64::{Engine, engine::general_purpose::STANDARD};
    use serde_json::{Value, json};

    const BRIDGE: &str = "1.2.99";
    const MAC: &str = "darwin-aarch64";
    const WINDOWS: &str = "windows-x86_64";

    // The supplied bytes are the entire transport. An unexpected URL, a
    // third request or a fallback to another asset fails the rehearsal.
    async fn select(fixture: &Value, platform: Target) -> NativeResult<Candidate> {
        let mut count = 0;
        let Discovery::Package(candidate) = discover(BRIDGE, platform, |url, limit| {
            count += 1;
            let bytes = match count {
                1 => {
                    assert_eq!(url, format!("{RELEASES}?per_page=100&page=1"));
                    assert_eq!(limit, PAGE_LIMIT);
                    serde_json::to_vec(&fixture["releases"]).unwrap()
                }
                2 => {
                    assert_eq!(
                        url,
                        format!("https://github.com{ASSETS}v1.3.0/release.json")
                    );
                    assert_eq!(limit, MANIFEST_LIMIT);
                    fixture["manifest"].as_str().unwrap().as_bytes().to_owned()
                }
                _ => panic!("unexpected release request"),
            };
            std::future::ready(Ok(Fetched { bytes, more: false }))
        })
        .await?
        else {
            return Err(super::error(super::INVALID));
        };
        assert_eq!(count, 2);
        assert_eq!(candidate.version, "1.3.0");
        Ok(*candidate)
    }

    async fn exercise(fixture: &Value, setup: &mut [u8]) {
        let key = public_key(fixture["publicKey"].as_str().unwrap()).unwrap();
        let mac = select(fixture, Target::Mac).await.unwrap();
        let windows = select(fixture, Target::Windows).await.unwrap();
        let archive = fixture["mac"].as_str().unwrap().as_bytes();
        assert!(mac.url.ends_with("/Vesivo-v1.3.0-macos-arm64.app.tar.gz"));
        assert!(
            windows
                .url
                .ends_with("/Vesivo-v1.3.0-windows-x86_64-setup.exe")
        );
        mac.verify(&key, archive).unwrap();
        windows.verify(&key, setup).unwrap();
        assert!(mac.verify(&key, setup).is_err());
        assert!(windows.verify(&key, archive).is_err());
        *setup.last_mut().unwrap() ^= 1;
        assert!(windows.verify(&key, setup).is_err());
        *setup.last_mut().unwrap() ^= 1;

        for (index, target) in [(0, Target::Windows), (1, Target::Mac), (2, Target::Windows)] {
            let mut bad = fixture.clone();
            bad["releases"][1]["assets"]
                .as_array_mut()
                .unwrap()
                .remove(index);
            assert!(select(&bad, target).await.is_err());
        }
        let mut duplicate = fixture.clone();
        duplicate["releases"][1]["assets"]
            .as_array_mut()
            .unwrap()
            .push(fixture["releases"][1]["assets"][2].clone());
        assert!(select(&duplicate, Target::Windows).await.is_err());
        let mut bad = fixture.clone();
        bad["releases"][1]["assets"][2]["digest"] = json!(format!("sha256:{}", "00".repeat(32)));
        let candidate = select(&bad, Target::Windows).await.unwrap();
        assert!(candidate.verify(&key, setup).is_err());
        let mut changed = fixture.clone();
        changed["manifest"] = json!(format!("{}\n", fixture["manifest"].as_str().unwrap()));
        assert!(select(&changed, Target::Windows).await.is_err());

        let raw = fixture["manifest"].as_str().unwrap();
        let doc: Value = serde_json::from_str(raw).unwrap();
        let parse = |v: &Value, platform| {
            Candidate::for_target(&serde_json::to_vec(v).unwrap(), BRIDGE, platform)
        };
        assert!(
            Candidate::for_target(raw.as_bytes(), "1.3.0", Target::Windows)
                .unwrap()
                .is_none()
        );
        let mut bridge = doc.clone();
        bridge["platforms"].as_object_mut().unwrap().remove(WINDOWS);
        Candidate::parse(&serde_json::to_vec(&bridge).unwrap(), BRIDGE)
            .unwrap()
            .unwrap()
            .verify(&key, archive)
            .unwrap();
        assert!(parse(&bridge, Target::Windows).is_err());
        let mut swapped = doc.clone();
        swapped["platforms"][WINDOWS]["signature"] = doc["platforms"][MAC]["signature"].clone();
        swapped["platforms"][MAC]["signature"] = doc["platforms"][WINDOWS]["signature"].clone();
        for platform in [Target::Windows, Target::Mac] {
            assert!(parse(&swapped, platform).is_err());
            assert!(
                Candidate::for_target(raw.replace("1.3.0", "1.3.1").as_bytes(), BRIDGE, platform)
                    .is_err()
            );
        }
        let mut forged = doc.clone();
        let sig = &mut forged["platforms"][WINDOWS]["signature"];
        let text = String::from_utf8(STANDARD.decode(sig.as_str().unwrap()).unwrap()).unwrap();
        *sig = json!(STANDARD.encode(text.replace("timestamp:1700000000", "timestamp:1700000001")));
        let candidate = parse(&forged, Target::Windows).unwrap().unwrap();
        assert!(candidate.verify(&key, setup).is_err());
    }

    // stageBuild deliberately omits test resources. Read this offline sample
    // at test time so the real release-profile rehearsal can compile without it.
    fn sample() -> Value {
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../test/windows/release/dual-wire.json");
        serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap()
    }

    #[tokio::test]
    async fn shared_manifest_selects_only_the_matching_signed_package() {
        let fixture = sample();
        let mut setup = fixture["windows"].as_str().unwrap().as_bytes().to_vec();
        exercise(&fixture, &mut setup).await;
    }

    #[tokio::test]
    async fn a_major_without_a_known_package_format_is_only_a_notice() {
        for platform in [Target::Mac, Target::Windows] {
            let status = discover(BRIDGE, platform, |url, limit| {
                assert_eq!(url, format!("{RELEASES}?per_page=100&page=1"));
                assert_eq!(limit, PAGE_LIMIT);
                let tags = json!([
                    {"tag_name":"v2.0.0", "draft":false, "prerelease":false},
                    {"tag_name":format!("v{BRIDGE}"), "draft":false, "prerelease":false}
                ]);
                std::future::ready(Ok(Fetched {
                    bytes: serde_json::to_vec(&tags).unwrap(),
                    more: false,
                }))
            })
            .await
            .unwrap();
            assert!(matches!(status, Discovery::Major(v) if v == "2.0.0"));
        }
    }

    #[test]
    fn reject_ambiguous_or_unexpected_manifest_entries() {
        let fixture = sample();
        let raw = fixture["manifest"].as_str().unwrap();
        let doc: Value = serde_json::from_str(raw).unwrap();
        let reject = |bytes: &[u8]| {
            for platform in [Target::Mac, Target::Windows] {
                assert!(Candidate::for_target(bytes, BRIDGE, platform).is_err());
            }
        };
        let mut unknown = doc.clone();
        unknown["platforms"]["linux-x86_64"] = doc["platforms"][MAC].clone();
        reject(&serde_json::to_vec(&unknown).unwrap());
        let mut absent = doc.clone();
        absent["platforms"].as_object_mut().unwrap().remove(MAC);
        reject(&serde_json::to_vec(&absent).unwrap());
        for value in [
            Value::Null,
            json!({}),
            json!(["url", "signature"]),
            doc["platforms"][MAC].clone(),
        ] {
            let mut changed = doc.clone();
            changed["platforms"][WINDOWS] = value;
            reject(&serde_json::to_vec(&changed).unwrap());
        }
        reject(
            raw.replacen("github.com/", "example.invalid/", 1)
                .as_bytes(),
        );
        reject(
            raw.replace(
                "windows-x86_64-setup.exe",
                "windows-x86_64-setup.exe?mirror",
            )
            .as_bytes(),
        );
        reject(raw.replacen('{', r#"{"version":"1.3.0","#, 1).as_bytes());
        reject(&vec![b' '; MANIFEST_LIMIT as usize + 1]);
    }

    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "requires the disposable hosted NSIS rehearsal and its ephemeral signatures"]
    async fn signed_nsis_rehearsal() {
        use super::channel::LIMIT;
        use std::{env, fs::OpenOptions, io::Read, os::windows::fs::OpenOptionsExt, path::PathBuf};
        use vesivo_core::platform;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
        };
        assert_eq!(env!("CARGO_PKG_VERSION"), "1.3.0");
        assert_eq!(
            env::var("RUNNER_ENVIRONMENT").as_deref(),
            Ok("github-hosted")
        );
        assert_eq!(
            env::var("GITHUB_REPOSITORY").as_deref(),
            Ok("Orivelle-Labs/Vesivo")
        );
        let wire: Value =
            serde_json::from_str(&env::var("VESIVO_TEST_UPDATE_WIRE").unwrap()).unwrap();
        let path = PathBuf::from(env::var_os("VESIVO_TEST_INSTALLER").unwrap());
        assert!(
            path.is_absolute()
                && path.file_name().unwrap() == "Vesivo-v1.3.0-windows-x86_64-setup.exe"
        );
        let id = platform::path_id(&path).unwrap();
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .share_mode(FILE_SHARE_READ)
            .open(path)
            .unwrap();
        assert_eq!(platform::file_id(&file).unwrap(), id);
        let meta = file.metadata().unwrap();
        assert!(meta.is_file() && (1..=LIMIT).contains(&meta.len()));
        let mut bytes = Vec::with_capacity(meta.len() as usize);
        file.take(LIMIT + 1).read_to_end(&mut bytes).unwrap();
        assert!(bytes.len() as u64 == meta.len() && bytes.starts_with(b"MZ"));
        exercise(&wire, &mut bytes).await;
    }
}
