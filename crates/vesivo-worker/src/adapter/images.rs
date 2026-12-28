//! Only a message-bound user download. Neither the caller nor a CLI
//! response can supply a path, command, URL, or account.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
#[cfg(unix)]
use std::os::unix::{
    fs::{MetadataExt, OpenOptionsExt},
    process::CommandExt,
};
use std::path::PathBuf;
use vesivo_core::platform;
use vesivo_core::vision;

#[cfg(target_os = "macos")]
mod image_io;
#[cfg(any(windows, target_os = "macos"))]
mod large_png;
#[cfg(any(windows, target_os = "macos"))]
mod limits;
#[cfg(target_os = "macos")]
pub(super) use image_io::{jpeg, pdf_bitmap};
#[cfg(windows)]
#[path = "images/image_io_windows.rs"]
mod image_io;
#[cfg(windows)]
pub(super) use image_io::{PdfRaster, jpeg};
#[cfg(test)]
mod tests;

const MAX_SOURCE: u64 = 24 * 1024 * 1024;
const FILE: &str = "original.bin";
struct Scratch(PathBuf);
impl Scratch {
    fn create(base: &Path) -> std::io::Result<Self> {
        let path = base.join(format!("vision-{}", uuid::Uuid::new_v4()));
        platform::create_private_dir(&path)?;
        Ok(Self(path))
    }
    fn read(&self, size: u64) -> Option<Zeroizing<Vec<u8>>> {
        if !(1..=MAX_SOURCE).contains(&size) {
            return None;
        }
        #[cfg(windows)]
        let f = platform::open_private_file(self.0.join(FILE)).ok()?;
        #[cfg(unix)]
        let f = fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(self.0.join(FILE))
            .ok()?;
        let meta = f.metadata().ok()?;
        if !meta.is_file() || meta.len() != size {
            return None;
        }
        #[cfg(unix)]
        if meta.nlink() != 1 || meta.uid() != unsafe { libc::geteuid() } {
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
            || platform::check_private_dir(entry.path()).is_err()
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

pub(super) fn download(cmd: Command, p: &V, cancelled: &dyn Fn() -> bool) -> V {
    let Some(plan) = plan(p) else {
        return fail("validation");
    };
    downloaded(cmd, "messageImage", p, plan, cancelled)
}

pub(super) fn download_cloud(cmd: Command, name: &str, p: &V, cancelled: &dyn Fn() -> bool) -> V {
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
    downloaded(cmd, name, p, plan, cancelled)
}

fn downloaded(mut cmd: Command, name: &str, p: &V, plan: Plan, cancelled: &dyn Fn() -> bool) -> V {
    let Some(dir) = cmd
        .get_current_dir()
        .and_then(|cwd| Scratch::create(cwd).ok())
    else {
        return fail("storage");
    };
    cmd.current_dir(&dir.0);
    // Limit only the child performing this read, including temporary output.
    #[cfg(unix)]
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
    #[cfg(windows)]
    let monitor = &|| {
        cancelled()
            || fs::read_dir(&dir.0).map_or(true, |mut entries| {
                entries
                    .try_fold(0u64, |sum, entry| {
                        let meta = entry.ok()?.metadata().ok()?;
                        meta.is_file().then_some(())?;
                        sum.checked_add(meta.len())
                    })
                    .is_none_or(|bytes| bytes > MAX_SOURCE)
            })
    };
    #[cfg(unix)]
    let monitor = cancelled;
    let receipt = parse::handle(name, p, &plan, run(cmd, &plan, monitor));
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
    #[cfg(not(any(windows, target_os = "macos")))]
    return fail("unsupported");
    #[cfg(any(windows, target_os = "macos"))]
    normalized(name, p, &data, cancelled)
}

#[cfg(any(windows, target_os = "macos"))]
fn normalized(name: &str, p: &V, data: &[u8], cancelled: &dyn Fn() -> bool) -> V {
    use limits::ImageError;
    let image = match image_io::normalize(data, vision::MAX_JPEG) {
        Err(ImageError::Dimensions)
            if name == "messageImage"
                && matches!(limits::format(data), Ok(limits::Format::Png)) =>
        {
            large_png::preview(data, cancelled)
                .and_then(|small| image_io::normalize(&small, vision::MAX_JPEG))
        }
        other => other,
    };
    let bytes = match image {
        Ok(bytes) => bytes,
        Err(ImageError::Cancelled) => return fail("process"),
        Err(reason) => {
            let mut out = fail("unsupported");
            if name == "messageImage"
                && let Some(code) = reason.subtype()
            {
                out["subtype"] = json!(code);
            }
            return out;
        }
    };
    if cancelled() {
        return fail("process");
    }
    ok(json!({"messageId":p["messageId"],"jpeg":STANDARD.encode(Zeroizing::new(bytes).as_slice())}))
}

#[cfg(any(windows, target_os = "macos"))]
pub(crate) fn smaller_jpeg(encoded: &str) -> Option<String> {
    if encoded.len() > vision::MAX_ENCODED {
        return None;
    }
    let bytes = Zeroizing::new(STANDARD.decode(encoded).ok()?);
    let smaller = Zeroizing::new(image_io::smaller(&bytes)?);
    Some(STANDARD.encode(smaller.as_slice()))
}
