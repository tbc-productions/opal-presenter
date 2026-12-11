//! macOS: cover a monitor with a plain borderless window at a raised level.
//!
//! winit's `Fullscreen::Borderless` uses a native fullscreen Space on macOS:
//! the window animates into its own Space (about a second of dropped frames),
//! hides the other windows on that display, and with "Displays have separate
//! Spaces" turned off it takes over every display (output rule 3).
//! Presentation software wants none of that, so outputs are ordinary
//! borderless windows sized to the screen and raised above the menu bar and
//! Dock.

// Turning winit's raw `NSView` pointer into a reference is the one unsafe
// step; everything after it is safe AppKit calls.
#![allow(unsafe_code)]

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSNormalWindowLevel, NSScreen, NSStatusWindowLevel, NSView, NSWindow,
    NSWindowAnimationBehavior, NSWindowCollectionBehavior,
};
use wgpu::rwh::{HasWindowHandle, RawWindowHandle};

use opal_ui::wgpu_bridge::winit::window::Window;

/// The `NSWindow` behind a winit window. Main thread only.
fn ns_window(window: &Window) -> Result<Retained<NSWindow>, String> {
    let handle = window.window_handle().map_err(|error| error.to_string())?;
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return Err("not an AppKit window".into());
    };
    // SAFETY: winit hands out a valid, retained `NSView` pointer for as long
    // as `window` is alive, and we only use it within this call, on the main
    // thread, where AppKit objects may be used. `window()` returns its own
    // retained reference, so nothing outlives the borrow.
    let view: &NSView = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
    view.window()
        .ok_or_else(|| "the view has no window".to_owned())
}

/// Raises `window` above the menu bar and Dock and makes it cover the screen
/// it is on exactly. Must be called on the main thread, after the window has
/// been placed on the monitor it should cover.
pub(crate) fn cover_screen(window: &Window) -> Result<(), String> {
    let ns_window = ns_window(window)?;
    let screen = ns_window.screen().ok_or("the window is not on a screen")?;
    // Above the menu bar (24) and the Dock (20), below pop-up menus and the
    // screen saver, so the operator's own menus still appear over an output
    // on the same display.
    ns_window.setLevel(NSStatusWindowLevel);
    // Stay put when the operator switches Spaces, and keep out of window
    // cycling (Cmd+`) so focus does not land on an output by accident.
    ns_window.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::Stationary
            | NSWindowCollectionBehavior::IgnoresCycle
            | NSWindowCollectionBehavior::FullScreenAuxiliary,
    );
    ns_window.setHasShadow(false);
    ns_window.setHidesOnDeactivate(false);
    // An output comes and goes at once: the system's zoom for a window
    // that appears would show the screen behind it around the edges.
    ns_window.setAnimationBehavior(NSWindowAnimationBehavior::None);
    // The screen's full frame, including the area under the menu bar.
    ns_window.setFrame_display(screen.frame(), true);
    Ok(())
}

/// Undoes [`cover_screen`]: `window` goes back to the normal level and
/// behaves like any other window, for an output on the main window's
/// screen. Main thread only.
pub(crate) fn uncover(window: &Window) -> Result<(), String> {
    let ns_window = ns_window(window)?;
    ns_window.setLevel(NSNormalWindowLevel);
    ns_window.setCollectionBehavior(NSWindowCollectionBehavior::Default);
    ns_window.setHasShadow(true);
    Ok(())
}

/// Raises `window` above the menu bar and Dock and makes it cover part of
/// the screen it is on: `area` is the left, top, width and height as
/// fractions of the screen. Main thread only.
pub(crate) fn cover_part(window: &Window, area: (f64, f64, f64, f64)) -> Result<(), String> {
    cover_screen(window)?;
    let ns_window = ns_window(window)?;
    let screen = ns_window.screen().ok_or("the window is not on a screen")?;
    let mut frame = screen.frame();
    let (x, y, width, height) = area;
    let (full_width, full_height) = (frame.size.width, frame.size.height);
    // AppKit counts up from the bottom of the screen.
    frame.origin.x += x * full_width;
    frame.origin.y += (1.0 - y - height) * full_height;
    frame.size.width = width * full_width;
    frame.size.height = height * full_height;
    ns_window.setFrame_display(frame, true);
    Ok(())
}

/// How solid `window` is, from 0 (unseen, though on the screen) to 1.
/// Main thread only.
pub(crate) fn set_alpha(window: &Window, alpha: f64) -> Result<(), String> {
    ns_window(window)?.setAlphaValue(alpha);
    Ok(())
}

/// Shows or hides `window` without making it the key window, so an output
/// coming back never takes the keyboard from the operator. Main thread only.
pub(crate) fn set_shown(window: &Window, shown: bool) -> Result<(), String> {
    let ns_window = ns_window(window)?;
    if shown {
        ns_window.orderFrontRegardless();
    } else {
        ns_window.orderOut(None);
    }
    Ok(())
}

/// Where `window` is on the desktop, in points from the top left of the
/// main screen, as the system's screen capture measures: left, top, width
/// and height. Main thread only.
pub(crate) fn desktop_rect(window: &Window) -> Result<(f64, f64, f64, f64), String> {
    let mtm = MainThreadMarker::new().ok_or("not on the main thread")?;
    let frame = ns_window(window)?.frame();
    // AppKit measures up from the bottom of the first screen.
    let first = NSScreen::screens(mtm)
        .firstObject()
        .ok_or("there are no screens")?
        .frame();
    let top = first.size.height - (frame.origin.y + frame.size.height);
    Ok((frame.origin.x, top, frame.size.width, frame.size.height))
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
}

/// Whether macOS lets Opal record the screen (Privacy & Security, then
/// Screen & System Audio Recording). When it doesn't, macOS is asked to
/// offer it: the first time, it shows the operator where to allow it.
pub(crate) fn may_record_screen() -> bool {
    // SAFETY: both take nothing and return a flag; they may be called from
    // any thread.
    let allowed = unsafe { CGPreflightScreenCaptureAccess() };
    if !allowed {
        // SAFETY: as above.
        let _ = unsafe { CGRequestScreenCaptureAccess() };
    }
    allowed
}

/// A PNG of the `rect` of the desktop (see [`desktop_rect`]) as it looks
/// now, without the pointer, taken by the system's `screencapture`.
pub(crate) fn capture(rect: (f64, f64, f64, f64)) -> Result<Vec<u8>, String> {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let file = std::env::temp_dir().join(format!(
        "opal-still-{}-{}.png",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let (x, y, width, height) = rect;
    let status = std::process::Command::new("/usr/sbin/screencapture")
        .args(["-x", "-t", "png", "-R"])
        .arg(format!("{x:.0},{y:.0},{width:.0},{height:.0}"))
        .arg(&file)
        .status()
        .map_err(|error| error.to_string());
    let png = std::fs::read(&file).map_err(|error| error.to_string());
    let _ = std::fs::remove_file(&file);
    if !status?.success() {
        return Err("screencapture failed".into());
    }
    png
}

/// The name the system shows for the screen whose left edge is at `x` and
/// whose size is `size`, all in points (such as "Built-in Retina Display"
/// or "DELL U2720Q"), as System Settings names it. `None` off the main
/// thread or when no screen matches.
pub(crate) fn screen_name(x: f64, size: (f64, f64)) -> Option<String> {
    let mtm = MainThreadMarker::new()?;
    let near = |a: f64, b: f64| (a - b).abs() < 1.5;
    NSScreen::screens(mtm).iter().find_map(|screen| {
        let frame = screen.frame();
        (near(frame.origin.x, x)
            && near(frame.size.width, size.0)
            && near(frame.size.height, size.1))
        .then(|| screen.localizedName().to_string())
    })
}
