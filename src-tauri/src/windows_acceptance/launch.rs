//! Inspect two real loads of the packaged main document. Only the second
//! preference is emulated, and only for this disposable WebView2 instance.
use super::{Probe, desktop_windows, evaluate, local, rendered};
use std::{
    path::Path,
    sync::{atomic::Ordering, mpsc},
    thread,
    time::{Duration, Instant},
};
use tauri::WebviewWindow;
use webview2_com::CallDevToolsProtocolMethodCompletedHandler;
use windows::core::w;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
};

fn reduced_motion() -> Result<bool, &'static str> {
    let mut enabled = 0i32;
    // SAFETY: SPI_GETCLIENTAREAANIMATION writes one BOOL. No setting is changed.
    let ok = unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut enabled).cast(), 0)
    };
    (ok != 0).then_some(enabled == 0).ok_or("launch_system")
}

fn emulate(
    window: &WebviewWindow,
    folder: &Path,
    reduced: Option<bool>,
) -> Result<(), &'static str> {
    let folder = folder.to_owned();
    let (tx, rx) = mpsc::sync_channel(1);
    window
        .with_webview(move |view| {
            let Some(core) = desktop_windows::private_core(&view, &folder) else {
                let _ = tx.try_send(false);
                return;
            };
            let done = tx.clone();
            let callback =
                CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |status, _| {
                    let _ = done.try_send(status.is_ok());
                    Ok(())
                }));
            let params = match reduced {
                Some(true) => {
                    w!(r#"{"features":[{"name":"prefers-reduced-motion","value":"reduce"}]}"#)
                }
                Some(false) => w!(
                    r#"{"features":[{"name":"prefers-reduced-motion","value":"no-preference"}]}"#
                ),
                None => w!(r#"{"features":[]}"#),
            };
            // SAFETY: the main WebView and handler remain on its UI thread.
            // Only a completion flag goes back to the waiting inspection thread.
            let result = unsafe {
                core.CallDevToolsProtocolMethod(w!("Emulation.setEmulatedMedia"), params, &callback)
            };
            if result.is_err() {
                let _ = tx.try_send(false);
            }
        })
        .map_err(|_| "launch_webview")?;
    if rx.recv_timeout(Duration::from_secs(8)) != Ok(true) {
        return Err("launch_emulation");
    }
    Ok(())
}

fn wait_for_home(
    window: &WebviewWindow,
    probe: &Probe,
    until: Instant,
) -> Result<(), &'static str> {
    while Instant::now() < until {
        if let Some(stage) = probe.failure.get() {
            return Err(stage);
        }
        if probe.startup.load(Ordering::Acquire)
            && probe.snapshot.load(Ordering::Acquire)
            && window.url().is_ok_and(|url| local("main", &url))
            && rendered(window)?
        {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(150));
    }
    Err(if !probe.startup.load(Ordering::Acquire) {
        "startup"
    } else if !probe.snapshot.load(Ordering::Acquire) {
        "snapshot"
    } else {
        "home"
    })
}

// Reloading #/overview would be a deep link, which deliberately skips launch.
// Invalidate the old document before allowing another snapshot to satisfy us.
const PREPARE: &str = r#"(() => {
  if (location.origin !== 'http://tauri.localhost' || location.hash !== '#/overview') return 0;
  window.__vesivoReloading = true;
  history.replaceState(history.state, '', location.pathname);
  return location.hash ? 0 : 1;
})()"#;

fn reload(window: &WebviewWindow, probe: &Probe) -> Result<(), &'static str> {
    window.show().map_err(|_| "launch_show")?;
    window.set_focus().map_err(|_| "launch_focus")?;
    if evaluate(window, PREPARE)? != 1 {
        return Err("launch_prepare");
    }
    probe.snapshot.store(false, Ordering::Release);
    window.reload().map_err(|_| "launch_reload")
}

fn verify(
    window: &WebviewWindow,
    probe: &Probe,
    until: Instant,
    reduced: bool,
) -> Result<(), &'static str> {
    let script = if reduced {
        "window.__vesivoLaunch?.(true) ?? -1"
    } else {
        "window.__vesivoLaunch?.(false) ?? -1"
    };
    // A real resize, blur or occlusion can end startup before the first frame.
    // Retry only an interrupted load. Never accept it as evidence of a launch.
    for attempt in 0..3 {
        wait_for_home(window, probe, until)?;
        match evaluate(window, script)? {
            1 => return Ok(()),
            0 if attempt < 2 => reload(window, probe)?,
            0 => return Err("launch_interrupted"),
            -2 => return Err("launch_route"),
            -3 => return Err("launch_preference"),
            -4 => return Err("launch_reduced_motion"),
            -5 => return Err("launch_cleanup"),
            -6 => return Err("launch_interactive"),
            -7 => return Err("launch_inert"),
            -8 => return Err("launch_pixels"),
            -9 => return Err("launch_flight"),
            -10 => return Err("launch_reveal"),
            _ => return Err("launch_observer"),
        }
    }
    Err("launch_interrupted")
}

pub(super) fn inspect(
    window: &WebviewWindow,
    probe: &Probe,
    folder: &Path,
) -> Result<(), &'static str> {
    let until = Instant::now() + Duration::from_secs(70);
    let system = reduced_motion()?;
    let pinned = window.is_always_on_top().map_err(|_| "launch_window")?;
    // Keep this fixture in view on headless runners. Restore the original
    // z-order policy before the two native authorization windows are opened.
    window
        .set_always_on_top(true)
        .map_err(|_| "launch_window")?;
    let result = (|| {
        verify(window, probe, until, system)?;
        emulate(window, folder, Some(!system))?;
        reload(window, probe)?;
        verify(window, probe, until, !system)?;
        emulate(window, folder, None)
    })();
    window
        .set_always_on_top(pinned)
        .map_err(|_| "launch_window")?;
    result
}
