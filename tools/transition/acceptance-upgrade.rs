// Compiled under updates::install in an isolated copy of the published v1.1.0
// source. Exercise its own v5 reader, then its unmodified certificate policy.
#[test]
fn published_bridge_reads_v5_but_rejects_engineering_signature() {
    let run = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap();
    let scratch = super::tests::scratch();
    let prior = run.join("T/Vesivo.app");
    verify_bundle(&prior, "1.1.0", &scratch).unwrap();
    let bytes = fs::read(run.join("R/Vesivo.app.tar.gz")).unwrap();
    let proof: Value =
        serde_json::from_slice(&fs::read(run.join("R/engineering.json")).unwrap()).unwrap();
    assert_eq!(proof["distribution"], "engineering-only");
    assert_eq!(proof["releaseReady"], false);
    assert_eq!(
        proof["archiveSha256"],
        format!("{:x}", Sha256::digest(&bytes))
    );
    permitted_hop("1.1.0", "1.2.0").unwrap();
    let app = extract(&bytes, &scratch).unwrap();
    let programs = read_bundle(&app, "1.2.0").unwrap();
    assert_eq!(
        programs.iter().map(|(_, id)| *id).collect::<Vec<_>>(),
        [
            "app.vesivo.client",
            "app.vesivo.client.cli.lark-cli",
            "app.vesivo.client.worker"
        ]
    );
    assert!(verify_bundle(&app, "1.2.0", &scratch).is_err());
    assert!(read_bundle(&app, "1.1.0").is_err());
    fs::create_dir(app.join("Contents/Resources/resources/runtime")).unwrap();
    assert!(read_bundle(&app, "1.2.0").is_err());
    fs::remove_dir_all(scratch).unwrap();
    println!(
        "Signed 1.1.0 verified. Its installer recognized v5, rejected ad-hoc signing, a wrong version and an extra runtime directory."
    );
}
