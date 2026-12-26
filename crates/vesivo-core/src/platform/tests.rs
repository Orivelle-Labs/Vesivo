use super::*;
use std::{fs, io::Write, path::PathBuf};

#[cfg(windows)]
mod windows;

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../.local/platform-tests")
            .join(uuid::Uuid::new_v4().to_string());
        create_private_dir_all(&root).unwrap();
        check_private_dir(&root).unwrap();
        Self(root.canonicalize().unwrap())
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn private_creation_identity_and_no_clobber() {
    let scratch = Scratch::new();
    let old = scratch.0.join("旧消息.sqlite");
    let new = scratch.0.join("new.tmp");
    let mut existing = create_private_file(&old).unwrap();
    existing.write_all(b"old").unwrap();
    existing.sync_all().unwrap();
    let id = file_id(&existing).unwrap();
    assert_eq!(path_id(&old).unwrap(), id);
    assert!(create_private_file(&old).is_err());
    assert!(check_owned_dir(&old).is_err());
    assert!(open_private_file(&scratch.0).is_err());
    let mut candidate = create_private_file(&new).unwrap();
    candidate.write_all(b"new").unwrap();
    candidate.sync_all().unwrap();
    let other = file_id(&candidate).unwrap();
    assert_ne!(id, other);
    drop(candidate);
    assert_eq!(
        publish_new(&new, &old).unwrap_err().kind(),
        io::ErrorKind::AlreadyExists
    );
    assert_eq!(fs::read(&old).unwrap(), b"old");
    // The prior owner still holds an open handle while the worker adopts.
    existing.try_lock().unwrap();
    replace(&new, &old).unwrap();
    sync_dir(&scratch.0).unwrap();
    assert_eq!(file_id(&existing).unwrap(), id);
    assert_eq!(file_id(&open_private_file(&old).unwrap()).unwrap(), other);
    assert_eq!(fs::read(&old).unwrap(), b"new");
    assert!(!new.exists());
}

#[test]
fn hard_link_is_never_a_private_file() {
    let scratch = Scratch::new();
    let file = scratch.0.join("private");
    let alias = scratch.0.join("alias");
    drop(create_private_file(&file).unwrap());
    fs::hard_link(&file, &alias).unwrap();
    assert!(open_private_file(&alias).is_err());
    assert!(check_owned_file(&file).is_err());
    assert!(set_private_file(&alias).is_err());
    fs::remove_file(alias).unwrap();
    check_private_file(file).unwrap();
}

#[cfg(unix)]
#[test]
fn legacy_permissions_and_symlinks_remain_rejected() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let scratch = Scratch::new();
    let file = scratch.0.join("private");
    let link = scratch.0.join("alias");
    drop(create_private_file(&file).unwrap());
    fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(open_private_file(&file).is_err());
    set_private_file(&file).unwrap();
    symlink(&file, &link).unwrap();
    assert!(open_private_file(&link).is_err());
    assert!(set_private_file(&link).is_err());
    check_private_file(&file).unwrap();
}

#[cfg(windows)]
#[test]
fn windows_rejects_alternate_streams_and_relative_paths() {
    let scratch = Scratch::new();
    let file = scratch.0.join("data");
    drop(create_private_file(&file).unwrap());
    assert!(open_private_file(scratch.0.join("data::$DATA")).is_err());
    assert!(create_private_file(scratch.0.join("data:other")).is_err());
    assert!(open_private_file("data").is_err());
    assert!(current_sid().unwrap().starts_with("S-1-"));
}
