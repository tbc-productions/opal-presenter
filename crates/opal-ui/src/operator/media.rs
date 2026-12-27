//! The media strips under Live's and Preview's slides: play, pause, start
//! again, a bar to move through a video or sound with the time played and
//! left, loop and stop; where it is heard (to choose another), what plays,
//! and its volume. Live's runs `live.control_media`; Preview's runs
//! `preview.control_media`, for media that plays only for the operator,
//! through the preview sound output. Where each has got comes from `media`
//! in `live.state` and `preview.state`, asked a few times a second while
//! something plays; the Preview panel's moving picture comes from the
//! player through a [`LatestPicture`].

use std::sync::Arc;
use std::time::{Duration, Instant};

use opal_api::{
    Command, ControlMedia, LiveState, MediaAction, MediaProgress, PreviewControlMedia,
    PreviewState, SetSoundOutput, SoundRole,
};
use opal_render::LatestPicture;
use slint::ComponentHandle;

use super::{Operator, spawn};
use crate::{LiveModel, PreviewModel};

/// How often the Preview panel's moving picture is looked at.
const PICTURE_TICK: Duration = Duration::from_millis(40);
/// How many picture ticks between asking where media has got.
const PROGRESS_EVERY: u32 = 6;
/// The least time between volume changes sent while a volume bar is
/// dragged.
const VOLUME_GAP: Duration = Duration::from_millis(100);

/// What the media bars know beyond the models.
#[derive(Default)]
pub(super) struct MediaView {
    /// Where the player puts pictures of the video in Preview.
    picture: Option<Arc<LatestPicture>>,
    /// The last picture change taken from it.
    seen: u64,
    /// Whether the Preview panel shows the video's picture (rather than
    /// the slide's).
    showing_video: bool,
    /// The Preview slide's own picture and shape, to go back to.
    slide: Option<(slint::Image, f32)>,
    /// What has media to follow.
    on: MediaOn,
    /// Ticks since progress was last asked for.
    ticks: u32,
    /// Whether an ask is under way.
    asking: bool,
    /// When a dragged volume was last sent.
    volume_sent: Option<Instant>,
    /// The preview sound output's name, or `None` for the default.
    pub(super) preview_sound: Option<String>,
    /// The live feed in Preview (its device's name, stream's address or
    /// NDI source), while one is there.
    feed: Option<String>,
    /// Whether that feed is an NDI source.
    feed_ndi: bool,
}

/// Whether live media is playing, and Preview holds media.
#[derive(Default, Clone, Copy)]
struct MediaOn {
    live: bool,
    preview: bool,
}

/// The command for a media bar's `action` (as `control-media` numbers
/// them) and `value`: what to do, with its seconds or volume.
fn media_action(action: i32, value: f32) -> Option<(MediaAction, Option<f64>, Option<f64>)> {
    let value = f64::from(value);
    Some(match action {
        0 => (MediaAction::Play, None, None),
        1 => (MediaAction::Pause, None, None),
        2 => (MediaAction::Restart, None, None),
        3 => (MediaAction::Seek, Some(value.max(0.0)), None),
        4 | 5 => (MediaAction::Volume, None, Some(value.clamp(0.0, 1.0))),
        6 => (MediaAction::Stop, None, None),
        7 => (MediaAction::Loop, None, None),
        8 => (MediaAction::Once, None, None),
        _ => return None,
    })
}

impl Operator {
    pub(super) fn set_media_texts(&self) {
        let live = self.window.global::<LiveModel<'_>>();
        let t = |id: &str| -> slint::SharedString { self.text.text(id).into() };
        live.set_position_label(t("media-position"));
        live.set_elapsed_label(t("media-elapsed"));
        live.set_remaining_label(t("media-remaining"));
        live.set_volume_label(t("media-volume"));
    }

    pub(super) fn connect_media(&self) {
        let weak = self.this.clone();
        self.window
            .global::<LiveModel<'_>>()
            .on_control_media(move |action, value| {
                opal_crash::guard(|| {
                    if let Some(operator) = weak.upgrade() {
                        operator.control_media(false, action, value);
                    }
                });
            });
        let weak = self.this.clone();
        self.window
            .global::<PreviewModel<'_>>()
            .on_control_media(move |action, value| {
                opal_crash::guard(|| {
                    if let Some(operator) = weak.upgrade() {
                        operator.control_media(true, action, value);
                    }
                });
            });
        let weak = self.this.clone();
        self.window
            .global::<PreviewModel<'_>>()
            .on_choose_sound(move |choice| {
                opal_crash::guard(|| {
                    if let Some(operator) = weak.upgrade() {
                        operator.choose_preview_sound(choice);
                    }
                });
            });
    }

    /// Runs a media bar's `action`, for Preview's bar or Live's.
    fn control_media(&self, preview: bool, action: i32, value: f32) {
        // While a volume bar is dragged, send only some of its changes.
        if action == 5 {
            let mut media = self.media.borrow_mut();
            if media
                .volume_sent
                .is_some_and(|sent| sent.elapsed() < VOLUME_GAP)
            {
                return;
            }
            media.volume_sent = Some(Instant::now());
        }
        let Some((action, seconds, volume)) = media_action(action, value) else {
            return;
        };
        let command: Command = if preview {
            PreviewControlMedia {
                action,
                seconds,
                volume,
            }
            .into()
        } else {
            ControlMedia {
                action,
                seconds,
                volume,
            }
            .into()
        };
        self.dispatch(command);
    }

    /// Chooses where media in Preview is heard: choice 0 is the computer's
    /// default, then each sound output, as in the Live panel's list.
    pub(super) fn choose_preview_sound(&self, choice: i32) {
        let Ok(choice) = usize::try_from(choice) else {
            return;
        };
        let device = match choice {
            0 => None,
            n => match self.view.borrow().sound_choices.get(n - 1) {
                Some(name) => Some(name.clone()),
                None => return,
            },
        };
        self.dispatch(
            SetSoundOutput {
                device,
                role: SoundRole::Preview,
            }
            .into(),
        );
    }

    /// The preview sound output's place in the Live panel's list of sound
    /// outputs (0 for the computer's default, or one no longer there).
    pub(super) fn preview_sound_choice(&self) -> i32 {
        let chosen = self.media.borrow().preview_sound.clone();
        chosen
            .and_then(|name| {
                self.view
                    .borrow()
                    .sound_choices
                    .iter()
                    .position(|choice| *choice == name)
            })
            .and_then(|place| i32::try_from(place + 1).ok())
            .unwrap_or(0)
    }

    /// Plays the video in Preview in the Preview panel's picture. Set by
    /// the app, which runs the player.
    pub fn set_preview_picture(&self, picture: Arc<LatestPicture>) {
        self.media.borrow_mut().picture = Some(picture);
    }

    /// Shows where the live video, sound or track has got.
    pub(super) fn show_live_media(&self, live: &LiveState) {
        let model = self.window.global::<LiveModel<'_>>();
        show_progress(live.media.as_ref(), |known, seconds, duration, volume| {
            model.set_media_known(known);
            model.set_media_seconds(seconds);
            model.set_media_duration(duration);
            model.set_media_volume(volume);
        });
        model.set_media_looped(live.media.as_ref().is_some_and(|media| media.looped));
        self.loop_bar_sound(false, live.media.is_some());
        let playing = live.track.is_some()
            || live
                .item
                .as_ref()
                .is_some_and(|item| item.plays || item.page_media);
        self.media.borrow_mut().on.live = playing;
        self.follow_media();
    }

    /// Shows the video or sound in Preview: its bar, and where it is heard.
    pub(super) fn show_preview_media(&self, preview: &PreviewState) {
        let model = self.window.global::<PreviewModel<'_>>();
        // A presentation's slide may have a video or sound of its own:
        // its bar shows while the player has it.
        let slides = preview
            .item
            .as_ref()
            .is_some_and(|item| !item.plays && item.pictured.is_some() && item.shown_in.is_none());
        let plays = preview.item.as_ref().is_some_and(|item| item.plays)
            || (slides && preview.media.is_some());
        let feed = preview.item.as_ref().and_then(|item| item.feed.clone());
        model.set_plays(plays);
        show_progress(
            preview.media.as_ref(),
            |known, seconds, duration, volume| {
                model.set_media_known(known);
                model.set_media_seconds(seconds);
                model.set_media_duration(duration);
                model.set_media_volume(volume);
            },
        );
        model.set_media_paused(preview.media.is_some_and(|media| media.paused));
        self.loop_bar_sound(true, preview.media.is_some());
        let went_live = preview.media.is_none()
            && preview.item.as_ref().is_some_and(|item| {
                self.view
                    .borrow()
                    .live
                    .as_ref()
                    .and_then(|live| live.item.as_ref())
                    .is_some_and(|live| live.path == item.path)
            });
        let title = if went_live {
            self.text.text("preview-media-stopped")
        } else {
            preview
                .item
                .as_ref()
                .map_or_else(String::new, |item| item.title.clone())
        };
        model.set_media_title(title.into());
        model.set_sound_index(self.preview_sound_choice());
        // Slides are asked about again, as another may be chosen.
        let follows = plays || slides || (feed.is_some() && !went_live);
        {
            let mut media = self.media.borrow_mut();
            media.on.preview = follows;
            if !follows && media.showing_video {
                media.showing_video = false;
            }
            media.feed.clone_from(&feed);
            media.feed_ndi = preview
                .item
                .as_ref()
                .is_some_and(|item| item.feed_kind == Some(opal_api::FeedKind::Ndi));
        }
        match &feed {
            Some(_) if went_live => self.show_feed_notice(Some("preview-feed-live"), false),
            Some(_) if !self.media.borrow().showing_video => {
                let failed = self
                    .media
                    .borrow()
                    .picture
                    .as_ref()
                    .is_some_and(|picture| picture.failed());
                self.show_feed_failed_or_opening(failed);
            }
            Some(_) => {}
            None => self.show_feed_notice(None, false),
        }
        self.follow_media();
    }

    /// Says over Preview's picture that the live feed there is opening,
    /// or (`failed`) that it couldn't be opened and what to do.
    fn show_feed_failed_or_opening(&self, failed: bool) {
        let Some(feed) = self.media.borrow().feed.clone() else {
            return;
        };
        let ndi = self.media.borrow().feed_ndi;
        let ndi_on = self
            .window
            .global::<crate::SettingsModel<'_>>()
            .get_ndi_on();
        let id = match (failed, feed.as_str()) {
            (true, _) if ndi && !ndi_on => "preview-feed-ndi-off",
            (true, _) if ndi => "preview-feed-failed-ndi",
            (true, "") => "preview-feed-failed-unset",
            (true, address) if address.contains("://") => "preview-feed-failed-stream",
            (true, _) => "preview-feed-failed",
            (false, _) => "preview-feed-opening",
        };
        self.show_feed_notice(Some(id), failed);
    }

    /// Shows message `id` (with the feed's name) over Preview's picture,
    /// or nothing.
    fn show_feed_notice(&self, id: Option<&str>, failed: bool) {
        let model = self.window.global::<PreviewModel<'_>>();
        let feed = self.media.borrow().feed.clone().unwrap_or_default();
        let text = id.map_or_else(String::new, |id| {
            self.text.text_with(id, &[("name", feed.as_str())])
        });
        model.set_feed_notice(text.into());
        model.set_feed_failed(failed);
    }

    /// Shows `picture` (the chosen slide, `None` without one) in the
    /// Preview panel, unless the video in Preview is showing there.
    pub(super) fn show_preview_slide(&self, picture: Option<slint::Image>, aspect: f32) {
        let model = self.window.global::<PreviewModel<'_>>();
        let showing_video = {
            let mut media = self.media.borrow_mut();
            media.slide = picture.clone().map(|picture| (picture, aspect));
            media.showing_video
        };
        if showing_video {
            return;
        }
        model.set_picture_aspect(aspect);
        match picture {
            Some(picture) => {
                model.set_picture(picture);
                model.set_has_picture(true);
            }
            None => model.set_has_picture(false),
        }
    }

    /// Keeps the media bars and the Preview picture moving while anything
    /// plays, and stops when nothing does.
    fn follow_media(&self) {
        let on = {
            let media = self.media.borrow();
            media.on.live || media.on.preview
        };
        if !on {
            self.media_timer.stop();
            return;
        }
        if self.media_timer.running() {
            return;
        }
        let weak = self.this.clone();
        self.media_timer
            .start(slint::TimerMode::Repeated, PICTURE_TICK, move || {
                opal_crash::guard(|| {
                    if let Some(operator) = weak.upgrade() {
                        operator.media_tick();
                    }
                });
            });
    }

    fn media_tick(&self) {
        self.take_preview_picture();
        let ask = {
            let mut media = self.media.borrow_mut();
            media.ticks += 1;
            if media.ticks < PROGRESS_EVERY || media.asking {
                false
            } else {
                media.ticks = 0;
                media.asking = true;
                true
            }
        };
        if ask {
            self.ask_media();
        }
    }

    /// Asks where live and preview media have got, now, and shows it.
    pub(super) fn ask_media(&self) {
        let operator = self.rc();
        let core = self.core.clone();
        spawn(async move {
            let on = operator.media.borrow().on;
            let (live_on, preview_on) = (on.live, on.preview);
            if live_on && let Ok(live) = core.live_state().await {
                operator.show_live_media(&live);
            }
            if preview_on && let Ok(preview) = core.preview_state().await {
                operator.show_preview_media(&preview);
            }
            operator.media.borrow_mut().asking = false;
        });
    }

    /// Shows the newest picture of the video in Preview, or the slide's
    /// picture again once there is none.
    fn take_preview_picture(&self) {
        let changed = {
            let media = self.media.borrow();
            media
                .picture
                .as_ref()
                .and_then(|picture| picture.since(media.seen))
        };
        let Some((seen, image)) = changed else {
            return;
        };
        let model = self.window.global::<PreviewModel<'_>>();
        let mut media = self.media.borrow_mut();
        media.seen = seen;
        match image {
            Some(image) if media.on.preview => {
                let buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
                    &image.pixels,
                    image.width,
                    image.height,
                );
                model.set_picture(slint::Image::from_rgba8(buffer));
                model.set_picture_aspect(super::aspect_ratio(image.width, image.height));
                model.set_has_picture(true);
                let first = !media.showing_video;
                media.showing_video = true;
                let feed = media.feed.is_some();
                drop(media);
                if first && feed {
                    self.show_feed_notice(None, false);
                }
            }
            _ => {
                media.showing_video = false;
                if media.feed.is_some() {
                    let failed = media
                        .picture
                        .as_ref()
                        .is_some_and(|picture| picture.failed());
                    drop(media);
                    self.show_feed_failed_or_opening(failed);
                    media = self.media.borrow_mut();
                }
                match media.slide.clone() {
                    Some((picture, aspect)) => {
                        model.set_picture(picture);
                        model.set_picture_aspect(aspect);
                        model.set_has_picture(true);
                    }
                    None => model.set_has_picture(false),
                }
            }
        }
    }
}

/// Hands a media bar where its media has got: whether that is known,
/// seconds played, how long it plays (0 when not known) and its volume.
#[allow(
    clippy::cast_possible_truncation,
    reason = "seconds and volumes shown on a bar"
)]
fn show_progress(progress: Option<&MediaProgress>, set: impl FnOnce(bool, f32, f32, f32)) {
    match progress {
        Some(progress) => set(
            true,
            progress.seconds as f32,
            progress.duration.unwrap_or(0.0) as f32,
            progress.volume as f32,
        ),
        None => set(false, 0.0, 0.0, 1.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bar_actions_become_commands() {
        assert_eq!(media_action(0, 0.0), Some((MediaAction::Play, None, None)));
        assert_eq!(
            media_action(3, 12.5),
            Some((MediaAction::Seek, Some(12.5), None))
        );
        assert_eq!(
            media_action(4, 1.5),
            Some((MediaAction::Volume, None, Some(1.0)))
        );
        assert_eq!(media_action(9, 0.0), None);
    }
}
