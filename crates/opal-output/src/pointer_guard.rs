//! Keeps the mouse pointer off the screens that show live output (View ›
//! Keep pointer off output screens, `output.set_keep_pointer_off`), so a
//! stray movement never puts it in front of the audience. Holding Cmd
//! (macOS) or Ctrl (elsewhere) lets it through.
//!
//! A thread looks at the pointer about 120 times a second while it is on
//! and some output covers a screen. How it is kept off depends on the
//! system:
//!
//! - **macOS**: the pointer is put back where it was, just outside, with
//!   `CGWarpMouseCursorPosition`. It can show on the other screen for a
//!   frame before it comes back.
//! - **Windows**: `ClipCursor` holds it inside the screens that show no
//!   output, when they make one rectangle that touches no output screen;
//!   otherwise it is put back as on macOS (`SetCursorPos`).
//! - **Linux (X11)**: put back with `XWarpPointer`, through x11rb.
//! - **Wayland** lets no app move or hold the pointer, so there it does
//!   nothing and the menu item is hidden ([`supported`]).
//!
//! Note: every call into the system for this, and all of its `unsafe`
//! code, lives in `platform` below, one block per system. Rectangles are
//! in the system's own pointer space: points from the top-left of the main
//! display on macOS, physical pixels on Windows and X11.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// A screen's rectangle in the pointer's space: left, top, width, height.
pub type Rect = (f64, f64, f64, f64);

/// How often the pointer is looked at.
const TICK: Duration = Duration::from_millis(8);

/// Whether this system lets Opal keep the pointer off a screen.
#[must_use]
pub fn supported() -> bool {
    platform::supported()
}

/// The screens to keep the pointer off, and those it may use, as the
/// output system last knew them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Screens {
    /// The screens live output covers.
    pub forbidden: Vec<Rect>,
    /// Every other screen.
    pub allowed: Vec<Rect>,
}

/// Turns the guard on and off. The thread stops when this is dropped.
pub struct PointerGuard {
    on: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
}

/// How many ticks pass between looks at where the output screens are.
const SCREENS_EVERY: u32 = 30;

impl PointerGuard {
    /// Starts the guard, off. `screens` says where the output screens are
    /// now; it is asked a few times a second while the guard is on.
    /// `None` where the system can't do it.
    #[must_use]
    pub fn start(screens: impl Fn() -> Screens + Send + 'static) -> Option<Self> {
        if !supported() {
            return None;
        }
        let on = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let guard = Self {
            on: on.clone(),
            stop: stop.clone(),
        };
        std::thread::Builder::new()
            .name("opal-pointer-guard".into())
            .spawn(move || run(&on, &screens, &stop))
            .ok()?;
        Some(guard)
    }

    /// Keeps the pointer off the output screens, or stops.
    pub fn set_on(&self, on: bool) {
        self.on.store(on, Ordering::Relaxed);
    }
}

impl Drop for PointerGuard {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn run(on: &AtomicBool, where_screens: &dyn Fn() -> Screens, stop: &AtomicBool) {
    let mut system = None;
    let mut outside: Option<(f64, f64)> = None;
    let mut holding = false;
    let mut screens = Screens::default();
    let mut ticks = 0u32;
    while !stop.load(Ordering::Relaxed) {
        if !on.load(Ordering::Relaxed) {
            // Off: look now and then, and let the pointer go.
            if holding && let Some(system) = system.as_mut() {
                platform::Pointer::release(system);
                holding = false;
            }
            std::thread::sleep(Duration::from_millis(250));
            ticks = 0;
            continue;
        }
        std::thread::sleep(TICK);
        if ticks.is_multiple_of(SCREENS_EVERY) {
            screens = where_screens();
        }
        ticks = ticks.wrapping_add(1);
        if system.is_none() {
            system = platform::Pointer::new();
        }
        if screens.forbidden.is_empty() {
            // No output covers a screen: look again in a while.
            std::thread::sleep(Duration::from_millis(250));
            ticks = 0;
        }
        let active = !screens.forbidden.is_empty();
        let Some(system) = system.as_mut() else {
            continue;
        };
        if !active || system.let_through() {
            if holding {
                system.release();
                holding = false;
            }
            outside = None;
            continue;
        }
        if let Some(area) = one_rectangle(&screens) {
            system.hold(area);
            holding = true;
            continue;
        }
        let Some(at) = system.position() else {
            continue;
        };
        match step(at, outside, &screens.forbidden) {
            Step::Stay => outside = Some(at),
            Step::Back(to) => system.warp(to),
            Step::Leave => {}
        }
    }
    if let Some(system) = system.as_mut() {
        system.release();
    }
}

/// What to do with the pointer at `at`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Step {
    /// It is off the output screens: remember where.
    Stay,
    /// It has moved onto one: put it back here.
    Back((f64, f64)),
    /// It is on one, and has been since the guard started (or the key let
    /// it through): leave it, so the operator can bring it back.
    Leave,
}

pub(crate) fn step(at: (f64, f64), outside: Option<(f64, f64)>, forbidden: &[Rect]) -> Step {
    let inside = |(x, y): (f64, f64)| {
        forbidden.iter().any(|&(left, top, width, height)| {
            x >= left && x < left + width && y >= top && y < top + height
        })
    };
    if !inside(at) {
        return Step::Stay;
    }
    match outside {
        Some(back) => Step::Back(back),
        None => Step::Leave,
    }
}

/// The one rectangle the screens without output make, when they make one
/// and it touches no output screen: Windows can hold the pointer in it.
pub(crate) fn one_rectangle(screens: &Screens) -> Option<Rect> {
    if !platform::HOLDS {
        return None;
    }
    let first = *screens.allowed.first()?;
    let (mut left, mut top, mut right, mut bottom) =
        (first.0, first.1, first.0 + first.2, first.1 + first.3);
    let mut area = 0.0;
    for &(x, y, w, h) in &screens.allowed {
        left = left.min(x);
        top = top.min(y);
        right = right.max(x + w);
        bottom = bottom.max(y + h);
        area += w * h;
    }
    // The screens must fill the box between them (no gaps the pointer
    // could reach), and no output screen may be in it.
    let boxed = (right - left) * (bottom - top);
    let overlaps = |&(x, y, w, h): &Rect| x < right && x + w > left && y < bottom && y + h > top;
    ((boxed - area).abs() < 1.0 && !screens.forbidden.iter().any(overlaps)).then_some((
        left,
        top,
        right - left,
        bottom - top,
    ))
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod platform {
    //! CoreGraphics: where the pointer is, which keys are held, and moving
    //! it. Each call is thread safe.
    use std::ffi::c_void;

    pub const HOLDS: bool = false;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGPoint {
        x: f64,
        y: f64,
    }

    /// `kCGEventSourceStateCombinedSessionState`.
    const COMBINED_SESSION: i32 = 0;
    /// `kCGEventFlagMaskCommand`.
    const COMMAND: u64 = 0x0010_0000;

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventCreate(source: *const c_void) -> *mut c_void;
        fn CGEventGetLocation(event: *const c_void) -> CGPoint;
        fn CGEventSourceFlagsState(state: i32) -> u64;
        fn CGWarpMouseCursorPosition(point: CGPoint) -> i32;
        fn CGAssociateMouseAndMouseCursorPosition(connected: u32) -> i32;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRelease(object: *const c_void);
    }

    pub fn supported() -> bool {
        true
    }

    pub struct Pointer;

    #[allow(
        clippy::unused_self,
        clippy::unnecessary_wraps,
        reason = "the same shape as the other platforms', which keep state"
    )]
    impl Pointer {
        pub fn new() -> Option<Self> {
            Some(Self)
        }

        pub fn position(&mut self) -> Option<(f64, f64)> {
            // SAFETY: a null source asks for an event describing the
            // current state; it is released straight after reading it.
            unsafe {
                let event = CGEventCreate(std::ptr::null());
                if event.is_null() {
                    return None;
                }
                let at = CGEventGetLocation(event);
                CFRelease(event);
                Some((at.x, at.y))
            }
        }

        pub fn let_through(&mut self) -> bool {
            // SAFETY: reads the keyboard's modifier state; no pointers.
            unsafe { CGEventSourceFlagsState(COMBINED_SESSION) & COMMAND != 0 }
        }

        pub fn warp(&mut self, (x, y): (f64, f64)) {
            // SAFETY: plain values. Warping stops the pointer following the
            // mouse for a moment; reconnecting them makes it follow at once.
            unsafe {
                CGWarpMouseCursorPosition(CGPoint { x, y });
                CGAssociateMouseAndMouseCursorPosition(1);
            }
        }

        #[allow(clippy::unused_self, reason = "X11 can't hold the pointer in")]
        pub fn hold(&mut self, _area: super::Rect) {}

        #[allow(clippy::unused_self, reason = "X11 can't hold the pointer in")]
        pub fn release(&mut self) {}
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod platform {
    //! Win32: `GetCursorPos`, `SetCursorPos`, `ClipCursor` and the Ctrl key.
    use windows::Win32::Foundation::{POINT, RECT};
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL};
    use windows::Win32::UI::WindowsAndMessaging::{ClipCursor, GetCursorPos, SetCursorPos};

    pub const HOLDS: bool = true;

    pub fn supported() -> bool {
        true
    }

    pub struct Pointer;

    #[allow(
        clippy::unused_self,
        clippy::unnecessary_wraps,
        reason = "the same shape as the other platforms', which keep state"
    )]
    impl Pointer {
        pub fn new() -> Option<Self> {
            Some(Self)
        }

        pub fn position(&mut self) -> Option<(f64, f64)> {
            let mut at = POINT::default();
            // SAFETY: `at` is a valid place for the answer.
            unsafe { GetCursorPos(&raw mut at) }.ok()?;
            Some((f64::from(at.x), f64::from(at.y)))
        }

        pub fn let_through(&mut self) -> bool {
            // SAFETY: reads a key's state; no pointers.
            let state = unsafe { GetAsyncKeyState(i32::from(VK_CONTROL.0)) };
            state < 0
        }

        #[allow(clippy::cast_possible_truncation, reason = "screen positions")]
        pub fn warp(&mut self, (x, y): (f64, f64)) {
            // SAFETY: plain values.
            let _ = unsafe { SetCursorPos(x as i32, y as i32) };
        }

        #[allow(clippy::cast_possible_truncation, reason = "screen positions")]
        pub fn hold(&mut self, (left, top, width, height): super::Rect) {
            let area = RECT {
                left: left as i32,
                top: top as i32,
                right: (left + width) as i32,
                bottom: (top + height) as i32,
            };
            // SAFETY: `area` lives through the call. Windows drops the clip
            // when another window takes it over, so it is set again each
            // time round.
            let _ = unsafe { ClipCursor(Some(&raw const area)) };
        }

        pub fn release(&mut self) {
            // SAFETY: no area frees the pointer.
            let _ = unsafe { ClipCursor(None) };
        }
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod platform {
    //! X11 through x11rb (safe Rust). Wayland gives apps no way to move
    //! the pointer.
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{ConnectionExt, KeyButMask, Window};
    use x11rb::rust_connection::RustConnection;

    pub const HOLDS: bool = false;

    /// Opal's windows are on Wayland when there is a Wayland display, as
    /// Slint's winit backend chooses.
    pub fn supported() -> bool {
        std::env::var_os("WAYLAND_DISPLAY").is_none() && std::env::var_os("DISPLAY").is_some()
    }

    pub struct Pointer {
        connection: RustConnection,
        root: Window,
    }

    impl Pointer {
        pub fn new() -> Option<Self> {
            let (connection, screen) = x11rb::connect(None).ok()?;
            let root = connection.setup().roots.get(screen)?.root;
            Some(Self { connection, root })
        }

        fn query(&self) -> Option<(f64, f64, KeyButMask)> {
            let reply = self
                .connection
                .query_pointer(self.root)
                .ok()?
                .reply()
                .ok()?;
            Some((f64::from(reply.root_x), f64::from(reply.root_y), reply.mask))
        }

        pub fn position(&mut self) -> Option<(f64, f64)> {
            self.query().map(|(x, y, _)| (x, y))
        }

        pub fn let_through(&mut self) -> bool {
            self.query()
                .is_some_and(|(_, _, mask)| mask.contains(KeyButMask::CONTROL))
        }

        #[allow(clippy::cast_possible_truncation, reason = "screen positions")]
        pub fn warp(&mut self, (x, y): (f64, f64)) {
            let _ = self.connection.warp_pointer(
                x11rb::NONE,
                self.root,
                0,
                0,
                0,
                0,
                x as i16,
                y as i16,
            );
            let _ = self.connection.flush();
        }

        #[allow(clippy::unused_self, reason = "X11 can't hold the pointer in")]
        pub fn hold(&mut self, _area: super::Rect) {}

        #[allow(clippy::unused_self, reason = "X11 can't hold the pointer in")]
        pub fn release(&mut self) {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OUTPUT: Rect = (1512.0, 0.0, 1920.0, 1080.0);

    #[test]
    fn the_pointer_goes_back_where_it_was_off_the_output() {
        assert_eq!(step((100.0, 100.0), None, &[OUTPUT]), Step::Stay);
        assert_eq!(
            step((1520.0, 40.0), Some((1510.0, 40.0)), &[OUTPUT]),
            Step::Back((1510.0, 40.0))
        );
        // Already there when the guard started: left alone.
        assert_eq!(step((1600.0, 40.0), None, &[OUTPUT]), Step::Leave);
        // The far edge is outside.
        assert_eq!(step((3432.0, 40.0), None, &[OUTPUT]), Step::Stay);
    }

    #[test]
    fn screens_hold_the_pointer_only_as_one_rectangle_clear_of_outputs() {
        let screens = Screens {
            forbidden: vec![OUTPUT],
            allowed: vec![(0.0, 0.0, 1512.0, 982.0)],
        };
        let held = one_rectangle(&screens);
        if platform::HOLDS {
            assert_eq!(held, Some((0.0, 0.0, 1512.0, 982.0)));
            // Two screens with a gap between them make no rectangle.
            let gappy = Screens {
                forbidden: vec![OUTPUT],
                allowed: vec![(0.0, 0.0, 1512.0, 982.0), (0.0, 1080.0, 800.0, 600.0)],
            };
            assert_eq!(one_rectangle(&gappy), None);
        } else {
            assert_eq!(held, None);
        }
    }
}
