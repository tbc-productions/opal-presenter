//! The Service panel: the open service's running order, from
//! `service.state`, changed with the `service.*` commands.

use std::time::Duration;

use opal_api::{
    ApiError, Command, GetServiceState, GoToEntry, MoveInService, NewService, RemoveFromService,
    ServiceInfo, SetServiceEntry,
};
use slint::{ComponentHandle, ModelRc, VecModel};

use super::{Operator, spawn};
use crate::{ServiceModel, ServiceRow};

/// The panel's own state.
#[derive(Default)]
pub(super) struct ServiceView {
    /// The service as last read.
    pub service: Option<ServiceInfo>,
    /// The entry the keys are on (its id), whose details show.
    pub selected: Option<String>,
    /// The slide of `selected` the keys are on, when they are on one of
    /// its slides rather than on the entry.
    pub slide: Option<usize>,
    /// The entries chosen, by id: `selected`, and any others chosen with
    /// Shift or Command/Ctrl.
    pub chosen: Vec<String>,
    /// Where Shift starts choosing from: the entry last chosen alone.
    pub anchor: Option<String>,
    /// What has been typed to find a title, and when.
    pub typed: (String, Option<std::time::Instant>),
    /// Notes typed but not yet sent: the entry and the text.
    pub pending_notes: Option<(String, String)>,
    /// Entries shown with their slides, and those slides.
    pub expanded: std::collections::HashMap<String, opal_api::EntrySlides>,
    /// What each shown row is: an entry, or one of its slides.
    pub rows: Vec<(String, Option<usize>)>,
    /// Recent services: the files, newest first.
    pub recent: Vec<String>,
    /// The library's themes, by title: id, title and use.
    pub theme_list: Vec<(String, String, Option<String>)>,
    /// The ids behind each theme picker's choices after its first (the
    /// usual theme): the service's songs and slides, its passages, and
    /// the chosen entry.
    pub themes: Vec<String>,
    pub bible_themes: Vec<String>,
    /// Filled while the list is borrowed to show the chosen entry.
    pub entry_themes: std::cell::RefCell<Vec<String>>,
    /// The Bibles the passage pickers offer: their ids.
    pub bibles: Vec<String>,
    /// The passage and reference the Reference field last showed, so a
    /// change elsewhere doesn't undo what is being typed.
    pub shown_reference: Option<(String, String)>,
    /// The arrangements of the item the properties last showed: its id,
    /// and each arrangement's id in order.
    pub arrangements: Option<(String, Vec<String>)>,
}

/// The transitions a picker offers after its first choice (the theme's own,
/// or the default), in order: each kind, its direction, and its Fluent
/// message.
pub(super) const TRANSITIONS: [(&str, Option<&str>, &str); 96] = [
    ("cut", None, "transition-cut"),
    ("fade", None, "transition-fade"),
    ("through-black", None, "transition-through-black"),
    ("blur-in", None, "transition-blur-in"),
    ("drop-in", None, "transition-drop-in"),
    ("fade-and-scale", None, "transition-fade-and-scale"),
    ("rise", None, "transition-rise"),
    ("reveal", Some("left"), "transition-reveal-left"),
    ("reveal", Some("right"), "transition-reveal-right"),
    ("reveal", Some("up"), "transition-reveal-up"),
    ("reveal", Some("down"), "transition-reveal-down"),
    ("film-dissolve", None, "transition-film-dissolve"),
    ("slide", Some("left"), "transition-slide-left"),
    ("slide", Some("right"), "transition-slide-right"),
    ("slide", Some("up"), "transition-slide-up"),
    ("slide", Some("down"), "transition-slide-down"),
    ("wipe", Some("left"), "transition-wipe-left"),
    ("wipe", Some("right"), "transition-wipe-right"),
    ("wipe", Some("up"), "transition-wipe-up"),
    ("wipe", Some("down"), "transition-wipe-down"),
    ("cover", Some("left"), "transition-cover-left"),
    ("cover", Some("right"), "transition-cover-right"),
    ("cover", Some("up"), "transition-cover-up"),
    ("cover", Some("down"), "transition-cover-down"),
    ("uncover", Some("left"), "transition-uncover-left"),
    ("uncover", Some("right"), "transition-uncover-right"),
    ("uncover", Some("up"), "transition-uncover-up"),
    ("uncover", Some("down"), "transition-uncover-down"),
    ("split", Some("out"), "transition-split-out"),
    ("split", Some("in"), "transition-split-in"),
    ("zoom", Some("in"), "transition-zoom-in"),
    ("zoom", Some("out"), "transition-zoom-out"),
    ("circle", Some("out"), "transition-circle-out"),
    ("circle", Some("in"), "transition-circle-in"),
    ("diamond", Some("out"), "transition-diamond-out"),
    ("diamond", Some("in"), "transition-diamond-in"),
    ("box", Some("out"), "transition-box-out"),
    ("box", Some("in"), "transition-box-in"),
    ("plus", Some("out"), "transition-plus-out"),
    ("plus", Some("in"), "transition-plus-in"),
    ("clock", None, "transition-clock"),
    ("wedge", None, "transition-wedge"),
    ("wheel", None, "transition-wheel"),
    ("blinds", Some("horizontal"), "transition-blinds-horizontal"),
    ("blinds", Some("vertical"), "transition-blinds-vertical"),
    (
        "checkerboard",
        Some("horizontal"),
        "transition-checkerboard-horizontal",
    ),
    (
        "checkerboard",
        Some("vertical"),
        "transition-checkerboard-vertical",
    ),
    ("bars", Some("horizontal"), "transition-bars-horizontal"),
    ("bars", Some("vertical"), "transition-bars-vertical"),
    ("strips", Some("down-right"), "transition-strips-down-right"),
    ("strips", Some("down-left"), "transition-strips-down-left"),
    ("strips", Some("up-right"), "transition-strips-up-right"),
    ("strips", Some("up-left"), "transition-strips-up-left"),
    ("comb", Some("horizontal"), "transition-comb-horizontal"),
    ("comb", Some("vertical"), "transition-comb-vertical"),
    ("newsflash", None, "transition-newsflash"),
    ("dissolve", None, "transition-dissolve"),
    ("flash", None, "transition-flash"),
    ("ripple", None, "transition-ripple"),
    ("honeycomb", None, "transition-honeycomb"),
    ("glitter", Some("left"), "transition-glitter-left"),
    ("glitter", Some("right"), "transition-glitter-right"),
    ("glitter", Some("up"), "transition-glitter-up"),
    ("glitter", Some("down"), "transition-glitter-down"),
    ("shred", Some("in"), "transition-shred-in"),
    ("shred", Some("out"), "transition-shred-out"),
    ("window", Some("horizontal"), "transition-window-horizontal"),
    ("window", Some("vertical"), "transition-window-vertical"),
    ("cube", Some("left"), "transition-cube-left"),
    ("cube", Some("right"), "transition-cube-right"),
    ("cube", Some("up"), "transition-cube-up"),
    ("cube", Some("down"), "transition-cube-down"),
    ("flip", Some("left"), "transition-flip-left"),
    ("flip", Some("right"), "transition-flip-right"),
    ("flip", Some("up"), "transition-flip-up"),
    ("flip", Some("down"), "transition-flip-down"),
    ("doors", Some("vertical"), "transition-doors-vertical"),
    ("doors", Some("horizontal"), "transition-doors-horizontal"),
    ("pan", Some("left"), "transition-pan-left"),
    ("pan", Some("right"), "transition-pan-right"),
    ("pan", Some("up"), "transition-pan-up"),
    ("pan", Some("down"), "transition-pan-down"),
    ("ferris-wheel", Some("left"), "transition-ferris-wheel-left"),
    (
        "ferris-wheel",
        Some("right"),
        "transition-ferris-wheel-right",
    ),
    ("ferris-wheel", Some("up"), "transition-ferris-wheel-up"),
    ("ferris-wheel", Some("down"), "transition-ferris-wheel-down"),
    ("conveyor", Some("left"), "transition-conveyor-left"),
    ("conveyor", Some("right"), "transition-conveyor-right"),
    ("conveyor", Some("up"), "transition-conveyor-up"),
    ("conveyor", Some("down"), "transition-conveyor-down"),
    ("gallery", Some("left"), "transition-gallery-left"),
    ("gallery", Some("right"), "transition-gallery-right"),
    ("gallery", Some("up"), "transition-gallery-up"),
    ("gallery", Some("down"), "transition-gallery-down"),
    ("fly-through", Some("in"), "transition-fly-through-in"),
    ("fly-through", Some("out"), "transition-fly-through-out"),
];

/// A transition picker's choices: `first` (the theme's own, or the
/// default), then every transition.
pub(super) fn transition_choices(
    text: &opal_i18n::Localiser,
    first: &str,
) -> ModelRc<slint::SharedString> {
    let names: Vec<slint::SharedString> = std::iter::once(text.text(first).into())
        .chain(TRANSITIONS.iter().map(|(_, _, id)| text.text(id).into()))
        .collect();
    ModelRc::new(VecModel::from(names))
}

/// The picker choice for `transition` (0 for none).
pub(super) fn transition_index(transition: Option<&opal_api::EntryTransition>) -> i32 {
    transition
        .and_then(|t| {
            TRANSITIONS.iter().position(|(kind, direction, _)| {
                *kind == t.kind
                    && direction.is_none_or(|d| {
                        // With no way given, a kind goes its usual one.
                        let kind = opal_model::theme::TransitionType::from(t.kind.as_str());
                        let usual = kind.ways().first().map_or("left", |way| way.as_str());
                        t.direction.as_deref().unwrap_or(usual) == d
                    })
            })
        })
        .and_then(|at| i32::try_from(at + 1).ok())
        .unwrap_or(0)
}

/// The kind and direction of picker choice `index`: an empty kind for the
/// first (none).
pub(super) fn transition_choice(index: i32) -> (&'static str, Option<&'static str>) {
    usize::try_from(index)
        .ok()
        .and_then(|i| i.checked_sub(1))
        .and_then(|i| TRANSITIONS.get(i))
        .map_or(("", None), |(kind, direction, _)| (*kind, *direction))
}

/// The thumbnail a row of the service shows, when it shows one: the item
/// and slide of a picture, video, presentation or custom slides entry (its
/// first slide), or of one of a presentation's slides.
fn pictured_row(service: &ServiceInfo, entry: &str, slide: Option<usize>) -> Option<(String, u32)> {
    let entry = service.entries.iter().find(|e| e.id == entry)?;
    // One of a loop's items: its own picture.
    if let Some(index) = super::service_loops::loop_item_index(slide) {
        let shown = entry.looping.as_ref()?.items.get(index)?;
        return match shown.kind.as_deref() {
            Some("picture" | "video" | "presentation" | "slides") if !shown.missing => {
                Some((shown.item.clone(), 0))
            }
            _ => None,
        };
    }
    let item = entry.item.clone()?;
    match (entry.item_kind.as_deref(), slide) {
        // Custom slides show their first slide.
        (Some("media" | "presentation" | "slides"), None) => Some((item, 0)),
        (Some("presentation"), Some(slide)) => Some((item, u32::try_from(slide).ok()?)),
        _ => None,
    }
}

impl Operator {
    /// Row `index` of the service has come into view: asks for its
    /// thumbnail, and fills it in when it arrives.
    pub(super) fn service_thumbnail_wanted(&self, index: usize) {
        let wanted = {
            let view = self.service.borrow();
            let (Some(service), Some((entry, slide))) = (&view.service, view.rows.get(index))
            else {
                return;
            };
            pictured_row(service, entry, *slide)
        };
        let Some((id, at)) = wanted else { return };
        let shown = id.clone();
        let thumb = self.thumb(&id, at, move |operator| {
            if let Some(thumb) = operator.thumb_held(&shown, at) {
                operator.set_service_thumb(index, &shown, at, &thumb);
            }
        });
        if !matches!(thumb, super::thumbs::Thumb::Pending) {
            self.set_service_thumb(index, &id, at, &thumb);
        }
    }

    /// Puts `thumb` in row `index` of the service, if it still pictures
    /// slide `at` of item `id`.
    fn set_service_thumb(&self, index: usize, id: &str, at: u32, thumb: &super::thumbs::Thumb) {
        use slint::Model;
        let still = {
            let view = self.service.borrow();
            match (&view.service, view.rows.get(index)) {
                (Some(service), Some((entry, slide))) => {
                    pictured_row(service, entry, *slide) == Some((id.to_owned(), at))
                }
                _ => false,
            }
        };
        if !still {
            return;
        }
        if let Some(mut row) = self.service_rows.row_data(index) {
            row.thumbnail = thumb.image();
            row.no_picture = thumb.none();
            row.redrawing = thumb.redrawing();
            self.service_rows.set_row_data(index, row);
        }
    }
}

/// The colour index (see `KindColours` in the theme) for an entry's kind.
fn kind_colour(entry: &opal_api::EntryInfo) -> i32 {
    match (entry.kind.as_str(), entry.item_kind.as_deref()) {
        ("heading", _) => -1,
        ("passage", _) => 3,
        ("loop", _) | (_, Some("loop")) => 7,
        (_, Some("song")) => 0,
        (_, Some("slides")) => 1,
        (_, Some("countdown")) => 2,
        (_, Some("media")) => 4,
        (_, Some("presentation")) => 5,
        _ => 6,
    }
}

/// A number of seconds as `m:ss`, or `h:mm:ss` from an hour.
#[must_use]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a service lasts hours, not centuries, and is never negative here"
)]
pub fn clock(seconds: f64) -> String {
    let total = seconds.max(0.0).round() as u64;
    let (h, m, s) = (total / 3600, (total / 60) % 60, total % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// A length or place in a video as the time fields show it: whole
/// seconds, or -1 when there is none.
#[allow(
    clippy::cast_possible_truncation,
    reason = "a length is at most hours, rounded to whole seconds"
)]
pub(super) fn whole_seconds(seconds: Option<f64>) -> i32 {
    seconds
        .filter(|s| s.is_finite() && *s > 0.0)
        .map_or(-1, |s| s.round().min(f64::from(i32::MAX)) as i32)
}

/// A typed time in a video, in seconds: `1:30` (minutes and seconds),
/// `1:02:03`, or `90` (seconds). Empty is 0, which clears it. `None` when
/// it can't be read.
#[must_use]
pub fn parse_time(typed: &str) -> Option<f64> {
    let typed = typed.trim();
    if typed.contains(':') {
        return parse_length(typed);
    }
    if typed.is_empty() {
        return Some(0.0);
    }
    typed
        .parse::<f64>()
        .ok()
        .filter(|s| s.is_finite() && *s >= 0.0)
}

/// `title` with the characters file names can't hold taken out.
pub(super) fn file_safe(title: &str) -> String {
    let safe: String = title
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => ' ',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let safe = safe.split_whitespace().collect::<Vec<_>>().join(" ");
    if safe.is_empty() {
        "Service".to_owned()
    } else {
        safe
    }
}

/// A typed length in seconds: `4:30` (minutes and seconds) or `4` (minutes).
/// Empty is 0, which clears it. `None` when it can't be read.
#[must_use]
pub fn parse_length(typed: &str) -> Option<f64> {
    let typed = typed.trim();
    if typed.is_empty() {
        return Some(0.0);
    }
    let parts: Vec<&str> = typed.split(':').collect();
    let number = |text: &str| text.trim().parse::<f64>().ok().filter(|n| *n >= 0.0);
    match parts.as_slice() {
        [minutes] => number(minutes).map(|m| m * 60.0),
        [minutes, seconds] => Some(number(minutes)? * 60.0 + number(seconds)?),
        [hours, minutes, seconds] => {
            Some(number(hours)? * 3600.0 + number(minutes)? * 60.0 + number(seconds)?)
        }
        _ => None,
    }
}

impl Operator {
    #[allow(clippy::too_many_lines, reason = "one line per text")]
    pub(super) fn set_service_texts(&self) {
        let t = |id: &str| -> slint::SharedString { self.text.text(id).into() };
        let model = self.window.global::<ServiceModel<'_>>();
        model.set_new_text(t("service-panel-new"));
        model.set_open_text(t("service-panel-open"));
        model.set_empty_text(t("service-panel-empty"));
        model.set_save_text(t("service-panel-save"));
        model.set_changed_text(t("service-panel-unsaved-changes"));
        model.set_recovered_text(t("service-panel-recovered"));
        model.set_themes_heading(t("service-panel-themes"));
        model.set_actions_label(t("service-panel-actions"));
        model.set_show_text(t("service-panel-go-live"));
        model.set_move_up_text(t("service-panel-move-up"));
        model.set_move_down_text(t("service-panel-move-down"));
        model.set_to_top_text(t("service-panel-to-top"));
        model.set_to_bottom_text(t("service-panel-to-bottom"));
        model.set_remove_text(t("service-panel-remove"));
        model.set_notes_label(t("service-panel-notes"));
        model.set_properties_text(t("service-panel-properties"));
        model.set_fonts_text(t("library-panel-fonts"));
        model.set_edit_in_powerpoint_text(t("library-panel-edit-in-powerpoint"));
        model.set_edit_file_text(t("library-panel-edit-file"));
        model.set_properties_tooltip(t("service-panel-properties-tooltip"));
        model.set_properties_heading(t("service-properties-heading"));
        model.set_general_heading(t("service-properties-general"));
        model.set_showing_heading(t("service-properties-showing"));
        model.set_media_heading(t("service-properties-playing"));
        model.set_bible_heading(t("service-properties-bible"));
        model.set_title_label(t("service-properties-title"));
        model.set_arrangement_label(t("service-properties-arrangement"));
        model.set_ok_text(t("service-properties-ok"));
        model.set_cancel_text(t("library-panel-cancel"));
        model.set_length_label(t("service-panel-length"));
        model.set_length_hint(t("service-panel-length-hint"));
        model.set_list_label(t("service-panel-list"));
        model.set_expand_label(t("service-panel-expand"));
        model.set_live_text(t("service-panel-live"));
        model.set_advance_label(t("service-panel-advance"));
        model.set_seconds_text(t("service-panel-seconds"));
        model.set_loop_text(t("service-panel-loop"));
        model.set_themes_text(t("service-panel-themes"));
        model.set_undo_text(t("service-panel-undo"));
        model.set_redo_text(t("service-panel-redo"));
        model.set_times_text(t("service-panel-times"));
        model.set_theme_label(t("service-panel-theme"));
        model.set_songs_theme_label(t("service-panel-songs-theme"));
        model.set_bible_theme_label(t("service-panel-bible-theme"));
        model.set_transition_label(t("service-panel-transition"));
        model.set_plays_label(t("service-panel-plays"));
        model.set_plays_to_text(t("service-panel-plays-to"));
        model.set_time_hint(t("service-panel-time-hint"));
        model.set_preview_text(t("service-panel-preview"));
        model.set_rename_text(t("service-panel-rename"));
        model.set_rename_label(t("service-panel-rename-label"));
        model.set_edit_text(t("service-panel-edit"));
        model.set_edit_here_text(t("service-panel-edit-here"));
        model.set_library_words_text(t("service-panel-library-words"));
        model.set_own_words_text(t("service-panel-own-words"));
        model.set_expand_all_text(t("service-panel-expand-all"));
        model.set_collapse_all_text(t("service-panel-collapse-all"));
        model.set_transitions(transition_choices(
            &self.text,
            "service-panel-transition-own",
        ));
        model.set_item_transitions(transition_choices(
            &self.text,
            "service-panel-item-transition-default",
        ));
        model.set_item_transition_label(t("service-panel-item-transition"));
        model.set_passage_changed_text(t("service-panel-passage-changed"));
        model.set_refresh_passage_text(t("service-panel-passage-refresh"));
        model.set_reference_label(t("service-panel-passage-reference"));
        model.set_bible_label(t("service-panel-passage-bible"));
        model.set_second_bible_label(t("service-panel-passage-second-bible"));
        model.set_passage_layout_label(t("bible-layout"));
        model.set_passage_layouts(ModelRc::new(VecModel::from(
            std::iter::once(t("service-panel-passage-default"))
                .chain(super::bible::LAYOUT_NAMES.iter().map(|id| t(id)))
                .collect::<Vec<_>>(),
        )));
        let print = self.window.global::<crate::PrintModel<'_>>();
        print.set_heading(t("print-dialog-heading"));
        print.set_previous_text(t("print-dialog-previous"));
        print.set_page_field_text(t("print-dialog-page-field"));
        print.set_next_text(t("print-dialog-next"));
        print.set_zoom_in_text(t("print-dialog-zoom-in"));
        print.set_zoom_out_text(t("print-dialog-zoom-out"));
        print.set_fit_text(t("print-dialog-fit"));
        print.set_print_text(t("print-dialog-print"));
        print.set_save_text(t("print-dialog-save"));
        print.set_cancel_text(t("print-dialog-cancel"));
        print.set_items_text(t("print-dialog-items"));
        print.set_page_text(t("print-dialog-on-page"));
        print.set_start_times_text(t("print-dialog-start-times"));
        print.set_lengths_text(t("print-dialog-lengths"));
        print.set_notes_text(t("print-dialog-notes"));
        print.set_words_text(t("print-dialog-words"));
        print.set_sections_text(t("print-dialog-sections"));
        print.set_icons_text(t("print-dialog-icons"));
        print.set_thumbnails_text(t("print-dialog-thumbnails"));
        print.set_header_text(t("print-dialog-header"));
        print.set_page_numbers_text(t("print-dialog-page-numbers"));
        print.set_dividers_text(t("print-dialog-dividers"));
        print.set_colour_label(t("print-dialog-colour"));
        print.set_colours(ModelRc::new(VecModel::from(vec![
            t("print-dialog-full-colour"),
            t("print-dialog-black-and-white"),
        ])));
        print.set_paper_label(t("print-dialog-paper"));
        print.set_papers(ModelRc::new(VecModel::from(vec![
            t("print-dialog-a4"),
            t("print-dialog-letter"),
        ])));
    }

    #[allow(clippy::too_many_lines, reason = "one short callback each")]
    pub(super) fn connect_service(&self) {
        let weak = self.this.clone();
        let with = move |f: &dyn Fn(&Operator)| {
            if let Some(operator) = weak.upgrade() {
                f(&operator);
            }
        };
        let model = self.window.global::<ServiceModel<'_>>();
        {
            let with = with.clone();
            model.on_new_service(move || opal_crash::guard(|| with(&Operator::new_service)));
        }
        {
            let with = with.clone();
            model.on_open_service(move || opal_crash::guard(|| with(&Operator::open_service_file)));
        }
        {
            let with = with.clone();
            model.on_save(move || opal_crash::guard(|| with(&Operator::save_service)));
        }
        {
            let with = with.clone();
            model.on_undo(move || {
                opal_crash::guard(|| with(&|o| o.dispatch(opal_api::Undo {}.into())));
            });
        }
        {
            let with = with.clone();
            model.on_redo(move || {
                opal_crash::guard(|| with(&|o| o.dispatch(opal_api::Redo {}.into())));
            });
        }
        {
            let with = with.clone();
            model.on_toggle_times(move || {
                opal_crash::guard(|| {
                    with(&|o| o.dispatch(opal_api::ToggleServiceTimes {}.into()));
                });
            });
        }
        {
            let with = with.clone();
            model.on_select(move |index| opal_crash::guard(|| with(&|o| o.service_select(index))));
        }
        {
            let with = with.clone();
            model.on_thumbnail_wanted(move |index| {
                opal_crash::guard(|| {
                    if let Ok(index) = usize::try_from(index) {
                        with(&|o| o.service_thumbnail_wanted(index));
                    }
                });
            });
        }
        {
            let with = with.clone();
            model.on_activate(move |index| {
                opal_crash::guard(|| with(&|o| o.service_activate(index)));
            });
        }
        {
            let with = with.clone();
            model.on_toggle(move |index| opal_crash::guard(|| with(&|o| o.service_toggle(index))));
        }
        {
            let with = with.clone();
            model.on_move(move |by| {
                opal_crash::guard(|| with(&|o| o.service_move(Some(by), false)));
            });
        }
        {
            let with = with.clone();
            model.on_move_to(move |end| opal_crash::guard(|| with(&|o| o.service_move(None, end))));
        }
        {
            let with = with.clone();
            model.on_remove(move || opal_crash::guard(|| with(&Operator::service_remove)));
        }
        {
            let with = with.clone();
            model.on_notes_edited(move |text| {
                opal_crash::guard(|| with(&|o| o.service_notes(text.to_string())));
            });
        }
        {
            let with = with.clone();
            model.on_length_edited(move |text| {
                opal_crash::guard(|| with(&|o| o.service_length(&text)));
            });
        }
        {
            let with = with.clone();
            model.on_advance_edited(move |text| {
                opal_crash::guard(|| with(&|o| o.service_advance(&text)));
            });
        }
        {
            let with = with.clone();
            model.on_loop_toggled(move |looped| {
                opal_crash::guard(|| {
                    with(&|o| {
                        if let Some(entry) = o.service.borrow().selected.clone() {
                            o.dispatch(Command::SetServiceEntry(SetServiceEntry {
                                entry,
                                looped: Some(looped),
                                ..entry_change()
                            }));
                        }
                    });
                });
            });
        }
        self.connect_service_choices(&with);
        self.connect_service_list(&with);
    }

    /// Choosing entries, the list's keys, renaming and the entry menu.
    #[allow(clippy::too_many_lines, reason = "one short callback each")]
    fn connect_service_list(&self, with: &(impl Fn(&dyn Fn(&Operator)) + Clone + 'static)) {
        let model = self.window.global::<ServiceModel<'_>>();
        {
            let with = with.clone();
            model.on_choose(move |index, extend, toggle| {
                opal_crash::guard(|| {
                    with(&|o| o.service_choose(index, extend, toggle));
                });
            });
        }
        {
            let weak = self.this.clone();
            self.window.global::<crate::LibraryModel<'_>>().on_typed(
                move |tab, text, control, alt, shift, meta| {
                    opal_crash::guard(|| {
                        let press = crate::shortcuts::KeyPress {
                            text: text.to_string(),
                            control,
                            alt,
                            shift,
                            meta,
                        };
                        weak.upgrade()
                            .map_or(-1, |operator| operator.library_typed(tab, &press))
                    })
                },
            );
        }
        {
            let weak = self.this.clone();
            self.window.global::<crate::LibraryModel<'_>>().on_list_key(
                move |tab, text, control, alt, shift, meta| {
                    opal_crash::guard(|| {
                        let press = crate::shortcuts::KeyPress {
                            text: text.to_string(),
                            control,
                            alt,
                            shift,
                            meta,
                        };
                        weak.upgrade()
                            .is_some_and(|operator| operator.library_list_key(tab, &press))
                    })
                },
            );
        }
        {
            let weak = self.this.clone();
            model.on_list_key(move |text, control, alt, shift, meta| {
                opal_crash::guard(|| {
                    let press = crate::shortcuts::KeyPress {
                        text: text.to_string(),
                        control,
                        alt,
                        shift,
                        meta,
                    };
                    weak.upgrade()
                        .is_some_and(|operator| operator.service_list_key(&press))
                })
            });
        }
        {
            let with = with.clone();
            model.on_rename(move |index| opal_crash::guard(|| with(&|o| o.service_rename(index))));
        }
        {
            let with = with.clone();
            model.on_renamed(move |index, text| {
                opal_crash::guard(|| {
                    with(&|o| o.service_renamed(index, text.as_str()));
                });
            });
        }
        {
            let with = with.clone();
            model.on_rename_cancelled(move || {
                opal_crash::guard(|| {
                    with(&|o| {
                        let model = o.window.global::<ServiceModel<'_>>();
                        model.set_renaming(-1);
                        model.set_keys_requests(model.get_keys_requests().wrapping_add(1));
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_preview(move |index| {
                opal_crash::guard(|| {
                    with(&|o| {
                        if let Some((entry, slide)) = o.service_row(index) {
                            o.preview_entry(entry, slide);
                        }
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_edit(move |index| {
                opal_crash::guard(|| with(&|o| o.service_edit(index, false)));
            });
        }
        {
            let with = with.clone();
            model.on_edit_here(move |index| {
                opal_crash::guard(|| with(&|o| o.service_edit(index, true)));
            });
        }
        {
            let with = with.clone();
            model.on_library_words(move |index| {
                opal_crash::guard(|| with(&|o| o.service_library_words(index)));
            });
        }
        {
            let with = with.clone();
            model.on_properties(move |index| {
                opal_crash::guard(|| with(&|o| o.open_properties(index)));
            });
        }
        {
            let with = with.clone();
            model.on_edit_file({
                let with = with.clone();
                move |index| {
                    opal_crash::guard(|| {
                        with(&|o| {
                            let item = o.service_row(index).and_then(|(entry, _)| {
                                let view = o.service.borrow();
                                let entries = &view.service.as_ref()?.entries;
                                entries.iter().find(|e| e.id == entry)?.item.clone()
                            });
                            if let Some(id) = item {
                                o.dispatch(opal_api::EditPresentationFile { id }.into());
                            }
                        });
                    });
                }
            });
            model.on_show_fonts(move |index| {
                opal_crash::guard(|| {
                    with(&|o| {
                        let item = o.service_row(index).and_then(|(entry, _)| {
                            let view = o.service.borrow();
                            let entries = &view.service.as_ref()?.entries;
                            entries.iter().find(|e| e.id == entry)?.item.clone()
                        });
                        if let Some(id) = item {
                            o.show_presentation_fonts(id);
                        }
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_properties_closed(move || {
                opal_crash::guard(|| with(&Operator::close_properties));
            });
        }
        {
            let with = with.clone();
            model.on_arrangement_chosen(move |index| {
                opal_crash::guard(|| with(&|o| o.arrangement_chosen(index)));
            });
        }
        {
            let with = with.clone();
            model.on_properties_cancelled(move || {
                opal_crash::guard(|| with(&Operator::cancel_properties));
            });
        }
        {
            let with = with.clone();
            model.on_title_edited(move |text| {
                opal_crash::guard(|| {
                    with(&|o| {
                        let entry = o.service.borrow().selected.clone();
                        if let Some(entry) = entry {
                            o.set_entry_title(entry, &text);
                        }
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_expand_all(move |expand| {
                opal_crash::guard(|| {
                    with(&|o| {
                        o.dispatch(if expand {
                            Command::ExpandEntries(opal_api::ExpandEntries {
                                entries: Vec::new(),
                            })
                        } else {
                            Command::CollapseEntries(opal_api::CollapseEntries {
                                entries: Vec::new(),
                            })
                        });
                    });
                });
            });
        }
    }

    /// The details form's choices: themes, transitions, where a video
    /// plays, a loop's items, and printing.
    #[allow(clippy::too_many_lines, reason = "one short callback each")]
    fn connect_service_choices(&self, with: &(impl Fn(&dyn Fn(&Operator)) + Clone + 'static)) {
        let model = self.window.global::<ServiceModel<'_>>();
        {
            let with = with.clone();
            model.on_refresh_passage(move || {
                opal_crash::guard(|| with(&Operator::refresh_selected_passage));
            });
        }
        {
            let with = with.clone();
            model.on_reference_edited(move |text| {
                opal_crash::guard(|| with(&|o| o.passage_reference_edited(&text)));
            });
        }
        {
            let with = with.clone();
            model.on_bible_chosen(move |index| {
                opal_crash::guard(|| with(&|o| o.passage_bible_chosen(index, false)));
            });
        }
        {
            let with = with.clone();
            model.on_second_bible_chosen(move |index| {
                opal_crash::guard(|| {
                    with(&|o| o.passage_bible_chosen(index, true));
                });
            });
        }
        {
            let with = with.clone();
            model.on_passage_layout_chosen(move |index| {
                opal_crash::guard(|| {
                    with(&|o| {
                        // The first choice is the default; then each layout style.
                        let layout = super::bible::layout_at(index - 1).map_or("", |l| l.name());
                        o.change_selected(|change| change.verse_layout = Some(layout.to_owned()));
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_entry_theme_chosen(move |index| {
                opal_crash::guard(|| {
                    with(&|o| {
                        let theme = o.theme_choice(index, ThemeList::Entry);
                        o.change_selected(|change| change.theme = Some(theme.clone()));
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_service_theme_chosen(move |index| {
                opal_crash::guard(|| {
                    with(&|o| o.set_service_theme(index, false));
                });
            });
        }
        {
            let with = with.clone();
            model.on_bible_theme_chosen(move |index| {
                opal_crash::guard(|| {
                    with(&|o| o.set_service_theme(index, true));
                });
            });
        }
        {
            let with = with.clone();
            model.on_transition_chosen(move |index| {
                opal_crash::guard(|| {
                    with(&|o| {
                        let (kind, direction) = transition_choice(index);
                        o.change_selected(|change| {
                            change.transition = Some(kind.to_owned());
                            change.transition_direction = direction.map(str::to_owned);
                        });
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_transition_seconds_edited(move |text| {
                opal_crash::guard(|| {
                    with(&|o| o.service_transition_seconds(&text, false));
                });
            });
        }
        {
            let with = with.clone();
            model.on_item_transition_chosen(move |index| {
                opal_crash::guard(|| {
                    with(&|o| {
                        let (kind, direction) = transition_choice(index);
                        o.change_selected(|change| {
                            change.item_transition = Some(kind.to_owned());
                            change.item_transition_direction = direction.map(str::to_owned);
                        });
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_item_transition_seconds_edited(move |text| {
                opal_crash::guard(|| {
                    with(&|o| o.service_transition_seconds(&text, true));
                });
            });
        }
        {
            let with = with.clone();
            model.on_start_edited(move |text| {
                opal_crash::guard(|| with(&|o| o.service_play_time(&text, true)));
            });
        }
        {
            let with = with.clone();
            model.on_end_edited(move |text| {
                opal_crash::guard(|| with(&|o| o.service_play_time(&text, false)));
            });
        }
        let print = self.window.global::<crate::PrintModel<'_>>();
        {
            let weak = self.this.clone();
            print.on_page_label(move |page, count| {
                weak.upgrade()
                    .map_or_else(slint::SharedString::new, |operator| {
                        operator
                            .text
                            .text_with(
                                "print-dialog-page",
                                &[("page", &page.to_string()), ("count", &count.to_string())],
                            )
                            .into()
                    })
            });
        }
        {
            let weak = self.this.clone();
            print.on_page_of(move |count| {
                weak.upgrade()
                    .map_or_else(slint::SharedString::new, |operator| {
                        operator
                            .text
                            .text_with("print-dialog-page-of", &[("count", &count.to_string())])
                            .into()
                    })
            });
        }
        {
            let with = with.clone();
            print.on_options_changed(move || {
                opal_crash::guard(|| with(&Operator::count_print_pages));
            });
        }
        {
            let with = with.clone();
            print.on_zoom_changed(move || {
                opal_crash::guard(|| with(&Operator::sharpen_print_pages));
            });
        }
        {
            let with = with.clone();
            print.on_print(move || opal_crash::guard(|| with(&Operator::print_service)));
        }
        {
            let with = with.clone();
            print.on_save(move || opal_crash::guard(|| with(&Operator::save_service_pdf)));
        }
        {
            let with = with.clone();
            print.on_cancelled(move || {
                opal_crash::guard(|| {
                    with(&|o| o.window.global::<crate::PrintModel<'_>>().set_open(false));
                });
            });
        }
    }

    /// Changes the selected entry with `change`.
    /// Asks whether passage `entry`'s Bible has other words now, for the
    /// hint in the details; none for no passage.
    fn check_passage(&self, entry: Option<String>) {
        let model = self.window.global::<ServiceModel<'_>>();
        let Some(entry) = entry else {
            model.set_passage_changed(false);
            return;
        };
        let operator = self.rc();
        let core = self.core.clone();
        spawn(async move {
            let changed = core
                .ask(opal_api::GetPassageStatus {
                    entry: entry.clone(),
                })
                .await
                .is_ok_and(|status| status.changed);
            // Only if it is still the one chosen.
            if operator.service.borrow().selected.as_deref() == Some(entry.as_str()) {
                operator
                    .window
                    .global::<ServiceModel<'_>>()
                    .set_passage_changed(changed);
            }
        });
    }

    /// Takes the chosen passage's words from its Bible again.
    fn refresh_selected_passage(&self) {
        let Some(entry) = self.service.borrow().selected.clone() else {
            return;
        };
        self.dispatch(Command::RefreshPassage(opal_api::RefreshPassage { entry }));
    }

    fn change_selected(&self, change: impl FnOnce(&mut SetServiceEntry)) {
        let Some(entry) = self.service.borrow().selected.clone() else {
            return;
        };
        let mut command = SetServiceEntry {
            entry,
            ..entry_change()
        };
        change(&mut command);
        self.dispatch(Command::SetServiceEntry(command));
    }

    /// The theme id for choice `index` of picker `list`: empty for the
    /// usual theme (the first choice).
    fn theme_choice(&self, index: i32, list: ThemeList) -> String {
        let view = self.service.borrow();
        let entry = view.entry_themes.borrow();
        let ids = match list {
            ThemeList::Service => &view.themes,
            ThemeList::Bible => &view.bible_themes,
            ThemeList::Entry => &*entry,
        };
        usize::try_from(index)
            .ok()
            .and_then(|i| i.checked_sub(1))
            .and_then(|i| ids.get(i).cloned())
            .unwrap_or_default()
    }

    fn set_service_theme(&self, index: i32, bible: bool) {
        let list = if bible {
            ThemeList::Bible
        } else {
            ThemeList::Service
        };
        let theme = Some(self.theme_choice(index, list)).filter(|d| !d.is_empty());
        self.dispatch(Command::SetServiceTheme(opal_api::SetServiceTheme {
            theme,
            bible,
        }));
    }

    /// How long the selected entry's transition takes: between its slides,
    /// or (`item`) into it from the item before.
    fn service_transition_seconds(&self, typed: &str, item: bool) {
        let typed = typed.trim();
        let seconds = if typed.is_empty() {
            Some(None)
        } else {
            typed
                .parse::<f64>()
                .ok()
                .filter(|s| (0.0..=10.0).contains(s))
                .map(Some)
        };
        let Some(seconds) = seconds else {
            self.show_message(&self.text.text("service-panel-transition-problem"), true);
            return;
        };
        let kind = {
            let view = self.service.borrow();
            view.selected
                .as_ref()
                .and_then(|id| view.service.as_ref()?.entries.iter().find(|e| &e.id == id))
                .and_then(|e| {
                    if item {
                        e.item_transition.clone()
                    } else {
                        e.transition.clone()
                    }
                })
        };
        // A length goes with a transition; without one, the theme's own
        // (or the default) is kept.
        let Some(kind) = kind else { return };
        self.change_selected(|change| {
            if item {
                change.item_transition = Some(kind.kind.clone());
                change.item_transition_seconds = seconds;
                change.item_transition_direction.clone_from(&kind.direction);
            } else {
                change.transition = Some(kind.kind.clone());
                change.transition_seconds = seconds;
                change.transition_direction.clone_from(&kind.direction);
            }
        });
    }

    /// Where the selected video or sound starts (`start`) or ends playing.
    fn service_play_time(&self, typed: &str, start: bool) {
        let Some(seconds) = parse_time(typed) else {
            self.show_message(&self.text.text("service-panel-time-problem"), true);
            return;
        };
        self.change_selected(|change| {
            if start {
                change.start = Some(seconds);
            } else {
                change.end = Some(seconds);
            }
        });
    }

    /// Opens the print dialog, if a service is open, with the choices
    /// made last.
    pub(super) fn open_print(&self) {
        let has_times = {
            let view = self.service.borrow();
            let Some(service) = view.service.as_ref() else {
                drop(view);
                self.show_error(&ApiError::NoService);
                return;
            };
            service.time.is_some()
                || service.planned_length > 0.0
                || service
                    .entries
                    .iter()
                    .any(|entry| entry.planned_start > 0.0 || entry.length.is_some())
        };
        let operator = self.rc();
        let core = self.core.clone();
        spawn(async move {
            let options = core.ask(opal_api::GetSettings {}).await.map_or_else(
                |_| opal_api::PrintOptions::default(),
                |settings| settings.print,
            );
            let print = operator.window.global::<crate::PrintModel<'_>>();
            show_print_options(&print, options);
            print.set_has_times(has_times);
            // `unavailable` stays as the last preview found it: this
            // computer can draw the pages or it can't.
            print.set_page(1);
            print.set_pages(0);
            print.set_zoom(1.0);
            print.set_open(true);
            operator.count_print_pages();
        });
    }

    /// Draws the running order's pages exactly as they will print
    /// (`service.preview_order`), for the preview.
    fn count_print_pages(&self) {
        let print = self.window.global::<crate::PrintModel<'_>>();
        if print.get_unavailable() {
            return;
        }
        print.set_pages(0);
        self.draw_print_pages();
    }

    /// Zoomed in past what the pages were drawn for: draws them again,
    /// sharper, keeping the ones shown until the new ones are ready.
    pub(super) fn sharpen_print_pages(&self) {
        let print = self.window.global::<crate::PrintModel<'_>>();
        if print.get_unavailable() || print_resolution(print.get_zoom()) <= self.print_drawn.get() {
            return;
        }
        self.draw_print_pages();
    }

    /// Asks for the pages at the size the zoom needs, and shows them.
    fn draw_print_pages(&self) {
        let print = self.window.global::<crate::PrintModel<'_>>();
        let options = print_options(&print);
        let longest = print_resolution(print.get_zoom());
        let operator = self.rc();
        let core = self.core.clone();
        spawn(async move {
            let answer = core
                .ask(opal_api::PreviewServiceOrder { options, longest })
                .await;
            let print = operator.window.global::<crate::PrintModel<'_>>();
            // Only if it is still the same question.
            if !print.get_open()
                || print_options(&print) != options
                || print_resolution(print.get_zoom()) != longest
            {
                return;
            }
            let preview = match answer {
                Ok(preview) => preview,
                Err(error) => {
                    print.set_open(false);
                    operator.show_error(&error);
                    return;
                }
            };
            let pictures: Vec<slint::Image> = preview
                .pages
                .iter()
                .filter_map(|page| page.path.as_deref())
                .filter_map(|path| slint::Image::load_from_path(std::path::Path::new(path)).ok())
                .collect();
            let pages = i32::try_from(pictures.len()).unwrap_or(0);
            operator.print_drawn.set(longest);
            print.set_pictures(ModelRc::new(VecModel::from(pictures)));
            // No pages: this computer can't draw them, so no preview.
            print.set_unavailable(pages == 0);
            print.set_pages(pages);
            print.set_page(print.get_page().clamp(1, pages.max(1)));
        });
    }

    /// Print…: prints the running order with the computer's print dialog
    /// (`service.print_order`).
    fn print_service(&self) {
        let print = self.window.global::<crate::PrintModel<'_>>();
        print.set_open(false);
        let options = print_options(&print);
        self.dispatch(opal_api::PrintServiceOrder { options }.into());
    }

    /// Save PDF…: asks where, then saves the running order there
    /// (`service.export_order`).
    fn save_service_pdf(&self) {
        let print = self.window.global::<crate::PrintModel<'_>>();
        let options = print_options(&print);
        let title = self
            .service
            .borrow()
            .service
            .as_ref()
            .map_or_else(String::new, |s| s.title.clone());
        let name = format!(
            "{} – {}.pdf",
            self.text.text("print-dialog-file"),
            file_safe(&title)
        );
        let operator = self.rc();
        spawn(async move {
            let text = &operator.text;
            let Some(mut path) = crate::pickers::save_file(
                &operator.window,
                &text.text("print-save-title"),
                &text.text("print-save-kind"),
                &["pdf"],
                &name,
            )
            .await
            else {
                // Cancelled: the dialog stays, as it was.
                return;
            };
            operator
                .window
                .global::<crate::PrintModel<'_>>()
                .set_open(false);
            if !path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
            {
                path.set_extension("pdf");
            }
            let file = path
                .file_name()
                .map_or_default(|n| n.to_string_lossy().into_owned());
            match operator
                .core
                .dispatch(opal_api::ExportServiceOrder {
                    path: path.to_string_lossy().into_owned(),
                    options,
                })
                .await
            {
                Ok(_) => operator.show_message(
                    &text.text_with("export-slides-saved", &[("file", &file)]),
                    false,
                ),
                Err(error) => operator.show_error(&error),
            }
        });
    }

    /// Whether an entry of the open service shows library item `id`, or
    /// uses it as its theme.
    pub(super) fn service_uses(&self, id: &str) -> bool {
        self.service
            .borrow()
            .service
            .as_ref()
            .is_some_and(|service| {
                service
                    .entries
                    .iter()
                    .any(|e| e.item.as_deref() == Some(id) || e.theme.as_deref() == Some(id))
            })
    }

    /// Reads the open service and shows it, with the slides of entries
    /// shown expanded read again.
    pub(super) async fn refresh_service(&self) {
        match self.core.ask(GetServiceState {}).await {
            Ok(state) => {
                let open: Vec<String> = {
                    let mut view = self.service.borrow_mut();
                    view.service = state.service;
                    let ids: Vec<String> = view
                        .service
                        .iter()
                        .flat_map(|s| s.entries.iter().map(|e| e.id.clone()))
                        .collect();
                    // Entries the service no longer has can't be chosen.
                    view.chosen.retain(|id| ids.contains(id));
                    if view.selected.as_ref().is_some_and(|id| !ids.contains(id)) {
                        view.selected = None;
                        view.slide = None;
                    }
                    let open: Vec<String> = view
                        .service
                        .iter()
                        .flat_map(|s| {
                            s.entries
                                .iter()
                                .filter(|e| e.expanded)
                                .map(|e| e.id.clone())
                        })
                        .collect();
                    view.expanded.retain(|id, _| open.contains(id));
                    if view.slide.is_some()
                        && view.selected.as_ref().is_none_or(|id| !open.contains(id))
                    {
                        view.slide = None;
                    }
                    open
                };
                for entry in open {
                    // A loop shows its items, which `service.state` has.
                    if self.service_entry_loops(&entry) {
                        self.service.borrow_mut().expanded.insert(
                            entry,
                            opal_api::EntrySlides {
                                slides: Vec::new(),
                                raised: Vec::new(),
                                notes: Vec::new(),
                                notes_marks: Vec::new(),
                                sections: Vec::new(),
                            },
                        );
                        continue;
                    }
                    if let Ok(slides) = self
                        .core
                        .ask(opal_api::GetEntrySlides {
                            entry: entry.clone(),
                        })
                        .await
                    {
                        self.service.borrow_mut().expanded.insert(entry, slides);
                    }
                }
                self.refresh_service_choices().await;
                self.show_service();
                self.check_listed_fonts();
                self.refresh_entry_theme().await;
            }
            Err(error) => self.show_error(&error),
        }
    }

    /// Says which theme the selected entry shows with, naming the theme
    /// level when that is why; and, at global level, that the service's
    /// own themes aren't used.
    pub(super) async fn refresh_entry_theme(&self) {
        let level = self.core.ask(opal_api::GetSettings {}).await.map_or_else(
            |_| opal_api::ThemeLevel::Item,
            |settings| settings.theme_level,
        );
        let model = self.window.global::<ServiceModel<'_>>();
        model.set_themes_level_hint(if level == opal_api::ThemeLevel::Global {
            self.text.text("service-panel-themes-unused").into()
        } else {
            slint::SharedString::new()
        });
        // Only entries the theme rule dresses: not headings, loops,
        // pictures, videos or presentations, which show as they are.
        let asked = {
            let view = self.service.borrow();
            view.selected.clone().filter(|id| {
                view.service.as_ref().is_some_and(|service| {
                    service
                        .entries
                        .iter()
                        .any(|e| &e.id == id && entry_themed(e))
                })
            })
        };
        let answer = match &asked {
            Some(entry) => self
                .core
                .ask(opal_api::GetEntryTheme {
                    entry: entry.clone(),
                })
                .await
                .ok(),
            None => None,
        };
        // The selection may have moved on while asking.
        if self.service.borrow().selected != asked {
            return;
        }
        let hint = answer.map_or_else(String::new, |theme| {
            let source = opal_model::theme::ThemeSource::from_name(&theme.source)
                .unwrap_or(opal_model::theme::ThemeSource::Builtin);
            let level = model_level(theme.level);
            let title = theme
                .title
                .unwrap_or_else(|| self.text.text("editor-theme-builtin"));
            self.text.text_with(
                "service-panel-shows-with",
                &[
                    ("title", &title),
                    ("source", &theme_source(&self.text, source, level)),
                ],
            )
        });
        model.set_entry_theme_hint(hint.into());
    }

    /// Lights an entry just added to the service shown before (not one
    /// that was opened), so the eye finds it; the highlight goes after a
    /// moment.
    fn mark_added(&self, service: &opal_api::ServiceInfo) {
        let ids: Vec<String> = service.entries.iter().map(|e| e.id.clone()).collect();
        let added = {
            let known = self.service_known.borrow();
            if known.0 == service.id {
                ids.iter().rev().find(|id| !known.1.contains(id)).cloned()
            } else {
                None
            }
        };
        *self.service_known.borrow_mut() = (service.id.clone(), ids);
        let Some(added) = added else { return };
        let model = self.window.global::<ServiceModel<'_>>();
        model.set_added_id(added.into());
        let weak = self.this.clone();
        self.added_timer.start(
            slint::TimerMode::SingleShot,
            // Held as long as Motion's `highlight-hold`, then it fades.
            std::time::Duration::from_millis(150),
            move || {
                opal_crash::guard(|| {
                    if let Some(operator) = weak.upgrade() {
                        let model = operator.window.global::<ServiceModel<'_>>();
                        model.set_added_id(slint::SharedString::new());
                        model.set_added_row(-1);
                    }
                });
            },
        );
    }

    #[allow(clippy::too_many_lines, reason = "the running order, row by row")]
    pub(super) fn show_service(&self) {
        let model = self.window.global::<ServiceModel<'_>>();
        let view = self.service.borrow();
        self.show_window_title(view.service.as_ref());
        self.show_status_bar();
        let Some(service) = &view.service else {
            model.set_open(false);
            crate::docking::sync(&self.service_rows, Vec::new());
            model.set_rows(ModelRc::from(self.service_rows.clone()));
            model.set_selected(-1);
            return;
        };
        model.set_open(true);
        self.mark_added(service);
        model.set_title(self.service_name(service).into());
        model.set_saved(service.saved);
        // Saved once and changed since, or new with something in it.
        model
            .set_changed(!service.saved && (service.file.is_some() || !service.entries.is_empty()));
        model.set_recovered(service.recovered);
        // Running times only once something has a planned length.
        let times = times_shown(service) && model.get_times_on();
        model.set_times_available(times_shown(service));
        let mut targets = Vec::new();
        let mut rows: Vec<ServiceRow> = Vec::new();
        for entry in &service.entries {
            let heading = entry.kind == "heading";
            let mut detail = Vec::new();
            // Renamed for this service: what it really is comes first.
            // A passage's reference is its title already: it says so again
            // only when it has a title of its own that doesn't.
            if let Some(original) = &entry.original_title
                && !(entry.kind == "passage" && same_reference(&entry.title, original))
            {
                detail.push(original.clone());
            }
            let loop_kind = super::service_loops::loop_kind(entry);
            // A presentation Opal draws: its fonts, and a mark while any
            // are missing.
            let fonts = entry
                .item
                .as_deref()
                .filter(|_| entry.item_kind.as_deref() == Some("presentation"))
                .and_then(|id| self.listed_fonts(id));
            if own_words(entry) {
                detail.push(self.text.text(if loop_kind == 0 {
                    "service-panel-own-words"
                } else {
                    "service-panel-own-changes"
                }));
            }
            // A loop: how many items, and how long a round takes.
            if let Some(looping) = &entry.looping {
                detail.push(super::service_loops::loop_summary(&self.text, looping));
            }
            // Which arrangement, when it isn't the item's default.
            if let Some(name) = &entry.variation_name {
                detail.push(name.clone());
            }
            // The note's first line; the whole note is in the tooltip.
            if let Some(first) = first_line(entry.notes.as_deref()) {
                detail.push(first.to_owned());
            }
            let expanded = view.expanded.get(&entry.id);
            let live = service.live_entry.as_deref() == Some(entry.id.as_str());
            rows.push(ServiceRow {
                id: entry.id.as_str().into(),
                title: entry.title.as_str().into(),
                detail: detail.join("  ·  ").into(),
                heading,
                live,
                notes: entry.notes.as_deref().unwrap_or_default().trim().into(),
                start: if times {
                    clock(entry.planned_start).into()
                } else {
                    slint::SharedString::new()
                },
                #[allow(
                    clippy::cast_possible_truncation,
                    reason = "a service's times fit a float"
                )]
                start_seconds: entry.planned_start.max(0.0).round() as f32,
                kind: kind_colour(entry),
                expandable: !heading,
                expanded: expanded.is_some(),
                slide: false,
                section: slint::SharedString::new(),
                section_colour: -1,
                top: 0.0,
                height: 0.0,
                next_gap: 0,
                chosen: view.chosen.contains(&entry.id),
                own_words: own_words(entry),
                background: takes_background(entry),
                loop_kind,
                can_loop: super::service_loops::can_loop(entry),
                problem: super::presentation_fonts::with_problem(
                    &entry
                        .problem
                        .as_ref()
                        .map_or_default(|p| crate::text::problem(&self.text, &p.problem)),
                    fonts.as_deref().unwrap_or_default(),
                )
                .into(),
                fonts: fonts.is_some(),
                edit_file: edit_file(entry),
                problem_error: entry
                    .problem
                    .as_ref()
                    .is_some_and(|p| p.severity == opal_api::IssueSeverity::Error),
                ..ServiceRow::default()
            });
            targets.push((entry.id.clone(), None));
            // A loop's items, with their times, the one showing live
            // marked.
            if let (Some(looping), Some(_)) = (&entry.looping, expanded) {
                let playing = live.then(|| self.live_loop_item(looping)).flatten();
                for (index, row) in
                    super::service_loops::loop_item_rows(&self.text, &entry.id, looping, playing)
                        .into_iter()
                        .enumerate()
                {
                    rows.push(row);
                    targets.push((
                        entry.id.clone(),
                        Some(super::service_loops::LOOP_ITEM + index),
                    ));
                }
            } else if let Some(slides) = expanded {
                // Its slides, each with its section's name where one
                // starts.
                for (index, row) in self.slide_rows(&entry.id, slides).into_iter().enumerate() {
                    rows.push(row);
                    targets.push((entry.id.clone(), Some(index)));
                }
            }
        }
        for (row, (entry, slide)) in rows.iter_mut().zip(&targets) {
            if let Some((id, index)) = pictured_row(service, entry, *slide) {
                row.pictured = true;
                // A presentation's slide is only numbered: the number is
                // there already, and the picture says the rest.
                if row.slide && row.title == row.start {
                    row.title = slint::SharedString::new();
                }
                if let Some(thumb) = self.thumb_held(&id, index) {
                    row.thumbnail = thumb.image();
                    row.no_picture = thumb.none();
                    row.redrawing = thumb.redrawing();
                }
            }
        }
        let entry = view
            .selected
            .as_ref()
            .and_then(|id| service.entries.iter().find(|e| &e.id == id));
        let selected = view.selected.as_ref().and_then(|id| {
            targets
                .iter()
                .position(|(e, slide)| e == id && *slide == view.slide)
                .or_else(|| {
                    targets
                        .iter()
                        .position(|(e, slide)| e == id && slide.is_none())
                })
        });
        model.set_chosen_count(i32::try_from(view.chosen.len()).unwrap_or(i32::MAX));
        model.set_remove_chosen_text(
            self.text
                .text_with(
                    "service-panel-remove-chosen",
                    &[("count", &view.chosen.len().to_string())],
                )
                .into(),
        );
        self.show_loop_choices(service, &view.chosen);
        model.set_click_previews(self.view.borrow().behaviour.click_previews);
        let has_slides = || service.entries.iter().filter(|e| e.kind != "heading");
        model.set_all_expanded(has_slides().next().is_some() && has_slides().all(|e| e.expanded));
        place_rows(&mut rows);
        crate::docking::sync(&self.service_rows, rows);
        model.set_rows(ModelRc::from(self.service_rows.clone()));
        model.set_selected(selected.and_then(|i| i32::try_from(i).ok()).unwrap_or(-1));
        model.set_notes(
            entry
                .and_then(|e| e.notes.clone())
                .unwrap_or_default()
                .into(),
        );
        model.set_length(
            entry
                .and_then(|e| e.length)
                .map_or_else(String::new, clock)
                .into(),
        );
        model.set_length_seconds(whole_seconds(entry.and_then(|e| e.length)));
        model.set_selected_item(entry.is_some_and(|e| e.kind != "heading"));
        model.set_selected_themed(entry.is_some_and(entry_themed));
        model.set_entry_title(entry.map_or_else(String::new, |e| e.title.clone()).into());
        model.set_own_title(entry.is_some_and(|e| e.original_title.is_some()));
        // The properties are the selected entry's: with none, they close.
        if entry.is_none() {
            model.set_properties_open(false);
        }
        let advance = entry.and_then(|e| e.advance);
        model.set_advance(
            advance
                .map_or_else(String::new, |a| format!("{}", a.seconds))
                .into(),
        );
        model.set_looped(advance.is_some_and(|a| a.looped));
        self.show_entry_choices(&view, service, entry);
        drop(view);
        // The row of an entry just added, to bring into view.
        let added = model.get_added_id();
        if !added.is_empty() {
            let row = targets
                .iter()
                .position(|(id, slide)| id.as_str() == added.as_str() && slide.is_none());
            model.set_added_row(row.and_then(|row| i32::try_from(row).ok()).unwrap_or(-1));
        }
        self.service.borrow_mut().rows = targets;
    }

    /// The selected entry's theme, transition, part to play and looping
    /// set, and the service's themes.
    fn show_entry_choices(
        &self,
        view: &ServiceView,
        service: &ServiceInfo,
        entry: Option<&opal_api::EntryInfo>,
    ) {
        let model = self.window.global::<ServiceModel<'_>>();
        let theme_index = |ids: &[String], id: Option<&String>| -> i32 {
            id.and_then(|id| ids.iter().position(|d| d == id))
                .and_then(|at| i32::try_from(at + 1).ok())
                .unwrap_or(0)
        };
        model.set_service_theme(theme_index(&view.themes, service.theme.as_ref()));
        model.set_bible_theme(theme_index(
            &view.bible_themes,
            service.bible_theme.as_ref(),
        ));
        // The entry's list: the themes for its kind of item, and the one
        // it has already, whatever that is for.
        let own = entry.and_then(|e| e.theme.as_ref());
        let kind = entry.and_then(|e| e.item_kind.clone()).unwrap_or_default();
        let passage = entry.is_some_and(|e| e.kind == "passage");
        let fitting: Vec<&(String, String, Option<String>)> = view
            .theme_list
            .iter()
            .filter(|(id, _, theme_for)| {
                Some(id) == own
                    || super::themes::theme_fits(
                        theme_for.as_deref(),
                        if passage { "slides" } else { kind.as_str() },
                        passage,
                    )
            })
            .collect();
        let ids: Vec<String> = fitting.iter().map(|(id, ..)| id.clone()).collect();
        let mut names: Vec<slint::SharedString> =
            vec![self.text.text("service-panel-usual-theme").into()];
        names.extend(fitting.iter().map(|(_, title, _)| title.as_str().into()));
        model.set_entry_themes(ModelRc::new(VecModel::from(names)));
        model.set_entry_theme(theme_index(&ids, own));
        *view.entry_themes.borrow_mut() = ids;
        let seconds = |t: Option<&opal_api::EntryTransition>| -> slint::SharedString {
            t.and_then(|t| t.seconds)
                .map_or_else(String::new, |s| format!("{s:.1}"))
                .into()
        };
        let transition = entry.and_then(|e| e.transition.as_ref());
        model.set_transition(transition_index(transition));
        model.set_transition_seconds(seconds(transition));
        let item_transition = entry.and_then(|e| e.item_transition.as_ref());
        model.set_item_transition(transition_index(item_transition));
        model.set_item_transition_seconds(seconds(item_transition));
        model.set_selected_plays(entry.is_some_and(|e| e.plays));
        let passage = entry.and_then(|e| e.passage.as_ref());
        model.set_selected_passage(passage.is_some());
        self.check_passage(entry.filter(|_| passage.is_some()).map(|e| e.id.clone()));
        self.show_passage_source(entry.filter(|_| passage.is_some()));
        model.set_passage_layout(
            passage
                .and_then(|p| p.verse_layout)
                .map_or(0, |layout| super::bible::layout_index(layout) + 1),
        );
        let time = |t: Option<f64>| t.map_or_else(String::new, clock);
        model.set_start_at(time(entry.and_then(|e| e.start)).into());
        model.set_end_at(time(entry.and_then(|e| e.end)).into());
        model.set_start_seconds(whole_seconds(entry.and_then(|e| e.start)));
        model.set_end_seconds(whole_seconds(entry.and_then(|e| e.end)));
        self.show_entry_arrangements(view, entry);
    }

    /// The chosen entry's arrangements, in its properties: read from its
    /// item while the properties are open, then the one it shows chosen.
    fn show_entry_arrangements(&self, view: &ServiceView, entry: Option<&opal_api::EntryInfo>) {
        let model = self.window.global::<ServiceModel<'_>>();
        let item = entry
            .filter(|e| e.kind == "item" && !e.own_copy)
            .and_then(|e| e.item.clone());
        let Some(item) = item else {
            model.set_arrangements(ModelRc::default());
            return;
        };
        match &view.arrangements {
            Some((id, ids)) if *id == item => {
                let chosen = entry
                    .and_then(|e| e.variation.as_ref())
                    .and_then(|v| ids.iter().position(|id| id == v))
                    .unwrap_or(0);
                model.set_arrangement(i32::try_from(chosen).unwrap_or(0));
            }
            _ if model.get_properties_open() => {
                model.set_arrangements(ModelRc::default());
                let operator = self.rc();
                let core = self.core.clone();
                spawn(async move {
                    let Ok(details) = core.ask(opal_api::GetItem { id: item.clone() }).await else {
                        return;
                    };
                    let choices = arrangement_choices(&operator.text, &details.item);
                    let (ids, names): (Vec<String>, Vec<slint::SharedString>) =
                        choices.into_iter().unzip();
                    operator.service.borrow_mut().arrangements = Some((item, ids));
                    operator
                        .window
                        .global::<ServiceModel<'_>>()
                        .set_arrangements(ModelRc::new(VecModel::from(names)));
                    operator.show_service();
                });
            }
            _ => model.set_arrangements(ModelRc::default()),
        }
    }

    /// A choice of arrangement in the properties: the entry shows it, for
    /// this service only. The first is the item's default.
    pub(super) fn arrangement_chosen(&self, index: i32) {
        let change = {
            let view = self.service.borrow();
            let Some(entry) = view.selected.clone() else {
                return;
            };
            let Some((_, ids)) = &view.arrangements else {
                return;
            };
            let Some(id) = usize::try_from(index).ok().and_then(|at| ids.get(at)) else {
                return;
            };
            // The default is shown by choosing none, so it follows the
            // item's.
            let variation = if index == 0 {
                String::new()
            } else {
                id.clone()
            };
            SetServiceEntry {
                entry,
                variation: Some(variation),
                ..entry_change()
            }
        };
        self.dispatch(change.into());
    }

    /// The library's themes, for the details form's choices.
    async fn refresh_service_choices(&self) {
        self.refresh_add_choices().await;
        let search = |kinds: &str| opal_api::Search {
            query: String::new(),
            kinds: vec![kinds.to_owned()],
            types: Vec::new(),
            fields: Vec::new(),
            favourites: false,
            tags: Vec::new(),
            folder: None,
            subfolders: false,
            sort: opal_api::SearchSort::Title,
            sort_field: None,
            descending: false,
            limit: None,
            offset: 0,
        };
        let mut found = Vec::new();
        for kind in ["theme"] {
            let hits = self
                .core
                .ask(search(kind))
                .await
                .map_or_else(|_| Vec::new(), |results| results.hits);
            found.push(hits);
        }
        let model = self.window.global::<ServiceModel<'_>>();
        let list: Vec<(String, String, Option<String>)> = found[0]
            .iter()
            .map(|h| {
                (
                    h.item.id.clone(),
                    h.item.title.clone(),
                    h.item.theme_for.clone(),
                )
            })
            .collect();
        // The service's own: for its songs and slides, and its passages.
        let pick = |fits: &dyn Fn(Option<&str>) -> bool| {
            let chosen: Vec<&(String, String, Option<String>)> =
                list.iter().filter(|(_, _, f)| fits(f.as_deref())).collect();
            let mut names: Vec<slint::SharedString> =
                vec![self.text.text("service-panel-usual-theme").into()];
            names.extend(chosen.iter().map(|(_, title, _)| title.as_str().into()));
            let ids: Vec<String> = chosen.iter().map(|(id, ..)| id.clone()).collect();
            (names, ids)
        };
        let (song_names, song_ids) = pick(&|f| {
            super::themes::theme_fits(f, "song", false)
                || super::themes::theme_fits(f, "slides", false)
        });
        let (bible_names, bible_ids) = pick(&|f| super::themes::theme_fits(f, "slides", true));
        model.set_themes(ModelRc::new(VecModel::from(song_names)));
        model.set_bible_themes(ModelRc::new(VecModel::from(bible_names)));
        let mut view = self.service.borrow_mut();
        view.theme_list = list;
        view.themes = song_ids;
        view.bible_themes = bible_ids;
    }

    /// The rows for an expanded entry's slides: each with its label at
    /// the left (as Preview and Live label them), its words on one line,
    /// and its section's full name for screen readers.
    fn slide_rows(&self, entry: &str, slides: &opal_api::EntrySlides) -> Vec<ServiceRow> {
        let names = self.editor.borrow().names.clone();
        let section_of = |index: usize| {
            slides
                .sections
                .iter()
                .find(|s| (s.start..s.start + s.count).contains(&index))
        };
        let tags: Vec<String> = (0..slides.slides.len())
            .map(|index| super::slide_tag(section_of(index), index))
            .collect();
        let tags_sample = widest_tags(&tags);
        slides
            .slides
            .iter()
            .zip(tags)
            .enumerate()
            .map(|(index, (text, tag))| {
                let section = section_of(index);
                // What a screen reader says before the words: the
                // section's name (with a passage slide's own label), or
                // the slide's number. A loop's picture is named by its
                // title already.
                let spoken = match section {
                    Some(s) if s.label.as_deref() == Some(text.as_str()) => String::new(),
                    Some(s) => {
                        let name = super::section_heading(&self.text, &names, s);
                        if s.tags.get(index - s.start).is_some_and(|t| !t.is_empty()) {
                            format!("{name} {tag}")
                        } else {
                            name
                        }
                    }
                    None => tag.clone(),
                };
                // A slide whose only words are its own number shows none:
                // the number is already its label.
                let words = if *text == (index + 1).to_string() {
                    String::new()
                } else {
                    text.replace('\n', " / ")
                };
                // Raised or lowered words (verse numbers, footnote
                // letters) in a quieter shade.
                let parts = slides.raised.get(index).map_or(&[][..], Vec::as_slice);
                let marked = !parts.is_empty() && !words.is_empty();
                let styled = |colour: &str| {
                    if marked {
                        slint::StyledText::from_markdown(&super::raised_markdown_joined(
                            text, parts, colour, " / ",
                        ))
                        .unwrap_or_else(|_| slint::StyledText::from_plain_text(&words))
                    } else {
                        slint::StyledText::default()
                    }
                };
                // A presentation's slide: its speaker notes, where it has
                // no words of its own to show.
                let notes = slides
                    .notes
                    .get(index)
                    .filter(|_| words.is_empty())
                    .map_or("", String::as_str);
                ServiceRow {
                    marked,
                    styled: styled(super::RAISED_LIGHT),
                    styled_dark: styled(super::RAISED_DARK),
                    id: entry.into(),
                    title: words.into(),
                    notes: super::wrapped(notes, 64).into(),
                    note_line: super::one_line(notes).into(),
                    slide: true,
                    tag: tag.into(),
                    tags: tags_sample.as_str().into(),
                    section: spoken.into(),
                    section_colour: section.map_or(-1, |s| super::editor::colour_of(&s.kind)),
                    kind: -1,
                    ..ServiceRow::default()
                }
            })
            .collect()
    }

    /// The service's name as shown: its title, or "Unsaved service" until
    /// it has a file.
    fn service_name(&self, service: &ServiceInfo) -> String {
        if service.file.is_some() {
            service.title.clone()
        } else {
            self.text.text("service-panel-unsaved")
        }
    }

    /// The window's title: the open service, and whether it has unsaved
    /// changes.
    fn show_window_title(&self, service: Option<&ServiceInfo>) {
        let title = match service {
            None => self.text.text("app-name"),
            Some(service) => self.text.text_with(
                if service.saved || service.file.is_none() {
                    "window-title-service"
                } else {
                    "window-title-unsaved"
                },
                &[("service", &self.service_name(service))],
            ),
        };
        self.window.set_window_title(title.into());
    }

    /// The entry shown at row `index` (an entry, or one of its slides), and
    /// the slide.
    pub(super) fn service_row(&self, index: i32) -> Option<(String, Option<usize>)> {
        let view = self.service.borrow();
        view.rows.get(usize::try_from(index).ok()?).cloned()
    }

    /// Shows or hides an entry's slides under it.
    pub(super) fn service_toggle(&self, index: i32) {
        let Some((entry, _)) = self.service_row(index) else {
            return;
        };
        let shown = self.service.borrow().expanded.contains_key(&entry);
        self.service_expand(entry, !shown);
    }

    /// Shows (or hides) `entry`'s slides under it.
    pub(super) fn service_expand(&self, entry: String, expand: bool) {
        let entries = vec![entry];
        self.dispatch(if expand {
            Command::ExpandEntries(opal_api::ExpandEntries { entries })
        } else {
            Command::CollapseEntries(opal_api::CollapseEntries { entries })
        });
    }

    /// Shows the entry at row `index` live, from the slide it names, and
    /// gives the keyboard back to Live.
    pub(super) fn service_activate(&self, index: i32) {
        let Some((entry, slide)) = self.service_row(index) else {
            return;
        };
        let moved = {
            let view = self.service.borrow();
            view.selected.as_ref() != Some(&entry) || view.slide != slide
        };
        if moved {
            self.service_select(index);
        }
        let model = self.window.global::<ServiceModel<'_>>();
        model.set_leave_requests(model.get_leave_requests().wrapping_add(1));
        // One of a loop's items: the loop, from its start.
        let slide = super::service_loops::shown_slide(slide);
        let operator = self.rc();
        let core = self.core.clone();
        spawn(async move {
            let mut result = core.dispatch(GoToEntry { entry }).await.map(|_| ());
            if let (Ok(()), Some(index)) = (&result, slide) {
                result = core
                    .dispatch(opal_api::GoToSlide { index })
                    .await
                    .map(|_| ());
            }
            if let Err(error) = result {
                operator.show_error(&error);
            }
        });
    }

    pub(super) fn service_select_row(&self, index: i32) {
        self.service_select(index);
    }

    pub(super) fn service_select(&self, index: i32) {
        self.flush_notes();
        let row = self.service_row(index);
        let entry = row.as_ref().map(|(entry, _)| entry.clone());
        {
            let mut view = self.service.borrow_mut();
            view.selected.clone_from(&entry);
            view.slide = row.as_ref().and_then(|(_, slide)| *slide);
            view.chosen = entry.iter().cloned().collect();
            view.anchor.clone_from(&entry);
        }
        self.show_service();
        // An item (not a heading) goes to Preview, at the slide clicked,
        // when the operator wants that.
        let previews = self.view.borrow().behaviour.click_previews;
        let previewable = previews
            && entry.as_ref().is_some_and(|id| {
                self.service
                    .borrow()
                    .service
                    .as_ref()
                    .is_some_and(|service| {
                        service
                            .entries
                            .iter()
                            .any(|e| &e.id == id && e.kind != "heading")
                    })
            });
        if let (true, Some((entry, slide))) = (previewable, row) {
            self.preview_entry(entry, slide);
        }
        let operator = self.rc();
        spawn(async move { operator.refresh_entry_theme().await });
    }

    /// The chosen entries' places in the running order, first to last.
    pub(super) fn chosen_places(&self) -> Vec<usize> {
        let view = self.service.borrow();
        let Some(service) = &view.service else {
            return Vec::new();
        };
        service
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| view.chosen.contains(&e.id))
            .map(|(at, _)| at)
            .collect()
    }

    /// The chosen entries' ids in running order: the first, and the rest.
    pub(super) fn chosen_entries(&self) -> Option<(String, Vec<String>)> {
        let places = self.chosen_places();
        let view = self.service.borrow();
        let entries = &view.service.as_ref()?.entries;
        let mut ids = places.iter().map(|&at| entries[at].id.clone());
        Some((ids.next()?, ids.collect()))
    }

    /// Moves the chosen entries by `by` places, or to the top or bottom,
    /// together.
    fn service_move(&self, by: Option<i32>, end: bool) {
        let places = self.chosen_places();
        let (Some(&first), Some(&last)) = (places.first(), places.last()) else {
            return;
        };
        let total = self
            .service
            .borrow()
            .service
            .as_ref()
            .map_or(0, |s| s.entries.len());
        let to = block_place(first, last, places.len(), total, by, end);
        if last - first + 1 == places.len() && to == first {
            return;
        }
        let Some((entry, others)) = self.chosen_entries() else {
            return;
        };
        self.dispatch(Command::MoveInService(MoveInService { entry, to, others }));
    }

    /// Takes the chosen entries out of the service, as one change to undo;
    /// the keys go to the entry after them.
    pub(super) fn service_remove(&self) {
        let Some((entry, others)) = self.chosen_entries() else {
            return;
        };
        // A loop always asks first, whatever the settings say.
        if self.ask_to_remove_loops(&entry, &others) {
            return;
        }
        self.service_remove_now(entry, others);
    }

    /// Removes `entry` and `others` from the service, choosing the entry
    /// after them (or before, at the end).
    pub(super) fn service_remove_now(&self, entry: String, others: Vec<String>) {
        let next = {
            let places = self.chosen_places();
            let view = self.service.borrow();
            view.service.as_ref().and_then(|s| {
                let after = places.last().map_or(0, |last| last + 1);
                s.entries
                    .get(after)
                    .or_else(|| {
                        places
                            .first()
                            .and_then(|first| first.checked_sub(1))
                            .and_then(|before| s.entries.get(before))
                    })
                    .map(|e| e.id.clone())
            })
        };
        {
            let mut view = self.service.borrow_mut();
            view.selected.clone_from(&next);
            view.slide = None;
            view.chosen = next.iter().cloned().collect();
            view.anchor = next;
        }
        self.dispatch(Command::RemoveFromService(RemoveFromService {
            entry,
            others,
        }));
    }

    /// Notes are sent a moment after typing stops, as one change to undo.
    fn service_notes(&self, text: String) {
        let Some(entry) = self.service.borrow().selected.clone() else {
            return;
        };
        self.service.borrow_mut().pending_notes = Some((entry, text));
        let weak = self.this.clone();
        self.service_timer.start(
            slint::TimerMode::SingleShot,
            Duration::from_millis(700),
            move || {
                opal_crash::guard(|| {
                    if let Some(operator) = weak.upgrade() {
                        operator.flush_notes();
                    }
                });
            },
        );
    }

    pub(super) fn flush_notes(&self) {
        let Some((entry, notes)) = self.service.borrow_mut().pending_notes.take() else {
            return;
        };
        self.dispatch(Command::SetServiceEntry(SetServiceEntry {
            entry,
            notes: Some(notes),
            ..entry_change()
        }));
    }

    fn service_length(&self, typed: &str) {
        let Some(entry) = self.service.borrow().selected.clone() else {
            return;
        };
        let Some(length) = parse_length(typed) else {
            self.show_message(&self.text.text("service-panel-length-problem"), true);
            return;
        };
        self.dispatch(Command::SetServiceEntry(SetServiceEntry {
            entry,
            length: Some(length),
            ..entry_change()
        }));
    }

    /// Seconds on each slide for the selected entry; empty or 0 turns
    /// moving on by itself off.
    fn service_advance(&self, typed: &str) {
        let Some(entry) = self.service.borrow().selected.clone() else {
            return;
        };
        let typed = typed.trim();
        let seconds = if typed.is_empty() {
            Some(0.0)
        } else {
            typed.parse::<f64>().ok().filter(|s| {
                *s == 0.0
                    || (opal_api::AutoAdvance::MIN_SECONDS..=opal_api::AutoAdvance::MAX_SECONDS)
                        .contains(s)
            })
        };
        let Some(seconds) = seconds else {
            self.show_message(&self.text.text("service-panel-advance-problem"), true);
            return;
        };
        self.dispatch(Command::SetServiceEntry(SetServiceEntry {
            entry,
            advance: Some(seconds),
            ..entry_change()
        }));
    }

    /// Adds library item `id` to the service, starting one if none is open.
    pub(super) fn add_to_service(&self, id: String) {
        self.add_to_service_at(id, None);
    }

    /// Adds library item `id` to the service at place `at` (the end when
    /// none), starting a service if none is open.
    pub(super) fn add_to_service_at(&self, id: String, at: Option<usize>) {
        self.add_items_to_service(id, Vec::new(), at);
    }

    /// Adds library item `id` and then `others`, in order, to the end of the
    /// service, as one change to undo.
    pub(super) fn add_several_to_service(&self, id: String, others: Vec<String>) {
        self.add_items_to_service(id, others, None);
    }

    /// Adds library item `id` and then `others` to the service at place
    /// `at` (the end when none), starting a service if none is open.
    pub(super) fn add_items_to_service(&self, id: String, others: Vec<String>, at: Option<usize>) {
        let operator = self.rc();
        let core = self.core.clone();
        spawn(async move {
            let add = || opal_api::AddToService {
                item: id.clone(),
                variation: None,
                at,
                others: others.clone(),
            };
            let mut result = core.dispatch(add()).await;
            if matches!(result, Err(ApiError::NoService)) {
                result = match core
                    .dispatch(NewService {
                        title: None,
                        date: None,
                    })
                    .await
                {
                    Ok(_) => core.dispatch(add()).await,
                    Err(error) => Err(error),
                };
            }
            if let Err(error) = result {
                operator.show_error(&error);
            }
        });
    }
}

/// The space between rows in the Service panel's list.
const ROW_SPACING: f32 = 1.0;

/// Sets each row's height and place in the list, and the row a drop on
/// its lower half goes before: the next entry, past any slides shown under
/// it. The list draws rows at these heights, so a drop's line can be drawn
/// between any two of them.
fn place_rows(rows: &mut [ServiceRow]) {
    let mut top = 0.0;
    for row in rows.iter_mut() {
        row.height = if row.slide {
            // One line each, label and words, so every slide is as tall.
            26.0
        } else if row.heading || row.detail.is_empty() {
            // One line: a heading, or an entry with nothing to add under
            // its title.
            32.0
        } else {
            42.0
        };
        row.top = top;
        top += row.height + ROW_SPACING;
    }
    let mut next = i32::try_from(rows.len()).unwrap_or(i32::MAX);
    for (index, row) in rows.iter_mut().enumerate().rev() {
        row.next_gap = next;
        if !row.slide {
            next = i32::try_from(index).unwrap_or(i32::MAX);
        }
    }
}

/// Where a theme came from, in words: `default`, `this item`, or the
/// theme level when that is why (`global level`).
fn theme_source(
    text: &opal_i18n::Localiser,
    source: opal_model::theme::ThemeSource,
    level: opal_model::theme::ThemeLevel,
) -> String {
    if level.decided(source) {
        return text.text(&format!("editor-theme-source-{}-level", level.as_str()));
    }
    text.text(&format!(
        "editor-theme-source-{}",
        source.as_str().replace('_', "-")
    ))
}

/// The theme level as the model has it.
const fn model_level(level: opal_api::ThemeLevel) -> opal_model::theme::ThemeLevel {
    use opal_model::theme::ThemeLevel;
    match level {
        opal_api::ThemeLevel::Item => ThemeLevel::Item,
        opal_api::ThemeLevel::Service => ThemeLevel::Service,
        opal_api::ThemeLevel::Global => ThemeLevel::Global,
    }
}

/// The widest of an entry's slide labels, a line each, for laying out
/// unseen to size the label column: the longest ones (at most a dozen, so
/// a long passage doesn't lay out every verse on every row).
fn widest_tags(tags: &[String]) -> String {
    let longest = tags.iter().map(|t| t.chars().count()).max().unwrap_or(0);
    let mut widest: Vec<&str> = Vec::new();
    for tag in tags.iter().filter(|t| t.chars().count() == longest) {
        if widest.len() == 12 {
            break;
        }
        if !widest.contains(&tag.as_str()) {
            widest.push(tag);
        }
    }
    widest.join("\n")
}

/// Whether the running order shows its time column (each entry's planned
/// start and length): only once some entry has a planned length, since
/// until then every start would read 0:00.
fn times_shown(service: &ServiceInfo) -> bool {
    service.entries.iter().any(|e| e.length.is_some())
}

/// Where a block of chosen entries (first at `first`, last at `last`,
/// `count` of them, in a service of `total`) goes, for `service.move`: up
/// or down a place (`by`), or to the top or bottom (`end`). Places count
/// without the entries that move.
fn block_place(
    first: usize,
    last: usize,
    count: usize,
    total: usize,
    by: Option<i32>,
    end: bool,
) -> usize {
    let room = total.saturating_sub(count);
    match by {
        Some(by) if by < 0 => first.saturating_sub(1),
        Some(_) => (last + 2).saturating_sub(count).min(room),
        None if end => room,
        None => 0,
    }
}

/// Whether an entry shows words of its own for this service.
/// Whether `entry` takes a dropped picture, video or live feed as its
/// background: a song, custom slides, a countdown or a Bible passage.
pub(super) fn takes_background(entry: &opal_api::EntryInfo) -> bool {
    entry.passage.is_some()
        || (entry.looping.is_none()
            && matches!(
                entry.item_kind.as_deref(),
                Some("song" | "slides" | "countdown")
            ))
}

/// Whether an entry is a presentation whose file can be opened to edit,
/// as the entry menu wants it: 0 no, 1 a PowerPoint file, 2 another
/// app's. A PDF has no app to edit it in.
fn edit_file(entry: &opal_api::EntryInfo) -> i32 {
    if entry.item.is_none() || entry.item_kind.as_deref() != Some("presentation") {
        return 0;
    }
    match entry.item_type.as_deref() {
        None | Some("" | "pdf") => 0,
        Some("powerpoint") => 1,
        Some(_) => 2,
    }
}

fn own_words(entry: &opal_api::EntryInfo) -> bool {
    entry.own_copy
}

/// A change to an entry that changes nothing yet: fill in what changes.
pub(super) fn entry_change() -> SetServiceEntry {
    SetServiceEntry {
        entry: String::new(),
        notes: None,
        length: None,
        variation: None,
        title: None,
        advance: None,
        looped: None,
        theme: None,
        transition: None,
        transition_seconds: None,
        transition_direction: None,
        item_transition: None,
        item_transition_seconds: None,
        item_transition_direction: None,
        start: None,
        end: None,
        verse_layout: None,
        passage_reference: None,
        passage_bible: None,
        second_bible: None,
    }
}

/// A song's (or custom slides') arrangements, each id with its name and
/// order as the properties list them ("Short · V1 C B C"). Empty for an
/// item without them.
fn arrangement_choices(
    text: &opal_i18n::Localiser,
    item: &serde_json::Value,
) -> Vec<(String, slint::SharedString)> {
    let Ok(content) = serde_json::from_value::<opal_model::LyricContent>(item["content"].clone())
    else {
        return Vec::new();
    };
    let every: Vec<opal_model::SectionId> = content.sections.iter().map(|s| s.id.clone()).collect();
    content
        .variations
        .iter()
        .map(|variation| {
            let order = opal_model::lyrics::format_order(
                &content.sections,
                variation.order.as_deref().unwrap_or(&every),
            );
            let shown = if order.is_empty() {
                variation.name.clone()
            } else {
                text.text_with(
                    "service-properties-arrangement-choice",
                    &[("name", variation.name.as_str()), ("order", order.as_str())],
                )
            };
            (variation.id.to_string(), shown.into())
        })
        .collect()
}

/// Whether two references read the same, whatever their dashes, spaces and
/// capitals.
fn same_reference(a: &str, b: &str) -> bool {
    let plain = |s: &str| -> String {
        s.chars()
            .filter(|c| !c.is_whitespace())
            .map(|c| {
                if matches!(c, '–' | '—' | '‐') {
                    '-'
                } else {
                    c
                }
            })
            .flat_map(char::to_lowercase)
            .collect()
    };
    plain(a) == plain(b)
}

/// The first line of a note with words on it, for the entry's second line.
fn first_line(notes: Option<&str>) -> Option<&str> {
    notes?.lines().map(str::trim).find(|line| !line.is_empty())
}

/// Whether a service entry is drawn with an Opal theme, so a theme can be
/// chosen for it: songs, custom slides, countdowns and Bible passages. Not
/// headings, loops, pictures, videos, sound, web pages, live feeds or
/// presentations made in other apps, which show as they are.
fn entry_themed(entry: &opal_api::EntryInfo) -> bool {
    entry.kind == "passage"
        || (entry.kind == "item"
            && entry
                .item_kind
                .as_deref()
                .is_none_or(|kind| matches!(kind, "song" | "slides" | "countdown")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrangements_are_listed_with_their_orders() {
        let text = crate::text::localiser();
        let song = serde_json::json!({"content": {
            "sections": [
                {"id": "v1", "type": "verse", "slides": [["a"]]},
                {"id": "c", "type": "chorus", "slides": [["b"]]},
                {"id": "v2", "type": "verse", "slides": [["c"]]}
            ],
            "variations": [
                {"id": "default", "name": "Default"},
                {"id": "short", "name": "Short", "order": ["v1", "c", "c"]}
            ]
        }});
        let choices = arrangement_choices(&text, &song);
        let shown: Vec<(&str, &str)> = choices
            .iter()
            .map(|(id, name)| (id.as_str(), name.as_str()))
            .collect();
        assert_eq!(
            shown,
            [
                ("default", "Default · V1 C V2"),
                ("short", "Short · V1 C C")
            ]
        );
        // Pictures and the like have none.
        assert_eq!(
            arrangement_choices(&text, &serde_json::json!({"content": {"asset": "x"}})).len(),
            0
        );
    }

    #[test]
    fn a_passage_says_its_reference_once() {
        assert!(same_reference("John 3:16–18", "john 3:16-18"));
        assert!(!same_reference("Gospel reading", "John 3:16-18"));
    }

    #[test]
    fn chosen_entries_move_together() {
        // B and D of A B C D E: up gathers them before A.
        assert_eq!(block_place(1, 3, 2, 5, Some(-1), false), 0);
        // Down: after C (place 2 once they are out).
        assert_eq!(block_place(1, 3, 2, 5, Some(1), false), 3);
        // At the bottom already: stays at the end.
        assert_eq!(block_place(3, 4, 2, 5, Some(1), false), 3);
        assert_eq!(block_place(1, 3, 2, 5, None, true), 3);
        assert_eq!(block_place(1, 3, 2, 5, None, false), 0);
        // One entry, as before.
        assert_eq!(block_place(2, 2, 1, 5, Some(1), false), 3);
        assert_eq!(block_place(0, 0, 1, 5, Some(-1), false), 0);
    }

    /// A service whose entries have these planned lengths.
    fn service_with(lengths: &[Option<f64>]) -> ServiceInfo {
        let entries: Vec<serde_json::Value> = lengths
            .iter()
            .enumerate()
            .map(|(n, length)| {
                serde_json::json!({
                    "id": format!("e{n}"),
                    "kind": "item",
                    "item": "song",
                    "title": "Amazing Grace",
                    "variation": null,
                    "notes": null,
                    "length": length,
                    "planned_start": 0.0,
                })
            })
            .collect();
        serde_json::from_value(serde_json::json!({
            "id": "s",
            "title": "Sunday",
            "date": null,
            "saved": true,
            "planned_length": lengths.iter().flatten().sum::<f64>(),
            "entries": entries,
            "live_entry": null,
            "recovered": false,
        }))
        .unwrap()
    }

    #[test]
    fn a_note_shows_its_first_line() {
        assert_eq!(first_line(None), None);
        assert_eq!(first_line(Some("  \n ")), None);
        assert_eq!(
            first_line(Some("\n Band drops out \nfor verse 3")),
            Some("Band drops out")
        );
    }

    #[test]
    fn times_show_once_something_has_a_length() {
        assert!(!times_shown(&service_with(&[])));
        assert!(!times_shown(&service_with(&[None, None])));
        assert!(times_shown(&service_with(&[None, Some(240.0)])));
        assert!(times_shown(&service_with(&[Some(60.0)])));
    }

    #[test]
    fn rows_without_a_subtitle_are_one_line() {
        let row = |detail: &str, heading: bool| ServiceRow {
            detail: detail.into(),
            heading,
            ..ServiceRow::default()
        };
        let mut rows = vec![row("", false), row("Notes", false), row("", true)];
        place_rows(&mut rows);
        let heights: Vec<f32> = rows.iter().map(|r| r.height).collect();
        let tops: Vec<f32> = rows.iter().map(|r| r.top).collect();
        assert_eq!(
            format!("{heights:?} {tops:?}"),
            "[32.0, 42.0, 32.0] [0.0, 33.0, 76.0]"
        );
    }

    #[test]
    fn slides_are_one_line_each() {
        let slide = |section: &str| ServiceRow {
            slide: true,
            tag: "V1".into(),
            section: section.into(),
            ..ServiceRow::default()
        };
        let mut rows = vec![slide("Verse 1"), slide("Verse 1"), slide("")];
        place_rows(&mut rows);
        assert!(rows.iter().all(|r| (r.height - 26.0).abs() < f32::EPSILON));
    }

    #[test]
    fn the_label_column_fits_the_widest_labels() {
        let tags = |list: &[&str]| list.iter().map(|t| (*t).to_owned()).collect::<Vec<_>>();
        assert_eq!(widest_tags(&tags(&["V1", "C1", "PC1", "V1"])), "PC1");
        assert_eq!(
            widest_tags(&tags(&["3:9", "3:10", "3:11", "3:10"])),
            "3:10\n3:11"
        );
        assert_eq!(widest_tags(&[]), "");
        let many: Vec<String> = (100..200).map(|v| format!("119:{v}")).collect();
        assert_eq!(widest_tags(&many).lines().count(), 12);
    }

    #[test]
    fn lengths_read_and_show() {
        assert_eq!(parse_length("4"), Some(240.0));
        assert_eq!(parse_length("4:30"), Some(270.0));
        assert_eq!(parse_length("1:02:03"), Some(3723.0));
        assert_eq!(parse_length(""), Some(0.0));
        assert_eq!(parse_length("soon"), None);
        assert_eq!(clock(270.0), "4:30");
        assert_eq!(clock(3723.0), "1:02:03");
        assert_eq!(clock(0.0), "0:00");
    }
}

/// Which theme picker a choice is from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ThemeList {
    /// The service's theme for its songs and slides.
    Service,
    /// The service's theme for its Bible passages.
    Bible,
    /// The chosen entry's theme.
    Entry,
}

/// How many pixels the preview's pages are drawn along their longest
/// side for `zoom`: sharp at the preview's size on a 2x screen, with room
/// to spare, and sharper when zoomed in.
fn print_resolution(zoom: f32) -> u32 {
    if zoom > 1.0 { 2400 } else { 1200 }
}

/// The print dialog's choices.
fn print_options(print: &crate::PrintModel<'_>) -> opal_api::PrintOptions {
    opal_api::PrintOptions {
        header: print.get_header(),
        page_numbers: print.get_page_numbers(),
        start_times: print.get_start_times(),
        lengths: print.get_lengths(),
        notes: print.get_notes(),
        words: print.get_words(),
        sections: print.get_sections(),
        icons: print.get_icons(),
        thumbnails: print.get_thumbnails(),
        dividers: print.get_dividers(),
        colour: print.get_colour_index() == 0,
        paper: if print.get_paper_index() == 1 {
            opal_api::PaperSize::Letter
        } else {
            opal_api::PaperSize::A4
        },
    }
}

/// Shows `options` as the print dialog's choices.
fn show_print_options(print: &crate::PrintModel<'_>, options: opal_api::PrintOptions) {
    print.set_header(options.header);
    print.set_page_numbers(options.page_numbers);
    print.set_start_times(options.start_times);
    print.set_lengths(options.lengths);
    print.set_notes(options.notes);
    print.set_words(options.words);
    print.set_sections(options.sections);
    print.set_icons(options.icons);
    print.set_thumbnails(options.thumbnails);
    print.set_dividers(options.dividers);
    print.set_colour_index(i32::from(!options.colour));
    print.set_paper_index(i32::from(options.paper == opal_api::PaperSize::Letter));
}
