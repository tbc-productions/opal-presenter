//! Windows: the window a web view is drawn in.
//!
//! Opal's windows draw themselves with the graphics card, and what they
//! draw covers any window placed inside them, so a web view made as a
//! child of one loads its page but can't be seen. Instead each web view
//! gets a borderless window of its own, owned by the Opal window and kept
//! exactly over its place there: it moves, resizes, hides and minimises
//! with that window, stays in front of it, and closes with it.

#![allow(unsafe_code, reason = "the window is made and kept with Win32 calls")]

use std::cell::Cell;
use std::num::NonZeroIsize;
use std::sync::Once;

use raw_window_handle::{
    HandleError, HasWindowHandle, RawWindowHandle, Win32WindowHandle, WindowHandle,
};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    CREATESTRUCTW, CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_USERDATA,
    GetWindowLongPtrW, IDC_ARROW, IsIconic, IsWindow, IsWindowVisible, LoadCursorW, PostMessageW,
    RegisterClassExW, SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOOWNERZORDER, SWP_NOZORDER,
    SWP_SHOWWINDOW, SendMessageW, SetWindowLongPtrW, SetWindowPos, WA_INACTIVE, WINDOW_EX_STYLE,
    WM_ACTIVATE, WM_CLOSE, WM_DESTROY, WM_ERASEBKGND, WM_NCACTIVATE, WM_NCCREATE, WM_SIZE,
    WM_WINDOWPOSCHANGED, WNDCLASSEXW, WS_CLIPCHILDREN, WS_EX_NOACTIVATE, WS_POPUP,
};
use windows::core::w;

/// Where a web view sits in its Opal window, in physical pixels from the
/// top left of the window's inside.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Place {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// What the web view's window and its Opal window share: boxed, so both
/// window procedures can reach it by address while it lives.
struct State {
    owner: HWND,
    window: Cell<HWND>,
    place: Cell<Place>,
    shown: Cell<bool>,
}

impl State {
    /// Puts the web view's window over its place, shown if it should be and
    /// its Opal window is shown and not minimised.
    fn follow(&self) {
        let window = self.window.get();
        let place = self.place.get();
        // SAFETY: plain calls on window handles, which the system checks.
        unsafe {
            let owner_shown =
                IsWindowVisible(self.owner).as_bool() && !IsIconic(self.owner).as_bool();
            let mut corner = POINT {
                x: place.x,
                y: place.y,
            };
            let _ = ClientToScreen(self.owner, &raw mut corner);
            let showing = if self.shown.get() && owner_shown {
                SWP_SHOWWINDOW
            } else {
                SWP_HIDEWINDOW
            };
            let _ = SetWindowPos(
                window,
                None,
                corner.x,
                corner.y,
                place.width.max(1),
                place.height.max(1),
                SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER | showing,
            );
        }
    }
}

/// A web view's own window, over its place in an Opal window.
pub(crate) struct Host {
    state: Box<State>,
}

impl std::fmt::Debug for Host {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Host").finish_non_exhaustive()
    }
}

const CLASS: windows::core::PCWSTR = w!("OpalWebViewHost");

/// Registers the class once, with the first web view.
static REGISTER: Once = Once::new();

impl Host {
    /// Makes the window over `place` in `owner`. One that may `activate`
    /// takes the keyboard when clicked, as a page the user reads does; one
    /// that may not (an output's page) never does.
    pub(crate) fn new(
        owner: &impl HasWindowHandle,
        place: Place,
        activate: bool,
        shown: bool,
    ) -> Result<Self, String> {
        let owner = match owner.window_handle().map_err(|e| e.to_string())?.as_raw() {
            RawWindowHandle::Win32(handle) => HWND(handle.hwnd.get() as *mut _),
            _ => return Err("not a Windows window".into()),
        };
        let state = Box::new(State {
            owner,
            window: Cell::new(HWND::default()),
            place: Cell::new(place),
            shown: Cell::new(shown),
        });
        let address = std::ptr::from_ref::<State>(&state);
        // SAFETY: the class's procedure reads `State` by the address given
        // here, which stays valid until `Drop` destroys the window.
        let window = unsafe {
            let instance = GetModuleHandleW(None).map_err(|e| e.to_string())?;
            REGISTER.call_once(|| {
                let class = WNDCLASSEXW {
                    cbSize: u32::try_from(std::mem::size_of::<WNDCLASSEXW>()).unwrap_or(0),
                    lpfnWndProc: Some(host_procedure),
                    hInstance: instance.into(),
                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    lpszClassName: CLASS,
                    ..Default::default()
                };
                RegisterClassExW(&raw const class);
            });
            let extra = if activate {
                WINDOW_EX_STYLE::default()
            } else {
                WS_EX_NOACTIVATE
            };
            CreateWindowExW(
                extra,
                CLASS,
                None,
                WS_POPUP | WS_CLIPCHILDREN,
                0,
                0,
                1,
                1,
                Some(owner),
                None,
                Some(instance.into()),
                Some(address.cast()),
            )
            .map_err(|e| e.to_string())?
        };
        state.window.set(window);
        // SAFETY: as above; the subclass is removed in `Drop`, or when the
        // Opal window goes first.
        unsafe {
            let _ = SetWindowSubclass(
                owner,
                Some(owner_procedure),
                subclass_id(window),
                address as usize,
            );
        }
        state.follow();
        Ok(Self { state })
    }

    /// Moves the window to `place`.
    pub(crate) fn place(&self, place: Place) {
        self.state.place.set(place);
        self.state.follow();
    }

    /// Shows or hides the window.
    pub(crate) fn set_shown(&self, shown: bool) {
        self.state.shown.set(shown);
        self.state.follow();
    }
}

impl HasWindowHandle for Host {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let address = NonZeroIsize::new(self.state.window.get().0 as isize)
            .ok_or(HandleError::Unavailable)?;
        let raw = RawWindowHandle::Win32(Win32WindowHandle::new(address));
        // SAFETY: the window lives as long as `self`.
        Ok(unsafe { WindowHandle::borrow_raw(raw) })
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        let window = self.state.window.get();
        // SAFETY: the subclass and window made in `new`; both calls do
        // nothing for a window already gone.
        unsafe {
            if IsWindow(Some(self.state.owner)).as_bool() {
                let _ = RemoveWindowSubclass(
                    self.state.owner,
                    Some(owner_procedure),
                    subclass_id(window),
                );
            }
            if IsWindow(Some(window)).as_bool() {
                SetWindowLongPtrW(window, GWLP_USERDATA, 0);
                let _ = DestroyWindow(window);
            }
        }
    }
}

/// The Opal window's subclass for one web view's window: each web view's
/// window has its own.
fn subclass_id(window: HWND) -> usize {
    window.0 as usize
}

/// The web view's window: keeps its Opal window looking active while the
/// page has the keyboard, and closes the Opal window when asked to close
/// (Alt+F4 in the page).
unsafe extern "system" fn host_procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: `State` is reached by the address `new` stored, cleared in
    // `Drop` before the window is destroyed.
    unsafe {
        if message == WM_NCCREATE {
            let create = lparam.0 as *const CREATESTRUCTW;
            SetWindowLongPtrW(window, GWLP_USERDATA, (*create).lpCreateParams as isize);
            return DefWindowProcW(window, message, wparam, lparam);
        }
        let state = GetWindowLongPtrW(window, GWLP_USERDATA) as *const State;
        if let Some(state) = state.as_ref() {
            match message {
                WM_ACTIVATE => {
                    // Clicking the page makes this window active; its Opal
                    // window should still look it, as one window. Going to
                    // another app, it no longer is.
                    let active =
                        u32::try_from(wparam.0 & 0xFFFF).unwrap_or_default() != WA_INACTIVE;
                    let other = HWND(lparam.0 as *mut _);
                    if active || other != state.owner {
                        SendMessageW(
                            state.owner,
                            WM_NCACTIVATE,
                            Some(WPARAM(usize::from(active))),
                            Some(LPARAM(0)),
                        );
                    }
                }
                WM_CLOSE => {
                    let _ = PostMessageW(Some(state.owner), WM_CLOSE, WPARAM(0), LPARAM(0));
                    return LRESULT(0);
                }
                // The page covers it all.
                WM_ERASEBKGND => return LRESULT(1),
                _ => {}
            }
        }
        DefWindowProcW(window, message, wparam, lparam)
    }
}

/// The Opal window: its web view's window follows it.
unsafe extern "system" fn owner_procedure(
    owner: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    data: usize,
) -> LRESULT {
    // SAFETY: `data` is the `State` the subclass was added with, which
    // lives until `Drop` removes the subclass.
    unsafe {
        let result = DefSubclassProc(owner, message, wparam, lparam);
        match message {
            WM_WINDOWPOSCHANGED | WM_SIZE => {
                if let Some(state) = (data as *const State).as_ref() {
                    state.follow();
                }
            }
            WM_DESTROY => {
                let _ = RemoveWindowSubclass(owner, Some(owner_procedure), id);
            }
            _ => {}
        }
        result
    }
}
