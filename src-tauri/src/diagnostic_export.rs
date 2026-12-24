//! The renderer supplies a record ID, never a path or file contents. The
//! worker rechecks the current owner and regenerates exactly the selected
//! summary after the user chooses a destination.
use crate::protocol::{NativeError, NativeResult};
use std::{
    io::Write,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};

fn unavailable() -> NativeError {
    NativeError::new(
        "storage",
        "无法保存诊断摘要。请使用新的 .txt 文件名，或复制摘要。",
    )
}
#[cfg(target_os = "macos")]
pub(crate) async fn destination(app: &tauri::AppHandle, id: &str) -> NativeResult<Option<PathBuf>> {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSModalResponseCancel, NSModalResponseOK, NSSavePanel};
    use objc2_foundation::NSString;
    let uuid = uuid::Uuid::parse_str(id).map_err(|_| unavailable())?;
    let short = uuid.simple().to_string()[..8].to_ascii_uppercase();
    let name = format!("Vesivo-{}-{}.txt", &short[..4], &short[4..]);
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.run_on_main_thread(move || {
        let result = (|| {
            let panel = NSSavePanel::savePanel(MainThreadMarker::new().ok_or_else(unavailable)?);
            panel.setTitle(Some(&NSString::from_str("保存诊断摘要")));
            panel.setNameFieldStringValue(&NSString::from_str(&name));
            match panel.runModal() {
                code if code == NSModalResponseOK => {
                    let file = panel
                        .URL()
                        .filter(|u| u.isFileURL())
                        .ok_or_else(unavailable)?;
                    Ok(Some(PathBuf::from(
                        file.path().ok_or_else(unavailable)?.to_string(),
                    )))
                }
                code if code == NSModalResponseCancel => Ok(None),
                _ => Err(unavailable()),
            }
        })();
        let _ = tx.send(result);
    })
    .map_err(|_| unavailable())?;
    rx.await.map_err(|_| unavailable())?
}
#[cfg(not(target_os = "macos"))]
pub(crate) async fn destination(_: &tauri::AppHandle, _: &str) -> NativeResult<Option<PathBuf>> {
    Err(unavailable())
}
pub(crate) fn save(path: &Path, summary: &str) -> NativeResult<()> {
    if !path.is_absolute()
        || !path
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("txt"))
        || summary.is_empty()
        || summary.len() > 16_384
    {
        return Err(unavailable());
    }
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .mode(0o600)
        .create_new(true)
        .open(path)
        .map_err(|_| unavailable())?;
    file.write_all(summary.as_bytes())
        .and_then(|_| file.sync_all())
        .map_err(|_| unavailable())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::PermissionsExt};
    #[test]
    fn diagnostic_export_is_private_and_never_replaces_an_existing_file() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../.local/diagnostic-export")
            .join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("sample.txt");
        let link = dir.join("link.txt");
        let text = "诊断摘要\n仅合成数据";
        save(&file, text).unwrap();
        assert_eq!(
            fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o600
        );
        std::os::unix::fs::symlink(&file, &link).unwrap();
        assert!(save(&link, "other").is_err());
        assert!(save(&file, "other").is_err());
        assert!(save(&dir.join("unexpected.html"), "other").is_err());
        assert!(save(Path::new("relative.txt"), "other").is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), text);
        fs::remove_dir_all(dir).unwrap();
    }
}
