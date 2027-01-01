//! The SongSelect window (Songs › New › From SongSelect…): CCLI's site in a
//! window of its own, under a bar of Opal's. The user signs in and downloads
//! songs there as they would in a browser; on a song's page the bar says how
//! to download it. Each download is imported into the library
//! (`library.import`), and the bar says how that went.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use opal_api::{Event, ImportFiles};
use opal_web::songselect::{Area, SongSelect, is_song_page};
use slint::ComponentHandle;

use super::{Operator, spawn};
use crate::wgpu_bridge;
use crate::{DownloadHint, SongSelectModel, SongSelectWindow};

/// How often the page's address is checked, to show or hide the hint: the
/// site moves between pages without loading new ones, so no event says so.
const WATCH_TIME: Duration = Duration::from_millis(400);

/// How often, and how many times, to look for the window the system makes
/// for the SongSelect window after it is shown.
const ATTACH_TIME: Duration = Duration::from_millis(16);
const ATTACH_TRIES: u32 = 120;

/// The open SongSelect window.
pub(super) struct SongSelectView {
    window: SongSelectWindow,
    page: Rc<RefCell<Option<SongSelect>>>,
    watch: slint::Timer,
    result_timer: slint::Timer,
}

impl Operator {
    /// Opens the SongSelect window, or brings it to the front.
    pub(super) fn open_songselect(&self) {
        if let Some(view) = &*self.songselect.borrow() {
            wgpu_bridge::raise(view.window.window());
            return;
        }
        if let Err(message) = self.make_songselect() {
            eprintln!("[opal-ui] the SongSelect window can't be opened: {message}");
            self.show_message(&self.text.text("songselect-unavailable"), true);
        }
    }

    fn make_songselect(&self) -> Result<(), String> {
        if !opal_web::AVAILABLE {
            return Err("web pages can't be shown on this system".into());
        }
        let folder = opal_dirs::cache_dir()
            .map(|dir| dir.join("songselect"))
            .ok_or("there is no cache folder")?;
        // `OPAL_SONGSELECT_URL` points it elsewhere, for testing.
        let url = std::env::var("OPAL_SONGSELECT_URL")
            .unwrap_or_else(|_| opal_web::songselect::SONGSELECT_URL.to_owned());

        let window = SongSelectWindow::new().map_err(|e| e.to_string())?;
        window
            .global::<crate::TypeScale<'_>>()
            .set_family(crate::interface_font().into());
        self.set_songselect_texts(&window);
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

        let page = Rc::new(RefCell::new(None));
        self.connect_songselect(&window, &page);
        let view = SongSelectView {
            window,
            page,
            watch: slint::Timer::default(),
            result_timer: slint::Timer::default(),
        };
        self.attach_songselect_page(&view, url, folder);
        *self.songselect.borrow_mut() = Some(view);
        Ok(())
    }

    /// Lays the page into the window once the system has made the window,
    /// which Slint does just after it is shown, then watches its address.
    fn attach_songselect_page(&self, view: &SongSelectView, url: String, folder: PathBuf) {
        let weak = view.window.as_weak();
        let page = Rc::clone(&view.page);
        let this = self.this.clone();
        let tries = std::cell::Cell::new(0_u32);
        let start = Rc::new(RefCell::new(Some((url, folder))));
        view.watch
            .start(slint::TimerMode::Repeated, ATTACH_TIME, move || {
                opal_crash::guard(|| {
                    let (Some(window), Some(operator)) = (weak.upgrade(), this.upgrade()) else {
                        return;
                    };
                    let Some((url, folder)) = start.borrow_mut().take() else {
                        return;
                    };
                    let (downloads, mut downloaded) =
                        tokio::sync::mpsc::unbounded_channel::<PathBuf>();
                    let opened = wgpu_bridge::with_native_window(window.window(), |native| {
                        SongSelect::open(
                            native,
                            page_area(&window),
                            &url,
                            folder.clone(),
                            move |path| {
                                let _ = downloads.send(path);
                            },
                        )
                    });
                    match opened {
                        Some(Ok(opened)) => {
                            *page.borrow_mut() = Some(opened);
                            spawn({
                                let operator = Rc::clone(&operator);
                                async move {
                                    while let Some(path) = downloaded.recv().await {
                                        operator.import_download(path).await;
                                    }
                                }
                            });
                            // The timer now watches the address instead.
                            slint::Timer::single_shot(Duration::ZERO, move || {
                                opal_crash::guard(|| {
                                    operator.watch_songselect();
                                });
                            });
                        }
                        None if tries.get() < ATTACH_TRIES => {
                            tries.set(tries.get() + 1);
                            *start.borrow_mut() = Some((url, folder));
                        }
                        failed => {
                            let message = match failed {
                                Some(Err(message)) => message,
                                _ => "the window was never made".to_owned(),
                            };
                            eprintln!("[opal-ui] the SongSelect page can't be shown: {message}");
                            slint::Timer::single_shot(Duration::ZERO, move || {
                                opal_crash::guard(|| {
                                    operator.close_songselect();
                                    operator.show_message(
                                        &operator.text.text("songselect-unavailable"),
                                        true,
                                    );
                                });
                            });
                        }
                    }
                });
            });
    }

    fn set_songselect_texts(&self, window: &SongSelectWindow) {
        let text = &self.text;
        let model = window.global::<SongSelectModel<'_>>();
        model.set_window_title(text.text("songselect-window-title").into());
        model.set_export_hint(download_hint(text, "songselect-export-hint"));
        model.set_download_hint(download_hint(text, "songselect-download-hint"));
        let fluent = self.fluent_texts();
        {
            use crate::{
                ColourTools, ComboTools, FieldEdit, FieldRun, FieldTextTools, GalleryItem,
                GalleryTools, HelpTips, InfoBarText, MenuChoice, Menus, ParsedColour, TagTools,
                TemplateToken, TimeFields, ToggleText,
            };
            opal_fluent::install!(*window, fluent, opal_crash::guard);
            window.global::<Menus<'_>>().set_own(crate::OWN_MENUS);
        }
    }

    /// Keeps the page under the bar, and closes the window.
    fn connect_songselect(
        &self,
        window: &SongSelectWindow,
        page: &Rc<RefCell<Option<SongSelect>>>,
    ) {
        let model = window.global::<SongSelectModel<'_>>();
        let weak = window.as_weak();
        let placed = Rc::clone(page);
        model.on_layout_changed(move || {
            opal_crash::guard(|| {
                if let (Some(window), Some(page)) = (weak.upgrade(), &*placed.borrow()) {
                    page.place(page_area(&window));
                }
            });
        });
        let weak = window.as_weak();
        model.on_dismiss_result(move || {
            opal_crash::guard(|| {
                if let Some(window) = weak.upgrade() {
                    window
                        .global::<SongSelectModel<'_>>()
                        .set_result(slint::SharedString::new());
                }
            });
        });
        let this = self.this.clone();
        window.window().on_close_requested(move || {
            opal_crash::guard(|| {
                if let Some(operator) = this.upgrade() {
                    operator.close_songselect();
                }
                slint::CloseRequestResponse::HideWindow
            })
        });
    }

    /// Shows the hint on a song's page, and only there.
    fn watch_songselect(&self) {
        let songselect = self.songselect.borrow();
        let Some(view) = &*songselect else { return };
        let weak = view.window.as_weak();
        let page = Rc::clone(&view.page);
        view.watch
            .start(slint::TimerMode::Repeated, WATCH_TIME, move || {
                opal_crash::guard(|| {
                    let Some(window) = weak.upgrade() else { return };
                    let on_song = page
                        .borrow()
                        .as_ref()
                        .and_then(SongSelect::url)
                        .is_some_and(|url| is_song_page(&url));
                    let model = window.global::<SongSelectModel<'_>>();
                    model.set_on_song(on_song);
                });
            });
    }

    /// Closes the page at once (so it stops loading and plays nothing),
    /// and lets the window go once its close has been handled.
    fn close_songselect(&self) {
        let Some(view) = self.songselect.borrow_mut().take() else {
            return;
        };
        view.watch.stop();
        view.result_timer.stop();
        view.page.borrow_mut().take();
        wgpu_bridge::before_surface_change();
        slint::Timer::single_shot(Duration::ZERO, move || opal_crash::guard(|| drop(view)));
    }

    /// Imports one SongSelect download and says what came in.
    async fn import_download(&self, path: PathBuf) {
        let imported = self
            .core
            .dispatch(ImportFiles {
                path: path.to_string_lossy().into_owned(),
                format: None,
            })
            .await;
        // The download has done its job either way.
        let _ = std::fs::remove_file(&path);
        match imported {
            Ok(receipt) => {
                let titles: Vec<&str> = receipt
                    .events
                    .iter()
                    .filter_map(|event| match event {
                        Event::LibraryItemAdded { kind, title, .. } if kind == "song" => {
                            Some(title.as_str())
                        }
                        _ => None,
                    })
                    .collect();
                let message = match titles.as_slice() {
                    [] => self.text.text("songselect-nothing-imported"),
                    [title] => self
                        .text
                        .text_with("songselect-imported", &[("title", title)]),
                    more => self.text.text_with(
                        "songselect-imported-several",
                        &[("count", &more.len().to_string())],
                    ),
                };
                self.show_songselect_result(&message, titles.is_empty());
            }
            Err(error) => {
                self.show_songselect_result(&crate::text::error(&self.text, &error), true);
            }
        }
    }

    /// Says how an import went in the SongSelect window's bar, where the
    /// user is: a success goes after a while, an error stays until it is
    /// dismissed. With the window closed, the main window says it.
    fn show_songselect_result(&self, message: &str, is_error: bool) {
        let songselect = self.songselect.borrow();
        let Some(view) = &*songselect else {
            drop(songselect);
            self.show_message(message, is_error);
            return;
        };
        let model = view.window.global::<SongSelectModel<'_>>();
        model.set_result(message.into());
        model.set_result_is_error(is_error);
        if is_error {
            view.result_timer.stop();
            return;
        }
        let weak = view.window.as_weak();
        view.result_timer.start(
            slint::TimerMode::SingleShot,
            self.message_time(),
            move || {
                opal_crash::guard(|| {
                    if let Some(window) = weak.upgrade() {
                        window
                            .global::<SongSelectModel<'_>>()
                            .set_result(slint::SharedString::new());
                    }
                });
            },
        );
    }
}

/// The hint `id`, cut where its two icons are drawn.
fn download_hint(text: &opal_i18n::Localiser, id: &str) -> DownloadHint {
    // A character no translation would hold, standing in for an icon.
    const ICON: &str = "\u{fffc}";
    let whole = text.text_with(id, &[("lyrics", ICON), ("button", ICON)]);
    // The bar spaces the icons from the text itself.
    let mut pieces = whole.splitn(3, ICON).map(|piece| piece.trim().into());
    DownloadHint {
        before: pieces.next().unwrap_or_default(),
        middle: pieces.next().unwrap_or_default(),
        after: pieces.next().unwrap_or_default(),
        spoken: whole.replace(&format!(" {ICON}"), "").into(),
    }
}

/// Where the page goes in `window`: everything under the bar.
fn page_area(window: &SongSelectWindow) -> Area {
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

#[cfg(test)]
mod tests {
    use super::download_hint;

    /// The icons stand between the pieces of text, and screen readers hear
    /// the hint without them.
    #[test]
    fn the_hint_is_cut_at_its_icons() {
        let text = crate::text::localiser();
        let hint = download_hint(&text, "songselect-export-hint");
        assert_eq!(hint.before, "To import this song, choose");
        assert_eq!(hint.middle, "Lyrics › Export");
        assert_eq!(hint.after, "› Download");
        assert_eq!(
            hint.spoken,
            "To import this song, choose Lyrics › Export › Download"
        );
        let hint = download_hint(&text, "songselect-download-hint");
        assert_eq!(hint.middle, "Lyrics › Download");
        assert_eq!(hint.after, "");
    }
}
