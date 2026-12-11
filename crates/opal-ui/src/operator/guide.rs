//! The user guide's window (`app.open_user_guide`: Help › User guide, F1,
//! the palette and MCP alike). The core writes the guide's pages and
//! decides which to show; the files port ([`crate::pickers::SystemFiles`])
//! hands that page here, on the window thread, and it is shown in a web
//! view under a strip with Back and Forward. Links to other sites open in
//! the computer's browser. Where there is no web view (Linux, for now),
//! the files port opens the page in the browser instead.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::time::Duration;

use opal_web::guide::{Area, GuideView};
use slint::ComponentHandle;

use super::Operator;
use crate::wgpu_bridge;
use crate::{GuideModel, GuideWindow};

/// How often Back and Forward check whether there is anywhere to go: a
/// link followed in the page says nothing to Opal.
const WATCH_TIME: Duration = Duration::from_millis(250);

/// How often, and how many times, to look for the window the system makes
/// for the guide's window after it is shown.
const ATTACH_TIME: Duration = Duration::from_millis(16);
const ATTACH_TRIES: u32 = 120;

/// How long the first page has to finish loading before the guide opens
/// in the browser instead.
const LOAD_TIME: Duration = Duration::from_secs(6);

thread_local! {
    /// The operator window that shows the guide, for the files port to
    /// reach from the core's thread.
    static HOST: RefCell<Weak<Operator>> = const { RefCell::new(Weak::new()) };
}

/// The open guide window.
pub(super) struct GuideWindowView {
    window: GuideWindow,
    page: Rc<RefCell<Option<GuideView>>>,
    /// The page to go to once the view is made.
    waiting: Rc<RefCell<Option<PathBuf>>>,
    timer: slint::Timer,
}

/// Shows the guide's `page` in the guide window, opening it or bringing it
/// to the front. Runs on the window thread; without an operator window
/// (or a web view), the page opens in the browser.
pub(crate) fn show_user_guide(page: PathBuf) {
    match HOST.with_borrow(Weak::upgrade) {
        Some(operator) => operator.show_guide_page(page),
        None => {
            if let Err(message) = crate::pickers::open_in_system(&page) {
                eprintln!("[opal-ui] the user guide can't be opened: {message}");
            }
        }
    }
}

impl Operator {
    /// Makes this window the one that shows the user guide.
    pub(super) fn host_user_guide(&self) {
        HOST.with_borrow_mut(|host| host.clone_from(&self.this));
    }

    fn show_guide_page(&self, page: PathBuf) {
        if let Some(view) = &*self.guide.borrow() {
            wgpu_bridge::raise(view.window.window());
            match &*view.page.borrow() {
                Some(shown) => {
                    shown.show(&page);
                    shown.focus();
                }
                None => *view.waiting.borrow_mut() = Some(page),
            }
            return;
        }
        if let Err(message) = self.make_guide(page.clone()) {
            eprintln!("[opal-ui] the user guide window can't be opened: {message}");
            self.close_guide();
            if let Err(message) = crate::pickers::open_in_system(&page) {
                eprintln!("[opal-ui] the user guide can't be opened: {message}");
            }
        }
    }

    fn make_guide(&self, page: PathBuf) -> Result<(), String> {
        if !opal_web::AVAILABLE {
            return Err("web pages can't be shown on this system".into());
        }
        let window = GuideWindow::new().map_err(|e| e.to_string())?;
        window
            .global::<crate::TypeScale<'_>>()
            .set_family(crate::interface_font().into());
        let model = window.global::<GuideModel<'_>>();
        model.set_window_title(self.text.text("guide-title").into());
        model.set_back_label(self.text.text("guide-back").into());
        model.set_forward_label(self.text.text("guide-forward").into());
        model.set_browser_label(self.text.text("guide-open-in-browser").into());
        let scheme = self
            .window
            .global::<crate::Palette<'_>>()
            .get_color_scheme();
        window
            .global::<crate::Palette<'_>>()
            .set_color_scheme(scheme);
        wgpu_bridge::before_surface_change();
        window.show().map_err(|e| e.to_string())?;
        super::colour_taskbar_icon(&window);
        wgpu_bridge::follow_appearance(window.window(), scheme_dark(scheme));

        let view = GuideWindowView {
            window,
            page: Rc::default(),
            waiting: Rc::new(RefCell::new(Some(page))),
            timer: slint::Timer::default(),
        };
        self.connect_guide(&view);
        self.attach_guide_page(&view);
        *self.guide.borrow_mut() = Some(view);
        Ok(())
    }

    /// Lays the page into the window once the system has made the window,
    /// which Slint does just after it is shown, then keeps Back and Forward
    /// up to date.
    fn attach_guide_page(&self, view: &GuideWindowView) {
        let weak = view.window.as_weak();
        let page = Rc::clone(&view.page);
        let waiting = Rc::clone(&view.waiting);
        let this = self.this.clone();
        let tries = std::cell::Cell::new(0_u32);
        view.timer
            .start(slint::TimerMode::Repeated, ATTACH_TIME, move || {
                let (Some(window), Some(operator)) = (weak.upgrade(), this.upgrade()) else {
                    return;
                };
                if page.borrow().is_some() {
                    return;
                }
                let Some(first) = waiting.borrow_mut().take() else {
                    return;
                };
                let dark = scheme_dark(window.global::<crate::Palette<'_>>().get_color_scheme());
                // Its title bar too, now that the system has made it.
                wgpu_bridge::follow_appearance(window.window(), dark);
                let opened = wgpu_bridge::with_native_window(window.window(), |native| {
                    GuideView::open(native, page_area(&window), &first, dark, |url| {
                        if let Err(message) = crate::pickers::open_in_system(Path::new(&url)) {
                            eprintln!("[opal-ui] the link can't be opened: {message}");
                        }
                    })
                });
                match opened {
                    Some(Ok(opened)) => {
                        opened.focus();
                        *page.borrow_mut() = Some(opened);
                        let waited = Rc::clone(&operator);
                        slint::Timer::single_shot(LOAD_TIME, move || {
                            waited.check_guide_loaded(&first);
                        });
                        // The timer now watches Back and Forward instead.
                        slint::Timer::single_shot(Duration::ZERO, move || {
                            operator.watch_guide();
                        });
                    }
                    None if tries.get() < ATTACH_TRIES => {
                        tries.set(tries.get() + 1);
                        *waiting.borrow_mut() = Some(first);
                    }
                    failed => {
                        let message = match failed {
                            Some(Err(message)) => message,
                            _ => "the window was never made".to_owned(),
                        };
                        eprintln!("[opal-ui] the user guide can't be shown: {message}");
                        slint::Timer::single_shot(Duration::ZERO, move || {
                            operator.close_guide();
                            if let Err(message) = crate::pickers::open_in_system(&first) {
                                eprintln!("[opal-ui] the user guide can't be opened: {message}");
                            }
                        });
                    }
                }
            });
    }

    /// Back and Forward, the page's place, and closing the window.
    fn connect_guide(&self, view: &GuideWindowView) {
        let model = view.window.global::<GuideModel<'_>>();
        let weak = view.window.as_weak();
        let placed = Rc::clone(&view.page);
        model.on_layout_changed(move || {
            if let (Some(window), Some(page)) = (weak.upgrade(), &*placed.borrow()) {
                page.place(page_area(&window));
            }
        });
        let page = Rc::clone(&view.page);
        model.on_back(move || {
            if let Some(page) = &*page.borrow() {
                page.back();
            }
        });
        let page = Rc::clone(&view.page);
        model.on_forward(move || {
            if let Some(page) = &*page.borrow() {
                page.forward();
            }
        });
        let page = Rc::clone(&view.page);
        let this = self.this.clone();
        model.on_open_in_browser(move || {
            let topic = page.borrow().as_ref().and_then(GuideView::topic);
            if let Some(operator) = this.upgrade() {
                operator.dispatch(
                    opal_api::OpenUserGuide {
                        topic,
                        in_browser: true,
                    }
                    .into(),
                );
            }
        });
        let this = self.this.clone();
        view.window.window().on_close_requested(move || {
            if let Some(operator) = this.upgrade() {
                operator.close_guide();
            }
            slint::CloseRequestResponse::HideWindow
        });
    }

    /// A guide whose first page hasn't loaded yet won't: it closes, and the
    /// page opens in the browser.
    fn check_guide_loaded(&self, first: &Path) {
        let loaded = self
            .guide
            .borrow()
            .as_ref()
            .is_none_or(|view| view.page.borrow().as_ref().is_none_or(GuideView::loaded));
        if loaded {
            return;
        }
        eprintln!("[opal-ui] the user guide didn't load in its window; opening it in the browser");
        self.close_guide();
        if let Err(message) = crate::pickers::open_in_system(first) {
            eprintln!("[opal-ui] the user guide can't be opened: {message}");
        }
    }

    /// Turns Back and Forward on when there is somewhere to go.
    fn watch_guide(&self) {
        let guide = self.guide.borrow();
        let Some(view) = &*guide else { return };
        let weak = view.window.as_weak();
        let page = Rc::clone(&view.page);
        let waiting = Rc::clone(&view.waiting);
        view.timer
            .start(slint::TimerMode::Repeated, WATCH_TIME, move || {
                let Some(window) = weak.upgrade() else { return };
                let page = page.borrow();
                let Some(page) = page.as_ref() else { return };
                // A page asked for while the view was being made.
                if let Some(next) = waiting.borrow_mut().take() {
                    page.show(&next);
                }
                let (back, forward) = page.can_go();
                let model = window.global::<GuideModel<'_>>();
                if model.get_can_go_back() != back {
                    model.set_can_go_back(back);
                }
                if model.get_can_go_forward() != forward {
                    model.set_can_go_forward(forward);
                }
            });
    }

    /// Makes the guide window light or dark (`None`: as the computer is),
    /// its page included, if it is open.
    pub(super) fn guide_appearance(&self, scheme: slint::language::ColorScheme) {
        let guide = self.guide.borrow();
        let Some(view) = &*guide else { return };
        view.window
            .global::<crate::Palette<'_>>()
            .set_color_scheme(scheme);
        wgpu_bridge::follow_appearance(view.window.window(), scheme_dark(scheme));
        if let Some(page) = &*view.page.borrow() {
            page.set_dark(scheme_dark(scheme));
        }
    }

    /// The user guide's window, while it is open (for checking it by
    /// screenshot).
    #[must_use]
    pub fn guide_window(&self) -> Option<GuideWindow> {
        self.guide
            .borrow()
            .as_ref()
            .map(|view| view.window.clone_strong())
    }

    /// Closes the page at once, and lets the window go once its close has
    /// been handled.
    fn close_guide(&self) {
        let Some(view) = self.guide.borrow_mut().take() else {
            return;
        };
        view.timer.stop();
        view.page.borrow_mut().take();
        wgpu_bridge::before_surface_change();
        slint::Timer::single_shot(Duration::ZERO, move || drop(view));
    }
}

/// Whether `scheme` is dark, light (`Some(false)`), or the computer's.
fn scheme_dark(scheme: slint::language::ColorScheme) -> Option<bool> {
    match scheme {
        slint::language::ColorScheme::Dark => Some(true),
        slint::language::ColorScheme::Light => Some(false),
        _ => None,
    }
}

/// Where the page goes in `window`: everything under the strip.
fn page_area(window: &GuideWindow) -> Area {
    let size = window.window().size();
    let scale = window.window().scale_factor();
    let top = (window.get_page_top() * scale).round();
    Area {
        width: size.width,
        // Whole pixels, so the top is never negative or past the bottom.
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "rounded and clamped to the window"
        )]
        top: (top.max(0.0) as u32).min(size.height),
        bottom: size.height,
    }
}
