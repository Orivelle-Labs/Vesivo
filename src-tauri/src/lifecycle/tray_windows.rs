//! Keep the pending mark and pause state independent. Only the system tooltip
//! has room for the count, so it must survive updates to either field.
use super::{TrayState, badge};
use tauri::{AppHandle, Manager, image::Image};

#[derive(Clone, Copy, Default)]
pub(super) struct Status {
    paused: Option<bool>,
    pending: u32,
    marked: bool,
}

impl Status {
    fn tooltip(self) -> String {
        let activity = match self.paused {
            Some(true) => "已全部停止",
            Some(false) => "代理活动就绪",
            None => "个人代理",
        };
        let mut text = format!("Vesivo · {activity}");
        if let Some(count) = badge(self.pending) {
            text.push_str(&format!(" · {count} 个会话待处理"));
        }
        text
    }
}

pub(super) enum Change {
    Paused(bool),
    Pending(u32),
    Restore,
}

// Check Explorer's NIM_MODIFY result before hiding. Tauri can retain a tray
// object without an icon in the shell, and overflow icons can lack a rectangle.
pub(crate) fn available(app: &AppHandle) -> bool {
    let Some(state) = app.try_state::<TrayState>() else {
        return false;
    };
    let status = *state.status.lock().unwrap_or_else(|e| e.into_inner());
    app.tray_by_id("vesivo")
        .is_some_and(|tray| tray.set_tooltip(Some(status.tooltip())).is_ok())
}

pub(super) fn update(app: &AppHandle, change: Change) {
    // Worker acknowledgements and renderer summaries arrive independently.
    // Serialize native mutations on the UI thread, outside the state lock.
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let Some(state) = handle.try_state::<TrayState>() else {
            return;
        };
        if let Change::Paused(paused) = change {
            // Restore the confirmed state even when a click auto-toggled it.
            let _ = state.pause.set_checked(paused);
        }
        let status = {
            let mut status = state.status.lock().unwrap_or_else(|e| e.into_inner());
            match change {
                Change::Paused(paused) => status.paused = Some(paused),
                Change::Pending(count)
                    if status.pending == count && status.marked == (count > 0) =>
                {
                    return;
                }
                Change::Pending(count) => status.pending = count,
                Change::Restore => {}
            }
            *status
        };
        let Some(tray) = handle.tray_by_id("vesivo") else {
            return;
        };
        if tray.set_tooltip(Some(status.tooltip())).is_err() {
            return;
        }
        let active = status.pending > 0;
        if active != status.marked || active && matches!(change, Change::Restore) {
            if tray.set_icon(Some(tray_icon(active))).is_ok() {
                state
                    .status
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .marked = active;
            }
            if let Some(window) = handle.get_webview_window("main") {
                let _ = window.set_overlay_icon(active.then(overlay));
            }
        }
    });
}

// A light rim keeps the red indicator visible against both taskbar themes.
fn dot(rgba: &mut [u8], size: u32, center: (f32, f32), radius: f32) {
    for (i, pixel) in rgba.chunks_exact_mut(4).enumerate() {
        let x = (i as u32 % size) as f32 + 0.5 - center.0;
        let y = (i as u32 / size) as f32 + 0.5 - center.1;
        let distance = x * x + y * y;
        if distance < radius * radius {
            pixel.copy_from_slice(if distance < (radius * 0.78).powi(2) {
                &[230, 52, 65, 255]
            } else {
                &[255; 4]
            });
        }
    }
}

pub(super) fn tray_icon(active: bool) -> Image<'static> {
    let icon = tauri::include_image!("icons/icon.png");
    if !active {
        return icon;
    }
    let mut rgba = icon.rgba().to_vec();
    let size = icon.width() as f32;
    let radius = size * 0.21;
    dot(&mut rgba, icon.width(), (size - radius, radius), radius);
    Image::new_owned(rgba, icon.width(), icon.height())
}

fn overlay() -> Image<'static> {
    let mut rgba = vec![0; 32 * 32 * 4];
    dot(&mut rgba, 32, (16., 16.), 15.);
    Image::new_owned(rgba, 32, 32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tooltip_keeps_status_and_bounds_pending_count() {
        let mut status = Status::default();
        assert_eq!(status.tooltip(), "Vesivo · 个人代理");
        status.paused = Some(true);
        status.pending = 99;
        assert_eq!(status.tooltip(), "Vesivo · 已全部停止 · 99 个会话待处理");
        status.paused = Some(false);
        status.pending = u32::MAX;
        assert_eq!(status.tooltip(), "Vesivo · 代理活动就绪 · 99+ 个会话待处理");
        status.pending = 0;
        assert_eq!(status.tooltip(), "Vesivo · 代理活动就绪");
    }

    #[test]
    fn tray_mark_is_local_and_taskbar_overlay_has_transparent_corners() {
        let base = tray_icon(false);
        let active = tray_icon(true);
        assert_ne!(base.rgba(), active.rgba());
        let bottom = base.rgba().len() / 2;
        assert_eq!(&base.rgba()[bottom..], &active.rgba()[bottom..]);
        assert_eq!(base.rgba(), tray_icon(false).rgba());
        let icon = overlay();
        assert_eq!(icon.rgba()[3], 0);
        assert_eq!(icon.rgba()[(16 * 32 + 16) * 4 + 3], 255);
    }
}
