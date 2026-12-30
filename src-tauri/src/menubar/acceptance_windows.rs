//! Offline smoke test. Dispatch the same gestures as Explorer without touching
//! the user's shell, moving the mouse or adding a renderer command.
use super::{BLUR_GUARD, LABEL, Panel, panel_url, tray_event};
use crate::{HostState, windows_acceptance::evaluate};
use std::{
    sync::{atomic::Ordering, mpsc},
    thread,
    time::{Duration, Instant},
};
use tauri::{
    AppHandle, Manager, PhysicalPosition, PhysicalSize, Rect,
    tray::{
        MouseButton::{Left, Right},
        MouseButtonState::{Down, Up},
        TrayIconEvent,
    },
};

const CHECK_PANEL: &str = r#"(() => {
  if (location.origin !== 'http://tauri.localhost' || location.pathname !== '/menubar.html'
      || !window.__vesivoStartupOk?.()) return -1;
  const root = document.querySelector('main.popover[aria-label="Vesivo 系统托盘"]');
  const count = root?.querySelector('.total strong');
  const button = root?.querySelector('button.primary');
  if (!count || !button || count.innerText.trim() !== '0') return 0;
  const visible = el => el?.checkVisibility({opacityProperty:true,visibilityProperty:true})
      && el.getBoundingClientRect().width > 0 && el.getBoundingClientRect().height > 0;
  return [root, count, button, root.querySelector('[role="status"]')].every(visible) ? 1 : 0;
})()"#;

const OPEN: &str = r#"(() => {
  const button = document.querySelector('main.popover button.primary');
  if (!button || button.disabled || !button.innerText.includes('打开 Vesivo')) return 0;
  button.click();
  return 1;
})()"#;

fn wait(stage: &'static str, mut ready: impl FnMut() -> bool) -> Result<(), &'static str> {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !ready() {
        if Instant::now() >= deadline {
            return Err(stage);
        }
        thread::sleep(Duration::from_millis(25));
    }
    Ok(())
}

pub(super) fn inspect(app: &AppHandle) -> Result<(), &'static str> {
    let main = app.get_webview_window("main").ok_or("tray_main")?;
    let panel = app.get_webview_window(LABEL).ok_or("tray_panel")?;
    let state = app.try_state::<Panel>().ok_or("tray_state")?;
    let tray = app.tray_by_id("vesivo").ok_or("tray_icon")?;
    let monitor = main
        .primary_monitor()
        .ok()
        .flatten()
        .ok_or("tray_monitor")?;
    let work = monitor.work_area();
    let x = work.position.x + work.size.width as i32 - 32;
    let y = work.position.y + work.size.height as i32 - 28;
    let rect = Rect {
        position: PhysicalPosition::new(x, y).into(),
        size: PhysicalSize::new(20_u32, 20_u32).into(),
    };
    let position = PhysicalPosition::new(f64::from(x + 10), f64::from(y + 10));
    let dispatch = |event| {
        let handle = tray.clone();
        let (tx, rx) = mpsc::sync_channel(1);
        app.run_on_main_thread(move || {
            tray_event(&handle, event);
            let _ = tx.send(());
        })
        .map_err(|_| "tray_dispatch")?;
        rx.recv_timeout(Duration::from_secs(5))
            .map_err(|_| "tray_timeout")
    };
    let click = |button, button_state| {
        dispatch(TrayIconEvent::Click {
            id: tray.id().clone(),
            position,
            rect,
            button,
            button_state,
        })
    };
    let hidden = || matches!(panel.is_visible(), Ok(false));
    let restored = || {
        hidden()
            && matches!(main.is_visible(), Ok(true))
            && matches!(main.is_minimized(), Ok(false))
    };
    let open = |button| {
        click(button, Down)?;
        if !hidden() {
            return Err("tray_open_on_press");
        }
        click(button, Up)?;
        wait("tray_show", || matches!(panel.is_visible(), Ok(true)))
    };
    // Let any focus-loss notification settle. In particular, the final up
    // after a double-click must stay suppressed even after this guard expires.
    let settle = || thread::sleep(BLUR_GUARD + Duration::from_millis(50));
    let dismiss = |button| {
        click(button, Down)?;
        wait("tray_dismiss", hidden)?;
        settle();
        click(button, Up)?;
        if !hidden() {
            return Err("tray_reopened");
        }
        Ok(())
    };
    wait("tray_ready", || state.ready.load(Ordering::SeqCst))?;
    if !hidden()
        || !panel.url().is_ok_and(|url| panel_url(&url))
        || !matches!(panel.is_decorated(), Ok(false))
    {
        return Err("tray_initial");
    }

    open(Left)?;
    wait("tray_render", || evaluate(&panel, CHECK_PANEL) == Ok(1))?;
    let origin = panel.outer_position().map_err(|_| "tray_bounds")?;
    let size = panel.inner_size().map_err(|_| "tray_bounds")?;
    if origin.x < work.position.x
        || origin.y < work.position.y
        || size.width == 0
        || size.height == 0
        || origin.x + size.width as i32 > work.position.x + work.size.width as i32
        || origin.y + size.height as i32 > work.position.y + work.size.height as i32
    {
        return Err("tray_bounds");
    }
    dismiss(Right)?;
    open(Right)?;
    wait("tray_right", || evaluate(&panel, CHECK_PANEL) == Ok(1))?;
    dismiss(Left)?;

    if app
        .state::<HostState>()
        .services
        .as_ref()
        .is_none_or(|s| s.quit_on_close.load(Ordering::SeqCst))
    {
        return Err("tray_close_preference");
    }
    // Hosted runners may have no Explorer. A minimized window remains reachable.
    let available = crate::lifecycle::tray_available(app);
    let closed = || {
        if available {
            matches!(main.is_visible(), Ok(false))
        } else {
            matches!(main.is_visible(), Ok(true)) && matches!(main.is_minimized(), Ok(true))
        }
    };
    main.close().map_err(|_| "tray_close")?;
    wait(
        if available {
            "tray_close"
        } else {
            "tray_fallback"
        },
        closed,
    )?;
    open(Right)?;
    if !closed() {
        return Err("tray_right_restored_main");
    }
    if evaluate(&panel, OPEN)? != 1 {
        return Err("tray_open");
    }
    wait("tray_restore", restored)?;
    settle();
    main.minimize().map_err(|_| "tray_minimize")?;
    wait("tray_minimize", || matches!(main.is_minimized(), Ok(true)))?;
    open(Left)?;
    dispatch(TrayIconEvent::DoubleClick {
        id: tray.id().clone(),
        position,
        rect,
        button: Left,
    })?;
    wait("tray_double", restored)?;
    settle();
    click(Left, Up)?;
    if !restored() {
        return Err("tray_double_release");
    }
    Ok(())
}
