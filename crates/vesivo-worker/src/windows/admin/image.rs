use super::{denied, security};
use sha2::{Digest, Sha256};
use std::{
    env,
    fs::OpenOptions,
    io,
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};
use vesivo_core::platform;
use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ};

const WORKER: &str = "vesivo-worker.exe";

pub(super) fn valid_stage_name(name: &str) -> bool {
    name.strip_prefix("Vesivo.Setup-").is_some_and(|id| {
        id.len() == 32
            && id
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}

pub(super) fn stage(programs: &Path) -> io::Result<PathBuf> {
    let exe = env::current_exe()?;
    let name = exe
        .parent()
        .and_then(Path::file_name)
        .and_then(|n| n.to_str())
        .ok_or_else(denied)?;
    if !valid_stage_name(name) {
        return Err(denied());
    }
    let stage = programs.join(name);
    let expected = stage.join(WORKER);
    security::check_image(&stage, true)?;
    security::check_image(&expected, false)?;
    if platform::path_id(&exe)? != platform::path_id(&expected)?
        || !platform::canonical_storage_path(&stage)?
    {
        return Err(denied());
    }
    Ok(stage)
}

fn digest(path: &Path, limit: u64) -> io::Result<String> {
    security::check_image(path, false)?;
    let mut file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let size = file.metadata()?.len();
    if !(1..=limit).contains(&size) || platform::file_id(&file)? != platform::path_id(path)? {
        return Err(denied());
    }
    let mut hash = Sha256::new();
    if io::copy(&mut file, &mut hash)? != size {
        return Err(denied());
    }
    Ok(format!("{:x}", hash.finalize()))
}

pub(super) fn installed(root: &Path, stage: Option<&Path>) -> io::Result<()> {
    let resources = root.join("resources");
    let worker = resources.join("worker");
    let cli = resources.join("cli");
    for path in [root, &resources, &worker, &cli] {
        security::check_image(path, true)?;
    }
    let worker = worker.join(WORKER);
    let cli = cli.join("lark-cli.exe");
    security::check_image(&root.join("Vesivo.exe"), false)?;
    if let Some(stage) = stage {
        // The worker is part of the trusted installer payload. Do not rely
        // solely on a mutable on-disk resource manifest for its own digest.
        let lock: serde_json::Value =
            serde_json::from_str(include_str!("../../../../../config/windows-assets.json"))
                .map_err(|_| denied())?;
        if digest(&worker, 512 << 20)? != digest(&stage.join(WORKER), 512 << 20)?
            || lock["binarySha256"] != digest(&cli, 128 << 20)?
        {
            return Err(denied());
        }
    } else {
        // An earlier, restored version can have different pinned assets.
        security::check_image(&worker, false)?;
        security::check_image(&cli, false)?;
    }
    Ok(())
}
