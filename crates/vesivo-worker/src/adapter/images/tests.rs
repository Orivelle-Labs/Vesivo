use super::*;
mod fixture;
use fixture::Fixture;

#[cfg(any(windows, target_os = "macos"))]
const PNG: &[u8] = include_bytes!("../../../../../src-tauri/icons/icon.png");

#[cfg(any(windows, target_os = "macos"))]
mod large;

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
    fs::hard_link(&source, &path).unwrap();
    assert!(dir.read(9).is_none());
    fs::remove_file(&path).unwrap();
    fs::write(&path, b"synthetic").unwrap();
    assert!(dir.read(0).is_none());
    assert!(dir.read(MAX_SOURCE + 1).is_none());
    assert!(dir.read(8).is_none());
    assert_eq!(dir.read(9).unwrap().as_slice(), b"synthetic");
    drop(dir);
    assert!(!path.exists() && source.is_file());
}
#[cfg(any(windows, target_os = "macos"))]
#[test]
fn vision_converts_local_png_into_a_valid_jpeg_and_rejects_bad_inputs() {
    let bytes = jpeg(PNG).expect("real PNG");
    assert!(vision::jpeg(&STANDARD.encode(&bytes)));
    let sample = include_bytes!("../../../../../evidence/phase2/screenshots/overview-light.jpg");
    let large = jpeg(sample).unwrap();
    let compact = smaller_jpeg(&STANDARD.encode(&large)).expect("smaller in-memory JPEG");
    assert!(vision::jpeg(&compact));
    assert!(STANDARD.decode(compact).unwrap().len() <= large.len() / 2);
    assert!(smaller_jpeg("not a JPEG").is_none());
    assert!(smaller_jpeg(&STANDARD.encode(b"not an image")).is_none());
    assert!(smaller_jpeg(&"A".repeat(vision::MAX_ENCODED + 1)).is_none());
    let mut tagged = bytes;
    let private = b"private-camera-comment";
    let len = (private.len() + 2) as u8;
    tagged.splice(
        2..2,
        [0xff, 0xfe, 0, len]
            .into_iter()
            .chain(private.iter().copied()),
    );
    let cleaned = jpeg(&tagged).unwrap();
    assert!(vision::jpeg(&STANDARD.encode(&cleaned)));
    assert!(!cleaned.windows(private.len()).any(|w| w == private));
    assert!(jpeg(b"not an image").is_none());
    assert!(jpeg(&PNG[..18]).is_none());
    assert!(jpeg(&sample[..8]).is_none());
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

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn vision_cli_receipt_normalizes_pixels_checks_size_and_drops_each_file() {
    let fixture = Fixture::new();
    let command = |bytes: &[u8], len: usize| {
        fixture.command(
            "im +messages-resources-download --as user --message-id om_fixture --file-key img_local --type image --output original.bin --format json",
            bytes, json!({"ok":true,"identity":"user","data":{"saved_path":FILE,"size_bytes":len}}),
        )
    };
    let args = json!({"messageId":"om_fixture","imageKey":"img_local"});
    let result = download(command(PNG, PNG.len()), &args, &|| false);
    assert_eq!(result["kind"], "success");
    assert_eq!(result["data"]["messageId"], args["messageId"]);
    assert!(crate::valid_images(&json!([result["data"]])));
    assert!(fixture.clean());
    let media = json!({"token":"DocImage01"});
    let media_command = |token: &str| {
        fixture.command(
        "docs +media-download --as user --token DocImage01 --type media --output original.bin --format json",
        PNG, json!({"ok":true,"identity":"user","data":{"file_token":token,"size_bytes":PNG.len()}}),
    )
    };
    assert!(vision::jpeg(s(&download_cloud(
        media_command("DocImage01"),
        "cloudMedia",
        &media,
        &|| false
    )["data"]["jpeg"])));
    assert!(fixture.clean());
    assert_eq!(
        download_cloud(media_command("WrongToken"), "cloudMedia", &media, &|| false),
        stopped("protocol", false)
    );
    assert!(fixture.clean());
    assert_eq!(
        download_cloud(
            media_command("DocImage01"),
            "cloudMedia",
            &json!({"token":"../evil"}),
            &|| false
        )["ok"],
        false
    );
    assert_eq!(
        download(command(PNG, PNG.len() + 1), &args, &|| false)["kind"],
        "protocol"
    );
    assert!(fixture.clean());
    assert_eq!(
        download(command(&PNG[..18], 18), &args, &|| false),
        fail("unsupported")
    );
    assert!(fixture.clean());
    assert_eq!(
        download(command(PNG, PNG.len()), &args, &|| true),
        stopped("process", false)
    );
    assert!(fixture.clean());
    // Cancellation can race native normalization after the source has gone.
    assert_eq!(
        download(command(PNG, PNG.len()), &args, &|| fixture.clean()),
        fail("process")
    );
    assert!(fixture.clean());
}

const FILE_ARGS: &str =
    "drive +download --as user --file-token FileFixture42 --output original.bin --format json";

#[test]
fn cloud_download_reads_only_scratch_file_and_never_uses_receipt_as_a_path() {
    let fixture = Fixture::new();
    let args = json!({"token":"FileFixture42"});
    let command = || {
        fixture.command(FILE_ARGS, b"cloud-data",
        json!({"ok":true,"identity":"user","data":{"file_token":"FileFixture42","size":10,"output":"../../secret"}}))
    };
    let response = download_cloud(command(), "cloudFile", &args, &|| false);
    assert_eq!(response["data"]["text"], "cloud-data", "{response}");
    assert_eq!(s(&response["data"]["digest"]).len(), 64);
    assert!(!response.to_string().contains("secret"));
    assert!(fixture.clean());
    assert_eq!(
        download_cloud(
            command(),
            "cloudFile",
            &json!({"token":"FileFixture42","file":"unexpected"}),
            &|| false
        )["kind"],
        "validation"
    );
    assert!(fixture.clean());
    let mut pending = command();
    pending.env("VESIVO_WAIT", "1");
    // Do not cancel until the child has actually written its partial result.
    let observed = std::cell::Cell::new(false);
    let response = download_cloud(pending, "cloudFile", &args, &|| {
        observed.set(observed.get() || fixture.has_output());
        observed.get()
    });
    assert!(observed.get());
    assert_eq!(response, stopped("process", false));
    assert!(fixture.clean());
}

#[cfg(windows)]
#[test]
fn cloud_download_stops_a_running_child_when_combined_output_exceeds_the_limit() {
    let fixture = Fixture::new();
    let args = json!({"token":"FileFixture42"});
    let mut command = fixture.command(
        FILE_ARGS,
        b"x",
        json!({"ok":true,"identity":"user","data":{"size":1}}),
    );
    // Neither file exceeds the limit on its own. The monitor must count both.
    command
        .env("VESIVO_EXTRA_SIZE", MAX_SOURCE.to_string())
        .env("VESIVO_WAIT", "1");
    let observed = std::cell::Cell::new(false);
    let result = download_cloud(command, "cloudFile", &args, &|| {
        observed.set(observed.get() || fixture.has_output());
        false
    });
    assert!(observed.get());
    assert_eq!(result, stopped("process", false));
    assert!(fixture.clean());
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn cloud_download_extracts_only_the_received_document_and_removes_the_source() {
    use crate::adapter::cloud::content::fixtures::{docx_fixture, pdf_fixture, pptx_fixture};
    use sha2::{Digest, Sha256};
    let fixture = Fixture::new();
    let args = json!({"token":"FileFixture42"});
    let read = |bytes: &[u8]| {
        // Without a size in a cloud receipt, the fixed local file is authoritative.
        let receipt = json!({"ok":true,"identity":"user","data":{"file_token":"FileFixture42"}});
        let result = download_cloud(
            fixture.command(FILE_ARGS, bytes, receipt),
            "cloudFile",
            &args,
            &|| false,
        );
        assert!(fixture.clean());
        result
    };
    for (bytes, text) in [
        (docx_fixture(), Some("正文合计")),
        (pptx_fixture(), Some("第二页")),
        (pdf_fixture(true), Some("Synthetic 42")),
        (pdf_fixture(false), None),
    ] {
        let result = read(&bytes);
        assert_eq!(result["kind"], "success");
        let data = &result["data"];
        assert_eq!(data["digest"], format!("{:x}", Sha256::digest(&bytes)));
        if let Some(text) = text {
            assert!(s(&data["text"]).contains(text));
            assert!(!data.to_string().contains("PRIVATE"));
        } else {
            assert!(vision::jpeg(s(&data["pictures"][0])));
        }
    }
    assert_eq!(read(b"PK\x03\x04not-a-document"), fail("unsupported"));
}
