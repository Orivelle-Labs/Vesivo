use crate::{
    HostState, Services, graceful_quit,
    protocol::{NativeError, NativeResult},
};
use serde_json::{Value, json};
use std::sync::atomic::Ordering;
#[cfg(target_os = "macos")]
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};
use tauri::{
    Emitter, Manager,
    menu::{CheckMenuItem, Menu, MenuItem},
    tray::TrayIconBuilder,
};

#[cfg(windows)]
mod tray_windows;
#[cfg(windows)]
pub(crate) use tray_windows::available as tray_available;

struct TrayState {
    pause: CheckMenuItem<tauri::Wry>,
    #[cfg(windows)]
    status: std::sync::Mutex<tray_windows::Status>,
    #[cfg(target_os = "macos")]
    last_restore: Mutex<Option<Instant>>,
    #[cfg(target_os = "macos")]
    pending: Mutex<Option<u32>>,
}

#[cfg(any(target_os = "macos", windows))]
fn badge(count: u32) -> Option<String> {
    match count {
        0 => None,
        1..=99 => Some(count.to_string()),
        _ => Some("99+".into()),
    }
}

// Keep the status icon a macOS template so the mark follows the actual
// menu bar appearance, which can differ from the app theme. Cut a clear
// halo around the top-right indicator, leaving the app mark intact below.
#[cfg(target_os = "macos")]
fn tray_icon(active: bool) -> tauri::image::Image<'static> {
    let icon = tauri::include_image!("icons/tray-template@2x.png");
    if !active {
        return icon;
    }
    let (w, h) = (icon.width(), icon.height());
    let mut rgba = icon.rgba().to_vec();
    for (i, pixel) in rgba.chunks_exact_mut(4).enumerate() {
        let x = i as u32 % w;
        let y = i as u32 / w;
        let distance = (x as f32 + 0.5 - w as f32 + 8.).hypot(y as f32 + 0.5 - 8.);
        if distance < 10. {
            let dot = (7.0 - distance).clamp(0., 1.);
            let edge = (distance - 9.).clamp(0., 1.);
            pixel[3] = (255. * dot + f32::from(pixel[3]) * edge).round() as u8;
        }
    }
    tauri::image::Image::new_owned(rgba, w, h)
}

#[cfg(target_os = "macos")]
pub fn show_pending(app: &tauri::AppHandle, count: u32) {
    let Some(state) = app.try_state::<TrayState>() else {
        return;
    };
    let previous = *state.pending.lock().unwrap_or_else(|e| e.into_inner());
    if previous == Some(count) {
        return;
    }
    let label = badge(count);
    let mut applied = app
        .get_webview_window("main")
        .is_some_and(|window| window.set_badge_label(label.clone()).is_ok());
    if let Some(tray) = app.tray_by_id("vesivo") {
        if previous.is_none_or(|old| (old > 0) != (count > 0)) {
            applied &= tray
                .set_icon_with_as_template(Some(tray_icon(count > 0)), true)
                .is_ok();
        }
        applied &= tray.set_title(label).is_ok();
    } else {
        applied = false;
    }
    *state.pending.lock().unwrap_or_else(|e| e.into_inner()) = applied.then_some(count);
}

#[cfg(target_os = "macos")]
fn replay_badge(pending: &Mutex<Option<u32>>, mut set: impl FnMut(Option<String>)) {
    // A suppressed label can still be cached by AppKit as the current label.
    // Release the lock before calling AppKit, which can reenter the app.
    let current = *pending.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(count) = current {
        set(None);
        if count > 0 {
            set(badge(count));
        }
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn refresh_dock_badge(app: &tauri::AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        // The count may have changed while the system was asking for permission.
        if let Some(state) = handle.try_state::<TrayState>()
            && let Some(window) = handle.get_webview_window("main")
        {
            replay_badge(&state.pending, |label| {
                let _ = window.set_badge_label(label);
            });
        }
    });
}

#[cfg(windows)]
pub fn show_pending(app: &tauri::AppHandle, count: u32) {
    tray_windows::update(app, tray_windows::Change::Pending(count));
}

fn pause_confirmed(reply: &NativeResult<Value>, requested: bool) -> bool {
    reply
        .as_ref()
        .is_ok_and(|r| r["ok"] == true && r["data"]["runtime"]["paused"] == requested)
}

#[cfg(windows)]
pub fn set_tray_paused(app: &tauri::AppHandle, paused: bool) {
    tray_windows::update(app, tray_windows::Change::Paused(paused));
}

#[cfg(not(windows))]
pub fn set_tray_paused(app: &tauri::AppHandle, paused: bool) {
    if let Some(menu) = app.try_state::<TrayState>() {
        let _ = menu.pause.set_checked(paused);
    }
    if let Some(tray) = app.tray_by_id("vesivo") {
        let _ = tray.set_tooltip(Some(if paused {
            "Vesivo · 已全部停止"
        } else {
            "Vesivo · 代理活动就绪"
        }));
    }
}

pub fn quit_on_close(snapshot: &Value) -> bool {
    snapshot["preferences"]["closeBehavior"] == "quit"
}

pub fn close_main(window: &tauri::Window) {
    let app = window.app_handle();
    let state = app.state::<HostState>();
    if state.quit.exiting()
        || state
            .services
            .as_ref()
            .is_some_and(|s| s.quit_on_close.load(Ordering::SeqCst))
    {
        graceful_quit(app.clone());
        return;
    }
    crate::menubar::hide(app);
    #[cfg(windows)]
    let available = tray_available(app);
    #[cfg(not(windows))]
    let available = app.tray_by_id("vesivo").is_some();
    if !available {
        let _ = window.minimize();
        return;
    }
    if window.hide().is_err() {
        #[cfg(windows)]
        let _ = window.minimize();
        return;
    }
    #[cfg(target_os = "macos")]
    hide_dock(app);
}

#[cfg(target_os = "macos")]
fn hide_dock(app: &tauri::AppHandle) {
    // Tao ignores Dock hides for one second after a show to avoid duplicate
    // icons. Defer only rapid re-closes and invalidate them on every restore.
    let state = app.state::<TrayState>();
    let restored = *state.last_restore.lock().unwrap_or_else(|e| e.into_inner());
    let delay = restored.and_then(|t| Duration::from_millis(1050).checked_sub(t.elapsed()));
    if let Some(delay) = delay {
        let handle = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(delay).await;
            let app = handle.clone();
            let _ = handle.run_on_main_thread(move || {
                let state = app.state::<TrayState>();
                let latest = *state.last_restore.lock().unwrap_or_else(|e| e.into_inner());
                if latest == restored
                    && app
                        .get_webview_window("main")
                        .is_some_and(|w| matches!(w.is_visible(), Ok(false)))
                {
                    hide_dock(&app);
                }
            });
        });
    } else if app.set_dock_visibility(false).is_err() {
        show_window(app);
    }
}

pub fn show_window(app: &tauri::AppHandle) {
    crate::menubar::hide(app);
    if let Some(w) = app.get_webview_window("main") {
        #[cfg(target_os = "macos")]
        if !w.is_visible().unwrap_or(false) {
            let _ = app.set_dock_visibility(true);
            if let Some(state) = app.try_state::<TrayState>() {
                *state.last_restore.lock().unwrap_or_else(|e| e.into_inner()) =
                    Some(Instant::now());
                let pending = *state.pending.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(count) = pending {
                    let _ = w.set_badge_label(badge(count));
                }
            }
        }
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
        #[cfg(windows)]
        tray_windows::update(app, tray_windows::Change::Restore);
    }
}

// Both menu surfaces use the worker's revision and wait for its acknowledgement.
// A stale "pause" click must never be interpreted as "resume".
pub fn request_pause(app: &tauri::AppHandle, paused: bool) {
    let state = app.state::<HostState>();
    let Some(s) = state.services.clone() else {
        show_window(app);
        return;
    };
    let revision = s.worker.revision.load(Ordering::SeqCst);
    let current = s.paused.load(Ordering::SeqCst);
    set_tray_paused(app, current);
    if current == paused || state.quit.exiting() {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let reply = s
            .worker
            .internal("runtime.pause", json!({"paused":paused}), Some(revision));
        if !pause_confirmed(&reply, paused) {
            set_tray_paused(&app, s.paused.load(Ordering::SeqCst));
            let _ = app.emit_to(
                "main",
                "vesivo://pause-unconfirmed",
                json!({"paused":paused}),
            );
            show_window(&app);
        }
    });
}

pub fn setup_tray(app: &tauri::AppHandle) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "打开 Vesivo", true, None::<&str>)?;
    let pause = CheckMenuItem::with_id(app, "pause", "全部停止", true, true, None::<&str>)?;
    let quit = MenuItem::with_id(
        app,
        "quit",
        "退出 Vesivo",
        true,
        (!cfg!(windows)).then_some("CmdOrCtrl+Q"),
    )?;
    app.on_menu_event(|app, event| match event.id().as_ref() {
        "show" => show_window(app),
        "quit" => graceful_quit(app.clone()),
        "pause" => {
            if let Some(s) = &app.state::<HostState>().services {
                request_pause(app, !s.paused.load(Ordering::SeqCst));
            }
        }
        _ => {}
    });
    #[cfg(target_os = "macos")]
    {
        // The predefined macOS Quit terminates directly, bypassing owned cleanup.
        let menu = Menu::default(app)?;
        if let Some(tauri::menu::MenuItemKind::Submenu(application)) = menu.items()?.first() {
            let count = application.items()?.len();
            application.remove_at(count - 1)?;
            application.append(&quit)?;
            application.insert(&show, 2)?;
        }
        app.set_menu(menu)?;
    }
    let menu = Menu::with_items(app, &[&show, &pause, &quit])?;
    app.manage(TrayState {
        pause,
        #[cfg(windows)]
        status: Default::default(),
        #[cfg(target_os = "macos")]
        last_restore: Mutex::default(),
        #[cfg(target_os = "macos")]
        pending: Mutex::default(),
    });
    #[cfg(target_os = "macos")]
    let icon = tauri::include_image!("icons/tray-template@2x.png");
    #[cfg(windows)]
    let icon = tray_windows::tray_icon(false);
    #[cfg(not(any(target_os = "macos", windows)))]
    let icon = tauri::include_image!("icons/icon.png");
    TrayIconBuilder::with_id("vesivo")
        .icon(icon)
        .icon_as_template(cfg!(target_os = "macos"))
        .tooltip("Vesivo · 个人代理")
        // Keep the native right-click fallback until the panel is ready.
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(crate::menubar::tray_event)
        .build(app)?;
    if let Some(s) = &app.state::<HostState>().services {
        set_tray_paused(app, s.paused.load(Ordering::SeqCst));
    }
    Ok(())
}

pub fn validate_official_url(input: &str) -> NativeResult<url::Url> {
    let u = url::Url::parse(input)
        .map_err(|_| NativeError::new("permission", "授权链接未通过飞书官方来源校验。"))?;
    let allowed = match u.host_str() {
        Some("open.feishu.cn") => u.path() == "/page/cli",
        Some("accounts.feishu.cn") => u.path().starts_with("/oauth/"),
        _ => false,
    };
    if !allowed
        || u.scheme() != "https"
        || !u.username().is_empty()
        || u.password().is_some()
        || u.port().is_some()
        || u.fragment().is_some()
    {
        return Err(NativeError::new(
            "permission",
            "授权链接未通过飞书官方来源校验，已停止打开。",
        ));
    }
    Ok(u)
}
// Configuration and personal OAuth share a window label and may share the
// same preparation attempt. Only the exact session and step can reuse a page.
#[derive(PartialEq, Eq)]
pub(crate) enum FeishuPage {
    Setup(String),
    Login(String),
}
impl FeishuPage {
    pub(crate) fn from_snapshot(snapshot: &serde_json::Value) -> Option<Self> {
        let c = &snapshot["connection"];
        let session = c["sessionId"].as_str().filter(|s| !s.is_empty())?;
        if c["canOpenBrowser"] != true {
            return None;
        }
        match (c["configState"].as_str()?, c["oauthState"].as_str()?) {
            ("preparing", "waiting_browser") => Some(Self::Setup(session.into())),
            ("ready", "waiting_browser" | "polling") => Some(Self::Login(session.into())),
            _ => None,
        }
    }
}

// The caller owns the connection gate. Recheck the worker's newest snapshot
// here so a delayed teardown cannot destroy a newer window with the same label.
fn close_obsolete_feishu_page(app: &tauri::AppHandle, s: &Services) -> NativeResult<()> {
    let current = s.worker.current_feishu_page();
    let obsolete = {
        let open = s.feishu_window.lock().unwrap_or_else(|e| e.into_inner());
        open.is_some() && *open != current
    };
    if obsolete {
        let visible = app
            .get_webview_window(OfficialAuthPurpose::Feishu.label())
            .is_some();
        close_isolated_auth(app, OfficialAuthPurpose::Feishu)?;
        if visible && current.is_none() {
            show_window(app);
        }
    }
    Ok(())
}

pub(crate) fn observe_feishu_page(app: &tauri::AppHandle, snapshot: &serde_json::Value) {
    let Some(state) = app.try_state::<HostState>() else {
        return;
    };
    let Some(s) = &state.services else { return };
    {
        let open = s.feishu_window.lock().unwrap_or_else(|e| e.into_inner());
        if open.is_none() || *open == FeishuPage::from_snapshot(snapshot) {
            return;
        }
    }
    // Worker stdout must remain free to deliver the reply that releases gate.
    let app = app.clone();
    let s = s.clone();
    tauri::async_runtime::spawn(async move {
        let _guard = s.gate.lock().await;
        if !app.state::<HostState>().quit.exiting() {
            let _ = close_obsolete_feishu_page(&app, &s);
        }
    });
}

pub(crate) fn open_feishu_page(
    app: &tauri::AppHandle,
    s: &Services,
    url: &str,
    snapshot: &serde_json::Value,
) -> NativeResult<()> {
    close_obsolete_feishu_page(app, s)?;
    let page = FeishuPage::from_snapshot(snapshot);
    {
        let mut open = s.feishu_window.lock().unwrap_or_else(|e| e.into_inner());
        if page.is_none() || page != s.worker.current_feishu_page() {
            return Err(NativeError::new(
                "conflict",
                "飞书授权步骤已变化，请核对当前进度。",
            ));
        }
        *open = page;
    }
    open_isolated_official_url(app, url, OfficialAuthPurpose::Feishu)
}

#[derive(Clone, Copy)]
pub enum OfficialAuthPurpose {
    Feishu,
    Codex,
}
impl OfficialAuthPurpose {
    fn label(self) -> &'static str {
        match self {
            Self::Feishu => "vesivo-auth-feishu",
            Self::Codex => "vesivo-auth-codex",
        }
    }
    fn title(self) -> &'static str {
        match self {
            Self::Feishu => "Vesivo · 飞书独立授权",
            Self::Codex => "Vesivo · Codex 独立登录",
        }
    }
}
fn clean_https(url: &url::Url) -> bool {
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
}
fn codex_callback(url: &url::Url) -> bool {
    url.scheme() == "http"
        && url.host_str() == Some("127.0.0.1")
        && matches!(url.port(), Some(1455 | 1457))
        && url.username().is_empty()
        && url.password().is_none()
        && matches!(url.path(), "/auth/callback" | "/success")
        && url.fragment().is_none()
}
fn validate_auth_start(input: &str, purpose: OfficialAuthPurpose) -> NativeResult<url::Url> {
    if matches!(purpose, OfficialAuthPurpose::Feishu) {
        return validate_official_url(input);
    }
    let denied = || NativeError::new("permission", "独立登录链接未通过官方来源校验。");
    let url = url::Url::parse(input).map_err(|_| denied())?;
    if !clean_https(&url)
        || url.host_str() != Some("auth.openai.com")
        || url.path() != "/oauth/authorize"
        || url.fragment().is_some()
    {
        return Err(denied());
    }
    let redirects: Vec<_> = url
        .query_pairs()
        .filter(|(key, _)| key == "redirect_uri")
        .collect();
    if redirects.len() != 1
        || !url::Url::parse(&redirects[0].1).is_ok_and(|redirect| {
            codex_callback(&redirect)
                && redirect.path() == "/auth/callback"
                && redirect.query().is_none()
        })
    {
        return Err(denied());
    }
    Ok(url)
}
// Feishu uses this intermediary before showing the unified account login.
// Allow the login hop only, never the general-purpose link service.
fn feishu_login_redirect(url: &url::Url) -> bool {
    if url.path() != "/link/safety" || url.fragment().is_some() {
        return false;
    }
    let mut targets = url
        .query_pairs()
        .filter(|(key, _)| key.eq_ignore_ascii_case("target"));
    let Some((key, target)) = targets.next() else {
        return false;
    };
    if key != "target" || targets.next().is_some() {
        return false;
    }
    url::Url::parse(&target).is_ok_and(|destination| {
        clean_https(&destination)
            && destination.host_str() == Some("accounts.doubao.com")
            && destination.path() == "/flow-account/oauth/authorize/"
            && destination.fragment().is_none()
    })
}
fn auth_navigation_allowed(
    url: &url::Url,
    purpose: OfficialAuthPurpose,
    callback_port: Option<u16>,
) -> bool {
    if matches!(purpose, OfficialAuthPurpose::Codex)
        && callback_port.is_some()
        && url.port() == callback_port
        && codex_callback(url)
    {
        return true;
    }
    if !clean_https(url) {
        return false;
    }
    match purpose {
        OfficialAuthPurpose::Feishu if url.host_str() == Some("security.feishu.cn") => {
            feishu_login_redirect(url)
        }
        OfficialAuthPurpose::Feishu => matches!(
            url.host_str(),
            Some(
                "open.feishu.cn"
                    | "accounts.feishu.cn"
                    | "passport.feishu.cn"
                    | "login.feishu.cn"
                    | "accounts.doubao.com"
                    | "www.feishu.cn"
            )
        ),
        OfficialAuthPurpose::Codex => url.host_str() == Some("auth.openai.com"),
    }
}
/// Only call for the current native-owned authorization attempt. No URL is
/// accepted from the renderer and the remote window has no product IPC access.
/// macOS uses Wry's nonPersistent WKWebsiteDataStore. On Windows verify a fresh
/// WebView2 profile and disable its bridge before the first remote navigation.
pub fn open_isolated_official_url(
    app: &tauri::AppHandle,
    input: &str,
    purpose: OfficialAuthPurpose,
) -> NativeResult<()> {
    let url = validate_auth_start(input, purpose)?;
    let callback_port = url
        .query_pairs()
        .find(|(key, _)| key == "redirect_uri")
        .and_then(|(_, redirect)| url::Url::parse(&redirect).ok())
        .and_then(|redirect| redirect.port());
    let existing_window = app.get_webview_window(purpose.label());
    let feishu = if matches!(purpose, OfficialAuthPurpose::Feishu) {
        let state = app.state::<HostState>();
        let worker = state
            .services
            .as_ref()
            .map(|services| &services.worker)
            .ok_or_else(|| NativeError::new("process", "独立授权准备无法确认，连接未继续。"))?;
        Some((
            std::sync::Arc::downgrade(worker),
            worker.auth_navigation_window(existing_window.is_some())?,
        ))
    } else {
        None
    };
    if let Some(window) = existing_window {
        window
            .show()
            .and_then(|_| window.set_focus())
            .map_err(|_| NativeError::new("process", "独立授权窗口无法显示，请取消后重试。"))?;
        return Ok(());
    }
    let on_navigation = app.clone();
    let navigation_binding = feishu.clone();
    #[cfg(windows)]
    let initial_navigation = std::sync::atomic::AtomicBool::new(true);
    #[cfg(windows)]
    let initial = url::Url::parse("about:blank").expect("static blank URL");
    #[cfg(not(windows))]
    let initial = url;
    let builder = tauri::WebviewWindowBuilder::new(
        app,
        purpose.label(),
        tauri::WebviewUrl::External(initial),
    )
    .title(purpose.title())
    .inner_size(940.0, 720.0)
    .incognito(true)
    .browser_extensions_enabled(false)
    .devtools(false)
    .on_navigation(move |url| {
        // WebView2 is constructed hidden and blank for the privacy check.
        // Never treat its own initial navigation as a blocked remote redirect.
        #[cfg(windows)]
        if initial_navigation.swap(false, Ordering::SeqCst) && url.as_str() == "about:blank" {
            return true;
        }
        let allowed = auth_navigation_allowed(url, purpose, callback_port);
        if !allowed {
            // Ignore late callbacks from an earlier authorization window.
            let current = navigation_binding
                .as_ref()
                .is_none_or(|(worker, generation)| {
                    worker
                        .upgrade()
                        .is_some_and(|worker| worker.auth_navigation_current(generation))
                });
            if current && let Some(window) = on_navigation.get_webview_window(purpose.label()) {
                let _ = window.set_title("Vesivo · 已阻止未支持的授权跳转，请取消本次连接");
            }
        }
        allowed
    })
    .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
    .on_download(|_, _| false)
    .on_permission_request(|_, _| tauri::webview::PermissionResponse::Deny);
    #[cfg(target_os = "macos")]
    let builder = builder.allow_link_preview(false);
    #[cfg(not(windows))]
    let built = builder.build();
    #[cfg(windows)]
    let built = crate::desktop_windows::build_auth(app, builder, url);
    let window = match built {
        Ok(window) => window,
        Err(_) => {
            if let Some((worker, generation)) = &feishu
                && let Some(worker) = worker.upgrade()
            {
                worker.close_auth_navigation(Some(generation));
            }
            return Err(NativeError::new(
                "unsupported",
                "独立授权窗口未能建立，连接未继续。",
            ));
        }
    };
    if let Some((worker, generation)) = feishu {
        window.on_window_event(move |event| {
            if matches!(
                event,
                tauri::WindowEvent::CloseRequested { .. } | tauri::WindowEvent::Destroyed
            ) && let Some(worker) = worker.upgrade()
            {
                worker.close_auth_navigation(Some(&generation));
            }
        });
    }
    Ok(())
}
pub fn close_isolated_auth(
    app: &tauri::AppHandle,
    purpose: OfficialAuthPurpose,
) -> NativeResult<()> {
    if matches!(purpose, OfficialAuthPurpose::Feishu)
        && let Some(state) = app.try_state::<HostState>()
        && let Some(services) = &state.services
    {
        // Disable callbacks before the asynchronous destruction begins. The
        // current attempt's classifications remain readable after cancellation.
        services.worker.close_auth_navigation(None);
    }
    if let Some(window) = app.get_webview_window(purpose.label()) {
        window.destroy().map_err(|_| {
            NativeError::new("process", "独立授权窗口尚未关闭，请先关闭窗口再继续。")
        })?;
        // Destroy is dispatched to the UI loop. Do not acknowledge cleanup or
        // let a later attempt reuse this label until the window is removed.
        let until = std::time::Instant::now() + std::time::Duration::from_millis(750);
        while app.get_webview_window(purpose.label()).is_some() {
            if std::time::Instant::now() >= until {
                return Err(NativeError::new(
                    "process",
                    "独立授权窗口关闭尚未确认，请稍后重试。",
                ));
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
    if matches!(purpose, OfficialAuthPurpose::Feishu)
        && let Some(state) = app.try_state::<HostState>()
        && let Some(s) = &state.services
    {
        *s.feishu_window.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
    Ok(())
}
pub fn close_all_isolated_auth(app: &tauri::AppHandle) -> NativeResult<()> {
    // Attempt both even when the first fails; never leave the other purpose's
    // temporary session alive merely because cleanup reported one error.
    let feishu = close_isolated_auth(app, OfficialAuthPurpose::Feishu);
    let codex = close_isolated_auth(app, OfficialAuthPurpose::Codex);
    feishu.and(codex)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn permission_callback_replays_the_current_count_even_if_the_label_was_cached() {
        let pending = Mutex::new(None);
        let redraw = || {
            let mut labels = vec![];
            replay_badge(&pending, |label| {
                assert!(pending.try_lock().is_ok());
                labels.push(label);
            });
            labels
        };
        assert!(redraw().is_empty());
        *pending.lock().unwrap() = Some(2);
        assert_eq!(redraw(), [None, Some("2".into())]);
        *pending.lock().unwrap() = Some(3);
        assert_eq!(redraw(), [None, Some("3".into())]);
        *pending.lock().unwrap() = Some(100);
        assert_eq!(redraw(), [None, Some("99+".into())]);
        *pending.lock().unwrap() = Some(0);
        assert_eq!(redraw(), [None]);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn pending_badge_follows_chat_count_and_restores_the_template_when_cleared() {
        assert_eq!(badge(0), None);
        assert_eq!(badge(1).as_deref(), Some("1"));
        assert_eq!(badge(99).as_deref(), Some("99"));
        assert_eq!(badge(100).as_deref(), Some("99+"));
        let base = tray_icon(false);
        let active = tray_icon(true);
        assert_eq!((active.width(), active.height()), (48, 48));
        let alpha =
            |icon: &tauri::image::Image<'_>, x: usize, y: usize| icon.rgba()[(y * 48 + x) * 4 + 3];
        assert_eq!(alpha(&active, 40, 8), 255);
        assert_eq!(alpha(&active, 40, 16), 0);
        assert_ne!(base.rgba(), active.rgba());
        assert_eq!(&base.rgba()[48 * 20 * 4..], &active.rgba()[48 * 20 * 4..]);
        assert_eq!(base.rgba(), tray_icon(false).rgba());
    }

    #[test]
    fn only_an_explicit_exit_preference_requests_shutdown() {
        for value in [Value::Null, json!("keep_running"), json!("unknown")] {
            assert!(!quit_on_close(
                &json!({"preferences":{"closeBehavior":value}})
            ));
        }
        assert!(!quit_on_close(&json!({"preferences":{}})));
        assert!(quit_on_close(
            &json!({"preferences":{"closeBehavior":"quit"}})
        ));
    }
    #[test]
    fn pause_requires_success_and_the_requested_state() {
        for paused in [true, false] {
            let good = Ok(json!({"ok":true,"data":{"runtime":{"paused":paused}}}));
            assert!(pause_confirmed(&good, paused));
            assert!(!pause_confirmed(&good, !paused));
            assert!(!pause_confirmed(&Ok(json!({"ok":true})), paused));
            assert!(!pause_confirmed(
                &Ok(json!({"ok":false,"error":{"kind":"conflict"}})),
                paused
            ));
            assert!(!pause_confirmed(
                &Err(NativeError::new("process", "测试进程已退出。")),
                paused
            ));
        }
    }

    #[test]
    fn feishu_setup_and_login_do_not_share_a_window_or_finish_on_poll_start() {
        let page = |session: &str, config: &str, oauth: &str, available: bool| {
            FeishuPage::from_snapshot(&json!({"connection":{
                "sessionId":session, "configState":config, "oauthState":oauth, "canOpenBrowser":available
            }}))
        };
        let setup = page("first", "preparing", "waiting_browser", true);
        let login = page("first", "ready", "waiting_browser", true);
        assert!(setup.is_some() && login.is_some() && setup != login);
        assert!(page("first", "remote_created_local_pending", "polling", false).is_none());
        assert!(page("first", "ready", "polling", false).is_none());
        assert!(page("first", "ready", "polling", true) == login);
        assert!(page("second", "ready", "waiting_browser", true) != login);
        assert!(page("", "ready", "waiting_browser", true).is_none());
        for terminal in [
            "complete",
            "partial",
            "expired",
            "declined_by_owner",
            "cancelled",
            "network_error",
        ] {
            assert!(page("first", "ready", terminal, true).is_none());
        }
    }

    #[test]
    fn feishu_login_redirect_only_allows_the_unified_login_hop() {
        let mut hop = url::Url::parse("https://security.feishu.cn/link/safety").unwrap();
        hop.query_pairs_mut()
            .append_pair("target", "https://accounts.doubao.com/flow-account/oauth/authorize/?biz_name=feishu&prompt=none")
            .append_pair("scene", "passport");
        assert!(auth_navigation_allowed(
            &hop,
            OfficialAuthPurpose::Feishu,
            None
        ));
        assert!(validate_auth_start(hop.as_str(), OfficialAuthPurpose::Feishu).is_err());
        assert!(validate_auth_start(hop.as_str(), OfficialAuthPurpose::Codex).is_err());
        assert!(!auth_navigation_allowed(
            &hop,
            OfficialAuthPurpose::Codex,
            Some(1455)
        ));

        for base in [
            "http://security.feishu.cn/link/safety",
            "https://security.feishu.cn:444/link/safety",
            "https://user@security.feishu.cn/link/safety",
            "https://security.feishu.cn.example.org/link/safety",
            "https://security.feishu.cn/link/safety/",
            "https://security.feishu.cn/link/other",
            "https://security.feishu.cn/link/safety#fragment",
        ] {
            let mut invalid = url::Url::parse(base).unwrap();
            invalid.set_query(hop.query());
            assert!(
                !auth_navigation_allowed(&invalid, OfficialAuthPurpose::Feishu, None),
                "{base}"
            );
        }
    }

    #[test]
    fn feishu_login_redirect_requires_one_unambiguous_clean_target() {
        let mut hop = url::Url::parse("https://security.feishu.cn/link/safety").unwrap();
        let allowed =
            |url: &url::Url| auth_navigation_allowed(url, OfficialAuthPurpose::Feishu, None);
        assert!(!allowed(&hop));
        for target in [
            "",
            "/flow-account/oauth/authorize/",
            "https%3A%2F%2Faccounts.doubao.com%2Fflow-account%2Foauth%2Fauthorize%2F",
            "http://accounts.doubao.com/flow-account/oauth/authorize/",
            "https://accounts.doubao.com:8443/flow-account/oauth/authorize/",
            "https://user@accounts.doubao.com/flow-account/oauth/authorize/",
            "https://accounts.doubao.com.example.org/flow-account/oauth/authorize/",
            "https://accounts.doubao.com/flow-account/oauth/authorize/#fragment",
            "https://accounts.doubao.com/other",
            "https://open.feishu.cn/page/cli",
            "https://security.feishu.cn/link/safety",
        ] {
            hop.set_query(None);
            hop.query_pairs_mut().append_pair("target", target);
            assert!(!allowed(&hop), "{target}");
        }
        let login = "https://accounts.doubao.com/flow-account/oauth/authorize/";
        for extra in ["target", "TARGET", "t%61rget"] {
            hop.set_query(Some(&format!("target={login}&{extra}={login}")));
            assert!(!allowed(&hop));
        }
    }

    #[test]
    fn feishu_www_navigation_is_exact_https_and_cannot_start_auth_or_enter_codex() {
        for allowed in [
            "https://www.feishu.cn/fixture",
            "https://www.feishu.cn:443/fixture",
        ] {
            let url = url::Url::parse(allowed).unwrap();
            assert!(url.port().is_none());
            assert!(auth_navigation_allowed(
                &url,
                OfficialAuthPurpose::Feishu,
                None
            ));
            assert!(!auth_navigation_allowed(
                &url,
                OfficialAuthPurpose::Codex,
                Some(1455)
            ));
            assert!(validate_auth_start(allowed, OfficialAuthPurpose::Feishu).is_err());
            assert!(validate_auth_start(allowed, OfficialAuthPurpose::Codex).is_err());
        }
        for denied in [
            "http://www.feishu.cn/fixture",
            "https://www.feishu.cn:444/fixture",
            "https://user@www.feishu.cn/fixture",
            "https://user:pass@www.feishu.cn/fixture",
            "https://sub.www.feishu.cn/fixture",
            "https://feishu.cn/fixture",
            "https://www.feishu.cn.evil.test/fixture",
            "https://wwwfeishu.cn/fixture",
            "https://www.feishu.cn./fixture",
        ] {
            let url = url::Url::parse(denied).unwrap();
            assert!(!auth_navigation_allowed(
                &url,
                OfficialAuthPurpose::Feishu,
                None
            ));
            assert!(!auth_navigation_allowed(
                &url,
                OfficialAuthPurpose::Codex,
                Some(1455)
            ));
            assert!(validate_auth_start(denied, OfficialAuthPurpose::Feishu).is_err());
            assert!(validate_auth_start(denied, OfficialAuthPurpose::Codex).is_err());
        }
    }
    #[test]
    fn feishu_public_login_redirect_is_exact_https_and_does_not_expand_start_or_codex() {
        let login = url::Url::parse("https://login.feishu.cn/accounts/page/login").unwrap();
        assert!(auth_navigation_allowed(
            &login,
            OfficialAuthPurpose::Feishu,
            None
        ));
        assert!(!auth_navigation_allowed(
            &login,
            OfficialAuthPurpose::Codex,
            None
        ));
        assert!(validate_auth_start(login.as_str(), OfficialAuthPurpose::Feishu).is_err());
        for denied in [
            "http://login.feishu.cn/accounts/page/login",
            "https://login.feishu.cn.evil.test/accounts/page/login",
            "https://other.feishu.cn/accounts/page/login",
            "https://user:pass@login.feishu.cn/accounts/page/login",
            "https://login.feishu.cn:444/accounts/page/login",
            "file:///accounts/page/login",
            "about:blank",
        ] {
            assert!(!auth_navigation_allowed(
                &url::Url::parse(denied).unwrap(),
                OfficialAuthPurpose::Feishu,
                None,
            ));
        }
    }
    #[test]
    fn feishu_unified_account_navigation_is_exact_and_does_not_expand_start_or_codex() {
        for allowed in [
            "https://accounts.doubao.com/open-apis/authen/v1/authorize",
            "https://accounts.doubao.com:443/open-apis/authen/v1/authorize",
        ] {
            let url = url::Url::parse(allowed).unwrap();
            // The URL parser canonicalizes the default HTTPS port to None.
            assert!(url.port().is_none());
            assert!(auth_navigation_allowed(
                &url,
                OfficialAuthPurpose::Feishu,
                None,
            ));
            assert!(!auth_navigation_allowed(
                &url,
                OfficialAuthPurpose::Codex,
                Some(1455),
            ));
            assert!(validate_auth_start(allowed, OfficialAuthPurpose::Feishu).is_err());
            assert!(validate_auth_start(allowed, OfficialAuthPurpose::Codex).is_err());
        }
        for denied in [
            "http://accounts.doubao.com/open-apis/authen/v1/authorize",
            "https://accounts.doubao.com:444/open-apis/authen/v1/authorize",
            "https://user@accounts.doubao.com/open-apis/authen/v1/authorize",
            "https://user:pass@accounts.doubao.com/open-apis/authen/v1/authorize",
            "https://accounts.doubao.com.evil.test/open-apis/authen/v1/authorize",
            "https://sub.accounts.doubao.com/open-apis/authen/v1/authorize",
            "https://other.doubao.com/open-apis/authen/v1/authorize",
            "https://doubao.com/open-apis/authen/v1/authorize",
            "https://evil.test/accounts.doubao.com",
            "about:blank",
            "data:text/plain,fixture",
            "javascript:void(0)",
            "doubao://accounts.doubao.com/open-apis/authen/v1/authorize",
            "file:///open-apis/authen/v1/authorize",
        ] {
            let url = url::Url::parse(denied).unwrap();
            assert!(!auth_navigation_allowed(
                &url,
                OfficialAuthPurpose::Feishu,
                None,
            ));
            assert!(!auth_navigation_allowed(
                &url,
                OfficialAuthPurpose::Codex,
                Some(1455),
            ));
            assert!(validate_auth_start(denied, OfficialAuthPurpose::Feishu).is_err());
        }
    }
    #[test]
    fn browser_policy_only_opens_official_feishu_authorization_paths() {
        for u in [
            "https://open.feishu.cn/page/cli?user_code=fixture",
            "https://accounts.feishu.cn/oauth/v1/verify?code=fixture",
        ] {
            assert!(validate_official_url(u).is_ok());
        }
        for u in [
            "http://accounts.feishu.cn/oauth/v1/verify",
            "https://accounts.feishu.cn.evil.test/oauth/v1/verify",
            "https://user:pass@accounts.feishu.cn/oauth/v1/verify",
            "https://open.feishu.cn/app/any",
            "https://accounts.feishu.cn:444/oauth/v1/verify",
            "https://accounts.feishu.cn/oauth/v1/verify#fragment",
            "file:///bin/sh",
        ] {
            assert!(validate_official_url(u).is_err());
        }
    }
    #[test]
    fn independent_auth_navigation_never_opens_host_browser_or_arbitrary_loopback() {
        let codex = OfficialAuthPurpose::Codex;
        let valid = "https://auth.openai.com/oauth/authorize?redirect_uri=http%3A%2F%2F127.0.0.1%3A1455%2Fauth%2Fcallback&state=fixture";
        assert!(validate_auth_start(valid, codex).is_ok());
        assert!(validate_auth_start(&valid.replace("1455", "1457"), codex).is_ok());
        for invalid in [
            "https://auth.openai.com/oauth/authorize",
            "https://auth.openai.com/oauth/authorize?redirect_uri=https%3A%2F%2Fevil.test%2Fcallback",
            "https://auth.openai.com/oauth/authorize?redirect_uri=http%3A%2F%2Flocalhost%3A9999%2Fauth%2Fcallback",
            "https://auth.openai.com/oauth/authorize?redirect_uri=http%3A%2F%2F127.0.0.1%3A1455%2Fauth%2Fcallback&redirect_uri=http%3A%2F%2F127.0.0.1%3A1455%2Fauth%2Fcallback",
            "https://auth.openai.com.evil.test/oauth/authorize?redirect_uri=http%3A%2F%2F127.0.0.1%3A1455%2Fauth%2Fcallback",
        ] {
            assert!(validate_auth_start(invalid, codex).is_err());
        }
        for allowed in [
            "https://auth.openai.com/log-in",
            "http://127.0.0.1:1455/auth/callback?code=fixture&state=fixture",
            "http://127.0.0.1:1455/success",
        ] {
            assert!(auth_navigation_allowed(
                &url::Url::parse(allowed).unwrap(),
                codex,
                Some(1455)
            ));
        }
        for blocked in [
            "http://localhost:1455/other",
            "http://localhost:1456/auth/callback",
            "http://127.0.0.1:1457/auth/callback",
            "http://localhost.evil.test:1455/auth/callback",
            "file:///fixture/config.toml",
            "codex://callback",
            "https://evil.test/",
            "https://user:pass@auth.openai.com/log-in",
        ] {
            assert!(!auth_navigation_allowed(
                &url::Url::parse(blocked).unwrap(),
                codex,
                Some(1455)
            ));
        }
        assert!(!auth_navigation_allowed(
            &url::Url::parse("https://auth.openai.com/log-in").unwrap(),
            OfficialAuthPurpose::Feishu,
            None,
        ));
    }
}
