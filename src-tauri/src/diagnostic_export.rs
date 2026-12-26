//! The renderer supplies a record ID, never a path or file contents. The
//! worker rechecks the current owner and regenerates exactly the selected
//! summary after the user chooses a destination.
use crate::protocol::{NativeError, NativeResult};
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
use std::{
    io::Write,
    path::{Path, PathBuf},
};

fn unavailable() -> NativeError {
    NativeError::new(
        "storage",
        "无法保存诊断摘要。请使用新的 .txt 文件名，或复制摘要。",
    )
}
#[cfg(any(target_os = "macos", windows))]
pub(crate) async fn destination(app: &tauri::AppHandle, id: &str) -> NativeResult<Option<PathBuf>> {
    let uuid = uuid::Uuid::parse_str(id).map_err(|_| unavailable())?;
    let short = uuid.simple().to_string()[..8].to_ascii_uppercase();
    let name = format!("Vesivo-{}-{}.txt", &short[..4], &short[4..]);
    let (tx, rx) = tokio::sync::oneshot::channel();
    let owner = app.clone();
    app.run_on_main_thread(move || {
        let _ = tx.send(choose(&owner, &name));
    })
    .map_err(|_| unavailable())?;
    rx.await.map_err(|_| unavailable())?
}
#[cfg(target_os = "macos")]
fn choose(_: &tauri::AppHandle, name: &str) -> NativeResult<Option<PathBuf>> {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSModalResponseCancel, NSModalResponseOK, NSSavePanel};
    use objc2_foundation::NSString;
    let panel = NSSavePanel::savePanel(MainThreadMarker::new().ok_or_else(unavailable)?);
    panel.setTitle(Some(&NSString::from_str("保存诊断摘要")));
    panel.setNameFieldStringValue(&NSString::from_str(name));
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
}

#[cfg(windows)]
fn choose(app: &tauri::AppHandle, name: &str) -> NativeResult<Option<PathBuf>> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt};
    use tauri::Manager;
    use windows::core::w;
    use windows_sys::Win32::UI::Controls::Dialogs::*;

    let window = app.get_webview_window("main").ok_or_else(unavailable)?;
    let mut file = vec![0u16; 32768];
    for (slot, unit) in file.iter_mut().zip(name.encode_utf16()) {
        *slot = unit;
    }
    let mut dialog = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: window.hwnd().map_err(|_| unavailable())?.0,
        lpstrTitle: w!("保存诊断摘要").as_ptr(),
        lpstrFilter: w!("文本文件 (*.txt)\0*.txt\0").as_ptr(),
        lpstrDefExt: w!("txt").as_ptr(),
        lpstrFile: file.as_mut_ptr(),
        nMaxFile: file.len() as u32,
        nFilterIndex: 1,
        Flags: OFN_EXPLORER
            | OFN_NOCHANGEDIR
            | OFN_NODEREFERENCELINKS
            | OFN_PATHMUSTEXIST
            | OFN_DONTADDTORECENT
            | OFN_NOTESTFILECREATE,
        ..Default::default()
    };
    // SAFETY: this synchronous dialog runs on the owner thread. All strings
    // and the counted, writable UTF-16 buffer outlive the call.
    if unsafe { GetSaveFileNameW(&mut dialog) } == 0 {
        // SAFETY: read the thread's common-dialog error immediately.
        return if unsafe { CommDlgExtendedError() } == 0 {
            Ok(None)
        } else {
            Err(unavailable())
        };
    }
    let end = file.iter().position(|c| *c == 0).ok_or_else(unavailable)?;
    Ok(Some(PathBuf::from(OsString::from_wide(&file[..end]))))
}
#[cfg(not(any(target_os = "macos", windows)))]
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
    #[cfg(windows)]
    let mut file = vesivo_core::platform::create_private_file(path).map_err(|_| unavailable())?;
    #[cfg(unix)]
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
    use std::fs;
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;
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
        #[cfg(unix)]
        assert_eq!(
            fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o600
        );
        #[cfg(unix)]
        std::os::unix::fs::symlink(&file, &link).unwrap();
        #[cfg(windows)]
        {
            vesivo_core::platform::check_private_file(&file).unwrap();
            fs::hard_link(&file, &link).unwrap();
            assert!(save(&dir.join("sample.txt:alternate.txt"), "other").is_err());
        }
        assert!(save(&link, "other").is_err());
        assert!(save(&file, "other").is_err());
        assert!(save(&dir.join("unexpected.html"), "other").is_err());
        assert!(save(Path::new("relative.txt"), "other").is_err());
        assert!(save(&dir.join("empty.txt"), "").is_err());
        assert!(save(&dir.join("large.txt"), &"a".repeat(16_385)).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), text);
        fs::remove_dir_all(dir).unwrap();
    }
}
