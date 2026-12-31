//! The small details dialog for library items without an editor of their
//! own: pictures, videos and sounds, presentations, web pages, live feeds
//! and countdowns. `editor.open` opens it in place of the editor window; it shares
//! the editor's draft, so Save, a change made elsewhere and a deleted item
//! work as they do there.

use opal_model::Body;
use opal_model::media::MediaType;
use slint::{ComponentHandle, SharedString};

use super::editor::Shown;
use super::{Operator, spawn};
use crate::ItemDetailsModel;

/// Whether items of `kind` open in the details dialog rather than the
/// editor window: every kind without an editor of its own.
#[must_use]
pub(super) fn in_dialog(kind: &str) -> bool {
    !matches!(kind, "song" | "slides" | "style" | "theme" | "loop")
}

/// The file manager, for "Show in Finder" (as the library's item menu).
const SYSTEM: &str = if cfg!(target_os = "macos") {
    "macos"
} else if cfg!(windows) {
    "windows"
} else {
    "other"
};

impl Operator {
    fn item_details_model(&self) -> ItemDetailsModel<'_> {
        self.window.global::<ItemDetailsModel<'_>>()
    }

    pub(super) fn set_item_details_texts(&self) {
        let text = &self.text;
        let model = self.item_details_model();
        let t = |id: &str| SharedString::from(text.text(id));
        model.set_heading(t("item-details-heading"));
        model.set_title_label(t("editor-title"));
        model.set_cancel_text(t("editor-cancel"));
        model.set_save_text(t("item-details-ok"));
        model.set_close_text(t("editor-close"));
        model.set_countdown_mode_label(t("editor-countdown-mode"));
        model.set_countdown_modes(super::strings(vec![
            text.text("editor-countdown-length-mode"),
            text.text("editor-countdown-until-mode"),
            text.text("editor-countdown-clock-mode"),
        ]));
        model.set_countdown_length_label(t("editor-countdown-length"));
        model.set_countdown_length_problem(t("editor-countdown-length-problem"));
        model.set_countdown_until_label(t("editor-countdown-until"));
        model.set_countdown_heading_label(t("editor-countdown-heading"));
        model.set_countdown_finished_label(t("editor-countdown-finished"));
        model.set_countdown_finished_help(t("editor-countdown-finished-help"));
        model.set_show_in_label(t("item-details-show-in"));
        model.set_timings_label(t("item-details-timings"));
        model.set_timings_help(t("item-details-timings-help"));
        model.set_timings_ways(super::strings(vec![
            text.text("item-details-timings-default"),
            text.text("item-details-timings-on"),
            text.text("item-details-timings-off"),
        ]));
        model.set_notes_label(t("item-details-notes"));
        model.set_notes_help(t("item-details-notes-help"));
        model.set_fonts_text(t("item-details-fonts"));
        model.set_show_in_folder_text(
            text.text_with("library-panel-show-in-folder", &[("system", SYSTEM)])
                .into(),
        );
    }

    /// The Fonts button: the presentation's fonts, in their own dialog.
    fn connect_item_fonts(&self) {
        let weak = self.this.clone();
        self.item_details_model().on_fonts(move || {
            opal_crash::guard(|| {
                let Some(o) = weak.upgrade() else { return };
                // The fonts are kept as they are chosen, so the details
                // close first.
                let id = o
                    .editor
                    .borrow()
                    .draft
                    .as_ref()
                    .map(|draft| draft.item().id.to_string());
                if let Some(id) = id {
                    o.item_details_model().invoke_cancelled();
                    o.show_presentation_fonts(id);
                }
            });
        });
    }

    /// Connects the choice of whether a presentation keeps its slides'
    /// timings.
    fn connect_item_timings(&self) {
        let weak = self.this.clone();
        self.item_details_model().on_timings_chosen(move |way| {
            opal_crash::guard(|| {
                let Some(operator) = weak.upgrade() else {
                    return;
                };
                let timings = match way {
                    1 => Some(true),
                    2 => Some(false),
                    _ => None,
                };
                operator.edit(Shown::Details, |draft| {
                    draft.set_presentation_timings(timings);
                });
            });
        });
    }

    /// Connects the choice of whether a presentation's speaker notes
    /// show beside its slides.
    fn connect_item_notes(&self) {
        let weak = self.this.clone();
        self.item_details_model().on_notes_chosen(move |way| {
            opal_crash::guard(|| {
                let Some(operator) = weak.upgrade() else {
                    return;
                };
                let notes = match way {
                    1 => Some(true),
                    2 => Some(false),
                    _ => None,
                };
                operator.edit(Shown::Details, |draft| {
                    draft.set_presentation_notes(notes);
                });
            });
        });
    }

    pub(super) fn connect_item_details(&self) {
        let model = self.item_details_model();
        let weak = self.this.clone();
        let with = move |f: &dyn Fn(&Operator)| {
            if let Some(operator) = weak.upgrade() {
                f(&operator);
            }
        };
        self.connect_item_fonts();
        {
            let with = with.clone();
            model.on_title_edited(move |title| {
                opal_crash::guard(|| {
                    with(&|o| o.edit(Shown::Status, |draft| draft.set_title(title.as_str())));
                });
            });
        }
        {
            let with = with.clone();
            model.on_show_in_folder(move || {
                opal_crash::guard(|| {
                    with(&|o| {
                        if let Some(id) = o.editor.borrow().id.clone() {
                            o.dispatch(
                                opal_api::ShowInFolder {
                                    id,
                                    others: Vec::new(),
                                }
                                .into(),
                            );
                        }
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_cancelled(move || {
                opal_crash::guard(|| {
                    with(&|o| {
                        let operator = o.rc();
                        spawn(async move { operator.editor_finish().await });
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_countdown_mode_chosen(move |mode| {
                opal_crash::guard(|| {
                    // The dialog's order: a timer, until a time, the time of
                    // day; the editor's: until, timer, clock.
                    let editor_mode = match mode {
                        0 => 1,
                        1 => 0,
                        _ => 2,
                    };
                    with(&|o| {
                        o.countdown_mode_chosen(editor_mode);
                        o.show_item_details(Shown::Details);
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_countdown_edited(move |field, text| {
                opal_crash::guard(|| {
                    with(&|o| o.editor_text(&field, &text));
                });
            });
        }
        {
            let with = with.clone();
            model.on_show_in_chosen(move |way| {
                opal_crash::guard(|| {
                    with(&|o| {
                        let ways = o
                            .editor
                            .borrow()
                            .draft
                            .as_ref()
                            .map_or_default(|draft| show_in_ways(&draft.item().body));
                        if let Some(way) = usize::try_from(way).ok().and_then(|at| ways.get(at)) {
                            o.edit(Shown::Details, |draft| draft.set_presentation_show(way));
                        }
                    });
                });
            });
        }
        self.connect_item_timings();
        self.connect_item_notes();
        model.on_saved(move || {
            opal_crash::guard(|| {
                with(&|o| o.item_details_save());
            });
        });
    }

    /// Save: writes the draft and closes the dialog (at once, when nothing
    /// changed).
    fn item_details_save(&self) {
        self.editor.borrow_mut().close_after_save = true;
        self.editor_save();
    }

    /// Opens the dialog, or brings what it shows up to date: `shown` says
    /// how much changed (with [`Shown::Status`], only whether it can be
    /// saved, so the fields being typed in are left alone).
    pub(super) fn show_item_details(&self, shown: Shown) {
        let text = &self.text;
        let model = self.item_details_model();
        {
            let view = self.editor.borrow();
            let Some(draft) = &view.draft else { return };
            model.set_read_only(draft.is_read_only());
            model.set_can_save(draft.can_save() && draft.has_changes());
            let (message, error) = view.dialog_message(text);
            model.set_message(message.into());
            model.set_message_is_error(error);
        }
        if shown == Shown::Status {
            return;
        }
        let (kind, id, facts) = {
            let view = self.editor.borrow();
            let Some(draft) = &view.draft else { return };
            let item = draft.item();
            if shown == Shown::Everything {
                model.set_title(item.title.as_str().into());
            }
            let kind = item.kind().as_str().to_owned();
            model.set_kind(kind.as_str().into());
            model.set_icon_kind(match kind.as_str() {
                "media" => 4,
                "presentation" => 5,
                "countdown" => 2,
                _ => 6,
            });
            if let Body::Countdown { content, .. } = &item.body {
                model.set_countdown_mode(match (&content.until, content.seconds) {
                    (Some(_), _) => 1,
                    (None, Some(_)) => 0,
                    (None, None) => 2,
                });
                if shown == Shown::Everything {
                    model.set_countdown_until(content.until.clone().unwrap_or_default().into());
                    model.set_countdown_until_seconds(super::editor::until_seconds(
                        content.until.as_deref(),
                    ));
                    model.set_countdown_length_seconds(super::service::whole_seconds(
                        content.seconds,
                    ));
                    model.set_countdown_length(
                        content
                            .seconds
                            .map_or_else(String::new, super::service::clock)
                            .into(),
                    );
                    model.set_countdown_heading(content.heading.clone().unwrap_or_default().into());
                    model.set_countdown_finished(
                        content.finished.clone().unwrap_or_default().into(),
                    );
                }
            }
            model.set_audio(matches!(
                &item.body,
                Body::Media { content, .. } if content.media_type == MediaType::Audio
            ));
            let has_file = matches!(&item.body, Body::Media { .. } | Body::Presentation { .. });
            model.set_can_show_in_folder(has_file);
            model.set_has_tags(matches!(&item.body, Body::Presentation { .. }));
            self.show_presentation_ways(&item.body);
            model.set_has_fonts(matches!(
                &item.body,
                Body::Presentation { content, .. }
                    if content.shown() == opal_model::presentation::PresentationShow::Drawn
            ));
            (kind, item.id.to_string(), facts(text, &item.body))
        };
        model.set_facts(facts.into());
        // Tags (a presentation's here, a picture's with its details) and a
        // picture's, video's or sound's details.
        if shown == Shown::Everything {
            let tags = self
                .editor
                .borrow()
                .draft
                .as_ref()
                .map_or_default(|d| d.item().tags.join(", "));
            self.window
                .global::<crate::MediaDetailsModel<'_>>()
                .set_tags(tags.into());
        }
        if kind == "media" {
            self.show_media_details();
        }
        if shown == Shown::Everything {
            self.show_file_details(&id);
        }
        self.show_item_details_thumbnail(&id);
        model.set_open(true);
    }

    /// The item's thumbnail, once the core has drawn it.
    /// Offers the ways `body` can be shown, when it is a presentation with
    /// more than one, with the one it is shown in chosen.
    fn show_presentation_ways(&self, body: &Body) {
        let (text, model) = (&self.text, self.item_details_model());
        let ways = show_in_ways(body);
        // Slide timings are Opal's to keep only for a file it draws.
        let timings = match body {
            Body::Presentation { content, .. }
                if content.shown() == opal_model::presentation::PresentationShow::Drawn =>
            {
                Some(content.timings)
            }
            _ => None,
        };
        // A PDF has no speaker notes.
        let notes = match body {
            Body::Presentation { content, .. }
                if content.presentation_type != opal_model::presentation::PresentationType::Pdf =>
            {
                Some(content.notes)
            }
            _ => None,
        };
        model.set_has_notes_choice(notes.is_some());
        model.set_notes(match notes.flatten() {
            None => 0,
            Some(true) => 1,
            Some(false) => 2,
        });
        model.set_has_timings(timings.is_some());
        model.set_timings(match timings.flatten() {
            None => 0,
            Some(true) => 1,
            Some(false) => 2,
        });
        if let Body::Presentation { content, .. } = body {
            let app = text.text(&format!(
                "library-type-{}",
                content.presentation_type.as_str()
            ));
            let shown = content.shown();
            model.set_show_in(
                ways.iter()
                    .position(|way| *way == shown.as_str())
                    .and_then(|at| i32::try_from(at).ok())
                    .unwrap_or(-1),
            );
            model.set_show_in_help(
                text.text_with(
                    if ways.contains(&"drawn") {
                        "item-details-show-in-help"
                    } else {
                        "item-details-show-in-help-app"
                    },
                    &[("app", &app)],
                )
                .into(),
            );
            model.set_show_in_ways(super::strings(
                ways.iter()
                    .map(|way| match *way {
                        "drawn" => text.text("item-details-show-in-opal"),
                        "live" => app.clone(),
                        _ => text.text("item-details-show-in-pictures"),
                    })
                    .collect(),
            ));
        } else {
            model.set_show_in_ways(super::strings(Vec::new()));
        }
    }

    /// Fills the rows under the item's own fields: what Opal has of it
    /// at once, then again with what its file says once that is read.
    fn show_file_details(&self, id: &str) {
        self.set_detail_rows(&opal_api::FileDetails::default());
        let (operator, id) = (self.rc(), id.to_owned());
        spawn(async move {
            let ask = opal_api::GetFileDetails { id: id.clone() };
            let Ok(details) = operator.core.ask(ask).await else {
                return;
            };
            if operator.editor.borrow().id.as_deref() == Some(id.as_str()) {
                operator.set_detail_rows(&details);
            }
        });
    }

    fn set_detail_rows(&self, file: &opal_api::FileDetails) {
        let rows = {
            let view = self.editor.borrow();
            let Some(draft) = &view.draft else { return };
            detail_rows(&self.text, draft.item(), file)
        };
        let rows: Vec<crate::DetailRow> = rows
            .into_iter()
            .map(|(name, value)| crate::DetailRow {
                name: self.text.text(name).into(),
                value: value.into(),
            })
            .collect();
        self.item_details_model()
            .set_details(std::rc::Rc::new(slint::VecModel::from(rows)).into());
    }

    fn show_item_details_thumbnail(&self, id: &str) {
        let wanted = id.to_owned();
        let thumb = self.thumb(id, 0, move |o| {
            if o.editor.borrow().id.as_deref() == Some(wanted.as_str()) {
                o.show_item_details_thumbnail(&wanted);
            }
        });
        let model = self.item_details_model();
        match thumb {
            super::thumbs::Thumb::Ready(image) => {
                model.set_thumbnail(image);
                model.set_has_thumbnail(true);
            }
            _ => model.set_has_thumbnail(false),
        }
    }

    /// Closes the dialog (the draft has gone).
    pub(super) fn hide_item_details(&self) {
        self.item_details_model().set_open(false);
    }
}

/// The ways a presentation can be shown, in the order they are offered:
/// drawn by Opal (the files it reads), in its own app, or as pictures.
/// None for a PDF, which is only ever its pages, or anything else.
fn show_in_ways(body: &Body) -> Vec<&'static str> {
    match body {
        Body::Presentation { content, .. }
            if content.presentation_type != opal_model::presentation::PresentationType::Pdf =>
        {
            let mut ways = vec!["live", "images"];
            if content.drawable() {
                ways.insert(0, "drawn");
            }
            ways
        }
        _ => Vec::new(),
    }
}

/// The rows that say what a picture's, video's, sound's or presentation's
/// file is like, each as its name's string and its value: only the ones
/// that apply, and none for any other kind of item.
fn detail_rows(
    text: &opal_i18n::Localiser,
    item: &opal_model::Item,
    file: &opal_api::FileDetails,
) -> Vec<(&'static str, String)> {
    let mut rows = Vec::new();
    match &item.body {
        Body::Media { content, .. } => {
            let kind = [file.format.as_deref(), file.codec.as_deref()];
            let kind: Vec<&str> = kind.into_iter().flatten().collect();
            if !kind.is_empty() {
                rows.push(("item-details-type", kind.join(" · ")));
            }
            if let (Some(width), Some(height)) = (content.width, content.height) {
                rows.push(("item-details-resolution", format!("{width} × {height}")));
            }
            if let Some(duration) = content.duration {
                let length = super::media_details::time_text(duration);
                rows.push(("item-details-length", length));
            }
        }
        Body::Presentation { .. } => {
            if let Some(slides) = file.slides {
                rows.push(("item-details-slide-count", slides.to_string()));
            }
            if let Some([width, height]) = file.slide_size {
                rows.push(("item-details-slide-size", shape(width, height)));
            }
        }
        _ => return rows,
    }
    if let Some(size) = file.size {
        let size = super::compare_libraries::size_text(text, size);
        rows.push(("item-details-file-size", size));
    }
    let date = super::compare_libraries::date_text;
    if let Some(modified) = &file.modified {
        rows.push(("item-details-modified", date(modified)));
    }
    if let Some(added) = &item.created {
        rows.push(("item-details-added", date(added.as_str())));
    }
    rows
}

/// A slide's shape as people say it: "16:9", "4:3", or for one that isn't
/// a ratio of small numbers, how many times wider than tall, "1.41:1".
fn shape(width: u32, height: u32) -> String {
    // Files round their sizes, so 16:9 is often a few units out.
    for (across, down) in [
        (16, 9),
        (16, 10),
        (4, 3),
        (3, 2),
        (5, 4),
        (1, 1),
        (9, 16),
        (3, 4),
    ] {
        let (a, b) = (u64::from(width) * down, u64::from(height) * across);
        if a.abs_diff(b) * 500 <= a.max(b) {
            return format!("{across}:{down}");
        }
    }
    format!("{:.2}:1", f64::from(width) / f64::from(height.max(1)))
}

/// What Opal knows about an item without an editor: "PDF · sermon.pdf",
/// "Video · sunrise.mp4", a web page's address or a live feed's camera.
/// What its file is like has rows of its own.
fn facts(text: &opal_i18n::Localiser, body: &Body) -> String {
    let mut facts: Vec<String> = Vec::new();
    match body {
        Body::Media { content, .. } => {
            facts.push(text.text(match content.media_type {
                MediaType::Image => "library-type-image",
                MediaType::Video => "library-type-video",
                _ => "library-type-audio",
            }));
            if let Some(name) = &content.file_name {
                facts.push(name.clone());
            }
        }
        Body::Presentation { content, .. } => {
            facts.push(text.text(&format!(
                "library-type-{}",
                content.presentation_type.as_str()
            )));
            if let Some(name) = &content.file_name {
                facts.push(name.clone());
            }
        }
        Body::Web { content, .. } => facts.push(content.url.clone()),
        Body::Camera { content, .. } => {
            if let Some(source) = content
                .device
                .as_ref()
                .or(content.url.as_ref())
                .or(content.ndi.as_ref())
            {
                facts.push(source.clone());
            }
        }
        _ => {}
    }
    facts.join(" · ")
}
