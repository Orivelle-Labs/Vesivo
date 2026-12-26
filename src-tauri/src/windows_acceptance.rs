//! One-shot offline check for the disposable Windows service fixture.
//! The packaged UI initiates its usual snapshot request. There is no test IPC.
#[cfg(not(debug_assertions))]
compile_error!("windows-acceptance is restricted to debug builds");

use crate::{HostState, NativeError, NativeResult, desktop_windows, graceful_quit};
use serde_json::{Value, json};
use std::{
    env,
    fs::File,
    io::{self, Seek, Write},
    path::PathBuf,
    process,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Manager, RunEvent, WebviewWindow, Wry};
use vesivo_core::platform;
use windows_sys::Win32::UI::Shell::IsUserAnAdmin;

struct Probe {
    profile: PathBuf,
    receipt: Mutex<File>,
    failure: OnceLock<&'static str>,
    startup: AtomicBool,
    snapshot: AtomicBool,
    home: AtomicBool,
    shutdown: AtomicBool,
}

impl Probe {
    fn write(&self, result: Value) -> io::Result<()> {
        let mut file = self.receipt.lock().unwrap_or_else(|e| e.into_inner());
        file.rewind()?;
        file.set_len(0)?;
        file.write_all(result.to_string().as_bytes())?;
        file.sync_all()
    }

    fn abort(&self, stage: &'static str) -> ! {
        let stage = self.failure.get_or_init(|| stage);
        let _ = self.write(json!({"ok": false, "stage": stage}));
        process::exit(1);
    }

    fn open() -> io::Result<Arc<Self>> {
        let cwd = env::current_dir()?;
        let executable = env::current_exe()?;
        if !env::args_os().skip(1).eq(["--windows-acceptance"])
            || !cwd.ends_with("desktop")
            || executable.parent() != cwd.parent()
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        platform::path_id(&cwd)?;
        let probe = Arc::new(Self {
            profile: cwd.join("desktop-profile"),
            receipt: Mutex::new(File::create_new(cwd.join("desktop.json"))?),
            failure: OnceLock::new(),
            startup: false.into(),
            snapshot: false.into(),
            home: false.into(),
            shutdown: false.into(),
        });
        // Leave a static failure even if native window construction aborts.
        probe.write(json!({"ok":false,"stage":"boot"}))?;
        if tauri::is_dev()
            // SAFETY: this API tests the effective process token and takes no pointers.
            || unsafe { IsUserAnAdmin() } != 0
            || env::var_os("VESIVO_DATA_DIR").is_some()
            || env::vars_os().any(|(k, _)| k.to_string_lossy().to_ascii_uppercase().starts_with("WEBVIEW2_"))
            || platform::create_private_dir(&probe.profile).is_err()
        {
            probe.abort("fixture");
        }
        Ok(probe)
    }
}

pub(super) fn profile(app: &AppHandle) -> PathBuf {
    app.state::<Arc<Probe>>().profile.clone()
}

pub(super) fn unexpected_call(app: &AppHandle) -> NativeError {
    let _ = app.state::<Arc<Probe>>().failure.set("unexpected_call");
    NativeError::new("permission", "离线验收只允许读取本机状态。")
}

pub(super) fn observe_startup(app: &AppHandle, result: &NativeResult<Value>) {
    let probe = app.state::<Arc<Probe>>();
    if result.as_ref().is_ok_and(|reply| reply["ok"] == true) {
        probe.startup.store(true, Ordering::Release);
    } else {
        let _ = probe.failure.set("startup");
    }
}

pub(super) fn observe_snapshot(app: &AppHandle, id: &str, reply: &Value) {
    let probe = app.state::<Arc<Probe>>();
    let data = &reply["data"];
    let runtime = &data["runtime"];
    if reply["ok"] == true
        && reply["requestId"] == id
        && data["schemaVersion"] == 2
        && data["phase"] == 3
        && runtime["engine"] == "rust"
        && runtime["externalProfile"]["profile"] == "vesivo-owned-v1"
        && runtime["externalProfile"]["state"] == "ready"
        && runtime["paused"] == true
        && runtime["activeReads"] == 0
        && data["chats"].as_array().is_some_and(Vec::is_empty)
        && data["connection"]["accountAlias"].is_null()
        && data["writesEnabled"] == false
        && data["autonomousEnabled"] == false
    {
        probe.snapshot.store(true, Ordering::Release);
    } else {
        let _ = probe.failure.set("snapshot");
    }
}

const AUTH_LABEL: &str = "vesivo-auth-feishu";
const BLANK: &str = "about:blank";

fn local(label: &str, url: &url::Url) -> bool {
    if label == AUTH_LABEL {
        return url.as_str() == BLANK;
    }
    url.origin().ascii_serialization() == "http://tauri.localhost"
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && match label {
            "main" => {
                crate::trusted_product_origin(label, url)
                    && matches!(url.fragment(), None | Some("" | "/" | "/overview"))
            }
            "menubar" => url.path() == "/menubar.html" && url.fragment().is_none(),
            _ => false,
        }
}

// Record only whether an error occurred, never error messages or page data.
const WATCH_ERRORS: &str = r#"(() => {
  if (location.origin !== 'http://tauri.localhost') return;
  let failed = false;
  const fail = () => { failed = true; };
  addEventListener('error', fail, true);
  addEventListener('unhandledrejection', fail);
  Object.defineProperty(window, '__vesivoStartupOk', { value: () => !failed });
})()"#;

fn inspect_auth(app: &AppHandle, main: platform::FileId) -> Result<(), &'static str> {
    // The fixture can only open about:blank. It never enters the product URL
    // validator, registers a real login attempt or accepts input from JS.
    let attempt = || {
        let blank = url::Url::parse(BLANK).map_err(|_| "auth_url")?;
        let builder = tauri::WebviewWindowBuilder::new(
            app,
            AUTH_LABEL,
            tauri::WebviewUrl::External(blank.clone()),
        )
        .incognito(true)
        .browser_extensions_enabled(false)
        .devtools(false)
        .on_navigation(|url| url.as_str() == BLANK)
        .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
        .on_download(|_, _| false)
        .on_permission_request(|_, _| tauri::webview::PermissionResponse::Deny);
        let window = desktop_windows::build_auth(app, builder, blank).map_err(|_| "auth_window")?;
        if !window.is_visible().unwrap_or(false)
            || !window.url().is_ok_and(|url| local(AUTH_LABEL, &url))
        {
            return Err("auth_blank");
        }
        desktop_windows::check_auth_release(app, window, main)
    };
    let (first, first_id) = attempt()?;
    let (second, second_id) = attempt()?;
    if first == second || first_id == second_id {
        return Err("auth_reuse");
    }
    Ok(())
}

pub(super) fn attach(builder: tauri::Builder<Wry>) -> tauri::Builder<Wry> {
    let probe = Probe::open().unwrap_or_else(|_| process::exit(1));
    let watchdog = probe.clone();
    thread::spawn(move || {
        thread::sleep(Duration::from_secs(150));
        watchdog.abort("timeout");
    });
    let plugin = tauri::plugin::Builder::<Wry>::new("windows-acceptance")
        .setup(|app, _| {
            // Plugin setup precedes creation of either WebView. Always use a new
            // Windows user with no previous Vesivo browser data.
            if !app
                .path()
                .app_local_data_dir()
                .is_ok_and(|p| p.try_exists().is_ok_and(|found| !found))
            {
                app.state::<Arc<Probe>>().abort("browser_profile");
            }
            Ok(())
        })
        .on_navigation(|view, url| {
            let allowed = local(view.label(), url);
            if !allowed {
                let _ = view.state::<Arc<Probe>>().failure.set("navigation");
            }
            allowed
        })
        .js_init_script(WATCH_ERRORS)
        .build();
    builder.manage(probe).plugin(plugin)
}

// The callback receives a number, never DOM text. Require a rendered overview
// with the post-snapshot empty state, not the initial loading placeholder.
const CHECK_HOME: &str = r#"(() => {
  if (location.origin !== 'http://tauri.localhost') return -1;
  if (document.readyState !== 'complete') return 0;
  if (!window.__vesivoStartupOk?.() ||
      document.querySelector('.vs-transition,.vs-native-notice,.vs-error-banner,[role="alert"]')) return -1;
  const visible = el => {
    if (!el || !el.innerText.trim() || !el.checkVisibility({opacityProperty:true,visibilityProperty:true})) return false;
    const r = el.getBoundingClientRect();
    return r.width > 0 && r.height > 0 && el.contains(document.elementFromPoint(r.x+r.width/2, r.y+r.height/2));
  };
  const nav = document.querySelector('#vesivo-ui .vs-nav [aria-current="page"]');
  const title = document.querySelector('#vs-content.vo-content .greeting h1');
  const digest = document.querySelector('#vs-content.vo-content .digest');
  return location.hash === '#/overview' && [nav,title,digest].every(visible) &&
    nav.innerText.includes('概览') && digest.innerText.trim() === '连接飞书后查看会话和任务。' ? 1 : 0;
})()"#;

fn inspect(app: &AppHandle, probe: &Probe) -> Result<(), &'static str> {
    let host = app.state::<HostState>();
    if host.boot_error.is_some() || host.services.is_none() {
        return Err("services");
    }
    let window = app.get_webview_window("main").ok_or("window")?;
    if !window.is_visible().unwrap_or(false)
        || !window.is_decorated().unwrap_or(false)
        || !window
            .inner_size()
            .is_ok_and(|size| size.width > 0 && size.height > 0)
    {
        return Err("window");
    }
    let folder = app
        .path()
        .app_local_data_dir()
        .map_err(|_| "browser_profile")?;
    let main = platform::path_id(&folder).map_err(|_| "browser_profile")?;
    let (tx, rx) = mpsc::sync_channel(1);
    window
        .with_webview(move |view| {
            let _ = tx.send(desktop_windows::private_core(&view, &folder).is_some());
        })
        .map_err(|_| "webview")?;
    if rx.recv_timeout(Duration::from_secs(10)) != Ok(true) {
        return Err("private_mode");
    }
    let until = Instant::now() + Duration::from_secs(70);
    while Instant::now() < until {
        if let Some(stage) = probe.failure.get() {
            return Err(stage);
        }
        if window.url().is_ok_and(|url| local("main", &url))
            && rendered(&window)?
            && probe.startup.load(Ordering::Acquire)
            && probe.snapshot.load(Ordering::Acquire)
        {
            inspect_auth(app, main)?;
            if !window.url().is_ok_and(|url| local("main", &url)) || !rendered(&window)? {
                return Err("home_after_auth");
            }
            return Ok(());
        }
        thread::sleep(Duration::from_millis(200));
    }
    Err(if !probe.startup.load(Ordering::Acquire) {
        "startup"
    } else if !probe.snapshot.load(Ordering::Acquire) {
        "snapshot"
    } else {
        "home"
    })
}

fn rendered(window: &WebviewWindow) -> Result<bool, &'static str> {
    let (tx, rx) = mpsc::sync_channel(1);
    window
        .eval_with_callback(CHECK_HOME, move |value| {
            let _ = tx.try_send(value);
        })
        .map_err(|_| "script")?;
    match rx.recv_timeout(Duration::from_secs(5)).as_deref() {
        Ok("1") => Ok(true),
        Ok("0") => Ok(false),
        Ok("-1") => Err("frontend"),
        _ => Err("script"),
    }
}

pub(super) fn run(app: tauri::App, mut events: impl FnMut(&AppHandle, RunEvent) + 'static) {
    let probe = app.state::<Arc<Probe>>().inner().clone();
    let exit = app.run_return(move |app, event| {
        match &event {
            RunEvent::Ready => {
                let app = app.clone();
                thread::spawn(move || {
                    let probe = app.state::<Arc<Probe>>();
                    match inspect(&app, &probe) {
                        Ok(()) => probe.home.store(true, Ordering::Release),
                        Err(stage) => {
                            let _ = probe.failure.set(stage);
                        }
                    }
                    graceful_quit(app.clone());
                });
            }
            RunEvent::Exit if app.state::<HostState>().quit.confirmed() => {
                app.state::<Arc<Probe>>()
                    .shutdown
                    .store(true, Ordering::Release);
            }
            _ => {}
        }
        events(app, event);
    });
    if exit != 0
        || !probe.shutdown.load(Ordering::Acquire)
        || !probe.home.load(Ordering::Acquire)
        || probe.failure.get().is_some()
    {
        probe.abort("shutdown");
    }
    if probe
        .write(json!({
            "ok":true,"window":true,"snapshot":true,"home":true,"shutdown":true,
            "auth_private":true,"auth_isolated":true,"auth_ipc_disabled":true,"auth_cleanup":true
        }))
        .is_err()
    {
        process::exit(1);
    }
}
