//! Only a message-bound user download. Neither the caller nor a CLI
//! response can supply a path, command, URL, or account.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use std::{
    os::unix::{
        fs::{DirBuilderExt, OpenOptionsExt},
        process::CommandExt,
    },
    path::PathBuf,
};
use vesivo_core::vision;

#[cfg(target_os = "macos")]
mod image_io;
#[cfg(target_os = "macos")]
pub(super) use image_io::{jpeg, pdf_bitmap};
#[cfg(test)]
mod tests;

const MAX_SOURCE: u64 = 24 * 1024 * 1024;
const FILE: &str = "original.bin";
struct Scratch(PathBuf);
impl Scratch {
    fn create(base: &Path) -> std::io::Result<Self> {
        let path = base.join(format!("vision-{}", uuid::Uuid::new_v4()));
        fs::DirBuilder::new().mode(0o700).create(&path)?;
        Ok(Self(path))
    }
    fn read(&self, size: u64) -> Option<Zeroizing<Vec<u8>>> {
        if !(1..=MAX_SOURCE).contains(&size) {
            return None;
        }
        let f = fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(self.0.join(FILE))
            .ok()?;
        let meta = f.metadata().ok()?;
        if !meta.is_file()
            || meta.len() != size
            || meta.nlink() != 1
            || meta.uid() != unsafe { libc::geteuid() }
        {
            return None;
        }
        let mut data = Zeroizing::new(Vec::with_capacity(size as usize));
        f.take(size + 1).read_to_end(&mut data).ok()?;
        (data.len() as u64 == size).then_some(data)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

// A force-quit can interrupt the CLI before Scratch::drop. Do not traverse
// links or remove unrelated files from the shared CLI working directory.
pub(super) fn cleanup(base: &Path) {
    let Ok(entries) = fs::read_dir(base) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(uuid) = name.to_str().and_then(|s| s.strip_prefix("vision-")) else {
            continue;
        };
        if !uuid::Uuid::parse_str(uuid)
            .is_ok_and(|id| id.to_string() == uuid && id.get_version_num() == 4)
            || !entry.metadata().is_ok_and(|m| {
                m.is_dir() && m.uid() == unsafe { libc::geteuid() } && m.mode() & 0o777 == 0o700
            })
        {
            continue;
        }
        let path = entry.path();
        let _ = fs::remove_file(path.join(FILE));
        let _ = fs::remove_dir(path);
    }
}

fn plan(p: &V) -> Option<Plan> {
    let mid = &p["messageId"];
    if p.as_object()?.len() != 2
        || !id(mid, "om_")
        || s(mid).len() > 160
        || !vision::key(s(&p["imageKey"]))
    {
        return None;
    }
    let mut plan = Plan::simple(&[
        "im",
        "+messages-resources-download",
        "--as",
        "user",
        "--message-id",
        s(mid),
        "--file-key",
        s(&p["imageKey"]),
        "--type",
        "image",
        "--output",
        FILE,
        "--format",
        "json",
    ]);
    plan.timeout = Duration::from_secs(15);
    plan.cap = 65536;
    Some(plan)
}

pub(super) fn download(root: &Path, cli: &Path, p: &V, cancelled: &dyn Fn() -> bool) -> V {
    let Some(plan) = plan(p) else {
        return fail("validation");
    };
    downloaded(root, cli, "messageImage", p, plan, cancelled)
}

pub(super) fn download_cloud(
    root: &Path,
    cli: &Path,
    name: &str,
    p: &V,
    cancelled: &dyn Fn() -> bool,
) -> V {
    let t = s(&p["token"]);
    if !token(t, 8, 128) || p.as_object().is_none_or(|o| o.len() != 1) {
        return fail("validation");
    }
    let mut plan = match name {
        "cloudFile" => Plan::simple(&[
            "drive",
            "+download",
            "--as",
            "user",
            "--file-token",
            t,
            "--output",
            FILE,
            "--format",
            "json",
        ]),
        "cloudMedia" => Plan::simple(&[
            "docs",
            "+media-download",
            "--as",
            "user",
            "--token",
            t,
            "--type",
            "media",
            "--output",
            FILE,
            "--format",
            "json",
        ]),
        _ => return fail("validation"),
    };
    plan.timeout = Duration::from_secs(15);
    plan.cap = 65536;
    downloaded(root, cli, name, p, plan, cancelled)
}

fn downloaded(
    root: &Path,
    cli: &Path,
    name: &str,
    p: &V,
    plan: Plan,
    cancelled: &dyn Fn() -> bool,
) -> V {
    let Ok(dir) = Scratch::create(&root.join("external/v1/feishu/cwd")) else {
        return fail("storage");
    };
    let mut cmd = environment(root, cli);
    cmd.current_dir(&dir.0);
    // Limit only the child performing this read, including temporary output.
    unsafe {
        cmd.pre_exec(|| {
            let bound = libc::rlimit {
                rlim_cur: MAX_SOURCE,
                rlim_max: MAX_SOURCE,
            };
            if libc::setrlimit(libc::RLIMIT_FSIZE, &bound) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let receipt = parse::handle(name, p, &plan, run(cmd, &plan, cancelled));
    if receipt["ok"] != true {
        return receipt;
    }
    if cancelled() {
        return fail("process");
    }
    let expected = uint(&receipt["data"]["size"]).or_else(|| {
        (name != "messageImage")
            .then(|| fs::symlink_metadata(dir.0.join(FILE)).ok().map(|m| m.len()))
            .flatten()
    });
    let Some(data) = dir.read(expected.unwrap_or(0)) else {
        return fail("protocol");
    };
    drop(dir);
    if name == "cloudFile" {
        let material = cloud::content::file(&data, cancelled);
        if cancelled() {
            return fail("process");
        }
        return material.map(ok).unwrap_or_else(|| fail("unsupported"));
    }
    #[cfg(target_os = "macos")]
    let image = image_io::jpeg(&data);
    #[cfg(not(target_os = "macos"))]
    let image: Option<Vec<u8>> = {
        drop(data);
        None
    };
    let Some(bytes) = image else {
        return fail("unsupported");
    };
    if cancelled() {
        return fail("process");
    }
    ok(json!({"messageId":p["messageId"],"jpeg":STANDARD.encode(Zeroizing::new(bytes).as_slice())}))
}

#[cfg(target_os = "macos")]
pub(crate) fn smaller_jpeg(encoded: &str) -> Option<String> {
    if encoded.len() > vision::MAX_ENCODED {
        return None;
    }
    let bytes = Zeroizing::new(STANDARD.decode(encoded).ok()?);
    let smaller = Zeroizing::new(image_io::smaller(&bytes)?);
    Some(STANDARD.encode(smaller.as_slice()))
}
