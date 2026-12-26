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

mod admin;
mod client;
mod scm;
mod security;
mod server;
pub(super) use admin::admin;
pub(super) use client::{available, call, initialize, live};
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
        let name = Self::name_for(vesivo_core::platform::WINDOWS_PROFILE, &owner);
        Ok(Self { owner, name })
    }
    fn name_for(channel: &str, owner: &str) -> String {
        let digest = format!("{:x}", Sha256::digest(format!("{channel}|{owner}")));
        format!("VesivoFeishu-{}", &digest[..24])
    }
    fn account(&self) -> String {
        format!("NT SERVICE\\{}", self.name)
    }
    fn pipe(&self) -> String {
        format!(r"\\.\pipe\{}.v1", self.name)
    }
    fn app(&self) -> io::Result<String> {
        let path = env::current_exe()?.canonicalize()?;
        self.command(&path)
    }
    fn command(&self, path: &Path) -> io::Result<String> {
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
// Up to 8 MiB of document text (each byte can expand to a six-byte JSON
// escape), 12 MiB of base64 pictures and the response envelope. This budget
// is private to the service pipe. It never changes the desktop/model limits.
const MAX_DOCUMENT_REPLY: usize = 64 * 1024 * 1024;
const REPLY_TOO_LARGE: &str = "reply_too_large";
type Reply = std::result::Result<V, String>;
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

// The budget is derived independently at each end, never sent as a field.
#[derive(serde::Deserialize)]
#[serde(tag = "name", rename_all = "camelCase", deny_unknown_fields)]
enum DocumentRead {
    CloudFile {
        params: FileToken,
        slot: Option<uuid::Uuid>,
    },
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct FileToken {
    token: String,
}

impl Request {
    fn valid(&self) -> bool {
        (operation(&self.kind) && self.params.is_object())
            || (self.kind == READY && self.params == V::Null)
    }

    fn reply_limit(&self) -> usize {
        use serde::Deserialize;
        if self.kind == "cli"
            && self.params["name"] == "cloudFile"
            && let Ok(DocumentRead::CloudFile { params, slot }) =
                DocumentRead::deserialize(&self.params)
            && slot.is_none_or(|id| !id.is_nil())
            && (8..=128).contains(&params.token.len())
            && params
                .token
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
        {
            MAX_DOCUMENT_REPLY
        } else {
            MAX_REPLY
        }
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
// Abort serialization at the wire limit, before sending even the header.
// A socket failure after publication must never cause a second frame.
struct BoundedFrame {
    bytes: Zeroizing<Vec<u8>>,
    limit: usize,
}
impl io::Write for BoundedFrame {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if data.len() > self.limit - self.bytes.len() {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        self.bytes.extend_from_slice(data);
        Ok(data.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn encode_frame(v: &impl serde::Serialize, limit: usize) -> io::Result<Zeroizing<Vec<u8>>> {
    let mut frame = BoundedFrame {
        bytes: Zeroizing::new(Vec::new()),
        limit,
    };
    serde_json::to_writer(&mut frame, v).map_err(io::Error::from)?;
    if frame.bytes.is_empty() {
        return Err(bad_frame());
    }
    Ok(frame.bytes)
}

fn encode_reply(reply: &Reply, limit: usize) -> io::Result<Zeroizing<Vec<u8>>> {
    match encode_frame(reply, limit) {
        Err(error) if error.kind() == io::ErrorKind::FileTooLarge => {
            encode_frame(&Reply::Err(REPLY_TOO_LARGE.into()), limit)
        }
        result => result,
    }
}

async fn send_frame(stream: &mut (impl AsyncWrite + Unpin), bytes: &[u8]) -> io::Result<()> {
    stream.write_u32(bytes.len() as u32).await?;
    stream.write_all(bytes).await?;
    stream.flush().await
}

#[cfg(test)]
mod tests {
    use super::*;
    fn document() -> Request {
        Request {
            kind: "cli".into(),
            params: json!({"name":"cloudFile","slot":null,"params":{"token":"synthetic_file"}}),
        }
    }

    #[test]
    fn only_document_reads_get_a_larger_local_reply() {
        assert_eq!(MAX_REQUEST, 512 * 1024);
        assert_eq!(MAX_REPLY, 8 * 1024 * 1024 + 4096);
        assert_eq!(MAX_DOCUMENT_REPLY, 64 * 1024 * 1024);
        let mut request = document();
        assert_eq!(request.reply_limit(), MAX_DOCUMENT_REPLY);
        request.params["slot"] = json!(uuid::Uuid::new_v4());
        assert_eq!(request.reply_limit(), MAX_DOCUMENT_REPLY);
        for kind in [
            "profile",
            "registration",
            "credential",
            "ready",
            "acceptance",
        ] {
            request.kind = kind.into();
            assert_eq!(request.reply_limit(), MAX_REPLY);
        }
        request.kind = "cli".into();
        for name in [
            "cloudMedia",
            "messageImage",
            "sendText",
            "cloudSlides",
            "cloudfile",
            "unknown",
        ] {
            request.params["name"] = json!(name);
            assert_eq!(request.reply_limit(), MAX_REPLY);
        }
        for params in [
            json!({"name":"cloudFile","params":{"token":"synthetic_file","limit":999}}),
            json!({"name":"cloudFile","params":{"token":"synthetic_file"},"replyLimit":999}),
            json!({"name":"cloudFile","params":{"token":"synthetic_file"},"slot":"../"}),
            json!({"name":"cloudFile","params":{"token":"../../private"}}),
            json!({"name":"cloudFile","params":{}}),
        ] {
            request.params = params;
            assert_eq!(request.reply_limit(), MAX_REPLY);
        }
    }

    #[tokio::test]
    async fn escaped_document_and_picture_cross_the_old_reply_limit_without_changing_other_frames()
    {
        let source: Reply = Ok(json!({"ok":true,"identity":"user","data":{
            "text":"line\n".repeat(4096),"pictures":["A".repeat(8*1024*1024)]
        }}));
        let limit = document().reply_limit();
        let frame = encode_reply(&source, limit).unwrap();
        assert!(frame.len() > MAX_REPLY);
        let (mut sender, mut reader) = tokio::io::duplex(65536);
        let (written, received) = tokio::join!(
            send_frame(&mut sender, &frame),
            receive::<Reply>(&mut reader, limit)
        );
        written.unwrap();
        assert!(received.unwrap() == source);
        let fallback = encode_reply(&source, MAX_REPLY).unwrap();
        assert_eq!(
            serde_json::from_slice::<Reply>(&fallback)
                .unwrap()
                .unwrap_err(),
            REPLY_TOO_LARGE
        );
    }

    #[tokio::test]
    async fn bounded_json_counts_escapes_and_rejects_large_headers_before_body_allocation() {
        let sample = Reply::Ok(json!({"text":"\u{1}".repeat(64)}));
        let expected = serde_json::to_vec(&sample).unwrap();
        assert_eq!(&*encode_frame(&sample, expected.len()).unwrap(), &expected);
        assert_eq!(
            encode_frame(&sample, expected.len() - 1)
                .unwrap_err()
                .kind(),
            io::ErrorKind::FileTooLarge
        );
        let too_large = encode_reply(&sample, expected.len() - 1).unwrap();
        assert_eq!(
            serde_json::from_slice::<Reply>(&too_large)
                .unwrap()
                .unwrap_err(),
            REPLY_TOO_LARGE
        );
        for limit in [MAX_REQUEST, MAX_REPLY, MAX_DOCUMENT_REPLY] {
            let header = (limit as u32 + 1).to_be_bytes();
            assert_eq!(
                receive::<V>(&mut &header[..], limit)
                    .await
                    .unwrap_err()
                    .kind(),
                io::ErrorKind::InvalidData
            );
        }
    }
    #[test]
    fn service_names_are_per_owner_and_reject_non_users() {
        let a = Identity::new("S-1-5-21-1-2-3-1001".into()).unwrap();
        let b = Identity::new("S-1-5-21-1-2-3-1002".into()).unwrap();
        assert_ne!(a.pipe(), b.pipe());
        let cases = ["Vesivo-Development", "Vesivo-Engineering", "Vesivo"];
        let names: std::collections::HashSet<_> = cases
            .iter()
            .map(|c| Identity::name_for(c, &a.owner))
            .collect();
        assert_eq!(names.len(), cases.len());
        assert!(names.contains(&a.name));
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
            let bytes = encode_frame(&value, MAX_REQUEST).unwrap();
            send_frame(&mut packet, &bytes).await.unwrap();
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
