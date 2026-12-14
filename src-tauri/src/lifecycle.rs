use crate::{
    HostState, Services, graceful_quit,
    protocol::{NativeError, NativeResult},
};
use serde_json::json;
use std::sync::atomic::Ordering;
use tauri::{
    Manager,
    image::Image,
    menu::{CheckMenuItem, Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};

pub struct PauseMenu(CheckMenuItem<tauri::Wry>);
pub fn set_tray_paused(app: &tauri::AppHandle, paused: bool) {
    if let Some(menu) = app.try_state::<PauseMenu>() {
        let _ = menu.0.set_checked(paused);
    }
    if let Some(tray) = app.tray_by_id("vesivo") {
        let _ = tray.set_tooltip(Some(if paused {
            "Vesivo · 代理活动已暂停"
        } else {
            "Vesivo · 代理活动就绪"
        }));
    }
}

pub fn show_window(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}
pub fn setup_tray(app: &tauri::AppHandle) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "打开 Vesivo", true, None::<&str>)?;
    let pause = CheckMenuItem::with_id(app, "pause", "暂停代理活动", true, true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "退出 Vesivo", true, Some("CmdOrCtrl+Q"))?;
    let menu = Menu::with_items(app, &[&show, &pause, &quit])?;
    app.manage(PauseMenu(pause));
    let mut rgba = vec![0u8; 22 * 22 * 4];
    // Code-native version of the approved connection-node symbol, suitable as a template icon.
    for y in 0i32..22 {
        for x in 0i32..22 {
            let dot = [(5, 5), (16, 5), (5, 16), (16, 16), (11, 11)]
                .iter()
                .any(|(a, b)| (x - a).pow(2) + (y - b).pow(2) <= 4);
            let line = (x - y).abs() <= 1 && (5..=16).contains(&x)
                || (x + y - 21).abs() <= 1 && (5..=16).contains(&x);
            if dot || line {
                let i = (y as usize * 22 + x as usize) * 4;
                rgba[i..i + 4].copy_from_slice(&[55, 90, 125, 255]);
            }
        }
    }
    TrayIconBuilder::with_id("vesivo")
        .icon(Image::new_owned(rgba, 22, 22))
        .icon_as_template(true)
        .tooltip("Vesivo · 个人代理")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "show" => show_window(app),
            "quit" => graceful_quit(app.clone()),
            "pause" => {
                let state = app.state::<HostState>();
                if let Some(s) = state.services.clone() {
                    std::thread::spawn(move || {
                        let paused = !s.paused.load(Ordering::SeqCst);
                        if paused {
                            s.model.cancel_all();
                        }
                        let revision = s.worker.revision.load(Ordering::SeqCst);
                        let _ = s.worker.internal(
                            "runtime.pause",
                            json!({"paused":paused}),
                            Some(revision),
                        );
                    });
                }
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            ) {
                show_window(tray.app_handle());
            }
        })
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
pub fn open_official_url(input: &str) -> NativeResult<()> {
    let u = validate_official_url(input)?;
    // Absolute system utility, fixed argv and validated URL; no shell or renderer URL capability.
    let status = std::process::Command::new("/usr/bin/open")
        .arg(u.as_str())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map_err(|_| {
            NativeError::new(
                "process",
                "无法打开默认浏览器，请检查本机浏览器设置后重试。",
            )
        })?;
    if status.success() {
        Ok(())
    } else {
        Err(NativeError::new(
            "process",
            "默认浏览器未能打开飞书授权页面，请稍后重试。",
        ))
    }
}

#[cfg(target_os = "macos")]
pub fn register_power_notifications(s: &Services) {
    use block2::RcBlock;
    use objc2_app_kit::{
        NSWorkspace, NSWorkspaceDidWakeNotification, NSWorkspaceWillSleepNotification,
    };
    use objc2_foundation::NSNotification;
    use std::ptr::NonNull;
    let center = NSWorkspace::sharedWorkspace().notificationCenter();
    let (tx, rx) = std::sync::mpsc::channel();
    let worker = std::sync::Arc::downgrade(&s.worker);
    std::thread::spawn(move || {
        while let Ok(sleep) = rx.recv() {
            if let Some(worker) = worker.upgrade() {
                let _ = worker.internal(
                    if sleep {
                        "runtime.sleep"
                    } else {
                        "runtime.wake"
                    },
                    json!({}),
                    None,
                );
            } else {
                break;
            }
        }
    });
    for (sleep, name) in [
        (true, unsafe { NSWorkspaceWillSleepNotification }),
        (false, unsafe { NSWorkspaceDidWakeNotification }),
    ] {
        let tx = tx.clone();
        let sleeping = s.sleeping.clone();
        let model = s.model.clone();
        let block = RcBlock::new(move |_notification: NonNull<NSNotification>| {
            sleeping.store(sleep, Ordering::SeqCst);
            if sleep {
                model.cancel_all();
            }
            let _ = tx.send(sleep);
        });
        // Notification center retains the block and observer for this process lifetime.
        // It captures only a Weak worker. No daemon or launch item is registered.
        let observer = unsafe {
            center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &block)
        };
        std::mem::forget(observer);
    }
}
#[cfg(not(target_os = "macos"))]
pub fn register_power_notifications(_: &Services) {}

#[cfg(test)]
mod tests {
    use super::*;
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
}
