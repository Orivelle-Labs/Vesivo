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
fn helper_path(cli: &Path) -> NativeResult<PathBuf> {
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
    Ok(path)
}

fn verify_code(path: &Path, identifier: &str, pin: Option<&str>) -> NativeResult<()> {
    let mut rule = format!("=identifier \"{identifier}\"");
    if let Some(sha1) = pin {
        require(valid_hex(sha1, 40))?;
        rule.push_str(&format!(" and certificate leaf = H\"{sha1}\""));
    }
    require(
        Command::new("/usr/bin/codesign")
            .args(["--verify", "--strict", "-R", &rule])
            .arg(path)
            .output()
            .is_ok_and(|o| o.status.success()),
    )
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
    verify_v5_files(resources, manifest)?;
    check_file(
        worker,
        true,
        release["workerSha256"]
            .as_str()
            .ok_or_else(resource_failure)?,
    )
}

fn verify_v5_files(resources: &Path, manifest: &Value) -> NativeResult<()> {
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
    require(expected.is_empty())
}

// The unversioned Tauri dev wrapper binds the helper at compile time and uses
// the exact upstream CLI. All staged builds also bind both in a v5 release.
fn development_manifest(v: &Value, cli_sha: &Value) -> bool {
    exact(v, &["schemaVersion", "phase", "cliVersion", "files"])
        && v["schemaVersion"] == 5
        && v["phase"] == 4
        && v["cliVersion"] == "1.0.100"
        && v["files"].as_array().is_some_and(|rows| {
            rows.iter()
                .any(|row| row["path"] == "cli/lark-cli" && row["sha256"] == *cli_sha)
        })
}

fn check_build(config: &Value, version: &str) -> NativeResult<()> {
    let v = crate::updates::version(version)?;
    let development = v[0] == 0 && v[1] == 0;
    require(
        config["version"] == version
            && config["resourceProtocolVersion"] == 5
            && config["bundleIdentifier"] == "app.vesivo.client"
            && (development || v >= [1, 2, 0])
            && (config["distribution"] == "engineering-only"
                || config["distribution"] == "self-signed-dmg")
            && (config["updateMode"] == "manual"
                || (!development
                    && config["distribution"] == "self-signed-dmg"
                    && config["updateMode"] == "github"))
            && config["buildNumber"].as_str().is_some_and(|n| {
                n.parse::<u64>()
                    .is_ok_and(|b| b.to_string() == n && (b == 0) == (version == "0.0.0"))
            }),
    )
}

pub(super) fn v5_assets(root: &Path, manifest: &str) -> NativeResult<(Assets, PathBuf)> {
    let config: Value = serde_json::from_str(RELEASE_CONFIG).map_err(|_| resource_failure())?;
    let lock: Value = serde_json::from_str(CLI_LOCK).map_err(|_| resource_failure())?;
    let v: Value = serde_json::from_str(manifest).map_err(|_| resource_failure())?;
    let version = env!("CARGO_PKG_VERSION");
    check_build(&config, version)?;
    verify_compiled_resource(root, "manifest.json", manifest)?;
    let cli = root.join("cli/lark-cli");
    let helper = helper_path(&cli)?;
    let hash = option_env!("VESIVO_WORKER_SHA256").ok_or_else(resource_failure)?;
    let upstream = &lock["binary"]["sha256"];
    let pin = config["signing"]["certificateSha1"]
        .as_str()
        .ok_or_else(resource_failure)?;
    let local = version == "0.0.0" || config["distribution"] == "engineering-only";
    if version == "0.0.0" {
        require(development_manifest(&v, upstream))?;
        verify_v5_files(root, &v)?;
        check_file(&helper, true, hash)?;
    } else {
        require(v["release"]["workerSha256"] == hash)?;
        verify_v5(root, &v, version, &config["buildNumber"], &helper)?;
        let raw_cli = v["files"].as_array().is_some_and(|rows| {
            rows.iter()
                .any(|row| row["path"] == "cli/lark-cli" && row["sha256"] == *upstream)
        });
        if !local || !raw_cli {
            verify_code(&cli, "app.vesivo.client.cli.lark-cli", Some(pin))?;
        }
    }
    verify_code(&helper, HELPER_ID, (!local).then_some(pin))?;
    Ok((
        Assets {
            cli,
            #[cfg(test)]
            node: PathBuf::new(),
            #[cfg(test)]
            worker: PathBuf::new(),
        },
        helper,
    ))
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
    fn only_v5_can_boot_and_only_a_signed_release_can_update() {
        let mut config: Value = serde_json::from_str(RELEASE_CONFIG).unwrap();
        config["version"] = json!("1.2.0");
        config["buildNumber"] = json!("118");
        config["distribution"] = json!("self-signed-dmg");
        config["updateMode"] = json!("github");
        check_build(&config, "1.2.0").unwrap();
        for (field, invalid) in [
            ("version", json!("1.1.0")),
            ("buildNumber", json!("0")),
            ("resourceProtocolVersion", json!(4)),
            ("distribution", json!("engineering-only")),
            ("distribution", json!("other")),
            ("updateMode", json!("auto")),
        ] {
            let mut bad = config.clone();
            bad[field] = invalid;
            assert!(check_build(&bad, "1.2.0").is_err(), "{field}");
        }
        for v in ["1.0.0", "1.1.0", "0.0.118"] {
            config["version"] = json!(v);
            assert!(check_build(&config, v).is_err());
        }
        config["updateMode"] = json!("manual");
        check_build(&config, "0.0.118").unwrap();
        config["version"] = json!("0.0.0");
        config["buildNumber"] = json!("0");
        check_build(&config, "0.0.0").unwrap();
        let mut v = json!({"schemaVersion":5,"phase":4,"cliVersion":"1.0.100",
            "files":[{"path":"cli/lark-cli","sha256":"locked"}]});
        assert!(development_manifest(&v, &json!("locked")));
        assert!(!development_manifest(&v, &json!("different")));
        v["release"] = Value::Null;
        assert!(!development_manifest(&v, &json!("locked")));
    }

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
