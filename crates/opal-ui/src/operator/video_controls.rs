//! The background video in the editors: what plays behind the theme
//! editor's canvas and the song and slides editor's slide, the play/pause
//! control and the time beside it, and the part of the video that plays
//! (its start and end), shared by both editors' Background group.
//!
//! Playing is view state (as the theme editor's transition Play is);
//! changing the start or end is a change to the theme (in the theme
//! editor, undone with its other changes) or to the item
//! (`editor.change_slide`, for the whole item).

use std::path::Path;
use std::time::Duration;

use opal_model::theme::ThemeContent;
use serde_json::{Value, json};
use slint::{ComponentHandle, SharedString};

use super::Operator;
use super::preview::{VideoProblem, VideoSourceKind as Source, Wanted};
use crate::ThemeEditorModel;

/// How often a playing video's picture is drawn again: often enough to
/// look smooth, rarely enough that the outputs keep every frame.
const FRAME_TICK: Duration = Duration::from_millis(40);

/// What plays behind a picture with `content`'s background, from the
/// library at `root`: `Ok(None)` for no video, `Err` for one whose file
/// isn't there. A live feed's camera or stream plays as a video does.
pub(super) fn wanted(content: &ThemeContent, root: Option<&Path>) -> Result<Option<Wanted>, ()> {
    if let Some(feed) = opal_render::background_feed(content) {
        return Ok(Some(Wanted {
            source: match feed {
                opal_render::BackgroundFeed::Device(name) => Source::Camera(name),
                opal_render::BackgroundFeed::Stream(url) => Source::Stream(url),
                opal_render::BackgroundFeed::Ndi(name) => Source::Ndi(name),
            },
            start: None,
            end: None,
            placement: opal_render::background_video_placement(content),
        }));
    }
    let Some(video) = opal_render::background_video(content) else {
        return Ok(None);
    };
    let path = root
        .and_then(|root| opal_render::FolderAssets::new(root).path(&video.asset))
        .filter(|path| path.is_file())
        .ok_or(())?;
    Ok(Some(Wanted {
        source: Source::File(path),
        start: video.start,
        end: video.end,
        placement: opal_render::background_video_placement(content),
    }))
}

/// `video`'s frame at its start, read on a thread of its own (it can take
/// a moment): for a theme's thumbnail. `None` when it can't be read, and
/// for a live feed (no camera opens just for a thumbnail).
pub(super) async fn still_frame(video: &Wanted) -> Option<opal_render::RgbaImage> {
    let (start, _) = opal_model::media::clip_part(video.start, video.end, None);
    let Source::File(path) = &video.source else {
        return None;
    };
    let path = path.clone();
    let (send, read) = tokio::sync::oneshot::channel();
    std::thread::Builder::new()
        .name("opal-ui theme frame".into())
        .spawn(move || {
            let _ = send.send(opal_media::video_frame(
                &path,
                start,
                Duration::from_secs(8),
            ));
        })
        .ok()?;
    read.await.ok().flatten()
}

/// A chosen file's name as the File row shows it: whole when short, else
/// its start and end with "…" between (the end keeps a number or an
/// extension in view).
pub(super) fn shown_name(name: &str) -> String {
    const MOST: usize = 28;
    let count = name.chars().count();
    if count <= MOST {
        return name.to_owned();
    }
    let tail = 12;
    let head: String = name.chars().take(MOST - tail - 1).collect();
    let end: String = name.chars().skip(count - tail).collect();
    format!("{}…{}", head.trim_end(), end.trim_start())
}

/// A time as `m:ss.t`, always with tenths (the position beside the
/// play/pause control).
fn tenths(seconds: f64) -> String {
    let tenths = (seconds.max(0.0) * 10.0).round();
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a clip's length in tenths of a second"
    )]
    let tenths = tenths as u64;
    let (whole, tenth) = (tenths / 10, tenths % 10);
    format!("{}:{:02}.{tenth}", whole / 60, whole % 60)
}

/// A typed start or end: the seconds (`None` for empty), or why not.
fn typed_time(text: &str) -> Result<Option<f64>, ()> {
    match super::media_details::parse_time(text) {
        Some(super::media_details::Typed::Empty) => Ok(None),
        Some(super::media_details::Typed::Seconds(seconds)) => Ok(Some(seconds)),
        None => Err(()),
    }
}

impl Operator {
    /// Plays `content`'s background video behind the editors' pictures (or
    /// stops, without one), opening paused when the system reduces motion,
    /// and keeps the pictures moving while it plays.
    pub(super) fn play_editor_video(&self, content: Option<&ThemeContent>) {
        let root = self
            .library
            .borrow()
            .info()
            .map(|info| std::path::PathBuf::from(info.root));
        let found = content.map_or(Ok(None), |content| wanted(content, root.as_deref()));
        {
            let mut view = self.editor.borrow_mut();
            view.theme_editor.video_missing = found.is_err();
            view.theme_editor
                .previewer
                .set_video(found.ok().flatten(), crate::motion::system_reduces_motion());
        }
        self.show_video_controls();
        self.follow_editor_video();
    }

    /// Plays the background video `item` (a song or slides in the editor)
    /// shows with: its theme's, or one the whole item chooses. A video
    /// chosen for one section or slide doesn't play, as on the screens.
    pub(super) fn play_item_video(&self, item: &opal_model::Item) {
        let content = {
            let view = self.editor.borrow();
            view.theme.as_ref().and_then(|(theme, _)| {
                let mut content = crate::editing::theme::content(theme)?.clone();
                if let Some(change) = item
                    .theme
                    .as_ref()
                    .and_then(|t| t.overrides.background.as_ref())
                {
                    opal_model::theme::edit::apply_background_change(&mut content, change);
                }
                Some(content)
            })
        };
        self.play_editor_video(content.as_ref());
    }

    /// Stops the editors' video and animated gradient ticks (the editor closed or hid).
    pub(super) fn stop_editor_video(&self) {
        let mut view = self.editor.borrow_mut();
        view.theme_editor.previewer.set_video(None, false);
        view.theme_editor.previewer.clear_animated_gradients();
        self.video_timer.stop();
    }

    /// Draws the pictures again with each new frame while a video or animated
    /// gradient plays.
    pub(super) fn follow_editor_video(&self) {
        let playing = {
            let view = self.editor.borrow();
            let previewer = &view.theme_editor.previewer;
            previewer.video_state().is_some()
                || (previewer.has_animated_gradient() && !crate::motion::system_reduces_motion())
        };
        if !playing {
            self.video_timer.stop();
            return;
        }
        if self.video_timer.running() {
            return;
        }
        let weak = self.this.clone();
        self.video_timer
            .start(slint::TimerMode::Repeated, FRAME_TICK, move || {
                opal_crash::guard(|| {
                    if let Some(operator) = weak.upgrade() {
                        operator.editor_video_tick();
                    }
                });
            });
    }

    fn editor_video_tick(&self) {
        if !self.editor.borrow().window_shown {
            self.stop_editor_video();
            return;
        }
        let (canvas, slide) = self.editor.borrow_mut().theme_editor.previewer.video_tick();
        if let Some(canvas) = canvas {
            self.editor_window
                .global::<ThemeEditorModel<'_>>()
                .set_canvas(canvas);
        }
        if let Some(slide) = slide {
            let model = self.editor_model();
            model.set_slide_picture(slide);
            model.set_has_slide_picture(true);
        }
        self.show_video_controls();
    }

    /// Shows where the video is, and whether it can play.
    pub(super) fn show_video_controls(&self) {
        let model = self.editor_window.global::<ThemeEditorModel<'_>>();
        let (state, missing) = {
            let view = self.editor.borrow();
            (
                view.theme_editor.previewer.video_state(),
                view.theme_editor.video_missing,
            )
        };
        // No video to show: said over the picture. A start or end the
        // clip can't keep: said under the fields.
        let problem = if missing {
            Some("editor-video-missing")
        } else {
            state
                .as_ref()
                .and_then(|s| s.problem.map(VideoProblem::fluent))
        };
        let camera = state
            .as_ref()
            .and_then(|s| s.camera.clone())
            .unwrap_or_default();
        let caution = state
            .as_ref()
            .filter(|s| s.problem.is_none() && !missing)
            .and_then(|s| s.caution);
        model.set_video_caution(
            caution.map_or_else(SharedString::new, |id| self.text.text(id).into()),
        );
        // A live feed has nothing to pause.
        model.set_video_can_play(
            state
                .as_ref()
                .is_some_and(|s| s.problem.is_none() && !s.feed),
        );
        model.set_video_paused(
            state
                .as_ref()
                .is_none_or(|s| s.paused || s.problem.is_some()),
        );
        // A live feed has no time to show.
        model.set_video_time(
            state
                .as_ref()
                .filter(|s| s.problem.is_none() && !s.feed)
                .and_then(|s| s.position.map(|at| (at, s.length)))
                .map_or_else(SharedString::new, |(at, length)| {
                    match length {
                        Some(length) => format!("{} / {}", tenths(at), tenths(length)),
                        None => tenths(at),
                    }
                    .into()
                }),
        );
        model.set_video_length(
            state
                .as_ref()
                .and_then(|s| s.length)
                .map_or_else(SharedString::new, |l| tenths(l).into()),
        );
        model.set_video_note(problem.map_or_else(SharedString::new, |id| {
            self.text.text_with(id, &[("name", camera.as_str())]).into()
        }));
    }

    /// Plays the editors' video on, or pauses it on its frame.
    pub(super) fn toggle_editor_video(&self) {
        {
            let mut view = self.editor.borrow_mut();
            let previewer = &mut view.theme_editor.previewer;
            let paused = previewer.video_state().is_none_or(|s| s.paused);
            previewer.set_video_paused(!paused);
        }
        self.show_video_controls();
        self.follow_editor_video();
    }

    /// The clip's length, once known.
    fn video_length(&self) -> Option<f64> {
        self.editor
            .borrow()
            .theme_editor
            .previewer
            .video_state()
            .and_then(|s| s.length)
    }

    /// A typed start or end checked against the other and the clip: the
    /// change to make (`{"start": 2.5}`, or null to clear it), or the
    /// message saying what is wrong.
    pub(super) fn video_part_change(
        &self,
        key: &str,
        text: &str,
        (start, end): (Option<f64>, Option<f64>),
    ) -> Result<Value, String> {
        let time = typed_time(text).map_err(|()| self.text.text("media-details-time-problem"))?;
        // Past the clip's length: its length.
        let time = time.map(|t| self.video_length().map_or(t, |length| t.min(length)));
        let (start, end) = if key == "start" {
            (time, end)
        } else {
            (start, time)
        };
        if let (Some(start), Some(end)) = (start, end)
            && end <= start
        {
            return Err(self.text.text("media-details-order-problem"));
        }
        let value = if key == "start" {
            start.filter(|s| *s > 0.0)
        } else {
            end
        };
        Ok(json!({ key: value }))
    }
}

/// A live feed background's name: its camera, stream address or NDI
/// source. `None` for any other background.
pub(super) fn feed_name(background: &opal_model::theme::edit::Background) -> Option<String> {
    (background.kind == opal_model::theme::edit::BackgroundKind::Feed)
        .then(|| {
            background
                .device
                .clone()
                .or_else(|| background.url.clone())
                .or_else(|| background.ndi.clone())
        })
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_show_tenths() {
        assert_eq!(tenths(0.0), "0:00.0");
        assert_eq!(tenths(7.24), "0:07.2");
        assert_eq!(tenths(90.0), "1:30.0");
        assert_eq!(typed_time(""), Ok(None));
        assert_eq!(typed_time("1:02.5"), Ok(Some(62.5)));
        assert_eq!(typed_time("soon"), Err(()));
    }

    #[test]
    fn long_names_keep_both_ends() {
        assert_eq!(shown_name("Sunrise"), "Sunrise");
        let long = "Harvest festival welcome loop, wide version 2026.mp4";
        let shown = shown_name(long);
        assert!(shown.starts_with("Harvest fest") && shown.ends_with("2026.mp4"));
        assert!(shown.contains('…') && shown.chars().count() <= 28);
    }
}
