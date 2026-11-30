//! Process-local roots only. No host environment/configuration/credential is copied.
#[path = "codex_policy.rs"]
mod policy;
use crate::protocol::{NativeError, NativeResult};
pub(crate) use policy::Guard as PolicyGuard;
#[cfg(unix)]
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

pub(crate) const PROFILE: &str = "vesivo-isolated-local-auth-v1";
fn blocked() -> NativeError {
    NativeError::new(
        "unsupported",
        "无法保护 Vesivo 独立 Codex 数据目录，请使用 API。",
    )
}
pub(crate) fn private_directory(path: &Path) -> NativeResult<()> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let mut builder = fs::DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }
            builder.create(path).map_err(|_| blocked())?;
            fs::symlink_metadata(path).map_err(|_| blocked())?
        }
        Err(_) => return Err(blocked()),
    };
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err(blocked());
    }
    #[cfg(unix)]
    if metadata.uid() != unsafe { libc::geteuid() }
        || metadata.permissions().mode() & 0o777 != 0o700
    {
        return Err(blocked());
    }
    Ok(())
}
pub(crate) fn prepare(codex_home: &Path) -> NativeResult<()> {
    let root = codex_home.parent().ok_or_else(blocked)?;
    for path in [
        codex_home.to_path_buf(),
        root.join("home"),
        root.join("config"),
        root.join("cache"),
        root.join("data"),
        root.join("state"),
        root.join("tmp"),
        root.join("runtime"),
    ] {
        private_directory(&path)?;
    }
    crate::codex_tls::prepare(codex_home)
}
pub(crate) fn environment(
    command: &mut Command,
    codex_home: &Path,
    cwd: &Path,
) -> NativeResult<()> {
    let root = codex_home.parent().ok_or_else(blocked)?;
    if !root.is_absolute() || !cwd.is_absolute() {
        return Err(blocked());
    }
    // Command owns this environment. std::env is never changed or inherited.
    for (key, path) in [
        ("HOME", root.join("home")),
        ("CFFIXED_USER_HOME", root.join("home")),
        ("CODEX_HOME", PathBuf::from(codex_home)),
        ("XDG_CONFIG_HOME", root.join("config")),
        ("XDG_CACHE_HOME", root.join("cache")),
        ("XDG_DATA_HOME", root.join("data")),
        ("XDG_STATE_HOME", root.join("state")),
        ("XDG_RUNTIME_DIR", root.join("runtime")),
        ("TMPDIR", root.join("tmp")),
    ] {
        command.env(key, path);
    }
    let scratch = cwd.parent().ok_or_else(blocked)?;
    command
        .env("OPENSSL_CONF", scratch.join("openssl.cnf"))
        .env("OPENSSL_CONF_INCLUDE", scratch);
    command
        .env("LANG", "en_US.UTF-8")
        .env("LC_ALL", "C")
        .env("TERM", "dumb");
    Ok(())
}
