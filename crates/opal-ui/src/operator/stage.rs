//! The Preview panel: what goes live next, from `preview.state`, with a
//! picture of the chosen slide drawn as the main output would draw it.
//! Changed with the `preview.*` commands.

use opal_api::{Command, GoLive, PreviewGoToSlide, PreviewState};
use slint::{ComponentHandle, ModelRc};

use super::{Operator, spawn};
use crate::{LiveModel, PreviewModel};

/// What the Preview panel knows beyond its model.
#[derive(Default)]
pub(super) struct PreviewView {
    /// The first frame of the background video last shown in Preview,
    /// kept so moving between slides doesn't read it again.
    pub video_still: Option<(
        super::preview::Wanted,
        std::sync::Arc<opal_render::RgbaImage>,
    )>,
    /// The library item in Preview, if it is one.
    library_item: Option<String>,
    /// Whether it was put in Preview from the library (not the service).
    from_library: bool,
    /// The service entry in Preview, if it came from one.
    pub entry: Option<String>,
    /// Whether a double click has added it to the service already.
    added: bool,
}

impl Operator {
    pub(super) fn set_preview_texts(&self) {
        let model = self.window.global::<PreviewModel<'_>>();
        let t = |id: &str| -> slint::SharedString { self.text.text(id).into() };
        model.set_go_live_text(t("preview-go-live"));
        model.set_slides_label(t("preview-slides"));
        model.set_empty_label(t("preview-panel-empty"));
        model.set_loading_label(t("slides-loading"));
        model.set_picture_label(t("preview-picture"));
        model.set_edit_text(t("preview-edit"));
        model.set_add_text(t("preview-add-to-service"));
    }

    pub(super) fn connect_preview(&self) {
        let weak = self.this.clone();
        let with = move |f: &dyn Fn(&Operator)| {
            if let Some(operator) = weak.upgrade() {
                f(&operator);
            }
        };
        let model = self.window.global::<PreviewModel<'_>>();
        {
            let with = with.clone();
            model.on_select(move |index| {
                opal_crash::guard(|| {
                    if let Ok(index) = usize::try_from(index) {
                        with(&|o| {
                            o.dispatch(Command::PreviewGoToSlide(PreviewGoToSlide { index }));
                        });
                    }
                });
            });
        }
        {
            let with = with.clone();
            model.on_thumbnail_wanted(move |index| {
                opal_crash::guard(|| {
                    if let Ok(index) = usize::try_from(index) {
                        with(&|o| {
                            o.slide_thumbnail_wanted(super::thumbs::SlideList::Preview, index);
                        });
                    }
                });
            });
        }
        {
            let with = with.clone();
            model.on_activate(move |index| {
                opal_crash::guard(|| {
                    if let Ok(index) = usize::try_from(index) {
                        with(&|o| o.preview_double_clicked(index));
                    }
                });
            });
        }
        {
            let with = with.clone();
            model.on_edit(move || {
                opal_crash::guard(|| {
                    with(&|o| {
                        if let Some(id) = o.previewed_item() {
                            o.dispatch(opal_api::OpenEditor { id, entry: None }.into());
                        }
                    });
                });
            });
        }
        {
            let with = with.clone();
            let with_notes = with.clone();
            model.on_toggle_notes(move || {
                opal_crash::guard(|| {
                    with_notes(&|o| o.dispatch(opal_api::ShowPreviewNotes { on: None }.into()));
                });
            });
            model.on_toggle_timings(move || {
                opal_crash::guard(|| {
                    with(&|o| o.dispatch(opal_api::PlayPreviewTimings { on: None }.into()));
                });
            });
        }
        {
            let with = with.clone();
            model.on_add_to_service(move || {
                opal_crash::guard(|| {
                    with(&|o| {
                        if let Some(id) = o.previewed_item() {
                            o.add_to_service(id);
                        }
                    });
                });
            });
        }
        model.on_go_live(move || opal_crash::guard(|| with(&|o| o.preview_go_live(None))));
    }

    /// The presentation `id`, whose file was saved again in its app, is
    /// read again into Preview if it is what Preview shows from the
    /// library. `path` is its item file, from the library folder.
    pub(super) fn preview_saved_again(&self, id: &str, path: &str) {
        let showing = {
            let view = self.preview_view.borrow();
            view.from_library && view.library_item.as_deref() == Some(id)
        };
        let root = self.library.borrow().info().map(|info| info.root.clone());
        if let (true, Some(root)) = (showing, root) {
            self.dispatch(Command::PreviewItem(opal_api::PreviewItem {
                path: std::path::Path::new(&root)
                    .join(path)
                    .to_string_lossy()
                    .into_owned(),
                variation: None,
                languages: None,
            }));
        }
    }

    /// The library item in Preview, if it is one.
    fn previewed_item(&self) -> Option<String> {
        self.preview_view.borrow().library_item.clone()
    }

    /// A Preview slide was double-clicked: it goes live, or the item is
    /// added to the service (once for each time it is put in Preview), as
    /// the operator chose.
    fn preview_double_clicked(&self, index: usize) {
        if self.view.borrow().behaviour.double_click_live {
            self.preview_go_live(Some(index));
            return;
        }
        self.dispatch(Command::PreviewGoToSlide(PreviewGoToSlide { index }));
        let added = {
            let mut view = self.preview_view.borrow_mut();
            let fresh = view.library_item.is_some() && view.from_library && !view.added;
            view.added |= fresh;
            fresh.then(|| view.library_item.clone()).flatten()
        };
        if let Some(id) = added {
            self.add_to_service(id);
        }
    }

    /// Goes live from Preview, first choosing slide `index` if given.
    fn preview_go_live(&self, index: Option<usize>) {
        let operator = self.rc();
        let core = self.core.clone();
        spawn(async move {
            let mut result = Ok(());
            if let Some(index) = index {
                result = core.dispatch(PreviewGoToSlide { index }).await.map(|_| ());
            }
            if result.is_ok() {
                result = core.dispatch(GoLive {}).await.map(|_| ());
            }
            if let Err(error) = result {
                operator.show_error(&error);
            }
        });
    }

    /// Reads what is in Preview and shows it.
    pub(super) async fn refresh_preview(&self) {
        if let Ok(state) = self.core.preview_state().await {
            self.show_preview(&state);
        }
    }

    /// Says whether Preview's presentation is timed, whether its timings
    /// are playing there and how long its slide has left.
    fn show_preview_timings(&self, state: &PreviewState) {
        let model = self.window.global::<PreviewModel<'_>>();
        model.set_timed(state.timings.iter().any(Option::is_some));
        model.set_timings_playing(state.timings_playing);
        #[allow(
            clippy::cast_possible_truncation,
            reason = "seconds left on a slide: far below what fits"
        )]
        model.set_timing_left(
            state
                .timing_left
                .map_or(0, |left| left.ceil().min(1e6) as i32),
        );
        model.set_timings_text(
            self.text
                .text(if state.timings_playing {
                    "preview-timings-stop"
                } else {
                    "preview-timings-play"
                })
                .into(),
        );
    }

    fn show_preview(&self, state: &PreviewState) {
        let model = self.window.global::<PreviewModel<'_>>();
        {
            let mut view = self.preview_view.borrow_mut();
            // Something new in Preview can be added again.
            if view.library_item != state.library_item {
                view.added = false;
            }
            view.library_item.clone_from(&state.library_item);
            view.from_library = state.entry.is_none();
            view.entry.clone_from(&state.entry);
        }
        model.set_can_edit(state.library_item.is_some());
        model.set_can_add(state.library_item.is_some() && state.entry.is_none());
        let mut rows = self.deck_rows(
            &state.slides,
            &state.raised,
            &state.notes,
            &state.notes_marks,
            state.index,
            state.item.as_ref(),
        );
        super::hide_notes(&mut rows, state.notes_on);
        model.set_has_notes(state.notes.iter().any(|notes| !notes.is_empty()));
        model.set_notes_on(state.notes_on);
        model.set_notes_text(super::notes_text(&self.text, state.notes_on).into());
        // The chosen slide counts down the clicks it has left.
        if let Some(row) = state.index.and_then(|index| rows.get_mut(index)) {
            let left = state.builds.saturating_sub(state.build);
            row.clicks = i32::try_from(left).unwrap_or(i32::MAX);
        }
        // Its slides' times show while they are played here, even for a
        // presentation whose timings are off.
        if state.timings_on || state.timings_playing {
            super::slide_timings(&self.text, &mut rows, &state.timings);
        }
        self.show_preview_timings(state);
        self.picture_rows(
            super::thumbs::SlideList::Preview,
            &mut rows,
            state
                .item
                .as_ref()
                .and_then(|item| item.pictured.as_deref()),
        );
        crate::docking::sync(&self.preview_slides, rows);
        model.set_slides(ModelRc::from(self.preview_slides.clone()));
        model.set_current(super::row_of(state.index));
        // An item with nothing to show yet (a new loop) says so.
        model.set_empty_text(if state.item.is_some() && state.slides.is_empty() {
            self.text.text("preview-empty").into()
        } else {
            slint::SharedString::new()
        });
        model.set_title(
            state
                .item
                .as_ref()
                .map_or_else(String::new, |item| item.title.clone())
                .into(),
        );
        model.set_position(
            super::slide_position(&self.text, state.index, state.slides.len()).into(),
        );
        model.set_warning(super::fonts_warning(&self.text, state.item.as_ref()).into());
        let aspect = self.window.global::<LiveModel<'_>>().get_picture_aspect();
        let aspect = if aspect.is_finite() && aspect > 0.1 {
            aspect
        } else {
            16.0 / 9.0
        };
        let item = self.core.preview_item().borrow().clone();
        let builder = self.deck_builder.borrow().clone();
        // Its height follows the main output's shape.
        let width = self.monitor_width();
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            clippy::cast_precision_loss,
            reason = "a picture at most a couple of thousand pixels high"
        )]
        let height = (width as f32 / aspect).round().max(1.0) as u32;
        let slide = item
            .clone()
            .zip(state.index)
            .zip(builder)
            .and_then(|((item, index), build)| build(&item).get(index).cloned());
        self.play_preview(item, slide.clone(), state, ((width, height), aspect));
        // A theme whose background is a video: the slide over the video's
        // first frame (read once, on a thread of its own).
        if let Some(slide) = slide {
            self.preview_over_video(slide, state.index, (width, height), aspect);
        }
        self.show_preview_media(state);
        self.show_loop_bar(
            true,
            state.looping,
            state.item.as_ref(),
            state.media.is_some(),
        );
    }

    /// Takes in what Preview shows now and draws it: a slide of the item
    /// already there plays its animations and comes in by its transition;
    /// something new shows as it is.
    fn play_preview(
        &self,
        item: Option<std::sync::Arc<opal_core::items::ItemSlides>>,
        slide: Option<std::sync::Arc<opal_render::Slide>>,
        state: &PreviewState,
        (size, aspect): ((u32, u32), f32),
    ) {
        {
            let mut playing = self.preview_playing.borrow_mut();
            let key = item
                .as_ref()
                .map(|item| (item.started, state.index, state.build));
            if playing.key != key {
                let same = playing
                    .key
                    .zip(key)
                    .is_some_and(|(was, now)| was.0 == now.0);
                let moves = same && !self.window.global::<crate::Motion<'_>>().get_reduce();
                if let Some(player) = self.preview_player.borrow_mut().as_mut() {
                    player.changed(item.as_deref(), state.index, state.build, moves);
                }
                playing.from = playing.shown.take().filter(|_| same);
                playing.key = key;
            }
            playing.item = item;
            playing.index = state.index;
            playing.whole = slide;
            (playing.size, playing.aspect) = (size, aspect);
        }
        self.preview_play_tick();
    }

    /// Draws Preview's slide as it looks now, and keeps drawing it while
    /// its animations or its transition play.
    pub(super) fn preview_play_tick(&self) {
        let now = std::time::Instant::now();
        let (picture, aspect, moving) = {
            let mut playing = self.preview_playing.borrow_mut();
            let player = self.preview_player.borrow();
            let whole = playing.whole.clone();
            let slide = match (&whole, &playing.item, playing.index, player.as_ref()) {
                (Some(whole), Some(item), Some(index), Some(player)) => {
                    Some(player.slide(item, index, std::sync::Arc::clone(whole)))
                }
                _ => whole,
            };
            let moving = player.as_ref().is_some_and(|player| player.moving(now));
            let coming = player.as_ref().and_then(|player| player.coming(now));
            // Smaller while it moves, so the frames keep up.
            let (width, height) = playing.size;
            let size = if moving {
                ((width / 2).max(1), (height / 2).max(1))
            } else {
                (width, height)
            };
            let mut editor = self.editor.borrow_mut();
            let previewer = &mut editor.theme_editor.previewer;
            let picture = slide.as_ref().and_then(|slide| match coming {
                Some(coming) => {
                    previewer.picture_coming(slide, playing.from.as_ref(), coming, size)
                }
                None => previewer.picture(slide, size.0, size.1),
            });
            playing.shown = slide;
            (picture, playing.aspect, moving)
        };
        self.show_preview_slide(picture, aspect);
        if !moving {
            self.preview_play_timer.stop();
        } else if !self.preview_play_timer.running() {
            let weak = self.this.clone();
            self.preview_play_timer.start(
                slint::TimerMode::Repeated,
                std::time::Duration::from_millis(33),
                move || {
                    opal_crash::guard(|| {
                        if let Some(operator) = weak.upgrade() {
                            operator.preview_play_tick();
                        }
                    });
                },
            );
        }
    }

    /// Shows Preview's `slide` (at `index`) over the first frame of its
    /// theme's background video, if it has one.
    fn preview_over_video(
        &self,
        slide: std::sync::Arc<opal_render::Slide>,
        index: Option<usize>,
        (width, height): (u32, u32),
        aspect: f32,
    ) {
        let Some(theme) = slide.theme.as_ref().map(|theme| theme.theme.clone()) else {
            return;
        };
        let root = self
            .library
            .borrow()
            .info()
            .map(|info| std::path::PathBuf::from(info.root));
        let Ok(Some(wanted)) = super::video_controls::wanted(&theme.content, root.as_deref())
        else {
            return;
        };
        let operator = self.rc();
        spawn(async move {
            let kept = operator
                .preview_view
                .borrow()
                .video_still
                .as_ref()
                .filter(|(was, _)| *was == wanted)
                .map(|(_, still)| still.clone());
            let still = if let Some(still) = kept {
                still
            } else {
                let Some(still) = super::video_controls::still_frame(&wanted).await else {
                    return;
                };
                let still = std::sync::Arc::new(still);
                operator.preview_view.borrow_mut().video_still = Some((wanted, still.clone()));
                still
            };
            // Preview may have moved on meanwhile.
            let now = operator
                .core
                .preview_state()
                .await
                .ok()
                .and_then(|s| s.index);
            if now != index {
                return;
            }
            let picture = operator
                .editor
                .borrow_mut()
                .theme_editor
                .previewer
                .picture_over_video(&slide, &theme.content, &still, width, height);
            if picture.is_some() {
                operator.show_preview_slide(picture, aspect);
            }
        });
    }

    /// Puts service entry `entry` in Preview, at `slide` if given.
    pub(super) fn preview_entry(&self, entry: String, slide: Option<usize>) {
        // One of a loop's items: the loop, from its start.
        let slide = super::service_loops::shown_slide(slide);
        let operator = self.rc();
        let core = self.core.clone();
        spawn(async move {
            let mut result = core
                .dispatch(opal_api::PreviewEntry { entry })
                .await
                .map(|_| ());
            if let (Ok(()), Some(index)) = (&result, slide) {
                result = core.dispatch(PreviewGoToSlide { index }).await.map(|_| ());
            }
            if let Err(error) = result {
                operator.show_error(&error);
            }
        });
    }
}
