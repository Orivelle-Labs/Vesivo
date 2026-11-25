//! Erase only the obsolete configuration subtree owned by this Vesivo data
//! directory. Never open its JSON, resolve secret references, or follow links.
use crate::protocol::{NativeError, NativeResult};
use std::{fs, path::Path};

pub(crate) fn erase_legacy_configuration(data_dir: &Path) -> NativeResult<()> {
    let failed = || NativeError::new("storage", "本应用的旧配置清理尚未完成，未确认彻底清除。");
    let root = fs::symlink_metadata(data_dir).map_err(|_| failed())?;
    if !root.is_dir()
        || root.file_type().is_symlink()
        || fs::canonicalize(data_dir).map_err(|_| failed())? != data_dir
    {
        return Err(failed());
    }
    let path = data_dir.join("lark-config");
    let metadata = match fs::symlink_metadata(&path) {
        Ok(value) => value,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(_) => return Err(failed()),
    };
    if metadata.is_dir() && !metadata.file_type().is_symlink() {
        // Rust's remove_dir_all does not follow symlinks, including links below
        // this directory. Only unlink entries in this known application subtree.
        fs::remove_dir_all(&path).map_err(|_| failed())?;
    } else {
        fs::remove_file(&path).map_err(|_| failed())?;
    }
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        _ => Err(failed()),
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    fn fixture() -> std::path::PathBuf {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join(".local/legacy-erase-unit")
            .join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(&root).unwrap();
        fs::canonicalize(root).unwrap()
    }
    #[test]
    fn erase_removes_only_own_legacy_entries_and_is_idempotent() {
        let root = fixture();
        let data = root.join("data");
        let outside = root.join("other-application-fixture");
        fs::create_dir_all(data.join("lark-config")).unwrap();
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("keep"), b"SYNTHETIC_OTHER_APP_STATE").unwrap();
        fs::write(
            data.join("lark-config/config.json"),
            b"SYNTHETIC_OLD_CONFIGURATION",
        )
        .unwrap();
        std::os::unix::fs::symlink(&outside, data.join("lark-config/alias")).unwrap();
        erase_legacy_configuration(&data).unwrap();
        erase_legacy_configuration(&data).unwrap();
        assert!(!data.join("lark-config").exists());
        assert_eq!(
            fs::read(outside.join("keep")).unwrap(),
            b"SYNTHETIC_OTHER_APP_STATE"
        );
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn erase_unlinks_a_legacy_alias_without_entering_its_target_and_refuses_root_aliases() {
        let root = fixture();
        let data = root.join("data");
        let outside = root.join("other-application-fixture");
        fs::create_dir(&data).unwrap();
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("keep"), b"SYNTHETIC_OTHER_APP_STATE").unwrap();
        std::os::unix::fs::symlink(&outside, data.join("lark-config")).unwrap();
        erase_legacy_configuration(&data).unwrap();
        assert!(fs::symlink_metadata(data.join("lark-config")).is_err());
        std::os::unix::fs::symlink(&data, root.join("data-alias")).unwrap();
        assert!(erase_legacy_configuration(&root.join("data-alias")).is_err());
        assert_eq!(
            fs::read(outside.join("keep")).unwrap(),
            b"SYNTHETIC_OTHER_APP_STATE"
        );
        fs::remove_dir_all(root).unwrap();
    }
}
