//! Windows engineering builds use the same embedded v5 resource manifest.
//! Only the two executable locations and their trust checks differ from macOS.
use super::{
    Asset, Assets, CLI_LOCK, MANIFEST, NativeResult, RELEASE_CONFIG, resource_failure, valid_hex,
    verify_compiled_resource, verify_inventory,
};
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs::OpenOptions,
    io::Read,
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};
use vesivo_core::platform;
use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ};

const PINS: &str = include_str!("../../../config/windows-assets.json");
const LUCIDE: &[u8] = include_bytes!("../../../client/licenses/lucide.LICENSE");
const CLI: &str = "cli/lark-cli.exe";
const HELPER: &str = "worker/vesivo-worker.exe";
const CLI_LICENSE: &str = "licenses/lark-cli-LICENSE";
const LUCIDE_LICENSE: &str = "licenses/lucide-LICENSE";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WindowsManifest {
    schema_version: u32,
    phase: u32,
    platform: String,
    cli_version: String,
    files: [Asset; 4],
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn checked_manifest(text: &str) -> NativeResult<WindowsManifest> {
    let pins: Value = serde_json::from_str(PINS).map_err(|_| resource_failure())?;
    let cli: Value = serde_json::from_str(CLI_LOCK).map_err(|_| resource_failure())?;
    let manifest: WindowsManifest = serde_json::from_str(text).map_err(|_| resource_failure())?;
    if manifest.schema_version != 5
        || manifest.phase != 4
        || manifest.platform != "windows-x86_64"
        || cli["version"] != manifest.cli_version
        || cli["tag"] != format!("v{}", manifest.cli_version)
        || pins["cliLockSha256"] != digest(CLI_LOCK.replace("\r\n", "\n").as_bytes())
    {
        return Err(resource_failure());
    }
    let mut names = HashSet::new();
    for asset in &manifest.files {
        let path = asset.path.as_str();
        let pinned = match path {
            CLI => pins["binarySha256"] == asset.sha256,
            HELPER => true, // The host embeds the build's worker hash in MANIFEST.
            CLI_LICENSE => pins["licenseSha256"] == asset.sha256,
            LUCIDE_LICENSE => digest(LUCIDE) == asset.sha256,
            _ => false,
        };
        if !pinned
            || !valid_hex(&asset.sha256, 64)
            || !names.insert(path)
            || asset.executable != matches!(path, CLI | HELPER)
        {
            return Err(resource_failure());
        }
    }
    Ok(manifest)
}

fn check_file(path: &Path, expected: &str) -> NativeResult<()> {
    let identity = platform::path_id(path).map_err(|_| resource_failure())?;
    let file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|_| resource_failure())?;
    let meta = file.metadata().map_err(|_| resource_failure())?;
    if !meta.is_file()
        || !(1..=512 * 1024 * 1024).contains(&meta.len())
        || platform::file_id(&file).map_err(|_| resource_failure())? != identity
    {
        return Err(resource_failure());
    }
    let mut hash = Sha256::new();
    let bytes =
        std::io::copy(&mut file.take(meta.len() + 1), &mut hash).map_err(|_| resource_failure())?;
    if bytes != meta.len() || format!("{:x}", hash.finalize()) != expected {
        return Err(resource_failure());
    }
    Ok(())
}

fn verify_payload(root: &Path, manifest: &str) -> NativeResult<()> {
    let entries = checked_manifest(manifest)?;
    verify_inventory(
        root,
        &entries.files.iter().map(|a| a.path.clone()).collect(),
    )?;
    platform::path_id(root.join("manifest.json")).map_err(|_| resource_failure())?;
    verify_compiled_resource(root, "manifest.json", MANIFEST)?;
    for entry in entries.files {
        check_file(&root.join(entry.path), &entry.sha256)?;
    }
    Ok(())
}

pub(super) fn v5_assets(root: &Path, manifest: &str) -> NativeResult<(Assets, PathBuf)> {
    let config: Value = serde_json::from_str(RELEASE_CONFIG).map_err(|_| resource_failure())?;
    let exe = std::env::current_exe().map_err(|_| resource_failure())?;
    let expected = exe.parent().ok_or_else(resource_failure)?.join("resources");
    if manifest != MANIFEST
        || config["version"] != env!("CARGO_PKG_VERSION")
        || config["resourceProtocolVersion"] != 5
        || config["bundleIdentifier"] != "app.vesivo.client"
        || config["updateMode"] != "manual"
        || platform::path_id(root).map_err(|_| resource_failure())?
            != platform::path_id(&expected).map_err(|_| resource_failure())?
    {
        return Err(resource_failure());
    }
    verify_payload(root, manifest)?;
    Ok((
        Assets {
            cli: root.join(CLI),
            #[cfg(test)]
            node: PathBuf::new(),
            #[cfg(test)]
            worker: PathBuf::new(),
        },
        root.join(HELPER),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;

    #[test]
    fn staged_payload_matches_the_embedded_manifest() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("resources");
        assert!(verify_payload(&root, MANIFEST).is_ok());
    }

    #[test]
    fn only_the_locked_windows_payload_is_recognized() {
        let pins: Value = serde_json::from_str(PINS).unwrap();
        let cli: Value = serde_json::from_str(CLI_LOCK).unwrap();
        let source = json!({
            "schemaVersion":5, "phase":4, "platform":"windows-x86_64", "cliVersion":cli["version"],
            "files":[
                {"path":CLI,"sha256":pins["binarySha256"],"executable":true},
                {"path":HELPER,"sha256":"a".repeat(64),"executable":true},
                {"path":CLI_LICENSE,"sha256":pins["licenseSha256"]},
                {"path":LUCIDE_LICENSE,"sha256":digest(LUCIDE)}
            ]
        });
        assert!(checked_manifest(&source.to_string()).is_ok());
        for (key, value) in [
            ("/platform", json!("darwin-arm64")),
            ("/cliVersion", json!("0.0.0")),
            ("/files/0/sha256", json!("b".repeat(64))),
            ("/files/1/path", json!("../worker.exe")),
            ("/files/1/executable", json!(false)),
            ("/files/2", source["files"][3].clone()),
            ("/files/3/sha256", json!("f".repeat(64))),
        ] {
            let mut altered = source.clone();
            *altered.pointer_mut(key).unwrap() = value;
            assert!(checked_manifest(&altered.to_string()).is_err(), "{key}");
        }
    }

    #[test]
    fn worker_replacement_and_hard_links_fail_verification() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir(&root).unwrap();
        let worker = root.join("vesivo-worker.exe");
        fs::write(&worker, b"fixture").unwrap();
        let hash = digest(b"fixture");
        check_file(&worker, &hash).unwrap();
        fs::write(&worker, b"changed").unwrap();
        assert!(check_file(&worker, &hash).is_err());
        fs::hard_link(&worker, root.join("alias")).unwrap();
        assert!(check_file(&worker, &digest(b"changed")).is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
