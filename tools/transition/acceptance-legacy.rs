// Test-only include next to the unchanged v1.0.0 extract and verify_bundle functions.
#[test]
fn engineering_bridge_cannot_pass_original_gate() {
    let original = PathBuf::from(std::env::var_os("VESIVO_TEST_ORIGINAL").unwrap());
    let run = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap();
    let dir = super::super::tests::scratch();
    verify_bundle(&original, "1.0.0", &dir).unwrap();
    let bytes = fs::read(run.join("T/Vesivo.app.tar.gz")).unwrap();
    let proof: Value =
        serde_json::from_slice(&fs::read(run.join("T/published.json")).unwrap()).unwrap();
    assert_eq!(
        proof["archiveSha256"],
        format!("{:x}", Sha256::digest(&bytes))
    );
    let app = extract(&bytes, &dir).unwrap();
    let resources = app.join("Contents/Resources/resources");
    let mut manifest: Value =
        serde_json::from_slice(&fs::read(resources.join("manifest.json")).unwrap()).unwrap();
    let config: Value = serde_json::from_str(CONFIG).unwrap();
    assert_eq!(manifest["schemaVersion"], 4);
    assert_eq!(manifest["release"]["version"], "1.1.0");
    assert_eq!(manifest["release"]["buildNumber"], proof["build"]);
    assert_eq!(
        manifest["release"]["signer"]["certificateSha256"],
        config["signing"]["certificateSha256"]
    );
    verify_bundle(&app, "1.1.0", &dir).unwrap();
    // Produce a negative control from a throwaway copy, preserving both nested
    // files from the original app just as in the earlier engineering fixture.
    for path in ["runtime/node", "cli/lark-cli"] {
        fs::copy(
            original.join("Contents/Resources/resources").join(path),
            resources.join(path),
        )
        .unwrap();
        assert_eq!(
            fs::read(resources.join(path)).unwrap(),
            fs::read(original.join("Contents/Resources/resources").join(path)).unwrap()
        );
        let row = manifest["files"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|row| row["path"] == path)
            .unwrap();
        row["sha256"] = json!(format!(
            "{:x}",
            Sha256::digest(fs::read(resources.join(path)).unwrap())
        ));
    }
    fs::write(
        resources.join("manifest.json"),
        serde_json::to_vec(&manifest).unwrap(),
    )
    .unwrap();
    assert!(
        Command::new("/usr/bin/codesign")
            .args(["--force", "-s", "-", "--timestamp=none"])
            .arg(&app)
            .status()
            .unwrap()
            .success()
    );
    assert_eq!(read_bundle(&app, "1.1.0").unwrap().len(), 4);
    assert!(verify_bundle(&app, "1.1.0", &dir).is_err());
    println!(
        "Original v1.0.0 verifier accepted signed original, accepted signed T and rejected an ad-hoc copy with the original nested programs"
    );
    fs::remove_dir_all(dir).unwrap();
}
