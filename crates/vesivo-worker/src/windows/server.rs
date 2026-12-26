use super::*;
use std::{
    ffi::OsString,
    fs::{self, File},
    os::windows::{ffi::OsStringExt, fs::OpenOptionsExt},
    sync::atomic::AtomicBool,
};
use tokio::task::JoinSet;
use vesivo_core::platform;
use windows_sys::Win32::{
    Storage::FileSystem::{FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ},
    System::Com::CoTaskMemFree,
    UI::Shell::{FOLDERID_ProgramData, SHGetKnownFolderPath},
};

fn storage(identity: &Identity) -> io::Result<PathBuf> {
    let mut ptr = null_mut();
    let program_data = unsafe {
        if SHGetKnownFolderPath(&FOLDERID_ProgramData, 0, null_mut(), &mut ptr) < 0 || ptr.is_null()
        {
            return Err(denied());
        }
        let mut size = 0;
        while *ptr.add(size) != 0 {
            size += 1;
        }
        let value = OsString::from_wide(std::slice::from_raw_parts(ptr, size));
        CoTaskMemFree(ptr.cast());
        PathBuf::from(value)
    };
    // Provisioning owns and protects the parent. This account alone creates
    // the private profile beneath it. No paths are taken from the caller.
    let parent = program_data.join("Vesivo").join(&identity.name);
    if !parent.is_dir() {
        return Err(denied());
    }
    let root = parent.join("profile");
    platform::create_private_dir_all(&root)?;
    // Give the bundled CLI an ordinary local drive path, as in the native
    // account probe. Verify its exact canonical form before passing it on.
    if !platform::canonical_storage_path(&root)? {
        return Err(denied());
    }
    Ok(root)
}

pub(super) struct Profile {
    // Prevent write/delete replacement of the immutable CLI during the session.
    _image: File,
    paths: &'static (PathBuf, PathBuf),
}

pub(super) fn prepare(identity: &Identity) -> io::Result<Profile> {
    let exe = env::current_exe()?.canonicalize()?;
    if !exe.ends_with("resources/worker/vesivo-worker.exe") {
        return Err(denied());
    }
    let cli = exe
        .ancestors()
        .nth(2)
        .ok_or_else(denied)?
        .join("cli/lark-cli.exe");
    let mut image = fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(&cli)?;
    if platform::file_id(&image)? != platform::path_id(&cli)?
        || !image.metadata()?.is_file()
        || image.metadata()?.len() > 128 * 1024 * 1024
    {
        return Err(denied());
    }
    let mut hash = Sha256::new();
    io::copy(&mut image, &mut hash)?;
    let lock: V = serde_json::from_str(include_str!("../../../../config/windows-assets.json"))
        .map_err(|_| denied())?;
    if lock["binarySha256"] != format!("{:x}", hash.finalize()) {
        return Err(denied());
    }
    let root = storage(identity)?;
    adapter::service_profile::prepare(&root).map_err(|_| denied())?;
    adapter::SERVICE_PROFILE
        .set((root, cli))
        .map_err(|_| denied())?;
    let paths = adapter::SERVICE_PROFILE.get().ok_or_else(denied)?;
    adapter::cleanup_scratch(&paths.0, &paths.1);
    Ok(Profile {
        _image: image,
        paths,
    })
}

fn stopping() -> bool {
    scm::STOPPING.load(Ordering::Acquire)
}

pub(super) async fn serve(
    identity: &Identity,
    sid: &str,
    profile: Profile,
    mut listener: NamedPipeServer,
) -> io::Result<()> {
    let mut work = JoinSet::new();
    let started = Instant::now();
    let mut owner: Option<security::Peer> = None;
    let mut tick = tokio::time::interval(Duration::from_millis(100));
    let mut failure = None;
    loop {
        tokio::select! {
            biased;
            _=tick.tick()=>{
                if stopping() || owner.as_ref().map_or_else(
                    ||started.elapsed()>=Duration::from_secs(25),|peer|!peer.running()) {
                    break;
                }
            }
            Some(result)=work.join_next(), if !work.is_empty()=>{
                if result.is_err(){failure=Some(denied());break;}
            }
            result=listener.connect(), if work.len()<6 => {
                if let Err(e)=result {failure=Some(e);break;}
                let next=match security::listen(identity,sid,false) {
                    Ok(next)=>next, Err(e)=>{failure=Some(e);break;}
                };
                let pipe=std::mem::replace(&mut listener,next);
                let Ok(peer)=security::Peer::inspect(&pipe) else{continue};
                if let Some(current)=&owner {
                    if current.pid!=peer.pid || !current.running(){continue;}
                } else {
                    owner=Some(peer);
                }
                let paths=profile.paths;
                work.spawn(async move {let _=handle(pipe,paths).await;});
            }
        }
    }
    scm::STOPPING.store(true, Ordering::Release);
    drop(listener);
    while work.join_next().await.is_some() {}
    drop(profile);
    failure.map_or(Ok(()), Err)
}

async fn handle(mut pipe: NamedPipeServer, paths: &'static (PathBuf, PathBuf)) -> io::Result<()> {
    let request = timeout(
        Duration::from_secs(5),
        receive::<Request>(&mut pipe, MAX_REQUEST),
    )
    .await
    .map_err(|_| bad_frame())??;
    if !request.valid() || stopping() {
        return Err(denied());
    }
    let cancelled = Arc::new(AtomicBool::new(false));
    let flag = cancelled.clone();
    let mut task = tokio::task::spawn_blocking(move || {
        let limit = request.reply_limit();
        let reply = dispatch(request, paths, &flag);
        encode_reply(&reply, limit)
    });
    let reply = tokio::select! {
        result=&mut task=>result.map_err(|_|denied())??,
        // A disconnected owner, a cancellation record or any unexpected bytes
        // stop the in-flight CLI and wait for its recovery record to settle.
        _=pipe.read_u8()=>{
            cancelled.store(true,Ordering::Release);
            let _=task.await;
            return Ok(());
        }
    };
    timeout(Duration::from_secs(10), async {
        send_frame(&mut pipe, &reply).await?;
        if pipe.read_u8().await? != ACK {
            return Err(bad_frame());
        }
        Ok(())
    })
    .await
    .map_err(|_| bad_frame())?
}

fn dispatch(request: Request, paths: &(PathBuf, PathBuf), flag: &AtomicBool) -> Reply {
    if request.kind == READY {
        return Ok(V::Bool(true));
    }
    #[cfg(feature = "windows-acceptance")]
    if request.kind == "acceptance" {
        let action = s(&request.params["action"]);
        if request.params != json!({"action":action}) {
            return Err("validation".into());
        }
        return adapter::service_profile::acceptance(&paths.0, &paths.1, action, &|| {
            stopping() || flag.load(Ordering::Acquire)
        })
        .map(|()| V::Bool(true))
        .map_err(|e| e.kind);
    }
    adapter::service_profile::dispatch(&paths.0, &paths.1, &request.kind, request.params, &|| {
        stopping() || flag.load(Ordering::Acquire)
    })
    .map_err(|e| e.kind)
}
