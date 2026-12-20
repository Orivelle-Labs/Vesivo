//! Select the profile before opening update transactions or changing permissions.
use crate::protocol::{NativeError, NativeResult};
use std::{
    fs,
    os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt},
    path::{Component, Path, PathBuf},
};

fn invalid() -> NativeError {
    NativeError::new("storage", "请为当前构建选择独立的本机数据目录。")
}

// Resolve aliases in the existing prefix before creating a new leaf. Comparing
// components also protects descendants on case-insensitive macOS volumes.
fn resolved(path: &Path) -> NativeResult<PathBuf> {
    if !path.is_absolute() || path.components().any(|c| c == Component::ParentDir) {
        return Err(invalid());
    }
    for ancestor in path.ancestors() {
        match fs::symlink_metadata(ancestor) {
            Ok(meta) => {
                if ancestor == path && !meta.is_dir() {
                    return Err(invalid());
                }
                let base = ancestor.canonicalize().map_err(|_| invalid())?;
                return if path == ancestor {
                    Ok(base)
                } else {
                    Ok(base.join(path.strip_prefix(ancestor).map_err(|_| invalid())?))
                };
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err(invalid()),
        }
    }
    Err(invalid())
}

pub(super) fn open(
    home: &Path,
    configured: Option<PathBuf>,
    version: &str,
    engineering: bool,
) -> NativeResult<PathBuf> {
    let profiles = ["Vesivo", "Vesivo-Development", "Vesivo-Engineering"];
    let index = if version.starts_with("0.0.") {
        1
    } else if engineering {
        2
    } else {
        0
    };
    let support = resolved(&home.join("Library/Application Support"))?;
    let dir = resolved(&configured.unwrap_or_else(|| support.join(profiles[index])))?;
    for (i, name) in profiles.iter().enumerate() {
        if i == index {
            continue;
        }
        let other = support.join(name);
        if dir
            .iter()
            .zip(other.iter())
            .all(|(a, b)| a.eq_ignore_ascii_case(b))
        {
            return Err(invalid());
        }
    }
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)
        .map_err(|_| invalid())?;
    let meta = fs::symlink_metadata(&dir).map_err(|_| invalid())?;
    if !meta.is_dir()
        || meta.uid() != unsafe { libc::geteuid() }
        || dir.canonicalize().map_err(|_| invalid())? != dir
    {
        return Err(invalid());
    }
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).map_err(|_| invalid())?;
    Ok(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_use_disjoint_profiles_before_updater_or_keychain_access() {
        let home = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join(".local")
            .join(uuid::Uuid::new_v4().to_string());
        let stable = open(&home, None, "1.1.0", false).unwrap();
        assert!(stable.ends_with("Library/Application Support/Vesivo"));
        let dev = open(&home, None, "0.0.105", false).unwrap();
        assert!(dev.ends_with("Vesivo-Development"));
        let sample = open(&home, None, "1.1.0", true).unwrap();
        assert!(sample.ends_with("Vesivo-Engineering"));
        let alias = home.join("alias");
        std::os::unix::fs::symlink(&stable, &alias).unwrap();
        for path in [
            stable.clone(),
            stable.with_file_name("vesivo"),
            alias.join("data"),
            dev.join("../Vesivo"),
            home.clone(),
        ] {
            assert!(open(&home, Some(path.clone()), "0.0.105", false).is_err());
            assert!(open(&home, Some(path), "1.1.0", true).is_err());
        }
        assert!(!stable.join("data").exists());
        assert!(open(&home, Some(dev), "1.1.0", false).is_err());
        let custom = home.join("isolated");
        assert_eq!(
            open(&home, Some(custom.clone()), "0.0.105", false).unwrap(),
            custom
        );
        fs::remove_dir_all(home).unwrap();
    }
}
