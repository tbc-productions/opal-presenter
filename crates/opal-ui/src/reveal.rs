//! Windows: keeps each new window of Opal's hidden from the screen until
//! it has drawn its first frame.
//!
//! Slint draws a window before showing it, but Windows throws away what is
//! drawn into a window that isn't shown yet, so a new window flashes an
//! empty frame and outline first. A thread hook sees each of winit's
//! top-level windows as it is created and cloaks it (the desktop composes
//! it, but doesn't show it); the event loop uncloaks it once it has drawn,
//! or after a moment whatever happens, so a window can never stay hidden.
//!
//! While Opal starts, every window stays hidden until the operator window
//! has read what it shows ([`hold`] and [`release`]), so none opens empty
//! or in the wrong colours and then fills in.
//!
//! The hook cloaks a window before it handles `WM_CREATE`, not after:
//! winit shows the window while handling that message, still at the
//! system's default place and size, and only then moves and sizes it.

#![allow(unsafe_code, reason = "Win32 calls: DWM, hooks and uxtheme")]

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAK, DwmSetWindowAttribute};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_LMENU, VK_MENU, VK_RMENU};
use windows::Win32::UI::WindowsAndMessaging::{
    CREATESTRUCTW, CWPSTRUCT, CallNextHookEx, MSG, PM_REMOVE, SetWindowsHookExW, WH_CALLWNDPROC,
    WH_GETMESSAGE, WM_CREATE, WM_DPICHANGED, WM_KEYDOWN, WM_KEYUP, WM_NULL, WM_SYSKEYDOWN,
    WM_SYSKEYUP, WS_CAPTION, WS_CHILD,
};
use windows::core::BOOL;

/// winit's window class.
const WINIT_CLASS: &str = "Window Class";
/// The longest a window stays hidden, if it never draws.
const LONGEST: Duration = Duration::from_millis(700);
/// The longest windows are held back while Opal starts, if the operator
/// window never says it is ready.
const LONGEST_HOLD: Duration = Duration::from_secs(6);

struct Cloaked {
    window: isize,
    since: Instant,
    drawn: bool,
    /// Whether it is one of Slint's windows, which draw again when asked
    /// (an output window draws only when its picture changes).
    redraws: bool,
}

thread_local! {
    static CLOAKED: RefCell<Vec<Cloaked>> = const { RefCell::new(Vec::new()) };
    /// Since when windows have been held back, while Opal starts.
    static HELD: Cell<Option<Instant>> = const { Cell::new(None) };
    /// Whether the next window made is hidden until drawn, even without a
    /// frame (see [`hide_next_window`]).
    static HIDE_NEXT: Cell<bool> = const { Cell::new(false) };
    /// Until when the Alt key's messages are dropped (see
    /// [`drop_pretend_alt`]).
    static DROP_ALT_UNTIL: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// How long after Opal brings a window forward its pretend Alt key is
/// dropped.
const PRETEND_ALT: Duration = Duration::from_millis(500);

/// winit brings a window forward (when asked to, and when it makes a full
/// screen window) by pressing and releasing a pretend Alt key, which
/// Windows lets a program do to take the foreground. Opal would take that
/// Alt as the operator's own and put the menu bar's key tips up, so for a
/// moment the Alt key's messages are dropped before they reach a window.
pub(crate) fn drop_pretend_alt() {
    DROP_ALT_UNTIL.set(Some(Instant::now() + PRETEND_ALT));
}

/// Whether `message` is the Alt key going down or up while pretend Alt
/// keys are being dropped.
fn is_pretend_alt(message: &MSG) -> bool {
    let alt = [VK_MENU, VK_LMENU, VK_RMENU]
        .iter()
        .any(|key| message.wParam.0 == usize::from(key.0));
    let key = matches!(
        message.message,
        WM_KEYDOWN | WM_KEYUP | WM_SYSKEYDOWN | WM_SYSKEYUP
    );
    key && alt
        && DROP_ALT_UNTIL
            .get()
            .is_some_and(|until| Instant::now() < until)
}

/// Sees each message the event loop takes from its queue, and turns a
/// pretend Alt key into a message that does nothing.
unsafe extern "system" fn getting(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && wparam.0 == PM_REMOVE.0 as usize {
        // SAFETY: for this hook, `lparam` points to the message about to
        // be handled, which the hook may change.
        let message = unsafe { &mut *(lparam.0 as *mut MSG) };
        if is_pretend_alt(message) {
            message.message = WM_NULL;
        }
    }
    // SAFETY: passes the message on, as every hook must.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// Hides the next of winit's windows made on this thread until it has
/// drawn, even if it has no frame (an output in an ordinary window). Other
/// windows without a frame show at once: an output covering a screen.
pub(crate) fn hide_next_window() {
    HIDE_NEXT.set(true);
}

/// Keeps every window hidden, even once drawn, until [`release`] (or
/// [`LONGEST_HOLD`], whatever happens).
pub(crate) fn hold() {
    HELD.set(Some(Instant::now()));
    slint::Timer::single_shot(LONGEST_HOLD, reveal_drawn);
}

/// Lets the windows held back show: Slint's once each has drawn again
/// (what they drew before may be out of date), outputs as soon as they
/// have drawn.
pub(crate) fn release() {
    if HELD.take().is_none() {
        return;
    }
    CLOAKED.with_borrow_mut(|cloaked| {
        for entry in cloaked.iter_mut().filter(|entry| entry.redraws) {
            entry.drawn = false;
            entry.since = Instant::now();
        }
    });
    slint::Timer::single_shot(LONGEST, reveal_drawn);
}

/// Whether windows are still held back.
fn holding() -> bool {
    match HELD.get() {
        Some(since) if since.elapsed() < LONGEST_HOLD => true,
        Some(_) => {
            HELD.set(None);
            false
        }
        None => false,
    }
}

/// Watches for new windows on this thread (the event loop's). Call once.
pub(crate) fn install() {
    // SAFETY: a hook on this thread only, with a callback that lives for
    // the whole program; the handle is never needed again.
    let installed =
        unsafe { SetWindowsHookExW(WH_CALLWNDPROC, Some(creating), None, GetCurrentThreadId()) };
    if let Err(error) = installed {
        eprintln!(
            "[opal-ui] couldn't watch for new windows, so they may flash as they open: {error}"
        );
    }
    // SAFETY: as above, for the messages taken from this thread's queue.
    let installed =
        unsafe { SetWindowsHookExW(WH_GETMESSAGE, Some(getting), None, GetCurrentThreadId()) };
    if let Err(error) = installed {
        eprintln!("[opal-ui] couldn't watch the keyboard's messages: {error}");
    }
}

/// Notes that window `id` (winit's id, its handle), one of Slint's, is
/// drawing a frame.
pub(crate) fn drawing(id: u64) {
    drew(id, true);
}

/// Notes that output window `id` has presented a frame.
pub(crate) fn presented(id: u64) {
    drew(id, false);
}

fn drew(id: u64, slint: bool) {
    let window = isize::try_from(id).unwrap_or_default();
    CLOAKED.with_borrow_mut(|cloaked| {
        for entry in cloaked.iter_mut().filter(|e| e.window == window) {
            entry.drawn = true;
            entry.redraws |= slint;
        }
    });
}

/// Shows the windows that have drawn (by now, their frames are on screen)
/// and any hidden too long.
pub(crate) fn reveal_drawn() {
    if holding() {
        return;
    }
    let due: Vec<isize> = CLOAKED.with_borrow_mut(|cloaked| {
        let mut due = Vec::new();
        cloaked.retain(|entry| {
            let show = entry.drawn || entry.since.elapsed() >= LONGEST;
            if show {
                due.push(entry.window);
            }
            !show
        });
        due
    });
    for window in due {
        cloak(window, false);
    }
}

fn cloak(window: isize, on: bool) {
    let value = BOOL::from(on);
    // SAFETY: `value` outlives the call, and its size is passed; a window
    // already destroyed just makes the call fail.
    let _ = unsafe {
        DwmSetWindowAttribute(
            HWND(window as *mut _),
            DWMWA_CLOAK,
            (&raw const value).cast(),
            u32::try_from(size_of::<BOOL>()).unwrap_or(4),
        )
    };
}

/// Whether a window being created with `create` is one of winit's
/// top-level windows with a title bar (not a menu, tooltip or file
/// dialog, nor an output screen without a frame).
fn is_framed_winit_window(create: &CREATESTRUCTW) -> bool {
    let style = u32::try_from(create.style).unwrap_or_default();
    style & WS_CAPTION.0 == WS_CAPTION.0 && is_winit_window(create)
}

/// Whether a window being created with `create` is one of winit's
/// top-level windows, framed or not.
fn is_winit_window(create: &CREATESTRUCTW) -> bool {
    let style = u32::try_from(create.style).unwrap_or_default();
    if style & WS_CHILD.0 != 0 {
        return false;
    }
    let class = create.lpszClass;
    // A class given by atom has no name to read.
    if (class.0 as usize) >> 16 == 0 {
        return false;
    }
    // SAFETY: a class given by name is a nul-terminated string that lives
    // for the call that creates the window.
    unsafe { class.to_string() }.is_ok_and(|name| name == WINIT_CLASS)
}

/// Sees each message before the window handles it. A window whose
/// creation then fails is uncloaked (harmlessly) when its time is up.
unsafe extern "system" fn creating(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY: for this hook, `lparam` points to the message about to
        // be handled, and a WM_CREATE message's `lParam` to how the window
        // is being created.
        let message = unsafe { &*(lparam.0 as *const CWPSTRUCT) };
        if message.message == WM_DPICHANGED && icons::is_ours(message.hwnd) {
            // Sharp icons on a screen of another scale.
            icons::give(message.hwnd);
        }
        if message.message == WM_CREATE {
            let create = unsafe { &*(message.lParam.0 as *const CREATESTRUCTW) };
            if is_winit_window(create) {
                // Every window of Opal's carries its icon, in its title bar
                // and on the taskbar: winit gives none of its own.
                icons::give(message.hwnd);
                // A window without a frame may be an output made full
                // screen, which winit brings forward with a pretend Alt.
                if !is_framed_winit_window(create) {
                    drop_pretend_alt();
                }
            }
            let hide = is_winit_window(create) && HIDE_NEXT.take();
            if hide || is_framed_winit_window(create) {
                let window = message.hwnd.0 as isize;
                cloak(window, true);
                CLOAKED.with_borrow_mut(|cloaked| {
                    cloaked.push(Cloaked {
                        window,
                        since: Instant::now(),
                        drawn: false,
                        redraws: false,
                    });
                });
                // The event loop may be idle by then.
                slint::Timer::single_shot(LONGEST, reveal_drawn);
            }
        }
    }
    // SAFETY: passes the message on, as every hook must.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// Opal's icon on its windows, from the icon file the installer ships,
/// at the sizes the window's screen wants.
mod icons {
    use std::cell::RefCell;

    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateIconFromResourceEx, GetClassNameW, HICON, ICON_BIG, ICON_SMALL, LR_DEFAULTCOLOR,
        SM_CXICON, SM_CXSMICON, SendMessageW, WM_SETICON,
    };

    /// The icon file: 16 to 256 pixel pictures of Opal's icon.
    const ICO: &[u8] = include_bytes!("../../../packaging/icons/opal-presenter.ico");

    thread_local! {
        /// Icons made so far, by size: each is made once and kept, since
        /// windows share them.
        static MADE: RefCell<Vec<(i32, isize)>> = const { RefCell::new(Vec::new()) };
    }

    /// Whether `window` is one of winit's (Opal's own windows).
    pub(super) fn is_ours(window: HWND) -> bool {
        let mut class = [0u16; 32];
        // SAFETY: the buffer outlives the call, which writes at most its
        // length.
        let length = unsafe { GetClassNameW(window, &mut class) };
        usize::try_from(length)
            .ok()
            .and_then(|length| class.get(..length))
            .is_some_and(|name| String::from_utf16_lossy(name) == super::WINIT_CLASS)
    }

    /// Gives `window` Opal's icon: the small one for its title bar, the
    /// large one for the taskbar and switching windows.
    pub(super) fn give(window: HWND) {
        // SAFETY: a window that is gone just makes the calls fail.
        let dpi = unsafe { GetDpiForWindow(window) }.max(96);
        for (which, metric) in [(ICON_SMALL, SM_CXSMICON), (ICON_BIG, SM_CXICON)] {
            // SAFETY: only reads a system setting.
            let size = unsafe { GetSystemMetricsForDpi(metric, dpi) };
            if let Some(icon) = icon(size) {
                // SAFETY: WM_SETICON takes which icon and its handle, which
                // lives for the whole program.
                unsafe {
                    SendMessageW(
                        window,
                        WM_SETICON,
                        Some(WPARAM(which as usize)),
                        Some(LPARAM(icon.0 as isize)),
                    );
                }
            }
        }
    }

    /// The icon `size` pixels square, made from the picture in the file
    /// nearest that size and no smaller, if there is one.
    fn icon(size: i32) -> Option<HICON> {
        if let Some(made) = MADE.with_borrow(|made| {
            made.iter()
                .find(|(at, _)| *at == size)
                .map(|(_, icon)| *icon)
        }) {
            return Some(HICON(made as *mut _));
        }
        let picture = picture_for(ICO, size)?;
        // SAFETY: `picture` is one picture from an icon file (a bitmap or
        // PNG, as icon resources hold them) and outlives the call; 0x30000
        // is the icon format every Windows since 3.0 reads.
        let icon = unsafe {
            CreateIconFromResourceEx(picture, true, 0x0003_0000, size, size, LR_DEFAULTCOLOR)
        }
        .ok()?;
        MADE.with_borrow_mut(|made| made.push((size, icon.0 as isize)));
        Some(icon)
    }

    /// The bytes of the picture in icon file `ico` that best suits `size`:
    /// the smallest at least that big, or else the biggest.
    pub(super) fn picture_for(ico: &[u8], size: i32) -> Option<&[u8]> {
        let read16 = |at: usize| Some(u16::from_le_bytes(ico.get(at..at + 2)?.try_into().ok()?));
        let read32 = |at: usize| Some(u32::from_le_bytes(ico.get(at..at + 4)?.try_into().ok()?));
        let count = usize::from(read16(4)?);
        let mut pictures = Vec::new();
        for index in 0..count {
            let entry = 6 + 16 * index;
            // A width of 0 means 256.
            let width = match ico.get(entry)? {
                0 => 256,
                width => i32::from(*width),
            };
            let length = usize::try_from(read32(entry + 8)?).ok()?;
            let offset = usize::try_from(read32(entry + 12)?).ok()?;
            pictures.push((width, ico.get(offset..offset.checked_add(length)?)?));
        }
        let fits = pictures
            .iter()
            .filter(|(width, _)| *width >= size)
            .min_by_key(|(width, _)| *width);
        fits.or_else(|| pictures.iter().max_by_key(|(width, _)| *width))
            .map(|(_, bytes)| *bytes)
    }

    #[cfg(test)]
    mod tests {
        use super::{ICO, picture_for};

        #[test]
        fn picks_the_nearest_picture_no_smaller() {
            let length = |size| picture_for(ICO, size).map(<[u8]>::len);
            // The file's 16, 24, 32 and 48 pixel pictures.
            assert_eq!(length(16), Some(1128));
            assert_eq!(length(20), Some(2440));
            assert_eq!(length(32), Some(4264));
            assert_eq!(length(40), Some(9640));
            // Bigger than any: the biggest.
            assert_eq!(length(512), Some(270_376));
        }

        #[test]
        fn a_broken_file_has_no_pictures() {
            assert_eq!(picture_for(&[0, 0, 1, 0, 1, 0], 16), None);
            assert_eq!(picture_for(&[], 16), None);
        }
    }
}

/// The first Windows build that draws Mica behind a window when asked
/// (Windows 11 2022 Update); Windows 10 and the first Windows 11 can't.
const FIRST_BACKDROP_BUILD: u32 = 22_621;

/// Whether this Windows can draw its Mica backdrop behind a window.
pub(crate) fn can_draw_backdrop() -> bool {
    static CAN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *CAN.get_or_init(|| windows_build().is_some_and(|build| build >= FIRST_BACKDROP_BUILD))
}

/// The running Windows' build number. `GetVersionEx` reports Windows 8
/// to programs without a compatibility manifest, so this asks `ntdll`.
fn windows_build() -> Option<u32> {
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    use windows::core::{s, w};
    /// `RTL_OSVERSIONINFOW`.
    #[repr(C)]
    struct VersionInfo {
        size: u32,
        major: u32,
        minor: u32,
        build: u32,
        platform: u32,
        service_pack: [u16; 128],
    }
    let mut info = VersionInfo {
        size: u32::try_from(size_of::<VersionInfo>()).ok()?,
        major: 0,
        minor: 0,
        build: 0,
        platform: 0,
        service_pack: [0; 128],
    };
    // SAFETY: ntdll.dll is in every process; `RtlGetVersion` has had this
    // signature since Windows 2000, and `info` says its own size and
    // lives for the call.
    let status = unsafe {
        let ntdll = GetModuleHandleW(w!("ntdll.dll")).ok()?;
        let get_version = GetProcAddress(ntdll, s!("RtlGetVersion"))?;
        let get_version: unsafe extern "system" fn(*mut VersionInfo) -> i32 =
            std::mem::transmute(get_version);
        get_version(&raw mut info)
    };
    (status == 0).then_some(info.build)
}

/// Asks Windows to draw Mica behind all of window `id` (winit's id, its
/// handle), title bar and client area, so it shows wherever Opal draws
/// nothing; or to stop. Light or dark follows the title bar's, which
/// winit sets from Opal's appearance.
///
/// The window must present with alpha. Slint creates its windows
/// transparent on Windows, and winit then has the desktop compose them
/// with their alpha (`DwmEnableBlurBehindWindow`), whichever swapchain
/// wgpu uses. Some graphics drivers may not pass the alpha on, which is
/// why the operator can turn this off.
pub(crate) fn set_backdrop(id: u64, on: bool) {
    use windows::Win32::Graphics::Dwm::{
        DWMSBT_MAINWINDOW, DWMSBT_NONE, DWMWA_SYSTEMBACKDROP_TYPE, DwmExtendFrameIntoClientArea,
    };
    use windows::Win32::UI::Controls::MARGINS;
    let Ok(window) = isize::try_from(id) else {
        return;
    };
    let window = HWND(window as *mut _);
    // Negative margins: the frame covers the whole window. None: only the
    // title bar is frame, as usual.
    let inset = if on { -1 } else { 0 };
    let margins = MARGINS {
        cxLeftWidth: inset,
        cxRightWidth: inset,
        cyTopHeight: inset,
        cyBottomHeight: inset,
    };
    let kind = if on { DWMSBT_MAINWINDOW } else { DWMSBT_NONE };
    // SAFETY: `margins` and `kind` outlive the calls, and `kind`'s size is
    // passed; a window already destroyed just makes the calls fail.
    unsafe {
        let _ = DwmExtendFrameIntoClientArea(window, &raw const margins);
        let _ = DwmSetWindowAttribute(
            window,
            DWMWA_SYSTEMBACKDROP_TYPE,
            (&raw const kind).cast(),
            u32::try_from(size_of_val(&kind)).unwrap_or(4),
        );
    }
}

/// How Windows draws this program's pop-up menus (the menu bar's menus
/// and right-click menus): light, dark, or as the computer is set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MenuLook {
    System,
    Light,
    Dark,
}

/// Draws pop-up menus light or dark. Windows has no documented way to do
/// this, so it uses the one File Explorer and other programs use
/// (`uxtheme.dll`'s functions 135 and 136, from Windows 10 1903 on); on an
/// older Windows the menus stay light.
pub(crate) fn set_menu_look(look: MenuLook) {
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows::core::{PCSTR, w};
    // SAFETY: uxtheme.dll is a system library that stays loaded; each
    // function is looked up by number and checked before it is called,
    // with the signature Windows has kept since 1903.
    unsafe {
        let Ok(uxtheme) = LoadLibraryW(w!("uxtheme.dll")) else {
            return;
        };
        let set_preferred_app_mode = GetProcAddress(uxtheme, PCSTR(135 as *const u8));
        let flush_menu_themes = GetProcAddress(uxtheme, PCSTR(136 as *const u8));
        let (Some(set_mode), Some(flush)) = (set_preferred_app_mode, flush_menu_themes) else {
            return;
        };
        let set_mode: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(set_mode);
        let flush: unsafe extern "system" fn() = std::mem::transmute(flush);
        // AllowDark follows the computer; ForceDark and ForceLight don't.
        set_mode(match look {
            MenuLook::System => 1,
            MenuLook::Dark => 2,
            MenuLook::Light => 3,
        });
        flush();
    }
}

/// The part of window `id`'s screen that windows may use (without the
/// taskbar): left, top, width and height in physical pixels.
pub(crate) fn work_area(id: u64) -> Option<crate::wgpu_bridge::ScreenRect> {
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
    };
    let window = HWND(isize::try_from(id).ok()? as *mut _);
    let mut info = MONITORINFO {
        cbSize: u32::try_from(size_of::<MONITORINFO>()).ok()?,
        ..MONITORINFO::default()
    };
    // SAFETY: `info` says its own size, and lives for the call.
    let found = unsafe {
        let monitor = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
        GetMonitorInfoW(monitor, &raw mut info).as_bool()
    };
    found.then(|| {
        let work = info.rcWork;
        crate::wgpu_bridge::ScreenRect {
            x: work.left,
            y: work.top,
            width: work.right - work.left,
            height: work.bottom - work.top,
        }
    })
}
