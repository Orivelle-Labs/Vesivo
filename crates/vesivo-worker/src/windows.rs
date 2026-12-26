//! Only this process, executing as its registered virtual service account,
//! may run the bundled Feishu CLI. The ordinary desktop process uses a local
//! authenticated pipe with a bounded, typed request, never an executable,
//! file path, shell command, environment, or general registry operation.
use super::*;
use sha2::{Digest, Sha256};
use std::{
    mem::{size_of, size_of_val},
    os::windows::io::{AsRawHandle, FromRawHandle, IntoRawHandle, OwnedHandle},
    ptr::{null, null_mut},
    sync::OnceLock,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::windows::named_pipe::{NamedPipeClient, NamedPipeServer, ServerOptions},
    time::{sleep, timeout},
};
use windows_sys::Win32::System::Services::*;

mod client;
mod scm;
mod security;
mod server;
pub(super) use client::{available, call, initialize};
#[cfg(feature = "windows-acceptance")]
pub(super) fn acceptance(action: &str) -> Result<()> {
    if !matches!(action, "create" | "verify" | "clear" | "empty") {
        return Err(safe_error("validation"));
    }
    initialize().inspect_err(|err| {
        let stage = match err.kind.as_str() {
            "permission" => "inspect_grant",
            "storage" => "owner_identity",
            "unsupported" => "open_service",
            _ => "handshake",
        };
        eprintln!("VESIVO_WINDOWS_FAIL {stage}");
    })?;
    if call("acceptance", json!({"action":action}), &|| false).inspect_err(|err| {
        let stage = &err.kind;
        if stage.len() <= 48 && stage.bytes().all(|b| b.is_ascii_lowercase() || b == b'_') {
            eprintln!("VESIVO_WINDOWS_FAIL {stage}");
        }
    })? != true
    {
        return Err(safe_error("protocol"));
    }
    println!("VESIVO_WINDOWS_OK {action}");
    Ok(())
}
pub(super) use scm::service;

fn denied() -> io::Error {
    io::ErrorKind::PermissionDenied.into()
}
fn bad_frame() -> io::Error {
    io::ErrorKind::InvalidData.into()
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

struct Identity {
    owner: String,
    name: String,
}

impl Identity {
    fn new(owner: String) -> io::Result<Self> {
        // Never interpolate a caller-provided string into SDDL. Parse a
        // canonical desktop account SID with its expected number of fields.
        let fields: Vec<_> = owner.split('-').collect();
        if owner.len() > 128
            || !(matches!(
                fields.as_slice(),
                ["S", "1", "5", "21", _, _, _, _] | ["S", "1", "12", "1", _, _, _, _]
            ))
            || !fields[4..]
                .iter()
                .all(|s| s.parse::<u32>().is_ok_and(|n| n.to_string() == *s))
        {
            return Err(denied());
        }
        let digest = format!("{:x}", Sha256::digest(owner.as_bytes()));
        Ok(Self {
            owner,
            name: format!("VesivoFeishu-{}", &digest[..24]),
        })
    }
    fn account(&self) -> String {
        format!("NT SERVICE\\{}", self.name)
    }
    fn pipe(&self) -> String {
        format!(r"\\.\pipe\{}.v1", self.name)
    }
    fn app(&self) -> io::Result<String> {
        let path = env::current_exe()?.canonicalize()?;
        let path = path.to_str().ok_or_else(denied)?;
        let path = path.strip_prefix(r"\\?\").unwrap_or(path);
        if path.contains(['"', '\n', '\r'])
            || !path.ends_with(r"\resources\worker\vesivo-worker.exe")
        {
            return Err(denied());
        }
        Ok(format!("\"{path}\" --feishu-service {}", self.owner))
    }
}

const MAX_REQUEST: usize = 512 * 1024;
const MAX_REPLY: usize = vesivo_core::vision::FRAME_BYTES + 4096;
const READY: &str = "ready";
const ACK: u8 = 0x06;
const CANCEL: u8 = 0x18;

fn operation(kind: &str) -> bool {
    #[cfg(feature = "windows-acceptance")]
    if kind == "acceptance" {
        return true;
    }
    matches!(kind, "profile" | "credential" | "registration" | "cli")
}
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    kind: String,
    params: V,
}
impl Request {
    fn valid(&self) -> bool {
        (operation(&self.kind) && self.params.is_object())
            || (self.kind == READY && self.params == V::Null)
    }
}

async fn receive<T: serde::de::DeserializeOwned>(
    stream: &mut (impl AsyncRead + Unpin),
    limit: usize,
) -> io::Result<T> {
    let len = stream.read_u32().await? as usize;
    if len == 0 || len > limit {
        return Err(bad_frame());
    }
    let mut data = Zeroizing::new(vec![0; len]);
    stream.read_exact(&mut data).await?;
    serde_json::from_slice(&data).map_err(|_| bad_frame())
}
async fn write_frame(
    stream: &mut (impl AsyncWrite + Unpin),
    v: &impl serde::Serialize,
    limit: usize,
) -> io::Result<()> {
    let bytes = Zeroizing::new(serde_json::to_vec(v).map_err(|_| bad_frame())?);
    if bytes.is_empty() || bytes.len() > limit {
        return Err(bad_frame());
    }
    stream.write_u32(bytes.len() as u32).await?;
    stream.write_all(&bytes).await?;
    stream.flush().await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn service_names_are_per_owner_and_reject_non_users() {
        let a = Identity::new("S-1-5-21-1-2-3-1001".into()).unwrap();
        let b = Identity::new("S-1-5-21-1-2-3-1002".into()).unwrap();
        assert_ne!(a.pipe(), b.pipe());
        assert_eq!(a.name, Identity::new(a.owner.clone()).unwrap().name);
        assert!(Identity::new("S-1-12-1-0-1-3-3124902000".into()).is_ok());
        for bad in [
            "",
            "S-1-5-18",
            "S-1-5-32-544",
            "S-1-5-21-2-0-04-1001",
            "S-1-5-21-1-2-3-4)(A;;GA;;;WD",
            "S-1-5-80-1-2-3-4-5",
        ] {
            assert!(Identity::new(bad.into()).is_err());
        }
    }
    #[tokio::test]
    async fn reject_unknown_or_oversize_requests_before_work() {
        for value in [
            json!({"kind":"cli","params":{},"argv":["config"]}),
            json!({"kind":"ready","params":{}}),
            json!({"kind":"cmd","params":{}}),
            json!({"kind":"cli","params":"bad"}),
        ] {
            let mut packet = vec![];
            write_frame(&mut packet, &value, MAX_REQUEST).await.unwrap();
            assert!(
                !receive::<Request>(&mut packet.as_slice(), MAX_REQUEST)
                    .await
                    .is_ok_and(|q| q.valid())
            );
        }
        let bytes = (MAX_REQUEST as u32 + 1).to_be_bytes();
        assert_eq!(
            receive::<V>(&mut &bytes[..], MAX_REQUEST)
                .await
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidData
        );
    }
}
