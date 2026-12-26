//! Desktop-user storage and WebView2 controls. The Feishu service never owns
//! this profile or receives its path.
use crate::{
    HostState,
    protocol::{NativeError, NativeResult},
};
use std::{
    fs::{self, File},
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::{Path, PathBuf},
    sync::{Mutex, mpsc},
    time::Duration,
};
use tauri::{AppHandle, Manager, WebviewWindow, WebviewWindowBuilder, WindowEvent, Wry};
use vesivo_core::platform;
use webview2_com::{
    Microsoft::Web::WebView2::Win32::{
        ICoreWebView2, ICoreWebView2_13, ICoreWebView2Environment7, ICoreWebView2Settings4,
    },
    take_pwstr,
};
use windows::{
    Win32::{
        Foundation::{HANDLE, WAIT_OBJECT_0},
        System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
    },
    core::{BOOL, Interface, PWSTR},
};

// Windows cannot lock an open directory as macOS does. Keep a stable file in
// the private profile until the worker has acquired its lifetime owner lock.
pub(super) fn startup_lock(data: &Path) -> NativeResult<File> {
    let path = data.join("desktop.startup.lock");
    let file = match platform::create_private_file(&path) {
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => platform::open_private_file(&path),
        result => result,
    }
    .map_err(|_| NativeError::new("storage", "无法打开启动锁。"))?;
    file.try_lock()
        .map_err(|_| NativeError::new("conflict", "另一实例正在接管本机数据。"))?;
    if !platform::file_id(&file)
        .is_ok_and(|id| platform::path_id(&path).is_ok_and(|other| id == other))
    {
        return Err(NativeError::new("storage", "启动锁身份发生变化。"));
    }
    Ok(file)
}

const AUTH_ROOT: &str = "auth-webviews";
const MARKER: &str = "vesivo.owner";

struct Attempt {
    path: PathBuf,
    marker: File,
}

impl Attempt {
    fn new(data: &Path) -> io::Result<Self> {
        let root = data.join(AUTH_ROOT);
        platform::create_private_dir_all(&root)?;
        let path = root.join(uuid::Uuid::new_v4().to_string());
        platform::create_private_dir(&path)?;
        let marker = platform::create_private_file(path.join(MARKER))?;
        marker.try_lock()?;
        Ok(Self { path, marker })
    }

    fn remove(self) -> io::Result<()> {
        platform::check_private_dir(&self.path)?;
        let owner = self.path.join(MARKER);
        if platform::file_id(&self.marker)? != platform::path_id(&owner)? {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        // Delete only the browser subtree. Keep the locked marker intact if
        // WebView2 is still releasing files so a later launch can retry.
        let browser = self.path.join("browser");
        if browser.try_exists()? {
            platform::check_owned_dir(&browser)?;
            fs::remove_dir_all(browser)?;
        }
        fs::remove_file(owner)?;
        drop(self.marker);
        fs::remove_dir(self.path)
    }
}

// Also cover interrupted application shutdown. Never select a previous
// directory for another authorization, even if cleanup cannot complete.
pub(super) fn retire_abandoned(data: &Path) {
    let root = data.join(AUTH_ROOT);
    if platform::check_private_dir(&root).is_err() {
        return;
    }
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if entry
            .file_name()
            .to_str()
            .is_some_and(|name| uuid::Uuid::parse_str(name).is_ok_and(|id| id.to_string() == name))
            && platform::check_private_dir(&path).is_ok()
            && let Ok(marker) = platform::open_private_file(path.join(MARKER))
            && marker.try_lock().is_ok()
        {
            let _ = Attempt { path, marker }.remove();
        }
    }
}

pub(super) fn private_core(
    view: &tauri::webview::PlatformWebview,
    folder: &Path,
) -> Option<ICoreWebView2> {
    // SAFETY: called in with_webview. All COM pointers stay on the UI thread.
    unsafe {
        let environment = view
            .environment()
            .cast::<ICoreWebView2Environment7>()
            .ok()?;
        let mut actual = PWSTR::null();
        environment.UserDataFolder(&mut actual).ok()?;
        let actual = PathBuf::from(take_pwstr(actual));
        if platform::path_id(&actual).ok()? != platform::path_id(folder).ok()? {
            return None;
        }
        let core = view.controller().CoreWebView2().ok()?;
        let profile = core.cast::<ICoreWebView2_13>().ok()?.Profile().ok()?;
        let mut private = BOOL::default();
        profile.IsInPrivateModeEnabled(&mut private).ok()?;
        private.as_bool().then_some(core)
    }
}

fn private_browser(view: tauri::webview::PlatformWebview, folder: &Path) -> Option<OwnedHandle> {
    let core = private_core(&view, folder)?;
    // SAFETY: still on the UI thread. Only an owned wait handle leaves it.
    unsafe {
        let settings = core.Settings().ok()?;
        settings.SetIsWebMessageEnabled(false).ok()?;
        settings.SetAreHostObjectsAllowed(false).ok()?;
        let autofill = settings.cast::<ICoreWebView2Settings4>().ok()?;
        autofill.SetIsPasswordAutosaveEnabled(false).ok()?;
        autofill.SetIsGeneralAutofillEnabled(false).ok()?;
    }
    verified_auth_process(&core)
}

fn verified_auth_process(core: &ICoreWebView2) -> Option<OwnedHandle> {
    // SAFETY: read settings on the owning WebView2 thread. The wait handle
    // refers to this browser process even if its numeric PID is later reused.
    unsafe {
        let settings = core.Settings().ok()?;
        let (mut messages, mut objects) = (BOOL::default(), BOOL::default());
        settings.IsWebMessageEnabled(&mut messages).ok()?;
        settings.AreHostObjectsAllowed(&mut objects).ok()?;
        if messages.as_bool() || objects.as_bool() {
            return None;
        }
        let mut pid = 0;
        core.BrowserProcessId(&mut pid).ok()?;
        let process = OpenProcess(PROCESS_SYNCHRONIZE, false, pid).ok()?;
        Some(OwnedHandle::from_raw_handle(process.0))
    }
}

fn browser_exited(process: &OwnedHandle) -> bool {
    // SAFETY: process owns a SYNCHRONIZE handle throughout the wait.
    unsafe { WaitForSingleObject(HANDLE(process.as_raw_handle()), 15_000) == WAIT_OBJECT_0 }
}

// Wry can fall back to a controller without InPrivate on old runtimes. Start
// blank and hidden. No remote navigation is queued until the checks return.
pub(super) fn build_auth(
    app: &AppHandle,
    builder: WebviewWindowBuilder<'_, Wry, AppHandle>,
    url: url::Url,
) -> tauri::Result<WebviewWindow> {
    let state = app.state::<HostState>();
    let services = state
        .services
        .as_ref()
        .ok_or_else(|| io::Error::from(io::ErrorKind::NotConnected))?;
    let attempt = Attempt::new(&services.data_dir)?;
    let folder = attempt.path.join("browser");
    platform::create_private_dir(&folder)?;
    let window = builder
        .visible(false)
        .focused(false)
        .data_directory(folder.clone())
        .disable_drag_drop_handler()
        .general_autofill_enabled(false)
        .build()?;
    let result = (|| -> tauri::Result<()> {
        let (send, receive) = mpsc::sync_channel(1);
        window.with_webview(move |view| {
            let _ = send.send(private_browser(view, &folder));
        })?;
        let process = receive
            .recv_timeout(Duration::from_secs(5))
            .ok()
            .flatten()
            .ok_or_else(|| io::Error::other("Unverified WebView2 authorization profile"))?;
        let cleanup = Mutex::new(Some((attempt, process)));
        window.on_window_event(move |event| {
            if matches!(event, WindowEvent::Destroyed)
                && let Some((attempt, process)) =
                    cleanup.lock().unwrap_or_else(|e| e.into_inner()).take()
            {
                std::thread::spawn(move || {
                    if browser_exited(&process) {
                        let _ = attempt.remove();
                    }
                });
            }
        });
        window.navigate(url)?;
        window.show()?;
        window.set_focus()
    })();
    if let Err(error) = result {
        let _ = window.destroy();
        return Err(error);
    }
    Ok(window)
}

/// Independently read the live settings after navigation, then watch the
/// product's close path. Never remove a directory to make the check pass.
#[cfg(feature = "windows-acceptance")]
pub(super) fn check_auth_release(
    app: &AppHandle,
    window: WebviewWindow,
    main: platform::FileId,
) -> Result<(PathBuf, platform::FileId), &'static str> {
    use crate::lifecycle::{OfficialAuthPurpose, close_isolated_auth};
    let state = app.state::<HostState>();
    let root = state
        .services
        .as_ref()
        .ok_or("services")?
        .data_dir
        .join(AUTH_ROOT);
    let mut attempts = fs::read_dir(&root).map_err(|_| "auth_directory")?;
    let attempt = attempts
        .next()
        .and_then(Result::ok)
        .ok_or("auth_directory")?
        .path();
    if attempts.next().is_some() || platform::check_private_dir(&attempt).is_err() {
        return Err("auth_directory");
    }
    drop(attempts);
    let marker = platform::open_private_file(attempt.join(MARKER)).map_err(|_| "auth_lock")?;
    if !matches!(marker.try_lock(), Err(fs::TryLockError::WouldBlock)) {
        return Err("auth_lock");
    }
    drop(marker);
    let folder = attempt.join("browser");
    let id = platform::path_id(&folder).map_err(|_| "auth_directory")?;
    if id == main {
        return Err("auth_reuse");
    }
    let (tx, rx) = mpsc::sync_channel(1);
    window
        .with_webview(move |view| {
            let result = private_core(&view, &folder)
                .ok_or("auth_private")
                .and_then(|core| verified_auth_process(&core).ok_or("auth_bridge"));
            let _ = tx.send(result);
        })
        .map_err(|_| "auth_webview")?;
    let browser = rx
        .recv_timeout(Duration::from_secs(5))
        .map_err(|_| "auth_webview")??;
    drop(window);
    close_isolated_auth(app, OfficialAuthPurpose::Feishu).map_err(|_| "auth_close")?;
    if !browser_exited(&browser) {
        return Err("auth_release");
    }
    let until = std::time::Instant::now() + Duration::from_secs(5);
    while std::time::Instant::now() < until {
        if matches!(attempt.try_exists(), Ok(false))
            && fs::read_dir(&root).is_ok_and(|mut entries| entries.next().is_none())
        {
            return Ok((attempt, id));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Err("auth_cleanup")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_startup_lock_is_exclusive_and_reusable() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        platform::create_private_dir(&root).unwrap();
        let guard = startup_lock(&root).unwrap();
        assert_eq!(startup_lock(&root).unwrap_err().kind, "conflict");
        drop(guard);
        drop(startup_lock(&root).unwrap());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn auth_attempts_never_reuse_a_directory_or_retire_a_live_owner() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        platform::create_private_dir(&root).unwrap();
        let first = Attempt::new(&root).unwrap();
        let second = Attempt::new(&root).unwrap();
        let old = first.path.clone();
        platform::create_private_dir(old.join("browser")).unwrap();
        assert_ne!(old, second.path);
        let unrelated = root.join(AUTH_ROOT).join(uuid::Uuid::new_v4().to_string());
        platform::create_private_dir(&unrelated).unwrap();
        drop(first);
        retire_abandoned(&root);
        assert!(!old.exists());
        assert!(second.path.join(MARKER).is_file());
        assert!(unrelated.is_dir());
        drop(second);
        fs::remove_dir_all(root).unwrap();
    }
}
