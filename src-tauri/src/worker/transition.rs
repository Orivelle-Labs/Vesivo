use super::*;
use std::{collections::HashSet, os::unix::fs::MetadataExt, process::Command};

pub(crate) const HELPER_ID: &str = "app.vesivo.client.worker";
pub(crate) const HELPER: &str = "Contents/Helpers/vesivo-worker";
const V5_FILES: [&str; 3] = [
    "cli/lark-cli",
    "licenses/lark-cli-LICENSE",
    "licenses/lucide-LICENSE",
];

fn require(ok: bool) -> NativeResult<()> {
    if ok { Ok(()) } else { Err(resource_failure()) }
}
fn check_file(path: &Path, exec: bool, sha: &str) -> NativeResult<()> {
    let meta = fs::symlink_metadata(path).map_err(|_| resource_failure())?;
    require(
        meta.is_file()
            && meta.nlink() == 1
            && meta.len() > 0
            && meta.len() <= 512 * 1024 * 1024
            && (meta.mode() & 0o111 != 0) == exec
            && valid_hex(sha, 64),
    )?;
    let mut f = fs::File::open(path).map_err(|_| resource_failure())?;
    let mut hash = Sha256::new();
    std::io::copy(&mut f, &mut hash).map_err(|_| resource_failure())?;
    require(format!("{:x}", hash.finalize()) == sha)
}
pub(crate) fn helper(cli: &Path) -> NativeResult<PathBuf> {
    let resources = cli
        .parent()
        .and_then(Path::parent)
        .ok_or_else(resource_failure)?;
    require(
        cli == resources.join("cli/lark-cli")
            && resources.canonicalize().map_err(|_| resource_failure())? == resources,
    )?;
    let path = if cfg!(debug_assertions) && !resources.ends_with("Contents/Resources/resources") {
        std::env::current_exe()
            .map_err(|_| resource_failure())?
            .parent()
            .ok_or_else(resource_failure)?
            .join("Helpers/vesivo-worker")
    } else {
        require(resources.ends_with("Contents/Resources/resources"))?;
        resources
            .ancestors()
            .nth(3)
            .ok_or_else(resource_failure)?
            .join(HELPER)
    };
    require(path.canonicalize().map_err(|_| resource_failure())? == path)?;
    let hash = option_env!("VESIVO_WORKER_SHA256").ok_or_else(resource_failure)?;
    check_file(&path, true, hash)?;
    let config: Value = serde_json::from_str(RELEASE_CONFIG).map_err(|_| resource_failure())?;
    let mut verify = Command::new("/usr/bin/codesign");
    verify.args(["--verify", "--strict"]);
    // Only an explicitly built offline engineering binary may be ad-hoc.
    // This decision and the final helper digest are compiled into the host.
    if config["distribution"] != "engineering-only" && config["version"] != "0.0.0" {
        let manifest: Value = serde_json::from_str(MANIFEST).map_err(|_| resource_failure())?;
        let pin = match manifest["schemaVersion"].as_u64() {
            Some(3) => &manifest["release"]["signingIdentitySha1"],
            Some(4 | 5) => &config["signing"]["certificateSha1"],
            _ => return Err(resource_failure()),
        }
        .as_str()
        .ok_or_else(resource_failure)?;
        require(valid_hex(pin, 40))?;
        verify.arg("-R").arg(format!(
            "=identifier \"{HELPER_ID}\" and certificate leaf = H\"{pin}\""
        ));
    } else {
        verify.arg("-R").arg(format!("=identifier \"{HELPER_ID}\""));
    }
    require(verify.arg(&path).output().is_ok_and(|o| o.status.success()))?;
    Ok(path)
}
fn exact(v: &Value, keys: &[&str]) -> bool {
    v.as_object()
        .is_some_and(|o| o.len() == keys.len() && keys.iter().all(|k| o.contains_key(*k)))
}
pub(crate) fn verify_v5(
    resources: &Path,
    manifest: &Value,
    version: &str,
    build: &Value,
    worker: &Path,
) -> NativeResult<()> {
    let config: Value = serde_json::from_str(RELEASE_CONFIG).map_err(|_| resource_failure())?;
    let lock: Value = serde_json::from_str(CLI_LOCK).map_err(|_| resource_failure())?;
    let release = &manifest["release"];
    let signer = &release["signer"];
    require(
        exact(
            manifest,
            &["schemaVersion", "phase", "cliVersion", "release", "files"],
        ) && manifest["schemaVersion"] == 5
            && manifest["phase"] == 4
            && manifest["cliVersion"] == "1.0.100"
            && exact(
                release,
                &[
                    "protocolVersion",
                    "bundleIdentifier",
                    "version",
                    "buildNumber",
                    "sourceCommit",
                    "signer",
                    "upstreamBinaries",
                    "workerSha256",
                ],
            )
            && release["protocolVersion"] == 3
            && release["version"] == version
            && release["buildNumber"] == *build
            && release["bundleIdentifier"] == "app.vesivo.client"
            && release["sourceCommit"]
                .as_str()
                .is_some_and(|s| valid_hex(s, 40))
            && release["upstreamBinaries"] == json!({"cli/lark-cli":lock["binary"]["sha256"]})
            && exact(
                signer,
                &["kind", "subject", "certificateSha1", "certificateSha256"],
            )
            && ["kind", "subject", "certificateSha1", "certificateSha256"]
                .iter()
                .all(|k| signer[k] == config["signing"][k]),
    )?;
    let files = manifest["files"].as_array().ok_or_else(resource_failure)?;
    let mut expected: HashSet<String> = V5_FILES.into_iter().map(str::to_owned).collect();
    verify_inventory(resources, &expected)?;
    for row in files {
        let path = row["path"].as_str().ok_or_else(resource_failure)?;
        let exec = path == "cli/lark-cli";
        require(
            expected.remove(path)
                && if exec {
                    exact(row, &["path", "sha256", "executable"]) && row["executable"] == true
                } else {
                    exact(row, &["path", "sha256"])
                },
        )?;
        check_file(
            &resources.join(path),
            exec,
            row["sha256"].as_str().ok_or_else(resource_failure)?,
        )?;
    }
    require(expected.is_empty())?;
    check_file(
        worker,
        true,
        release["workerSha256"]
            .as_str()
            .ok_or_else(resource_failure)?,
    )
}
pub(super) fn v5_assets(root: &Path, manifest: &str) -> NativeResult<Assets> {
    let config: Value = serde_json::from_str(RELEASE_CONFIG).map_err(|_| resource_failure())?;
    let v: Value = serde_json::from_str(manifest).map_err(|_| resource_failure())?;
    require(
        config["resourceProtocolVersion"] == 5
            && config["version"] == env!("CARGO_PKG_VERSION")
            && crate::updates::version(env!("CARGO_PKG_VERSION"))? >= [1, 2, 0],
    )?;
    verify_compiled_resource(root, "manifest.json", manifest)?;
    let cli = root.join("cli/lark-cli");
    verify_v5(
        root,
        &v,
        env!("CARGO_PKG_VERSION"),
        &config["buildNumber"],
        &helper(&cli)?,
    )?;
    Ok(Assets {
        cli,
        #[cfg(test)]
        node: PathBuf::new(),
        #[cfg(test)]
        worker: PathBuf::new(),
    })
}

/// A verified app signature covers metadata, but macOS also permits some
/// unsealed additions. Close the inventory for each *expected* release line.
pub(crate) fn bundle_layout(
    app: &Path,
    version: &str,
    build: &Value,
    m: &Value,
) -> NativeResult<()> {
    let v = crate::updates::version(version)?;
    require(build.as_str().is_some_and(|n| {
        n.parse::<u64>()
            .is_ok_and(|number| number > 0 && number.to_string() == n)
    }))?;
    let legacy = v == [1, 0, 0];
    let rust_only = v >= [1, 2, 0];
    require(legacy || v >= [1, 1, 0])?;
    let mut files = HashSet::new();
    let mut dirs = HashSet::new();
    inventory(app, Path::new(""), &mut files, &mut dirs)?;
    let mut allowed: HashSet<String> = [
        "Contents/Info.plist",
        "Contents/MacOS/vesivo",
        "Contents/Resources/Vesivo.icns",
        "Contents/Resources/Vesivo-Guide.md",
        "Contents/Resources/THIRD-PARTY-NOTICES.txt",
        "Contents/Resources/resources/manifest.json",
        "Contents/_CodeSignature/CodeResources",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    if !legacy {
        allowed.insert(HELPER.into());
    }
    let resources = app.join("Contents/Resources/resources");
    if rust_only {
        verify_v5(&resources, m, version, build, &app.join(HELPER))?;
        for name in V5_FILES {
            allowed.insert(format!("Contents/Resources/resources/{name}"));
        }
    } else {
        for file in m["files"].as_array().ok_or_else(resource_failure)? {
            let exec = matches!(file["path"].as_str(), Some("runtime/node" | "cli/lark-cli"));
            require(if exec {
                exact(file, &["path", "sha256", "executable"]) && file["executable"] == true
            } else {
                exact(file, &["path", "sha256"])
            })?;
        }
        let wire: Manifest = serde_json::from_value(m.clone()).map_err(|_| resource_failure())?;
        let Some(ReleaseManifest::SelfSigned(meta)) = wire.release else {
            return Err(resource_failure());
        };
        let config: Value = serde_json::from_str(RELEASE_CONFIG).map_err(|_| resource_failure())?;
        let runtime: Value = serde_json::from_str(RUNTIME_LOCK).map_err(|_| resource_failure())?;
        let cli: Value = serde_json::from_str(CLI_LOCK).map_err(|_| resource_failure())?;
        require(
            wire.schema_version == 4
                && wire.phase == Some(4)
                && wire.node_version == "v24.18.0"
                && wire.cli_version == "1.0.100"
                && meta.protocol_version == 2
                && meta.bundle_identifier == "app.vesivo.client"
                && meta.version == version
                && meta.build_number == *build
                && valid_hex(&meta.source_commit, 40)
                && meta.signer.kind == "self-signed"
                && config["signing"]["subject"] == meta.signer.subject
                && config["signing"]["certificateSha256"] == meta.signer.certificate_sha256
                && config["signing"]["certificateSha1"] == meta.signer.certificate_sha1
                && runtime["binary"]["sha256"] == meta.upstream_binaries.node
                && cli["binary"]["sha256"] == meta.upstream_binaries.cli,
        )?;
        let mut expected = distribution_files()?;
        if legacy {
            expected.remove("worker/src/agent/focus.mjs");
        }
        for row in wire.files {
            require(
                expected.remove(&row.path)
                    && row.executable
                        == matches!(row.path.as_str(), "runtime/node" | "cli/lark-cli"),
            )?;
            check_file(&resources.join(&row.path), row.executable, &row.sha256)?;
            allowed.insert(format!("Contents/Resources/resources/{}", row.path));
        }
        require(expected.is_empty())?;
    }
    let expected_dirs: HashSet<String> = allowed
        .iter()
        .flat_map(|p| {
            Path::new(p)
                .ancestors()
                .skip(1)
                .filter(|p| !p.as_os_str().is_empty())
                .map(|p| p.to_string_lossy().into_owned())
        })
        .collect();
    require(files == allowed && dirs == expected_dirs)?;
    for path in files {
        let info = fs::symlink_metadata(app.join(&path)).map_err(|_| resource_failure())?;
        require(
            info.nlink() == 1
                && (info.mode() & 0o111 != 0)
                    == matches!(
                        path.as_str(),
                        "Contents/MacOS/vesivo"
                            | HELPER
                            | "Contents/Resources/resources/cli/lark-cli"
                            | "Contents/Resources/resources/runtime/node"
                    ),
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn v5_exact_inventory_and_current_pins_are_mandatory() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../.local/manifest-v5")
            .join(uuid::Uuid::new_v4().to_string());
        let root = dir.join("resources");
        let helper = dir.join("vesivo-worker");
        let lock: Value = serde_json::from_str(CLI_LOCK).unwrap();
        let mut signer: Value =
            serde_json::from_str::<Value>(RELEASE_CONFIG).unwrap()["signing"].clone();
        signer
            .as_object_mut()
            .unwrap()
            .remove("notarizationRequired");
        let write = |path: &Path, exec: bool| {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, b"synthetic only").unwrap();
            fs::set_permissions(
                path,
                fs::Permissions::from_mode(if exec { 0o700 } else { 0o600 }),
            )
            .unwrap();
            format!("{:x}", Sha256::digest(b"synthetic only"))
        };
        let mut files = Vec::new();
        for path in V5_FILES {
            let executable = path == "cli/lark-cli";
            let mut file = json!({"path":path,"sha256":write(&root.join(path),executable)});
            if executable {
                file["executable"] = json!(true);
            }
            files.push(file);
        }
        let valid = json!({"schemaVersion":5,"phase":4,"cliVersion":"1.0.100","files":files,
            "release":{"protocolVersion":3,"bundleIdentifier":"app.vesivo.client","version":"1.2.0","buildNumber":"100","sourceCommit":"1".repeat(40),
            "signer":signer,"upstreamBinaries":{"cli/lark-cli":lock["binary"]["sha256"]},"workerSha256":write(&helper,true)}});
        let verify = |v: &Value| verify_v5(&root, v, "1.2.0", &json!("100"), &helper);
        verify(&valid).unwrap();
        for (key, value) in [
            ("/schemaVersion", json!(4)),
            ("/phase", json!(3)),
            ("/cliVersion", json!("other")),
            ("/release/version", json!("1.1.0")),
            ("/release/protocolVersion", json!(2)),
            ("/release/buildNumber", json!("101")),
            ("/release/workerSha256", json!("a".repeat(64))),
            ("/release/signer/certificateSha256", json!("f".repeat(64))),
            (
                "/release/upstreamBinaries/cli~1lark-cli",
                json!("0".repeat(64)),
            ),
            ("/files/0/executable", json!(false)),
            ("/files/1/path", json!("../escape")),
            ("/files/2/path", json!("cli/lark-cli")),
            ("/files/1/sha256", Value::Null),
        ] {
            let mut bad = valid.clone();
            *bad.pointer_mut(key).unwrap() = value;
            assert!(verify(&bad).is_err(), "{key}");
        }
        let mut mixed = valid.clone();
        mixed["nodeVersion"] = json!("v24.18.0");
        assert!(verify(&mixed).is_err());
        let mut extra = valid.clone();
        extra["release"]["upstreamBinaries"]["runtime/node"] = json!("1".repeat(64));
        assert!(verify(&extra).is_err());
        fs::create_dir(root.join("runtime")).unwrap();
        assert!(verify(&valid).is_err());
        fs::remove_dir(root.join("runtime")).unwrap();
        let cli = root.join("cli/lark-cli");
        fs::remove_file(&cli).unwrap();
        assert!(verify(&valid).is_err());
        std::os::unix::fs::symlink(&helper, &cli).unwrap();
        assert!(verify(&valid).is_err());
        fs::remove_file(&cli).unwrap();
        write(&cli, true);
        fs::set_permissions(&helper, fs::Permissions::from_mode(0o600)).unwrap();
        assert!(verify(&valid).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}
