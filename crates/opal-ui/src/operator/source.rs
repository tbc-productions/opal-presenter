//! New › Add a live feed… and Add a web page…: a small dialog for the
//! item's title and where it comes from (`library.add_live_feed`,
//! `library.add_web_page`), in place of the command palette's questions.

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use opal_api::{AddLiveFeed, AddWebPage, ListOutputs};
use opal_render::LatestPicture;
use slint::{ComponentHandle, SharedString};

use super::{Operator, spawn, strings};
use crate::SourceModel;

/// Shows a camera (`true`, by name) or a stream (by address) in a picture,
/// or (`None`) stops. Set by the app, which runs the players.
pub type FeedPreviewer = Rc<dyn Fn(&Arc<LatestPicture>, Option<(bool, String)>)>;

/// The camera or stream shown while a live feed is set up.
#[derive(Default)]
pub(super) struct FeedSetup {
    /// What shows it, once the app has said.
    previewer: Option<FeedPreviewer>,
    /// Where its pictures go.
    picture: Arc<LatestPicture>,
    /// The last picture change taken.
    seen: u64,
    /// What is shown now.
    shown: Option<(bool, String)>,
}

/// How often the picture is looked at while the dialog is open.
const FEED_TICK: Duration = Duration::from_millis(40);
/// How long typing pauses before a stream's address is tried.
const ADDRESS_PAUSE: Duration = Duration::from_millis(700);

impl Operator {
    pub(super) fn set_source_texts(&self) {
        let t = |id: &str| SharedString::from(self.text.text(id));
        let model = self.window.global::<SourceModel<'_>>();
        model.set_title_label(t("editor-title"));
        model.set_source_label(t("source-from"));
        model.set_sources(strings(vec![
            self.text.text("source-camera"),
            self.text.text("source-stream"),
        ]));
        model.set_camera_label(t("source-camera"));
        model.set_no_cameras_text(t("source-no-cameras"));
        model.set_add_text(t("source-add"));
        model.set_cancel_text(t("library-panel-cancel"));
        model.set_preview_label(t("source-preview"));
        model.set_preview_opening_text(t("source-preview-opening"));
        model.set_preview_failed_camera_text(t("source-preview-failed-camera"));
        model.set_preview_failed_stream_text(t("source-preview-failed-stream"));
    }

    /// Lets the dialog show the chosen camera or stream. Set by the app.
    pub fn set_feed_previewer(&self, previewer: FeedPreviewer) {
        self.feed_setup.borrow_mut().previewer = Some(previewer);
    }

    /// Shows what the dialog has chosen now: the camera, or the stream once
    /// its address looks whole; nothing once the dialog closes.
    fn preview_chosen_feed(&self) {
        use slint::Model;
        let model = self.window.global::<SourceModel<'_>>();
        let wanted = if !model.get_open() || !model.get_feed() {
            None
        } else if model.get_source() == 0 {
            usize::try_from(model.get_camera())
                .ok()
                .and_then(|i| model.get_cameras().row_data(i))
                .map(|name| (true, name.to_string()))
        } else {
            let address = model.get_address().trim().to_owned();
            opal_model::media::is_stream_url(&address).then_some((false, address))
        };
        let (previewer, picture) = {
            let mut setup = self.feed_setup.borrow_mut();
            if setup.shown == wanted {
                return;
            }
            setup.shown.clone_from(&wanted);
            (setup.previewer.clone(), setup.picture.clone())
        };
        let Some(previewer) = previewer else {
            model.set_preview_state(0);
            return;
        };
        model.set_has_preview(false);
        model.set_preview_state(i32::from(wanted.is_some()));
        previewer(&picture, wanted.clone());
        if wanted.is_some() {
            let weak = self.this.clone();
            self.feed_timer
                .start(slint::TimerMode::Repeated, FEED_TICK, move || {
                    opal_crash::guard(|| {
                        if let Some(operator) = weak.upgrade() {
                            operator.feed_setup_tick();
                        }
                    });
                });
        } else {
            self.feed_timer.stop();
        }
    }

    /// Shows the newest picture of the camera or stream being set up.
    fn feed_setup_tick(&self) {
        let changed = {
            let setup = self.feed_setup.borrow();
            setup
                .picture
                .since(setup.seen)
                .map(|change| (change, setup.picture.failed()))
        };
        let Some(((seen, image), failed)) = changed else {
            return;
        };
        self.feed_setup.borrow_mut().seen = seen;
        let model = self.window.global::<SourceModel<'_>>();
        if let Some(image) = image {
            let buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
                &image.pixels,
                image.width,
                image.height,
            );
            model.set_preview(slint::Image::from_rgba8(buffer));
            model.set_preview_aspect(super::aspect_ratio(image.width, image.height));
            model.set_has_preview(true);
            model.set_preview_state(2);
        } else {
            model.set_has_preview(false);
            if failed {
                model.set_preview_state(3);
            }
        }
    }

    pub(super) fn connect_source(&self) {
        let model = self.window.global::<SourceModel<'_>>();
        let weak = self.this.clone();
        model.on_accepted(move || {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade() {
                    operator.add_source();
                }
            });
        });
        let weak = self.this.clone();
        model.on_cancelled(move || {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade() {
                    operator.window.global::<SourceModel<'_>>().set_open(false);
                    operator.preview_chosen_feed();
                }
            });
        });
        let weak = self.this.clone();
        model.on_feed_changed(move || {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade() {
                    operator.preview_chosen_feed();
                }
            });
        });
        // A stream's address is tried once typing pauses.
        let weak = self.this.clone();
        model.on_address_edited(move || {
            opal_crash::guard(|| {
                let Some(operator) = weak.upgrade() else {
                    return;
                };
                let weak = operator.this.clone();
                slint::Timer::single_shot(ADDRESS_PAUSE, move || {
                    opal_crash::guard(|| {
                        if let Some(operator) = weak.upgrade() {
                            operator.preview_chosen_feed();
                        }
                    });
                });
            });
        });
    }

    /// Opens the dialog for a live feed (`feed`) or a web page.
    pub(super) fn open_source(&self, feed: bool) {
        let text = &self.text;
        let model = self.window.global::<SourceModel<'_>>();
        model.set_feed(feed);
        model.set_heading(
            text.text(if feed {
                "command-library-add-live-feed"
            } else {
                "command-library-add-web-page"
            })
            .into(),
        );
        model.set_title(
            text.text(if feed {
                "source-feed-title"
            } else {
                "source-page-title"
            })
            .into(),
        );
        model.set_address(SharedString::new());
        model.set_problem(SharedString::new());
        model.set_source(0);
        model.set_camera(0);
        model.set_address_label(
            text.text(if feed {
                "source-stream-address"
            } else {
                "source-page-address"
            })
            .into(),
        );
        model.set_address_placeholder(
            (if feed {
                "srt://… rtmp://… rtsp://…"
            } else {
                "https://…"
            })
            .into(),
        );
        model.set_cameras(strings(Vec::new()));
        model.set_open(true);
        if feed {
            let operator = self.rc();
            spawn(async move {
                let cameras = operator
                    .core
                    .ask(ListOutputs {})
                    .await
                    .map_or_else(|_| Vec::new(), |list| list.cameras);
                operator
                    .window
                    .global::<SourceModel<'_>>()
                    .set_cameras(strings(cameras));
                operator.preview_chosen_feed();
            });
        }
    }

    /// Add: makes the item, then chooses it in its tab.
    fn add_source(&self) {
        use slint::Model;
        let model = self.window.global::<SourceModel<'_>>();
        let title = model.get_title().trim().to_owned();
        let address = model.get_address().trim().to_owned();
        let feed = model.get_feed();
        let command: opal_api::Command = if feed {
            let camera = (model.get_source() == 0)
                .then(|| {
                    usize::try_from(model.get_camera())
                        .ok()
                        .and_then(|i| model.get_cameras().row_data(i))
                        .map(|name| name.to_string())
                })
                .flatten();
            AddLiveFeed {
                title,
                url: camera.is_none().then_some(address),
                camera,
            }
            .into()
        } else {
            AddWebPage {
                title,
                url: address,
            }
            .into()
        };
        let operator = self.rc();
        spawn(async move {
            match operator.core.dispatch(command).await {
                Ok(receipt) => {
                    operator.window.global::<SourceModel<'_>>().set_open(false);
                    operator.preview_chosen_feed();
                    if let Some(id) = super::library::added(&receipt.events) {
                        operator.select_id(if feed { "camera" } else { "web" }, id);
                    }
                }
                Err(error) => {
                    let message = crate::text::error(&operator.text, &error);
                    operator
                        .window
                        .global::<SourceModel<'_>>()
                        .set_problem(message.into());
                }
            }
        });
    }
}
