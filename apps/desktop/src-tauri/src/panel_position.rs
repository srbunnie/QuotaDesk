//! Where the main panel opens. Monitors can be unplugged, rearranged or rescaled while the
//! panel is hidden, so the saved position is checked every time the panel is shown.
use tauri::{LogicalSize, PhysicalPosition, PhysicalRect, PhysicalSize};

/// Windows parks minimized windows at (-32000, -32000); it is never a place chosen by the user.
const MINIMIZED: i32 = -32_000;
/// The header, which is what the user drags: enough of it must be visible to move the panel.
const HANDLE_HEIGHT: f64 = 32.0;
const HANDLE_WIDTH: f64 = 120.0;
const MARGIN: f64 = 18.0;
#[cfg(not(target_os = "macos"))]
const BOTTOM_MARGIN: f64 = 8.0;

pub struct Screen {
    pub full: PhysicalRect<i32, u32>,
    pub work: PhysicalRect<i32, u32>,
    pub scale: f64,
}

impl From<&tauri::Monitor> for Screen {
    fn from(monitor: &tauri::Monitor) -> Self {
        Self {
            full: PhysicalRect {
                position: *monitor.position(),
                size: *monitor.size(),
            },
            work: *monitor.work_area(),
            scale: monitor.scale_factor(),
        }
    }
}

pub fn is_minimized(x: i32, y: i32) -> bool {
    x <= MINIMIZED && y <= MINIMIZED
}

/// Width and height shared by a monitor and a window, zero when they do not touch.
fn overlap(
    area: &PhysicalRect<i32, u32>,
    position: PhysicalPosition<i32>,
    size: PhysicalSize<u32>,
) -> (i64, i64) {
    let shared = |start: i32, length: u32, other: i32, other_length: u32| {
        let end =
            (i64::from(start) + i64::from(length)).min(i64::from(other) + i64::from(other_length));
        (end - i64::from(start.max(other))).max(0)
    };
    (
        shared(area.position.x, area.size.width, position.x, size.width),
        shared(area.position.y, area.size.height, position.y, size.height),
    )
}

/// Whether the user can still see and drag the panel from its current place.
pub fn is_reachable(
    screens: &[Screen],
    position: PhysicalPosition<i32>,
    size: PhysicalSize<u32>,
) -> bool {
    screens.iter().any(|screen| {
        let handle_height = (HANDLE_HEIGHT * screen.scale).round() as u32;
        let handle = PhysicalSize::new(size.width, handle_height.min(size.height));
        // The taskbar stays above other windows: a header under it cannot be dragged.
        let (width, height) = overlap(&screen.work, position, handle);
        width >= ((HANDLE_WIDTH * screen.scale).round() as i64).min(i64::from(size.width))
            && height * 2 >= i64::from(handle.height)
    })
}

/// The saved place, pulled entirely into the free area of the monitor it is mostly on. A
/// place inside the monitor whose header is free is kept, even over the taskbar. `None` when
/// that monitor no longer exists.
pub fn restore(
    screens: &[Screen],
    saved: PhysicalPosition<i32>,
    size: LogicalSize<f64>,
) -> Option<PhysicalPosition<i32>> {
    let (screen, size, _) = screens
        .iter()
        .map(|screen| {
            let physical = size.to_physical::<u32>(screen.scale);
            let (width, height) = overlap(&screen.full, saved, physical);
            (screen, physical, width * height)
        })
        .filter(|(_, _, shared)| *shared > 0)
        .max_by_key(|(_, _, shared)| *shared)?;
    let pull = |start: i32, length: u32, value: i32, own: u32| {
        let last = start.saturating_add(length.saturating_sub(own) as i32);
        value.clamp(start, last)
    };
    let area = &screen.work;
    if overlap(&screen.full, saved, size) == (i64::from(size.width), i64::from(size.height))
        && is_reachable(std::slice::from_ref(screen), saved, size)
    {
        return Some(saved);
    }
    Some(PhysicalPosition::new(
        pull(area.position.x, area.size.width, saved.x, size.width),
        pull(area.position.y, area.size.height, saved.y, size.height),
    ))
}

/// Next to the notification area: the corner left free by the taskbar, whichever edge it is on.
pub fn default_place(screen: &Screen, size: LogicalSize<f64>) -> PhysicalPosition<i32> {
    let size = size.to_physical::<u32>(screen.scale);
    let area = &screen.work;
    let margin = (MARGIN * screen.scale).round() as i32;
    let free_width = area.size.width as i32 - size.width as i32;
    let x = area.position.x + (free_width - margin).max(0);
    #[cfg(target_os = "macos")]
    let y = area.position.y + margin;
    #[cfg(not(target_os = "macos"))]
    let y = {
        let bottom = (BOTTOM_MARGIN * screen.scale).round() as i32;
        area.position.y + (area.size.height as i32 - size.height as i32 - bottom).max(0)
    };
    PhysicalPosition::new(x, y)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PANEL: LogicalSize<f64> = LogicalSize::new(600.0, 494.0);

    fn rect(x: i32, y: i32, width: u32, height: u32) -> PhysicalRect<i32, u32> {
        PhysicalRect {
            position: PhysicalPosition::new(x, y),
            size: PhysicalSize::new(width, height),
        }
    }

    /// A 1920x1080 monitor with a 48 px taskbar at the bottom.
    fn screen(x: i32) -> Screen {
        Screen {
            full: rect(x, 0, 1920, 1080),
            work: rect(x, 0, 1920, 1032),
            scale: 1.0,
        }
    }

    #[test]
    fn a_saved_place_inside_a_monitor_is_kept() {
        let screens = [screen(0), screen(1920)];
        let saved = PhysicalPosition::new(2500, 300);
        assert_eq!(restore(&screens, saved, PANEL), Some(saved));
    }

    #[test]
    fn a_place_partly_outside_is_pulled_in_instead_of_forgotten() {
        let screens = [screen(0)];
        let restored = restore(&screens, PhysicalPosition::new(1500, -40), PANEL);
        assert_eq!(restored, Some(PhysicalPosition::new(1320, 0)));
    }

    #[test]
    fn a_place_on_an_unplugged_monitor_is_not_restored() {
        let saved = PhysicalPosition::new(2500, 300);
        assert_eq!(restore(&[screen(0)], saved, PANEL), None);
    }

    #[test]
    fn a_header_under_a_taskbar_at_the_top_is_brought_below_it() {
        let mut screen = screen(0);
        screen.work = rect(0, 48, 1920, 1032);
        let hidden = PhysicalPosition::new(300, 0);
        let size = PhysicalSize::new(600, 494);
        assert!(!is_reachable(std::slice::from_ref(&screen), hidden, size));
        let restored = restore(&[screen], hidden, PANEL);
        assert_eq!(restored, Some(PhysicalPosition::new(300, 48)));
    }

    #[test]
    fn a_place_chosen_over_a_taskbar_at_the_bottom_is_kept() {
        let saved = PhysicalPosition::new(300, 580);
        assert_eq!(restore(&[screen(0)], saved, PANEL), Some(saved));
    }

    #[test]
    fn a_monitor_smaller_than_the_panel_keeps_its_top_left_corner() {
        let mut small = screen(0);
        small.full = rect(0, 0, 500, 400);
        small.work = small.full;
        let restored = restore(&[small], PhysicalPosition::new(100, 100), PANEL);
        assert_eq!(restored, Some(PhysicalPosition::new(0, 0)));
    }

    #[test]
    fn the_panel_is_reachable_only_while_its_header_can_be_dragged() {
        let size = PhysicalSize::new(600, 494);
        let reachable = |x, y| is_reachable(&[screen(0)], PhysicalPosition::new(x, y), size);
        assert!(reachable(100, 100));
        assert!(reachable(1700, 900));
        assert!(!reachable(1850, 100));
        assert!(!reachable(100, -200));
        assert!(!reachable(100, 1075));
        assert!(!reachable(2500, 300));
        assert!(!reachable(MINIMIZED, MINIMIZED));
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn the_default_place_respects_a_taskbar_on_any_edge() {
        let mut screen = screen(0);
        let place = |screen: &Screen| default_place(screen, PANEL);
        assert_eq!(place(&screen), PhysicalPosition::new(1302, 530));
        screen.work = rect(0, 48, 1920, 1032);
        assert_eq!(place(&screen), PhysicalPosition::new(1302, 578));
        screen.work = rect(0, 0, 1860, 1080);
        assert_eq!(place(&screen), PhysicalPosition::new(1242, 578));
        screen.work = rect(0, 0, 1920, 1080);
        screen.scale = 1.5;
        assert_eq!(place(&screen), PhysicalPosition::new(993, 327));
    }

    #[test]
    fn the_minimized_marker_is_recognized() {
        assert!(is_minimized(-32_000, -32_000));
        assert!(!is_minimized(-1920, 0));
    }
}
