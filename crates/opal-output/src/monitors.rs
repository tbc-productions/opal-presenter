//! Monitors: listing them, recognising one again after the arrangement
//! changes, deciding whether an output covers one, and putting an output
//! window on one.

use opal_ui::wgpu_bridge::winit::{
    dpi::{LogicalPosition, LogicalSize},
    event_loop::ActiveEventLoop,
    monitor::MonitorHandle,
    window::Window,
};

use crate::types::MonitorInfo;

/// Describes `monitor` for the public API.
pub(crate) fn info(index: usize, monitor: &MonitorHandle, is_primary: bool) -> MonitorInfo {
    let position = monitor.position();
    let size = monitor.size();
    MonitorInfo {
        index,
        name: friendly_name(monitor),
        position: (position.x, position.y),
        size: (size.width, size.height),
        scale_factor: monitor.scale_factor(),
        refresh_hz: monitor
            .refresh_rate_millihertz()
            .map(|mhz| f64::from(mhz) / 1000.0),
        is_primary,
    }
}

/// The monitor's name as its owner knows it ("DELL U2720Q"), not the
/// system's handle for it ("Monitor #41039", `\\.\DISPLAY1`). `None` when
/// the system has no better name, so it is shown by its number alone.
fn friendly_name(monitor: &MonitorHandle) -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        let scale = monitor.scale_factor();
        let position = monitor.position().to_logical::<f64>(scale);
        let size = monitor.size().to_logical::<f64>(scale);
        if let Some(name) = crate::macos::screen_name(position.x, (size.width, size.height)) {
            return Some(name);
        }
    }
    monitor.name().filter(|name| !is_handle(name))
}

/// Whether `name` is a handle the system made up rather than the monitor's
/// own name: winit's "Monitor #1234" on macOS, a device path on Windows.
fn is_handle(name: &str) -> bool {
    name.starts_with("Monitor #") || name.starts_with(r"\\.\") || name.trim().is_empty()
}

/// Every monitor, in the system's order, with handles and descriptions.
pub(crate) fn list(event_loop: &ActiveEventLoop) -> Vec<(MonitorHandle, MonitorInfo)> {
    let primary = event_loop.primary_monitor();
    event_loop
        .available_monitors()
        .enumerate()
        .map(|(index, monitor)| {
            let description = info(index, &monitor, primary.as_ref() == Some(&monitor));
            (monitor, description)
        })
        .collect()
}

/// Finds the monitor an output was placed on among the monitors connected
/// now, or `None` if it has gone.
///
/// Indexes and positions change when monitors are plugged in or rearranged,
/// so the monitor is recognised by its name and size first, using the
/// position only to tell identical monitors apart. A monitor with no name is
/// recognised by position and size.
pub(crate) fn find(target: &MonitorInfo, monitors: &[MonitorInfo]) -> Option<usize> {
    let Some(name) = &target.name else {
        return monitors.iter().position(|m| {
            m.name.is_none() && m.position == target.position && m.size == target.size
        });
    };
    let named: Vec<usize> = monitors
        .iter()
        .enumerate()
        .filter(|(_, m)| m.name.as_ref() == Some(name))
        .map(|(i, _)| i)
        .collect();
    let same_size: Vec<usize> = named
        .iter()
        .copied()
        .filter(|&i| monitors[i].size == target.size)
        .collect();
    same_size
        .iter()
        .copied()
        .find(|&i| monitors[i].position == target.position)
        .or_else(|| same_size.first().copied())
        // The same monitor at a new resolution, if it is the only one with
        // that name.
        .or_else(|| (named.len() == 1).then(|| named[0]))
}

/// How an output chosen for a screen is shown there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fit {
    /// Full screen: borderless, above the menu bar and Dock.
    Cover,
    /// An ordinary window the operator can move, at the normal level.
    Window,
}

/// How an output chosen for screen `output` is shown, when the operator's
/// main window is on screen `main_window` and `screens` are connected.
///
/// The live output never covers the main window: on the main window's
/// screen (and so whenever there is only one screen) it opens as an
/// ordinary window. It goes full screen only on a screen the main window
/// isn't on.
pub(crate) fn fit(output: usize, main_window: Option<usize>, screens: usize) -> Fit {
    if screens <= 1 || main_window == Some(output) {
        Fit::Window
    } else {
        Fit::Cover
    }
}

/// The screen the main window is on, by its place in `monitors`: the one
/// last reported, else the main display, where the system opens windows
/// that have nowhere else to go.
pub(crate) fn main_window_screen(
    reported: Option<&MonitorHandle>,
    monitors: &[(MonitorHandle, MonitorInfo)],
) -> Option<usize> {
    reported
        .and_then(|handle| monitors.iter().position(|(m, _)| m == handle))
        .or_else(|| monitors.iter().position(|(_, info)| info.is_primary))
}

/// Where an output in an ordinary window goes on `monitor`, in logical
/// pixels: a third of the screen's width, in the screen's shape, near its
/// top right corner.
pub(crate) fn window_frame(monitor: &MonitorHandle) -> (LogicalPosition<f64>, LogicalSize<f64>) {
    let scale = monitor.scale_factor();
    let position = monitor.position().to_logical::<f64>(scale);
    let size = monitor.size().to_logical::<f64>(scale);
    let width = (size.width / 3.0).max(320.0);
    let height = width * size.height / size.width.max(1.0);
    let margin = size.width / 40.0;
    (
        LogicalPosition::new(
            position.x + size.width - width - margin,
            position.y + size.height / 10.0,
        ),
        LogicalSize::new(width, height),
    )
}

/// Turns `window` into an ordinary window on `monitor`: movable and
/// sizeable (without a frame: see [`frameless`](crate::frameless)), at the
/// normal level and no longer full screen, with the pointer shown.
#[cfg_attr(
    not(target_os = "macos"),
    allow(clippy::unnecessary_wraps, reason = "only the macOS version can fail")
)]
pub(crate) fn window_on(window: &Window, monitor: &MonitorHandle) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    crate::macos::uncover(window)?;
    #[cfg(not(target_os = "macos"))]
    window.set_fullscreen(None);
    window.set_decorations(false);
    window.set_resizable(true);
    window.set_cursor_visible(true);
    let (position, size) = window_frame(monitor);
    window.set_outer_position(position);
    let _ = window.request_inner_size(size);
    Ok(())
}

/// Moves `window` onto `monitor` and makes it cover it.
#[cfg_attr(
    not(target_os = "macos"),
    allow(clippy::unnecessary_wraps, reason = "only the macOS version can fail")
)]
pub(crate) fn place_on(window: &Window, monitor: &MonitorHandle) -> Result<(), String> {
    // The audience never sees the pointer.
    window.set_cursor_visible(false);
    // It may have been an ordinary window on the main window's screen.
    window.set_decorations(false);
    window.set_resizable(false);
    #[cfg(target_os = "macos")]
    {
        // Positions are in the monitor's physical pixels; AppKit wants points.
        let position = monitor.position().to_logical::<f64>(monitor.scale_factor());
        window.set_outer_position(LogicalPosition::new(position.x, position.y));
        crate::macos::cover_screen(window)
    }
    #[cfg(not(target_os = "macos"))]
    {
        window.set_fullscreen(Some(
            opal_ui::wgpu_bridge::winit::window::Fullscreen::Borderless(Some(monitor.clone())),
        ));
        Ok(())
    }
}

/// Shows or hides an output window without taking the keyboard focus.
#[cfg_attr(
    not(target_os = "macos"),
    allow(clippy::unnecessary_wraps, reason = "only the macOS version can fail")
)]
pub(crate) fn set_shown(window: &Window, shown: bool) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        crate::macos::set_shown(window, shown)
    }
    #[cfg(not(target_os = "macos"))]
    {
        window.set_visible(shown);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{Fit, find, fit};

    #[test]
    fn an_output_on_the_main_windows_screen_is_a_window() {
        assert_eq!(fit(0, Some(0), 2), Fit::Window);
        assert_eq!(fit(1, Some(1), 3), Fit::Window);
    }

    #[test]
    fn an_output_on_another_screen_covers_it() {
        assert_eq!(fit(1, Some(0), 2), Fit::Cover);
        assert_eq!(fit(0, Some(1), 2), Fit::Cover);
        assert_eq!(fit(2, Some(0), 3), Fit::Cover);
    }

    #[test]
    fn with_one_screen_the_output_is_a_window() {
        assert_eq!(fit(0, Some(0), 1), Fit::Window);
        // Even before the main window's screen is known.
        assert_eq!(fit(0, None, 1), Fit::Window);
    }

    #[test]
    fn other_screens_are_covered_while_the_main_windows_screen_is_unknown() {
        assert_eq!(fit(1, None, 2), Fit::Cover);
    }

    #[test]
    fn handles_are_not_names() {
        assert!(super::is_handle("Monitor #41039"));
        assert!(super::is_handle(r"\\.\DISPLAY1"));
        assert!(!super::is_handle("DELL U2720Q"));
    }

    use crate::types::MonitorInfo;

    fn monitor(name: Option<&str>, position: (i32, i32), size: (u32, u32)) -> MonitorInfo {
        MonitorInfo {
            index: 0,
            name: name.map(str::to_owned),
            position,
            size,
            scale_factor: 1.0,
            refresh_hz: Some(60.0),
            is_primary: false,
        }
    }

    #[test]
    fn a_monitor_is_found_after_the_arrangement_changes() {
        let target = monitor(Some("Projector"), (1512, 0), (1920, 1080));
        let now = [
            monitor(Some("Built-in"), (0, 0), (3024, 1964)),
            monitor(Some("Projector"), (-1920, 0), (1920, 1080)),
        ];
        assert_eq!(find(&target, &now), Some(1));
    }

    #[test]
    fn an_unplugged_monitor_is_not_found() {
        let target = monitor(Some("Projector"), (1512, 0), (1920, 1080));
        let now = [monitor(Some("Built-in"), (0, 0), (3024, 1964))];
        assert_eq!(find(&target, &now), None);
    }

    #[test]
    fn identical_monitors_are_told_apart_by_position() {
        let target = monitor(Some("TV"), (3840, 0), (1920, 1080));
        let now = [
            monitor(Some("TV"), (1920, 0), (1920, 1080)),
            monitor(Some("TV"), (3840, 0), (1920, 1080)),
        ];
        assert_eq!(find(&target, &now), Some(1));
    }

    #[test]
    fn a_new_resolution_is_the_same_monitor_only_if_unambiguous() {
        let target = monitor(Some("TV"), (1920, 0), (1920, 1080));
        let one = [monitor(Some("TV"), (1920, 0), (1280, 720))];
        assert_eq!(find(&target, &one), Some(0));
        let two = [
            monitor(Some("TV"), (1920, 0), (1280, 720)),
            monitor(Some("TV"), (3200, 0), (1280, 720)),
        ];
        assert_eq!(find(&target, &two), None);
    }

    #[test]
    fn unnamed_monitors_match_by_position_and_size() {
        let target = monitor(None, (1920, 0), (1920, 1080));
        assert_eq!(
            find(&target, &[monitor(None, (1920, 0), (1920, 1080))]),
            Some(0)
        );
        assert_eq!(find(&target, &[monitor(None, (0, 0), (1920, 1080))]), None);
    }
}
