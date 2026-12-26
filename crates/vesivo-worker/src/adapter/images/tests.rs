use super::*;
#[test]
fn vision_download_arguments_are_fixed_and_only_allow_user_message_images() {
    let mut p = json!({"messageId":"om_fixture","imageKey":"img_v3_fixture"});
    let cmd = plan(&p).unwrap();
    assert_eq!(
        cmd.args,
        [
            "im",
            "+messages-resources-download",
            "--as",
            "user",
            "--message-id",
            "om_fixture",
            "--file-key",
            "img_v3_fixture",
            "--type",
            "image",
            "--output",
            "original.bin",
            "--format",
            "json"
        ]
    );
    for key in ["img_", "../x", "img_x --as bot", "file_x", "img_x/y"] {
        p["imageKey"] = json!(key);
        assert!(plan(&p).is_none());
    }
    p["imageKey"] = json!("img_valid");
    p["output"] = json!("/tmp/never");
    assert!(plan(&p).is_none());
}
#[test]
fn vision_scratch_has_exact_bounded_read_and_removal() {
    let base = Scratch::create(&std::env::temp_dir()).unwrap();
    let dir = Scratch::create(&base.0).unwrap();
    let path = dir.0.join(FILE);
    let source = base.0.join("x");
    fs::write(&source, b"synthetic").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&source, &path).unwrap();
    #[cfg(windows)]
    std::os::windows::fs::symlink_file(&source, &path).unwrap();
    assert!(dir.read(9).is_none());
    fs::remove_file(&path).unwrap();
    fs::write(&path, b"synthetic").unwrap();
    assert!(dir.read(MAX_SOURCE + 1).is_none());
    assert!(dir.read(8).is_none());
    assert_eq!(dir.read(9).unwrap().as_slice(), b"synthetic");
    drop(dir);
    assert!(!path.exists() && source.is_file());
}
#[cfg(target_os = "macos")]
#[test]
fn vision_converts_local_png_into_a_valid_jpeg_and_rejects_bad_inputs() {
    let png = include_bytes!("../../../../../src-tauri/icons/icon.png");
    let bytes = image_io::jpeg(png).expect("real PNG");
    assert!(vision::jpeg(&STANDARD.encode(&bytes)));
    let sample = include_bytes!("../../../../../evidence/phase2/screenshots/overview-light.jpg");
    let large = image_io::jpeg(sample).unwrap();
    let compact = smaller_jpeg(&STANDARD.encode(&large)).expect("smaller in-memory JPEG");
    assert!(vision::jpeg(&compact));
    assert!(STANDARD.decode(compact).unwrap().len() <= large.len() / 2);
    assert!(smaller_jpeg("not a JPEG").is_none());
    let mut tagged = bytes;
    let private = b"private-camera-comment";
    let len = (private.len() + 2) as u8;
    tagged.splice(
        2..2,
        [0xff, 0xfe, 0, len]
            .into_iter()
            .chain(private.iter().copied()),
    );
    let cleaned = image_io::jpeg(&tagged).unwrap();
    assert!(!cleaned.windows(private.len()).any(|w| w == private));
    assert!(image_io::jpeg(b"not an image").is_none());
    assert!(image_io::jpeg(&png[..18]).is_none());
}

#[test]
fn vision_interrupted_download_cleanup_is_limited_to_our_own_output() {
    let base = Scratch::create(&std::env::temp_dir()).unwrap();
    let other = base.0.join("vision-old");
    fs::create_dir(&other).unwrap();
    fs::write(other.join(FILE), b"unrelated").unwrap();
    let link = base.0.join(format!("vision-{}", uuid::Uuid::new_v4()));
    #[cfg(unix)]
    std::os::unix::fs::symlink(&other, &link).unwrap();
    #[cfg(windows)]
    std::os::windows::fs::symlink_dir(&other, &link).unwrap();
    let dir = Scratch::create(&base.0).unwrap();
    let keep = Scratch::create(&base.0).unwrap();
    fs::write(dir.0.join(FILE), b"partial").unwrap();
    fs::write(keep.0.join("other.txt"), b"unrelated").unwrap();
    cleanup(&base.0);
    assert!(!dir.0.exists());
    assert!(other.join(FILE).is_file() && link.is_symlink() && keep.0.join("other.txt").is_file());
}

#[cfg(target_os = "macos")]
#[test]
fn vision_cli_receipt_normalizes_pixels_checks_size_and_drops_each_file() {
    use std::os::unix::fs::PermissionsExt;
    let root = Scratch::create(&std::env::temp_dir()).unwrap();
    let base = root.0.join("external/v1/feishu/cwd");
    fs::create_dir_all(&base).unwrap();
    let png = include_bytes!("../../../../../src-tauri/icons/icon.png");
    fs::write(root.0.join("source.png"), png).unwrap();
    let cli = root.0.join("fixture-cli");
    let install = |len: usize| {
        let receipt =
            json!({"ok":true,"identity":"user","data":{"saved_path":FILE,"size_bytes":len}});
        fs::write(&cli,format!("#!/bin/sh\nset -eu\n/bin/cp \"$VESIVO_DATA_DIR/source.png\" original.bin\nprintf '%s' '{receipt}'\n")).unwrap();
        fs::set_permissions(&cli, fs::Permissions::from_mode(0o700)).unwrap();
    };
    let args = json!({"messageId":"om_fixture","imageKey":"img_local"});
    install(png.len());
    let command = || environment(&root.0, &cli, base.parent().unwrap());
    let result = download(command(), &args, &|| false);
    assert_eq!(result["kind"], "success");
    assert_eq!(result["data"]["messageId"], args["messageId"]);
    assert!(crate::valid_images(&json!([result["data"]])));
    assert_eq!(fs::read_dir(&base).unwrap().count(), 0);
    let media = json!({"token":"DocImage01"});
    assert!(vision::jpeg(s(&download_cloud(
        command(),
        "cloudMedia",
        &media,
        &|| false
    )["data"]["jpeg"])));
    assert_eq!(fs::read_dir(&base).unwrap().count(), 0);
    assert_eq!(
        download_cloud(
            command(),
            "cloudMedia",
            &json!({"token":"../evil"}),
            &|| false
        )["ok"],
        false
    );
    install(png.len() + 1);
    assert_eq!(download(command(), &args, &|| false)["kind"], "protocol");
    assert_eq!(download(command(), &args, &|| true)["ok"], false);
    assert_eq!(fs::read_dir(&base).unwrap().count(), 0);
}

#[cfg(unix)]
#[test]
fn cloud_download_reads_only_scratch_file_and_never_uses_receipt_as_a_path() {
    use std::os::unix::fs::PermissionsExt;
    let root = Scratch::create(&std::env::temp_dir()).unwrap();
    let base = root.0.join("external/v1/feishu/cwd");
    fs::create_dir_all(&base).unwrap();
    let cli = root.0.join("fixture-cli");
    fs::write(&cli,r#"#!/bin/sh
set -eu
[ "$*" = 'drive +download --as user --file-token FileFixture42 --output original.bin --format json' ]
printf 'cloud-data' > original.bin
printf '%s' '{"ok":true,"identity":"user","data":{"file_token":"FileFixture42","size":10,"output":"../../secret"}}'
"#).unwrap();
    fs::set_permissions(&cli, fs::Permissions::from_mode(0o700)).unwrap();
    let args = json!({"token":"FileFixture42"});
    let command = || environment(&root.0, &cli, base.parent().unwrap());
    let response = download_cloud(command(), "cloudFile", &args, &|| false);
    assert_eq!(response["data"]["text"], "cloud-data", "{response}");
    assert_eq!(s(&response["data"]["digest"]).len(), 64);
    assert!(!response.to_string().contains("secret"));
    assert_eq!(fs::read_dir(&base).unwrap().count(), 0);
    assert_eq!(
        download_cloud(
            command(),
            "cloudFile",
            &json!({"token":"FileFixture42","file":"unexpected"}),
            &|| false
        )["kind"],
        "validation"
    );
}
