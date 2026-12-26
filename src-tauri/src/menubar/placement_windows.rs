//! Explorer supplies the notification icon's physical rectangle. Keep all
//! coordinates in that display's pixels, including negative virtual origins.
use super::{HEIGHT, WIDTH};
use tauri::{PhysicalPosition, PhysicalRect, PhysicalSize};

type Bounds = PhysicalRect<i32, u32>;

pub(super) fn place(icon: Bounds, screen: Bounds, work: Bounds, scale: f64) -> Bounds {
    let pixels = |n: f64| (n * scale).round() as i32;
    let gap = pixels(8.);
    let right = |r: Bounds| r.position.x + r.size.width as i32;
    let bottom = |r: Bounds| r.position.y + r.size.height as i32;
    let inset = |length: u32| gap.min((length.saturating_sub(1) / 2) as i32);
    let (gx, gy) = (inset(work.size.width), inset(work.size.height));
    let (left, top) = (work.position.x + gx, work.position.y + gy);
    let (end, base) = (right(work) - gx, bottom(work) - gy);
    let width = pixels(WIDTH).min(end - left).max(1);
    let height = pixels(HEIGHT).min(base - top).max(1);

    let anchor = icon.position.x + (icon.size.width as i32 - width) / 2;
    let (x, y) = if work.position.y > screen.position.y {
        (anchor, bottom(icon) + gy)
    } else if work.position.x > screen.position.x {
        (right(icon) + gx, bottom(icon) - height)
    } else if right(work) < right(screen) {
        (icon.position.x - width - gx, bottom(icon) - height)
    } else {
        // A bottom or auto-hidden taskbar may have opened the overflow above
        // the work-area edge. Keep the clicked icon clear in either case.
        (anchor, icon.position.y - height - gy)
    };
    Bounds {
        position: PhysicalPosition::new(
            x.clamp(left, (end - width).max(left)),
            y.clamp(top, (base - height).max(top)),
        ),
        size: PhysicalSize::new(width as u32, height as u32),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: i32, y: i32, w: u32, h: u32) -> Bounds {
        Bounds {
            position: (x, y).into(),
            size: (w, h).into(),
        }
    }

    #[test]
    fn panel_avoids_the_taskbar_and_the_overflow_icon() {
        let screen = rect(0, 0, 1920, 1080);
        for (work, icon, expected) in [
            (
                rect(0, 0, 1920, 1032),
                rect(1880, 1040, 24, 24),
                (1546, 586),
            ),
            (rect(0, 0, 1920, 1032), rect(1880, 924, 24, 24), (1546, 478)),
            (screen, rect(1800, 1056, 24, 24), (1546, 610)),
            (rect(0, 48, 1920, 1032), rect(1880, 8, 24, 24), (1546, 56)),
            (rect(48, 0, 1872, 1080), rect(8, 924, 24, 24), (56, 510)),
            (rect(0, 0, 1872, 1080), rect(1880, 924, 24, 24), (1498, 510)),
        ] {
            let placed = place(icon, screen, work, 1.);
            assert_eq!(placed.position, PhysicalPosition::from(expected));
            assert_eq!(placed.size, PhysicalSize::new(366, 438));
        }
    }

    #[test]
    fn target_dpi_controls_position_size_and_small_display_clamping() {
        let screen = rect(-2560, -200, 2560, 1440);
        let placed = place(
            rect(-88, 1192, 36, 36),
            screen,
            rect(-2560, -200, 2560, 1380),
            1.5,
        );
        assert_eq!(placed.position, PhysicalPosition::new(-561, 511));
        assert_eq!(placed.size, PhysicalSize::new(549, 657));
        let small = rect(-640, -800, 640, 800);
        let placed = place(rect(-640, -32, 32, 32), small, small, 2.);
        assert_eq!(placed.position, PhysicalPosition::new(-624, -784));
        assert_eq!(placed.size, PhysicalSize::new(608, 768));
    }
}
