//! The tray window has no product IPC. Only the main renderer can publish
//! display counts. Neither a service snapshot nor message text enters this view.
use crate::{graceful_quit, lifecycle, local_origin, trusted_product_origin};
use serde::{Deserialize, Serialize};
use std::{
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tauri::{
    AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent,
    tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconEvent},
};
#[cfg(not(windows))]
use tauri::{LogicalPosition, LogicalSize};

#[cfg(any(windows, test))]
mod placement_windows;

#[cfg(all(windows, feature = "windows-acceptance"))]
mod acceptance_windows;

#[cfg(all(windows, feature = "windows-acceptance"))]
pub(crate) fn acceptance(app: &tauri::AppHandle) -> Result<(), &'static str> {
    acceptance_windows::inspect(app)
}

const LABEL: &str = "menubar";
const PATH: &str = "menubar.html";
const WIDTH: f64 = 366.0;
const HEIGHT: f64 = 438.0;
const BLUR_GUARD: Duration = Duration::from_millis(180);

#[derive(Default)]
struct Panel {
    ready: AtomicBool,
    blurred: Mutex<Option<Instant>>,
    ignore_left_release: AtomicBool,
    ignore_right_release: AtomicBool,
}

impl Panel {
    fn activate(&self, disable_menu: impl FnOnce() -> Result<(), ()>) -> Result<(), ()> {
        if !self.ready.load(Ordering::SeqCst) {
            disable_menu()?;
            self.ready.store(true, Ordering::SeqCst);
        }
        Ok(())
    }

    fn release_guard(&self, button: MouseButton) -> Option<&AtomicBool> {
        match button {
            MouseButton::Left => Some(&self.ignore_left_release),
            MouseButton::Right if self.ready.load(Ordering::SeqCst) => {
                Some(&self.ignore_right_release)
            }
            _ => None,
        }
    }

    fn dismiss_on_press(&self, button: MouseButton, visible: impl FnOnce() -> bool) -> bool {
        let Some(ignore_release) = self.release_guard(button) else {
            return false;
        };
        // A press can blur the panel first. Consume that button's release
        // even if it arrives after the blur guard has expired.
        let dismiss = self.just_blurred() || visible();
        ignore_release.store(dismiss, Ordering::SeqCst);
        dismiss
    }

    fn toggle_on_release(&self, button: MouseButton) -> bool {
        self.release_guard(button)
            .is_some_and(|ignore| !ignore.swap(false, Ordering::SeqCst))
    }

    fn just_blurred(&self) -> bool {
        self.blurred
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
            .is_some_and(|when| when.elapsed() < BLUR_GUARD)
    }
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Action {
    Ready,
    Hide,
    Open,
    Settings,
    Inbox,
    Pending,
    Tasks,
    Pause,
    Resume,
    Quit,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Summary {
    dark: bool,
    paused: bool,
    sleeping: bool,
    // Older summaries only know about pending conversations.
    badge: Option<u32>,
    pending: u32,
    replies: u32,
    decisions: u32,
    unread: u32,
    due: u32,
    collection: String,
    agent: String,
}
impl Summary {
    fn badge_count(&self) -> u32 {
        self.badge.unwrap_or(self.pending)
    }

    fn valid(&self) -> bool {
        self.badge_count() >= self.pending
            && self.pending <= self.replies.saturating_add(self.decisions)
            && (self.pending > 0 || self.replies == 0 && self.decisions == 0)
            && matches!(
                self.collection.as_str(),
                "待就绪" | "已暂停" | "待连接" | "未开启" | "已到期" | "异常" | "收信中" | "准备中"
            )
            && matches!(
                self.agent.as_str(),
                "待就绪"
                    | "已暂停"
                    | "待连接"
                    | "待配置"
                    | "待授权"
                    | "自动发送"
                    | "发送前逐条确认"
            )
    }
}

fn panel_url(url: &url::Url) -> bool {
    local_origin(url)
        && url.path() == "/menubar.html"
        && url.query().is_none()
        && url.fragment().is_none()
}

pub(crate) fn setup(app: &AppHandle) -> tauri::Result<()> {
    app.manage(Panel::default());
    let panel = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App(PATH.into()))
        .title("Vesivo")
        .inner_size(WIDTH, HEIGHT)
        .visible(false)
        .focused(false)
        .decorations(false)
        .transparent(true)
        .shadow(true)
        .incognito(true)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .skip_taskbar(true)
        .always_on_top(true)
        .visible_on_all_workspaces(cfg!(target_os = "macos"))
        .disable_drag_drop_handler()
        .on_navigation(panel_url)
        .build()?;
    let handle = app.clone();
    panel.on_window_event(move |event| match event {
        WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            hide(&handle);
        }
        WindowEvent::Focused(false) => {
            let state = handle.state::<Panel>();
            *state.blurred.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
            hide(&handle);
        }
        _ => {}
    });
    Ok(())
}

pub(crate) fn hide(app: &AppHandle) {
    if let Some(panel) = app.get_webview_window(LABEL) {
        let _ = panel.hide();
    }
}

// All coordinates are logical points on the clicked display, including screens
// left of or above the primary screen and displays with a different scale.
#[cfg(any(not(windows), test))]
fn placement(
    anchor_x: f64,
    bottom: f64,
    origin: (f64, f64),
    size: (f64, f64),
) -> (f64, f64, f64, f64) {
    let (left, top) = (origin.0 + 8.0, origin.1 + 8.0);
    let width = WIDTH.min((size.0 - 16.0).max(1.0));
    let height = HEIGHT.min((size.1 - 16.0).max(1.0));
    let x = (anchor_x - width / 2.0).clamp(left, (origin.0 + size.0 - width - 8.0).max(left));
    let y = (bottom + 8.0).clamp(top, (origin.1 + size.1 - height - 8.0).max(top));
    (x, y, width, height)
}

fn show(panel: &WebviewWindow, rect: tauri::Rect) -> tauri::Result<()> {
    let p = rect.position.to_physical::<f64>(1.);
    let s = rect.size.to_physical::<f64>(1.);
    let monitor = panel
        .app_handle()
        .monitor_from_point(p.x + s.width / 2., p.y + s.height / 2.)?
        .or(panel.app_handle().primary_monitor()?)
        .ok_or_else(|| std::io::Error::other("No tray display"))?;
    position(panel, rect, &monitor)?;
    panel.show()?;
    panel.set_focus()?;
    panel.emit_to(LABEL, "vesivo://menubar-opened", ())?;
    panel.emit_to("main", "vesivo://menubar", Action::Ready)
}

#[cfg(windows)]
fn position(
    panel: &WebviewWindow,
    rect: tauri::Rect,
    monitor: &tauri::Monitor,
) -> tauri::Result<()> {
    let scale = monitor.scale_factor();
    let icon = tauri::PhysicalRect {
        position: rect.position.to_physical::<i32>(scale),
        size: rect.size.to_physical::<u32>(scale),
    };
    let screen = tauri::PhysicalRect {
        position: *monitor.position(),
        size: *monitor.size(),
    };
    let bounds = placement_windows::place(icon, screen, *monitor.work_area(), scale);
    // Move first, then size in target-display pixels after the DPI transition.
    panel.set_position(bounds.position)?;
    panel.set_size(bounds.size)
}

#[cfg(not(windows))]
fn position(
    panel: &WebviewWindow,
    rect: tauri::Rect,
    monitor: &tauri::Monitor,
) -> tauri::Result<()> {
    let scale = monitor.scale_factor();
    let p = rect.position.to_logical::<f64>(scale);
    let s = rect.size.to_logical::<f64>(scale);
    let work = monitor.work_area();
    let origin = work.position.to_logical::<f64>(scale);
    let size = work.size.to_logical::<f64>(scale);
    let (x, y, w, h) = placement(
        p.x + s.width / 2.,
        p.y + s.height,
        (origin.x, origin.y),
        (size.width, size.height),
    );
    panel.set_size(LogicalSize::new(w, h))?;
    panel.set_position(LogicalPosition::new(x, y))
}

pub(crate) fn tray_event(tray: &TrayIcon, event: TrayIconEvent) {
    let app = tray.app_handle();
    #[cfg(windows)]
    if let TrayIconEvent::DoubleClick {
        button: MouseButton::Left,
        ..
    } = event
    {
        // WM_LBUTTONDBLCLK replaces the second down, but still has an up.
        if let Some(state) = app.try_state::<Panel>() {
            state.ignore_left_release.store(true, Ordering::SeqCst);
        }
        return lifecycle::show_window(app);
    }
    let TrayIconEvent::Click {
        button,
        button_state,
        rect,
        ..
    } = event
    else {
        return;
    };
    let Some(state) = app.try_state::<Panel>() else {
        if button == MouseButton::Left && button_state == MouseButtonState::Up {
            lifecycle::show_window(app);
        }
        return;
    };
    if button_state == MouseButtonState::Down {
        if state.dismiss_on_press(button, || {
            app.get_webview_window(LABEL)
                .is_some_and(|panel| panel.is_visible().unwrap_or(false))
        }) {
            hide(app);
        }
        return;
    }
    #[cfg(target_os = "macos")]
    if button == MouseButton::Right && state.ready.load(Ordering::SeqCst) {
        // tray-icon 0.25 highlights both buttons but clears only left releases.
        let _ = tray.with_inner_tray_icon(|icon| {
            if let Some(mtm) = objc2::MainThreadMarker::new()
                && let Some(button) = icon.ns_status_item().and_then(|item| item.button(mtm))
            {
                button.highlight(false);
            }
        });
    }
    if state.toggle_on_release(button) {
        toggle(app, rect);
    }
}

fn toggle(app: &AppHandle, rect: tauri::Rect) {
    let Some(panel) = app.get_webview_window(LABEL) else {
        return lifecycle::show_window(app);
    };
    if panel.is_visible().unwrap_or(false) {
        return hide(app);
    }
    let state = app.state::<Panel>();
    // A status-item press can blur the panel before the mouse-up arrives.
    if state.just_blurred() {
        return;
    }
    if !state.ready.load(Ordering::SeqCst) || show(&panel, rect).is_err() {
        lifecycle::show_window(app);
    }
}

#[tauri::command]
pub(crate) fn menubar_publish(
    app: AppHandle,
    window: WebviewWindow,
    summary: Summary,
) -> Result<(), ()> {
    if !window
        .url()
        .is_ok_and(|url| trusted_product_origin(window.label(), &url))
        || !summary.valid()
    {
        return Err(());
    }
    #[cfg(any(target_os = "macos", windows))]
    lifecycle::show_pending(&app, summary.badge_count());
    app.emit_to(LABEL, "vesivo://menubar-summary", summary)
        .map_err(|_| ())
}

#[tauri::command]
pub(crate) fn menubar_action(
    app: AppHandle,
    window: WebviewWindow,
    action: Action,
) -> Result<(), ()> {
    if window.label() != LABEL || !window.url().is_ok_and(|url| panel_url(&url)) {
        return Err(());
    }
    if matches!(action, Action::Ready) {
        app.emit_to("main", "vesivo://menubar", action)
            .map_err(|_| ())?;
        return app.state::<Panel>().activate(|| {
            // Without this, AppKit opens the menu on press and Explorer on release.
            // Other platforms may only offer the native menu, without click events.
            #[cfg(any(target_os = "macos", windows))]
            app.tray_by_id("vesivo")
                .ok_or(())?
                .with_inner_tray_icon(|icon| icon.set_show_menu_on_right_click(false))
                .map_err(|_| ())?;
            Ok(())
        });
    }
    if !window.is_visible().unwrap_or(false) {
        return Err(());
    }
    match action {
        Action::Ready => unreachable!(),
        Action::Hide => hide(&app),
        Action::Quit => {
            hide(&app);
            graceful_quit(app);
        }
        Action::Pause | Action::Resume => {
            hide(&app);
            lifecycle::request_pause(&app, matches!(action, Action::Pause));
        }
        Action::Open => lifecycle::show_window(&app),
        Action::Settings | Action::Pending | Action::Inbox | Action::Tasks => {
            lifecycle::show_window(&app);
            app.emit_to("main", "vesivo://menubar", action)
                .map_err(|_| ())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn right_click_stays_native_until_the_card_takes_over() {
        use MouseButton::{Left, Middle, Right};
        let panel = Panel::default();
        assert!(panel.toggle_on_release(Left));
        assert!(!panel.dismiss_on_press(Right, || true));
        assert!(!panel.toggle_on_release(Right));
        assert!(panel.activate(|| Err(())).is_err());
        assert!(!panel.toggle_on_release(Right));
        panel.activate(|| Ok(())).unwrap();
        panel.activate(|| panic!("already activated")).unwrap();
        assert!(!panel.toggle_on_release(Middle));
        assert!(panel.toggle_on_release(Right));
    }

    #[test]
    fn either_button_opens_on_release_and_consumes_its_own_dismissal() {
        use MouseButton::{Left, Right};
        let panel = Panel::default();
        panel.activate(|| Ok(())).unwrap();
        for (button, other) in [(Left, Right), (Right, Left)] {
            assert!(!panel.dismiss_on_press(button, || false));
            assert!(panel.toggle_on_release(button));
            assert!(panel.dismiss_on_press(button, || true));
            assert!(panel.toggle_on_release(other));
            assert!(!panel.toggle_on_release(button));
        }
    }

    #[test]
    fn menu_has_a_separate_origin_boundary_and_a_closed_set_of_actions() {
        let origin = if cfg!(windows) {
            "http://tauri.localhost"
        } else {
            "tauri://localhost"
        };
        let url = url::Url::parse(&format!("{origin}/menubar.html")).unwrap();
        assert!(panel_url(&url));
        assert!(!trusted_product_origin(LABEL, &url));
        for other in [
            "https://localhost/menubar.html",
            "tauri://localhost/index.html",
            "tauri://localhost/menubar.html?value=1",
            "http://tauri.localhost/index.html",
            "http://tauri.localhost/menubar.html?value=1",
            "http://tauri.localhost/menubar.html#not-a-panel",
            "http://tauri.localhost:1428/menubar.html",
        ] {
            assert!(!panel_url(&url::Url::parse(other).unwrap()));
        }
        assert!(serde_json::from_value::<Action>(json!("open")).is_ok());
        for other in [
            json!("model.save"),
            json!("send"),
            json!({"open":"file:///tmp"}),
        ] {
            assert!(serde_json::from_value::<Action>(other).is_err());
        }
    }

    #[test]
    fn badge_includes_focus_without_changing_pending_conversations() {
        let mut summary = json!({"dark":false,"paused":false,"sleeping":false,"unread":0,
            "pending":0,"replies":0,"decisions":0,"due":0,"agent":"待就绪","collection":"收信中","badge":2});
        let focus = serde_json::from_value::<Summary>(summary.clone()).unwrap();
        assert!(focus.valid());
        assert_eq!(focus.badge_count(), 2);
        assert_eq!(focus.pending, 0);
        summary["pending"] = json!(1);
        summary["replies"] = json!(1);
        let mixed = serde_json::from_value::<Summary>(summary.clone()).unwrap();
        assert!(mixed.valid());
        assert_eq!(mixed.badge_count(), 2);
        summary["badge"] = json!(0);
        assert!(
            !serde_json::from_value::<Summary>(summary.clone())
                .unwrap()
                .valid()
        );
        summary.as_object_mut().unwrap().remove("badge");
        assert_eq!(
            serde_json::from_value::<Summary>(summary)
                .unwrap()
                .badge_count(),
            1
        );
    }

    #[test]
    fn summary_carries_counts_and_fixed_labels_only() {
        let mut summary = json!({"dark":true,"paused":false,"sleeping":false,"unread":12,
            "pending":2,"replies":2,"decisions":1,"due":2,"agent":"发送前逐条确认","collection":"收信中"});
        assert!(
            serde_json::from_value::<Summary>(summary.clone())
                .unwrap()
                .valid()
        );
        for count in [0, 4] {
            summary["pending"] = json!(count);
            assert!(
                !serde_json::from_value::<Summary>(summary.clone())
                    .unwrap()
                    .valid()
            );
        }
        summary["pending"] = json!(2);
        summary["agent"] = json!("arbitrary message");
        assert!(
            !serde_json::from_value::<Summary>(summary.clone())
                .unwrap()
                .valid()
        );
        summary["body"] = json!("private");
        assert!(serde_json::from_value::<Summary>(summary).is_err());
    }

    #[test]
    fn popup_stays_inside_the_clicked_display() {
        assert_eq!(
            placement(700., 25., (0., 25.), (1440., 875.)),
            (517., 33., 366., 438.)
        );
        assert_eq!(placement(-10., 0., (-1280., 0.), (1280., 900.)).0, -374.);
        assert_eq!(
            placement(0., -755., (0., -755.), (320., 400.)),
            (8., -747., 304., 384.)
        );
    }
}
