//! The only place that touches Slint's `unstable-*` APIs.
//!
//! Slint's GPU and winit interop is marked unstable and changes between minor
//! releases, so everything that depends on it is kept behind this small
//! surface:
//!
//! - [`install_backend`] makes Slint render on a wgpu device that Opal created,
//!   and lets Opal see winit events for windows it creates itself.
//! - [`image_from_texture`] shows a renderer texture in the interface without
//!   copying it through the CPU.
//! - [`run_on_event_loop`] runs code with winit's active event loop, which is
//!   needed to create output windows on Slint's event loop.
//! - [`monitors`] lists the connected screens, which decides which saved
//!   panel layout is used.
//! - [`follow_main_window`] tells the outputs which screen the operator's
//!   main window is on, so they never cover it; [`current_screen`] names
//!   that screen for the interface.
//! - [`window_presented`] shows an output window, kept hidden until it has
//!   drawn, once its first frame is presented.
//! - [`raise`] brings a window (the editor's) to the front.
//! - [`before_surface_change`] keeps other threads from submitting while
//!   Opal shows or resizes one of Slint's windows, which configures its
//!   surface.
//!
//! Upgrading Slint, wgpu or winit should only ever require changes here.

use slint::winit_030::{CustomApplicationHandler, EventResult, WinitWindowAccessor};

/// The winit release Slint was built against. Use this rather than depending
/// on winit directly, so the two can never drift apart.
pub use slint::winit_030::winit;

/// The wgpu objects Opal creates and Slint renders with.
#[derive(Clone, Debug)]
pub struct WgpuContext {
    /// The wgpu instance, needed to create surfaces for output windows.
    pub instance: wgpu::Instance,
    /// The adapter the device was created from.
    pub adapter: wgpu::Adapter,
    /// The shared device.
    pub device: wgpu::Device,
    /// The shared queue.
    pub queue: wgpu::Queue,
}

/// Receives winit events for windows that Opal creates itself, such as output
/// windows. Events for Slint's own windows are not passed on.
pub trait ExtraWindows {
    /// Called when the event loop starts or resumes. Windows may be created
    /// here.
    fn resumed(&mut self, _event_loop: &winit::event_loop::ActiveEventLoop) {}

    /// Called for every event on a window that Slint does not own.
    fn window_event(
        &mut self,
        _event_loop: &winit::event_loop::ActiveEventLoop,
        _window_id: winit::window::WindowId,
        _event: &winit::event::WindowEvent,
    ) {
    }

    /// Called just before Slint may reconfigure one of its own surfaces
    /// (window creation, resize, scale change). wgpu 30 refuses to configure
    /// a surface if another thread submits to the shared queue meanwhile, so
    /// render threads must pause submitting until [`Self::about_to_wait`].
    fn before_slint_surface_change(&mut self) {}

    /// Called just before Slint renders and submits a frame on the shared
    /// queue. Other threads must not reconfigure surfaces until
    /// [`Self::about_to_wait`].
    ///
    /// When the window's size has changed since its last frame (or it has
    /// none yet), Slint may reconfigure its surface while rendering, so
    /// [`Self::before_slint_surface_change`] is called instead.
    fn before_slint_render(&mut self) {}

    /// Called when the event loop has handled a batch of events.
    fn about_to_wait(&mut self, _event_loop: &winit::event_loop::ActiveEventLoop) {}

    /// Called when the operator's main window (see [`follow_main_window`])
    /// is found on another screen than before, or on none the system can
    /// name. Called on the event loop's thread; [`Self::about_to_wait`]
    /// follows.
    fn main_window_screen(&mut self, _monitor: Option<&winit::monitor::MonitorHandle>) {}
}

/// The hooks, shared between the event loop's handler and
/// [`before_surface_change`].
type Hooks = std::rc::Rc<std::cell::RefCell<dyn ExtraWindows>>;

thread_local! {
    static HOOKS: std::cell::RefCell<Option<Hooks>> = const { std::cell::RefCell::new(None) };
    /// The operator's main window, once [`follow_main_window`] has found it.
    static MAIN_WINDOW: std::cell::Cell<Option<winit::window::WindowId>> =
        const { std::cell::Cell::new(None) };
    /// Whether Slint's windows get the system backdrop as they open (see
    /// [`set_system_backdrop`]).
    static BACKDROP_WANTED: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
    /// The screen the hooks were last told the main window is on.
    static MAIN_SCREEN: std::cell::RefCell<MainScreen> =
        const { std::cell::RefCell::new(MainScreen::Untold) };
}

/// What the hooks were last told about the main window's screen.
#[derive(PartialEq)]
enum MainScreen {
    /// Nothing yet.
    Untold,
    /// It is on this screen, or on none the system can name.
    On(Option<winit::monitor::MonitorHandle>),
}

/// Tells `hooks` the main window is on `monitor`, if they were last told
/// something else.
fn note_main_screen(hooks: &mut dyn ExtraWindows, monitor: Option<&winit::monitor::MonitorHandle>) {
    let now = MainScreen::On(monitor.cloned());
    let changed = MAIN_SCREEN.with_borrow_mut(|last| {
        let changed = *last != now;
        if changed {
            *last = now;
        }
        changed
    });
    if changed {
        hooks.main_window_screen(monitor);
    }
}

struct Handler {
    hooks: Hooks,
    /// The Slint windows already moved on screen, if they needed it.
    fitted: std::collections::HashSet<winit::window::WindowId>,
    /// Each Slint window's size at its last frame.
    drawn: std::collections::HashMap<winit::window::WindowId, winit::dpi::PhysicalSize<u32>>,
}

impl CustomApplicationHandler for Handler {
    fn resumed(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) -> EventResult {
        let mut hooks = self.hooks.borrow_mut();
        hooks.resumed(event_loop);
        // Slint creates and configures its own surfaces after this.
        hooks.before_slint_surface_change();
        EventResult::Propagate
    }

    fn about_to_wait(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) -> EventResult {
        // New windows that have drawn show now.
        #[cfg(target_os = "windows")]
        crate::reveal::reveal_drawn();
        self.hooks.borrow_mut().about_to_wait(event_loop);
        EventResult::Propagate
    }

    fn window_event(
        &mut self,
        event_loop: &winit::event_loop::ActiveEventLoop,
        window_id: winit::window::WindowId,
        winit_window: Option<&winit::window::Window>,
        slint_window: Option<&slint::Window>,
        event: &winit::event::WindowEvent,
    ) -> EventResult {
        if slint_window.is_some() {
            // A new window too big for its screen, or partly off it (a
            // small laptop screen, or a screen since unplugged), shrinks
            // and moves onto it.
            if let Some(native) = winit_window
                && self.fitted.insert(window_id)
            {
                fit_on_screen(native);
                // Windows 11: Mica behind its chrome, from the start (it is
                // hidden until its first frame).
                #[cfg(target_os = "windows")]
                if BACKDROP_WANTED.get() && crate::reveal::can_draw_backdrop() {
                    crate::reveal::set_backdrop(u64::from(window_id), true);
                }
            }
            match event {
                winit::event::WindowEvent::Resized(_)
                | winit::event::WindowEvent::ScaleFactorChanged { .. } => {
                    self.hooks.borrow_mut().before_slint_surface_change();
                }
                winit::event::WindowEvent::RedrawRequested => {
                    #[cfg(target_os = "windows")]
                    crate::reveal::drawing(u64::from(window_id));
                    // A window drawn at a new size (or for the first time)
                    // may find its surface out of date and reconfigure it
                    // while rendering.
                    let size = winit_window.map(winit::window::Window::inner_size);
                    let resized = drawn_at(&mut self.drawn, window_id, size);
                    let mut hooks = self.hooks.borrow_mut();
                    if resized {
                        hooks.before_slint_surface_change();
                    } else {
                        hooks.before_slint_render();
                    }
                }
                winit::event::WindowEvent::Destroyed => {
                    self.drawn.remove(&window_id);
                    self.fitted.remove(&window_id);
                }
                // Opal's own menus: a menu opened by a right-click hears
                // of it before the window hands the press on, and a press
                // that closes a menu knows when its button is let go.
                winit::event::WindowEvent::MouseInput {
                    button:
                        button @ (winit::event::MouseButton::Right | winit::event::MouseButton::Left),
                    state,
                    ..
                } if crate::OWN_MENUS => {
                    if let Some(window) = slint_window {
                        opal_fluent::menus::button(
                            std::ptr::from_ref(window) as usize,
                            *button == winit::event::MouseButton::Right,
                            state.is_pressed(),
                        );
                    }
                }
                _ => {}
            }
            // The main window moving to another screen changes whether
            // an output there may cover it.
            if MAIN_WINDOW.get() == Some(window_id)
                && matches!(
                    event,
                    winit::event::WindowEvent::Moved(_)
                        | winit::event::WindowEvent::Resized(_)
                        | winit::event::WindowEvent::ScaleFactorChanged { .. }
                )
                && let Some(native) = winit_window
            {
                note_main_screen(
                    &mut *self.hooks.borrow_mut(),
                    native.current_monitor().as_ref(),
                );
            }
            return EventResult::Propagate;
        }
        self.hooks
            .borrow_mut()
            .window_event(event_loop, window_id, event);
        EventResult::PreventDefault
    }
}

/// A rectangle on the desktop, in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ScreenRect {
    pub(crate) x: i32,
    pub(crate) y: i32,
    pub(crate) width: i32,
    pub(crate) height: i32,
}

impl ScreenRect {
    fn contains(&self, other: &Self) -> bool {
        other.x >= self.x
            && other.y >= self.y
            && other.x + other.width <= self.x + self.width
            && other.y + other.height <= self.y + self.height
    }
}

/// Where a window's frame (`window`) goes so all of it is in `area`:
/// no bigger than the area (a little smaller, if it had to shrink) and,
/// if it was partly outside, centred in it. `None` when it already fits.
fn fit_rect(window: ScreenRect, area: ScreenRect) -> Option<ScreenRect> {
    if area.width <= 0 || area.height <= 0 || area.contains(&window) {
        return None;
    }
    // A window that has to shrink leaves a margin, so it doesn't look
    // maximised without being so.
    let shrink = |size: i32, room: i32| if size > room { room * 19 / 20 } else { size };
    let width = shrink(window.width, area.width);
    let height = shrink(window.height, area.height);
    Some(ScreenRect {
        x: area.x + (area.width - width) / 2,
        y: area.y + (area.height - height) / 2,
        width,
        height,
    })
}

/// The part of `window`'s screen that windows may use.
fn work_area(window: &winit::window::Window) -> Option<ScreenRect> {
    #[cfg(target_os = "windows")]
    {
        crate::reveal::work_area(u64::from(window.id()))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let monitor = window.current_monitor()?;
        let (position, size) = (monitor.position(), monitor.size());
        Some(ScreenRect {
            x: position.x,
            y: position.y,
            width: i32::try_from(size.width).ok()?,
            height: i32::try_from(size.height).ok()?,
        })
    }
}

/// Moves and shrinks `window` onto its screen if it isn't all on it.
fn fit_on_screen(window: &winit::window::Window) {
    // macOS keeps windows on screen itself; a maximised or full-screen
    // window fits already.
    if cfg!(target_os = "macos") || window.is_maximized() || window.fullscreen().is_some() {
        return;
    }
    let (Ok(position), Some(area)) = (window.outer_position(), work_area(window)) else {
        return;
    };
    let (outer, inner) = (window.outer_size(), window.inner_size());
    let frame = ScreenRect {
        x: position.x,
        y: position.y,
        width: i32::try_from(outer.width).unwrap_or(i32::MAX),
        height: i32::try_from(outer.height).unwrap_or(i32::MAX),
    };
    let Some(fitted) = fit_rect(frame, area) else {
        return;
    };
    let border = |outer: u32, inner: u32| i32::try_from(outer.saturating_sub(inner)).unwrap_or(0);
    let width = u32::try_from(fitted.width - border(outer.width, inner.width)).unwrap_or(1);
    let height = u32::try_from(fitted.height - border(outer.height, inner.height)).unwrap_or(1);
    if (width, height) != (inner.width, inner.height) {
        let _ = window.request_inner_size(winit::dpi::PhysicalSize::new(width, height));
    }
    window.set_outer_position(winit::dpi::PhysicalPosition::new(fitted.x, fitted.y));
}

/// Notes that window `id` is about to be drawn at `size` (when its size
/// is known). Returns whether that is its first frame or a new size, when
/// Slint may find its surface out of date and reconfigure it.
fn drawn_at<K: std::hash::Hash + Eq>(
    drawn: &mut std::collections::HashMap<K, winit::dpi::PhysicalSize<u32>>,
    id: K,
    size: Option<winit::dpi::PhysicalSize<u32>>,
) -> bool {
    match size {
        Some(size) => drawn.insert(id, size) != Some(size),
        None => true,
    }
}

/// Call before Opal shows, hides or resizes one of Slint's windows (the
/// editor's): Slint configures the window's surface there and then, and
/// wgpu refuses if another thread submits meanwhile, so other threads wait
/// until the event loop has handled this batch of events. Does nothing
/// before [`install_backend`], or while the hooks are already busy (they
/// are then running an event, and have closed what they need to).
pub fn before_surface_change() {
    HOOKS.with_borrow(|hooks| {
        if let Some(hooks) = hooks
            && let Ok(mut hooks) = hooks.try_borrow_mut()
        {
            hooks.before_slint_surface_change();
        }
    });
}

/// The event loop's handler around `extra`, which [`before_surface_change`]
/// shares.
fn handler(extra: impl ExtraWindows + 'static) -> Handler {
    let hooks: Hooks = std::rc::Rc::new(std::cell::RefCell::new(extra));
    HOOKS.with_borrow_mut(|shared| *shared = Some(hooks.clone()));
    Handler {
        hooks,
        fitted: std::collections::HashSet::new(),
        drawn: std::collections::HashMap::new(),
    }
}

/// Selects Slint's winit backend, rendering through wgpu on `context`'s
/// device, and routes events for Opal's own windows to `extra`.
///
/// Call this once, before creating any Slint component.
pub fn install_backend(
    context: &WgpuContext,
    extra: impl ExtraWindows + 'static,
) -> Result<(), slint::PlatformError> {
    slint::BackendSelector::new()
        .backend_name("winit".into())
        .require_wgpu_30(slint::wgpu_30::WGPUConfiguration::Manual {
            instance: context.instance.clone(),
            adapter: context.adapter.clone(),
            device: context.device.clone(),
            queue: context.queue.clone(),
        })
        .with_winit_custom_application_handler(handler(extra))
        .select()?;
    // Windows: new windows stay hidden until they have drawn, so they
    // don't flash an empty frame.
    #[cfg(target_os = "windows")]
    {
        crate::reveal::install();
        crate::reveal::set_menu_look(crate::reveal::MenuLook::System);
    }
    // Wayland matches windows to the installed desktop file (and so its
    // icon) by this name; it is the Flatpak's id.
    slint::set_xdg_app_id(APP_ID)
}

/// Opal's application id, as installed on Linux (the Flatpak and its
/// desktop file) and on macOS (the app bundle).
const APP_ID: &str = "net.tbcproductions.OpalPresenter";

/// Wraps a texture for display in Slint without a CPU copy. The texture must
/// be `Rgba8Unorm` or `Rgba8UnormSrgb`, created on the shared device, with
/// `TEXTURE_BINDING` and `RENDER_ATTACHMENT` usage.
pub fn image_from_texture(texture: wgpu::Texture) -> Result<slint::Image, String> {
    slint::Image::try_from(texture).map_err(|error| error.to_string())
}

/// Runs `callback` on Slint's event loop with winit's active event loop, from
/// any thread.
pub fn run_on_event_loop(
    callback: impl FnOnce(&winit::event_loop::ActiveEventLoop) + Send + 'static,
) -> Result<(), String> {
    slint::winit_030::invoke_from_active_event_loop(callback).map_err(|error| error.to_string())
}

/// Makes `window`'s title bar, menu bar and pop-up menus light or dark
/// (`None` follows the computer), as Opal's own appearance is set.
pub fn follow_appearance(window: &slint::Window, dark: Option<bool>) {
    let theme = dark.map(|dark| {
        if dark {
            winit::window::Theme::Dark
        } else {
            winit::window::Theme::Light
        }
    });
    // First: when following the computer, winit asks Windows whether apps
    // should be dark, and Windows answers as this program's menu look was
    // last forced.
    #[cfg(target_os = "windows")]
    crate::reveal::set_menu_look(match dark {
        None => crate::reveal::MenuLook::System,
        Some(true) => crate::reveal::MenuLook::Dark,
        Some(false) => crate::reveal::MenuLook::Light,
    });
    window.with_winit_window(|native| native.set_theme(theme));
}

/// Whether the system can draw a backdrop material (Mica, on Windows 11
/// 2022 Update and later) behind Opal's windows. `false` on Windows 10
/// and other systems, whose chrome stays solid.
#[must_use]
pub fn system_backdrop() -> bool {
    #[cfg(target_os = "windows")]
    {
        crate::reveal::can_draw_backdrop()
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

/// Has the system draw its backdrop behind `window` (`on`), where its
/// chrome is clear, or stop. Windows shown later get the same, as they
/// open; audience outputs never do. Does nothing where
/// [`system_backdrop`] is `false`.
pub fn set_system_backdrop(window: &slint::Window, on: bool) {
    BACKDROP_WANTED.set(on);
    #[cfg(target_os = "windows")]
    if crate::reveal::can_draw_backdrop() {
        window.with_winit_window(|native| crate::reveal::set_backdrop(u64::from(native.id()), on));
    }
    #[cfg(not(target_os = "windows"))]
    let _ = window;
}

/// On Windows, shows `rgba` (pixels, `width` × `height`) as `window`'s icon
/// in the taskbar and Alt+Tab, apart from the small one in its title bar
/// (the Slint window's `icon`). Elsewhere it does nothing. Returns `false`
/// when the system hasn't made the window yet (Slint makes it just after
/// it is shown), so the caller can try again.
pub fn set_taskbar_icon(window: &slint::Window, rgba: &[u8], width: u32, height: u32) -> bool {
    #[cfg(target_os = "windows")]
    {
        use winit::platform::windows::WindowExtWindows;
        let Ok(icon) = winit::window::Icon::from_rgba(rgba.to_vec(), width, height) else {
            return true;
        };
        window
            .with_winit_window(|native| native.set_taskbar_icon(Some(icon)))
            .is_some()
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (window, rgba, width, height);
        true
    }
}

/// Tells the interface that `window`, one Opal created and draws itself
/// (an output's), has presented its first frame. On Windows it was kept
/// hidden until then, so it never flashes an empty frame; it shows now
/// rather than after a fixed wait. Any thread may call this.
pub fn window_presented(window: winit::window::WindowId) {
    #[cfg(target_os = "windows")]
    {
        let id = u64::from(window);
        let _ = slint::invoke_from_event_loop(move || {
            crate::reveal::presented(id);
            crate::reveal::reveal_drawn();
        });
    }
    #[cfg(not(target_os = "windows"))]
    let _ = window;
}

/// Keeps the next window made on this thread hidden until it has drawn
/// (Windows), as every framed window is: for an output in a window, which
/// has no frame. Call on the event loop's thread, just before making it.
pub fn hide_next_window_until_drawn() {
    #[cfg(target_os = "windows")]
    crate::reveal::hide_next_window();
}

/// While Opal starts: keeps every window it opens hidden, even once drawn,
/// until [`windows_ready`], so none shows empty or in the wrong colours and
/// then fills in. On Windows only; elsewhere it does nothing.
pub fn hold_windows() {
    #[cfg(target_os = "windows")]
    crate::reveal::hold();
}

/// The operator window has what it shows: the windows held back show as
/// soon as each has drawn it. Call on the event loop's thread; calling it
/// again does nothing.
pub fn windows_ready() {
    #[cfg(target_os = "windows")]
    crate::reveal::release();
}

/// Brings `window` to the front and gives it the keyboard, if it has been
/// shown.
pub fn raise(window: &slint::Window) {
    before_surface_change();
    window.with_winit_window(|native| {
        native.set_minimized(false);
        // winit presses a pretend Alt key to take the foreground.
        #[cfg(target_os = "windows")]
        crate::reveal::drop_pretend_alt();
        native.focus_window();
    });
}

/// Runs `f` with `window`'s native window, for laying a system view (a
/// web page) over part of it; `None` if it has not been shown yet.
pub fn with_native_window<R>(
    window: &slint::Window,
    f: impl FnOnce(&winit::window::Window) -> R,
) -> Option<R> {
    window.with_winit_window(f)
}

/// Whether `window` has the keyboard (is the window in front).
#[must_use]
pub fn has_focus(window: &slint::Window) -> bool {
    window
        .with_winit_window(winit::window::Window::has_focus)
        .unwrap_or(false)
}

/// A connected screen, as the windowing system reports it.
#[derive(Clone, Debug, PartialEq)]
pub struct MonitorInfo {
    /// The system's name for the screen, if it has one.
    pub name: Option<String>,
    /// Left edge on the desktop, in physical pixels.
    pub x: i32,
    /// Top edge on the desktop, in physical pixels.
    pub y: i32,
    /// Width in physical pixels.
    pub width: u32,
    /// Height in physical pixels.
    pub height: u32,
    /// Scale factor.
    pub scale: f64,
}

/// Makes `window` the operator's main window, which outputs must never
/// cover, and tells the hooks which screen it is on now if that has
/// changed ([`ExtraWindows::main_window_screen`]). From then on the hooks
/// also hear as soon as it moves to another screen. Does nothing until the
/// window has been shown, so call it again from time to time: it is cheap,
/// and also catches a screen change that sent no move.
pub fn follow_main_window(window: &slint::Window) {
    let Some((id, monitor)) =
        window.with_winit_window(|native| (native.id(), native.current_monitor()))
    else {
        return;
    };
    MAIN_WINDOW.set(Some(id));
    HOOKS.with_borrow(|hooks| {
        if let Some(hooks) = hooks
            && let Ok(mut hooks) = hooks.try_borrow_mut()
        {
            note_main_screen(&mut *hooks, monitor.as_ref());
        }
    });
}

/// The screen `window` is on (the one holding most of it), or `None` if
/// it has not been shown or the system cannot say.
#[must_use]
pub fn current_screen(window: &slint::Window) -> Option<MonitorInfo> {
    window
        .with_winit_window(winit::window::Window::current_monitor)
        .flatten()
        .map(|monitor| monitor_info(&monitor))
}

fn monitor_info(monitor: &winit::monitor::MonitorHandle) -> MonitorInfo {
    let position = monitor.position();
    let size = monitor.size();
    MonitorInfo {
        name: monitor.name(),
        x: position.x,
        y: position.y,
        width: size.width,
        height: size.height,
        scale: monitor.scale_factor(),
    }
}

/// Lists the connected screens, or `None` if `window` has no native window
/// yet (it has not been shown).
#[must_use]
pub fn monitors(window: &slint::Window) -> Option<Vec<MonitorInfo>> {
    window.with_winit_window(|native| {
        native
            .available_monitors()
            .map(|monitor| monitor_info(&monitor))
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::drawn_at;
    use super::winit::dpi::PhysicalSize;

    #[test]
    fn windows_too_big_or_off_screen_move_onto_it() {
        use super::{ScreenRect, fit_rect};
        let area = ScreenRect {
            x: 0,
            y: 0,
            width: 1366,
            height: 728,
        };
        let fits = ScreenRect {
            x: 100,
            y: 50,
            width: 800,
            height: 600,
        };
        assert_eq!(fit_rect(fits, area), None);
        // 1400 × 860 at 125% on a small laptop screen.
        let big = ScreenRect {
            x: 30,
            y: 30,
            width: 1750,
            height: 1075,
        };
        let fitted = fit_rect(big, area).unwrap();
        assert!(fitted.width < area.width && fitted.height < area.height);
        assert!(area.contains(&fitted));
        // On a second screen that has gone.
        let away = ScreenRect {
            x: 2400,
            y: 100,
            width: 800,
            height: 600,
        };
        assert_eq!(
            fit_rect(away, area),
            Some(ScreenRect {
                x: 283,
                y: 64,
                width: 800,
                height: 600
            })
        );
    }

    #[test]
    fn a_first_frame_or_a_new_size_may_reconfigure() {
        let mut drawn = std::collections::HashMap::new();
        let small = Some(PhysicalSize::new(1440, 900));
        // The editor window's first frame, as it opens.
        assert!(drawn_at(&mut drawn, 1, small));
        // Its next frames, at the same size: others may submit meanwhile.
        assert!(!drawn_at(&mut drawn, 1, small));
        assert!(!drawn_at(&mut drawn, 1, small));
        // Resized, or moved to a screen of another scale.
        assert!(drawn_at(&mut drawn, 1, Some(PhysicalSize::new(2880, 1800))));
        // Another window is its own.
        assert!(drawn_at(&mut drawn, 2, small));
        // A size that can't be read is taken as new.
        assert!(drawn_at(&mut drawn, 1, None));
    }
}
