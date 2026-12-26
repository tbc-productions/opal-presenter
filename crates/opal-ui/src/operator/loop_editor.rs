//! The loop editor: a loop open in the editor window, with its ribbon
//! (`LoopRibbon`), its list of items and the chosen one beside it
//! (`LoopPage`), and the flyouts of an item's time and transition
//! (`ui/loop-editor.slint`).
//!
//! The draft is the loop as an item, like any other the editor holds.
//! Every change goes through the command bus as a `loop.*` command; the
//! core checks it against the loop as saved and passes it back as
//! [`EditorRequest`], which the editor makes to its draft with
//! [`opal_core::loops::edit_loop`] (so Undo takes it back, and Save keeps
//! it). Which items are chosen, and what the library says about each
//! item (its kind, length and pages), live here.

use std::collections::HashMap;

use opal_api::{Command, EditorRequest, GetItem, LoopEnd, Search};
use opal_model::loops::{LoopContent, LoopItem, LoopKind, RepeatThen, chosen_pages};
use opal_model::theme::{Transition, TransitionType};
use opal_model::{Body, Item, ItemId};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::editor::Shown;
use super::service_loops::length_words;
use super::thumbs::Thumb;
use super::{Operator, spawn};
use crate::editing::theme;
use crate::{GalleryItem, LoopFound, LoopLabels, LoopModel, LoopRow, RibbonFlyouts};

/// What the library says about one of a loop's items.
#[derive(Debug, Clone)]
pub(super) struct Facts {
    kind: LoopKind,
    /// A video's length, or a countdown's when it counts down a time.
    length: Option<f64>,
    /// A countdown to a time of day: the time, as written.
    until: Option<String>,
    /// A presentation's pages, or custom slides' slides.
    count: usize,
}

/// The loop editor's own state.
#[derive(Default)]
pub(super) struct LoopView {
    /// The chosen items, by id within the loop, in the order chosen.
    selection: Vec<String>,
    /// Where Shift-click and Shift+arrow extend the selection from.
    anchor: Option<String>,
    /// Each item's time in a round and where it starts, for the preview.
    plays: Vec<(f64, f64)>,
    /// What the library says about each library item, by id: `None` when
    /// it has gone missing. Items not asked about yet aren't in it.
    facts: HashMap<ItemId, Option<Facts>>,
    /// Being asked about.
    asking: Vec<ItemId>,
    /// The item whose time or transition flyout is open.
    cell: Option<String>,
    /// Replace…: the item the next choice replaces.
    replacing: Option<String>,
    /// What Add…'s search found: id, title and kind.
    found: Vec<(String, String, LoopKind)>,
    /// The loop belongs to the open service only (Save to library).
    pub(super) service_only: bool,
}

/// The kinds of library item a loop can hold, as `library.search` names
/// them.
const KINDS: [&str; 5] = ["slides", "media", "presentation", "countdown", "web"];

/// What shows after the last round, in the order Repeat's list offers.
const THENS: [LoopEnd; 4] = [LoopEnd::Last, LoopEnd::Black, LoopEnd::Theme, LoopEnd::Next];

impl Facts {
    /// What the library item `item` is in a loop, if it can be in one.
    fn of(item: &Item) -> Option<Self> {
        let kind = LoopKind::of(item)?;
        let mut facts = Self {
            kind,
            length: None,
            until: None,
            count: 1,
        };
        match &item.body {
            Body::Media { content, .. } => {
                facts.length = content.duration.map(|whole| {
                    let end = content.end.unwrap_or(whole).min(whole);
                    (end - content.start.unwrap_or(0.0)).max(0.0)
                });
            }
            Body::Presentation { content, .. } => facts.count = content.images.len().max(1),
            Body::Slides { content, .. } => {
                facts.count = content
                    .sections
                    .iter()
                    .map(|section| section.slides.len())
                    .sum::<usize>()
                    .max(1);
            }
            Body::Countdown { content, .. } => {
                facts.length = content.seconds;
                facts.until.clone_from(&content.until);
            }
            _ => {}
        }
        Some(facts)
    }
}

/// A number of seconds as the list writes it: whole, or to a tenth.
fn figure(seconds: f64) -> String {
    let tenths = (seconds * 10.0).round() / 10.0;
    if tenths.fract() == 0.0 {
        format!("{tenths:.0}")
    } else {
        format!("{tenths:.1}")
    }
}

/// A length as a clock: "0:42", "1:05:00".
fn clock(seconds: f64) -> String {
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a length in seconds, never negative"
    )]
    let total = seconds.max(0.0).round() as u64;
    let (hours, minutes, seconds) = (total / 3600, total / 60 % 60, total % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// The `then` choice for what the loop says.
fn then_index(then: &RepeatThen) -> i32 {
    match then {
        RepeatThen::Black => 1,
        RepeatThen::Theme => 2,
        RepeatThen::Next => 3,
        _ => 0,
    }
}

/// A transition's name, with its direction where it has one ("Slide
/// left").
fn transition_name(text: &opal_i18n::Localiser, transition: &Transition) -> String {
    let kind = transition.transition_type.as_str();
    if let Some(direction) = &transition.direction {
        let id = format!("transition-{kind}-{}", direction.as_str());
        if text.has(&id) {
            return text.text(&id);
        }
    }
    text.text(&format!("transition-{kind}"))
}

/// A transition with its length ("Fade · 0.5 sec"); a cut has none. With
/// none at all, each slide keeps its own.
fn transition_words(text: &opal_i18n::Localiser, transition: Option<&Transition>) -> String {
    match transition {
        Some(t) if t.transition_type != TransitionType::Cut => text.text_with(
            "loop-editor-transition-value",
            &[
                ("transition", &transition_name(text, t)),
                ("seconds", &figure(t.duration.unwrap_or(0.5))),
            ],
        ),
        Some(t) => transition_name(text, t),
        None => text.text("loop-editor-slides-own"),
    }
}

/// An item's transition in the list: its own, with its length, or the
/// loop's, named as the Default ("Default (Fade)").
fn row_transition(
    text: &opal_i18n::Localiser,
    own: Option<&Transition>,
    default: Option<&Transition>,
) -> String {
    match (own, default) {
        (Some(own), _) => transition_words(text, Some(own)),
        (None, Some(default)) => text.text_with(
            "loop-editor-default-value",
            &[("value", &transition_name(text, default))],
        ),
        (None, None) => text.text("loop-editor-slides-own"),
    }
}

/// The transition kind of gallery choice `index`.
fn transition_kind(index: i32) -> Option<&'static TransitionType> {
    usize::try_from(index)
        .ok()
        .and_then(|i| theme::TRANSITIONS.get(i))
}

/// How the preview plays a transition: its kind and direction as the
/// stage names them, and its length. With none, a slide's own is shown as
/// a fade; a slide or wipe with no direction goes left, a zoom in.
fn play_of(transition: Option<&Transition>) -> (String, String, f64) {
    let Some(t) = transition else {
        return ("fade".to_owned(), String::new(), 0.5);
    };
    let kind = t.transition_type.as_str().to_owned();
    let direction = t.direction.as_ref().map_or_else(
        || match t.transition_type {
            TransitionType::Slide
            | TransitionType::Wipe
            | TransitionType::Cover
            | TransitionType::Uncover => "left".to_owned(),
            TransitionType::Zoom => "in".to_owned(),
            TransitionType::Split => "out".to_owned(),
            _ => String::new(),
        },
        |d| d.as_str().to_owned(),
    );
    let seconds = if t.transition_type == TransitionType::Cut {
        0.0
    } else {
        t.duration.unwrap_or(0.5)
    };
    (kind, direction, seconds)
}

/// The item showing `at` seconds into a round, from each item's time and
/// start.
fn index_at(plays: &[(f64, f64)], at: f64) -> i32 {
    let found = plays
        .iter()
        .rposition(|(_, start)| *start <= at)
        .unwrap_or(0);
    i32::try_from(found).unwrap_or(0)
}

impl Operator {
    fn loop_model(&self) -> LoopModel<'_> {
        self.editor_window.global::<LoopModel<'_>>()
    }

    /// The loop open in the editor, as it is now (with unsaved changes).
    fn draft_loop(&self) -> Option<LoopContent> {
        let view = self.editor.borrow();
        view.draft.as_ref()?.item().body.looped().cloned()
    }

    /// Puts the loop editor's words in place, from Fluent.
    pub(super) fn set_loop_editor_texts(&self) {
        let t = |id: &str| -> SharedString { self.text.text(&format!("loop-editor-{id}")).into() };
        let model = self.loop_model();
        model.set_labels(LoopLabels {
            group_items: t("group-items"),
            timing: t("timing"),
            r#loop: t("loop"),
            defaults: t("defaults"),
            preview_width: t("preview-width"),
            play_transition: t("play-transition"),
            play_loop: t("play-loop"),
            pause_loop: t("pause-loop"),
            round_progress: t("round-progress"),
            add: t("add"),
            remove: t("remove"),
            move_up: t("move-up"),
            move_down: t("move-down"),
            time_on_screen: t("time-on-screen"),
            sec: t("sec"),
            mixed: t("mixed"),
            repeat: t("repeat"),
            repeat_forever: t("repeat-forever"),
            repeat_times: t("repeat-times"),
            rounds: t("rounds"),
            then: t("then"),
            transition: t("transition"),
            duration: t("duration"),
            all_transitions: self.text.text("ribbon-all-transitions").into(),
            column_item: t("column-item"),
            column_time: t("time-on-screen"),
            column_transition: t("transition"),
            items: t("items"),
            drag_handle: t("drag-handle"),
            default: t("default"),
            until_end: t("until-end"),
            seconds: t("seconds"),
            pages: t("pages"),
            sound: t("sound"),
            ends_loop: t("ends-loop"),
            this_items: t("this-items"),
            edit: t("edit"),
            replace: t("replace"),
            duplicate: t("duplicate"),
            reset: t("reset"),
            each_round: t("each-round"),
            every_item: t("every-item"),
            search: t("search"),
            no_results: t("no-results"),
            empty: t("empty"),
            own_value: t("own-value"),
        });
        model.set_repeat_choices(super::strings(vec![
            t("repeat-forever").into(),
            t("repeat-times").into(),
        ]));
        model.set_then_choices(super::strings(
            ["then-last", "then-black", "then-theme", "then-next"]
                .iter()
                .map(|id| self.text.text(&format!("loop-editor-{id}")))
                .collect(),
        ));
        model.set_save_to_library_text(self.text.text("service-panel-save-loop").into());
    }

    /// Connects the loop editor's controls to their commands.
    pub(super) fn connect_loop_editor(&self) {
        let model = self.loop_model();
        let weak = self.this.clone();
        let with = move |f: &dyn Fn(&Operator)| {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade() {
                    f(&operator);
                }
            });
        };
        macro_rules! on {
            ($setter:ident, |$($arg:ident),*| $o:ident => $body:expr) => {{
                let with = with.clone();
                model.$setter(move |$($arg),*| {
                    with(&|$o: &Operator| {
                        $body;
                    });
                });
            }};
        }
        on!(on_row_clicked, |index, toggle, extend| o => o.loop_row_clicked(index, toggle, extend));
        on!(on_row_pressed, |index| o => o.loop_row_clicked(index, false, false));
        on!(on_select_all, | | o => o.loop_select_all());
        on!(on_select_step, |by, extend| o => o.loop_select_step(by, extend));
        on!(on_add_opened, | | o => o.loop_add_opened(None));
        on!(on_searched, |typed| o => o.loop_search(typed.to_string()));
        on!(on_found_chosen, |index| o => o.loop_found_chosen(index));
        on!(on_remove, | | o => o.loop_remove());
        on!(on_move, |by| o => o.loop_move(by));
        on!(on_dropped, |from, to| o => o.loop_dropped(from, to));
        on!(on_time_edited, |seconds| o => o.loop_time(f64::from(seconds)));
        on!(on_repeat_chosen, |mode, times, then| o => o.loop_repeat(mode, times, then));
        on!(on_transition_chosen, |index| o => o.loop_transition(index, None));
        on!(on_transition_seconds_edited, |seconds| o => o.loop_transition(-1, Some(f64::from(seconds))));
        on!(on_time_until_end_chosen, | | o => o.loop_timing(None, true, false, false));
        on!(on_time_default_chosen, | | o => o.loop_timing(None, false, true, false));
        on!(on_transition_default_chosen, | | o => o.loop_transition_default(false));
        on!(on_transition_peek, |index| o => o.loop_peek(index));
        on!(on_default_time_edited, |seconds| o => o.loop_timing(Some(f64::from(seconds)), false, false, true));
        on!(on_default_transition_chosen, |index| o => {
            if index < 0 {
                o.loop_transition_default(true);
            } else {
                o.loop_default_transition(index, None);
            }
        });
        on!(on_default_transition_seconds_edited, |seconds| o => o.loop_default_transition(-1, Some(f64::from(seconds))));
        on!(on_cell_opened, |index| o => {
            let id = o.loop_row_id(index);
            o.editor.borrow_mut().looping.cell = id;
            o.show_loop();
        });
        on!(on_cell_time, |mode, seconds| o => o.loop_cell_time(mode, f64::from(seconds)));
        on!(on_cell_pages_edited, |typed| o => o.loop_cell_item(Some(typed.to_string()), None, None));
        on!(on_cell_sound_toggled, |on| o => o.loop_cell_item(None, Some(on), None));
        on!(on_cell_ends_loop_toggled, |on| o => o.loop_cell_item(None, None, Some(on)));
        on!(on_cell_transition, |mode, index, seconds| o => o.loop_cell_transition(mode, index, f64::from(seconds)));
        on!(on_menu_chosen, |action| o => o.loop_menu(&action));
        on!(on_save_to_library, | | o => o.loop_save_to_library());

        // The preview asks where the loop is as it plays.
        let weak = self.this.clone();
        model.on_index_at(move |at| {
            weak.upgrade().map_or(0, |o| {
                index_at(&o.editor.borrow().looping.plays, f64::from(at))
            })
        });
        let weak = self.this.clone();
        model.on_start_of(move |index| {
            weak.upgrade().map_or(0.0, |o| {
                let view = o.editor.borrow();
                #[allow(clippy::cast_possible_truncation, reason = "seconds in a round")]
                usize::try_from(index)
                    .ok()
                    .and_then(|i| view.looping.plays.get(i))
                    .map_or(0.0, |(_, start)| *start as f32)
            })
        });
        let weak = self.this.clone();
        model.on_position_text(move |index, at| {
            weak.upgrade().map_or_else(SharedString::new, |o| {
                let count = o.editor.borrow().looping.plays.len();
                if count == 0 {
                    return SharedString::new();
                }
                o.text
                    .text_with(
                        "loop-editor-position",
                        &[
                            ("index", &(index.max(0) + 1).to_string()),
                            ("count", &count.to_string()),
                            ("time", &clock(f64::from(at))),
                        ],
                    )
                    .into()
            })
        });
    }

    // Showing the loop ---------------------------------------------------------

    /// Fills the loop editor from the draft: its items, what is chosen,
    /// the ribbon's values and the side pane. Asks the library about items
    /// it hasn't yet.
    #[allow(clippy::too_many_lines, reason = "one part of the page after another")]
    pub(super) fn show_loop(&self) {
        let Some(content) = self.draft_loop() else {
            return;
        };
        self.loop_ask_facts(&content);
        let text = &self.text;
        let model = self.loop_model();
        let sec = |seconds: f64| {
            text.text_with(
                "loop-editor-seconds-value",
                &[("seconds", &figure(seconds))],
            )
        };
        let default_seconds = content.default_seconds();
        let mut view = self.editor.borrow_mut();
        // Items gone from the loop (removed, or Undo) leave the selection.
        let looping = &mut view.looping;
        looping
            .selection
            .retain(|id| content.items.iter().any(|item| item.id == *id));
        if looping
            .anchor
            .as_ref()
            .is_some_and(|id| content.item(id).is_none())
        {
            looping.anchor = None;
        }
        if looping.selection.is_empty()
            && let Some(first) = content.items.first()
        {
            looping.selection.push(first.id.clone());
            looping.anchor = Some(first.id.clone());
        }
        let facts = looping.facts.clone();
        let selection = looping.selection.clone();
        let cell = looping.cell.clone();
        let service_only = looping.service_only;
        drop(view);

        let fact = |item: &LoopItem| facts.get(&item.item).cloned().flatten();
        let missing = |item: &LoopItem| matches!(facts.get(&item.item), Some(None));
        // How long an item shows in a round, or `None` while that isn't
        // known (a countdown to a time of day, a video of unknown length).
        let length_of = |item: &LoopItem| -> Option<f64> {
            if missing(item) {
                return Some(0.0);
            }
            let facts = fact(item)?;
            let own = LoopContent::own_seconds(item);
            match facts.kind {
                LoopKind::Video | LoopKind::Countdown => own.or(facts.length),
                LoopKind::Presentation => {
                    let pages = chosen_pages(item.pages.as_deref(), facts.count).len();
                    #[allow(clippy::cast_precision_loss, reason = "a few hundred pages")]
                    Some(own.unwrap_or(default_seconds) * pages as f64)
                }
                LoopKind::Slides =>
                {
                    #[allow(clippy::cast_precision_loss, reason = "a few hundred slides")]
                    Some(own.unwrap_or(default_seconds) * facts.count as f64)
                }
                LoopKind::Picture | LoopKind::Web => Some(own.unwrap_or(default_seconds)),
            }
        };
        let until_end = |item: &LoopItem| {
            LoopContent::own_seconds(item).is_none()
                && fact(item).is_some_and(|f| f.kind.ends_by_itself())
        };
        let time_text = |item: &LoopItem| {
            if until_end(item) {
                text.text("loop-editor-until-end")
            } else {
                sec(LoopContent::own_seconds(item).unwrap_or(default_seconds))
            }
        };
        let detail = |item: &LoopItem| -> String {
            let Some(facts) = fact(item) else {
                return String::new();
            };
            let kind = text.text(&format!("loop-editor-kind-{}", facts.kind.name()));
            let extra = match facts.kind {
                LoopKind::Video => facts.length.map(clock),
                LoopKind::Countdown => facts.until.clone().or_else(|| facts.length.map(clock)),
                LoopKind::Presentation => Some(text.text_with(
                    "loop-editor-pages-count",
                    &[("count", &facts.count.to_string())],
                )),
                LoopKind::Slides if facts.count > 1 => Some(text.text_with(
                    "loop-editor-slides-count",
                    &[("count", &facts.count.to_string())],
                )),
                _ => None,
            };
            match extra {
                Some(extra) => {
                    text.text_with("loop-editor-detail", &[("kind", &kind), ("detail", &extra)])
                }
                None => kind,
            }
        };

        let rows: Vec<LoopRow> = content
            .items
            .iter()
            .map(|item| {
                let id = item.item.to_string();
                let thumb = self.thumb(&id, 0, super::Operator::show_loop);
                LoopRow {
                    id: item.id.as_str().into(),
                    title: if item.title.is_empty() {
                        id.as_str().into()
                    } else {
                        item.title.as_str().into()
                    },
                    detail: detail(item).into(),
                    time: time_text(item).into(),
                    transition: row_transition(
                        text,
                        item.transition.as_ref(),
                        content.defaults.transition.as_ref(),
                    )
                    .into(),
                    time_own: LoopContent::own_seconds(item).is_some(),
                    transition_own: item.transition.is_some(),
                    has_thumb: matches!(thumb, Thumb::Ready(_)),
                    thumb: match thumb {
                        Thumb::Ready(image) => image,
                        _ => slint::Image::default(),
                    },
                    selected: selection.contains(&item.id),
                    problem: if missing(item) {
                        text.text("service-loop-item-missing").into()
                    } else {
                        SharedString::new()
                    },
                    play_seconds: 0.0,
                    play_kind: SharedString::new(),
                    play_direction: SharedString::new(),
                    play_transition: 0.0,
                }
            })
            .collect();
        // How the preview plays each: an item of unknown length shows for
        // the Default.
        let mut plays = Vec::with_capacity(rows.len());
        let mut start = 0.0;
        let mut rows = rows;
        for (row, item) in rows.iter_mut().zip(&content.items) {
            let seconds = length_of(item)
                .filter(|s| *s > 0.0)
                .unwrap_or(default_seconds);
            let (kind, direction, length) = play_of(
                item.transition
                    .as_ref()
                    .or(content.defaults.transition.as_ref()),
            );
            #[allow(clippy::cast_possible_truncation, reason = "seconds in a round")]
            {
                row.play_seconds = seconds as f32;
                row.play_transition = length as f32;
            }
            row.play_kind = kind.into();
            row.play_direction = direction.into();
            plays.push((seconds, start));
            start += seconds;
        }
        #[allow(clippy::cast_possible_truncation, reason = "seconds in a round")]
        model.set_round_seconds(start as f32);
        self.editor.borrow_mut().looping.plays = plays;
        model.set_rows(ModelRc::new(VecModel::from(rows)));
        model.set_selected_count(i32::try_from(selection.len()).unwrap_or(0));
        model.set_chosen_text(if selection.len() > 1 {
            text.text_with(
                "loop-editor-chosen",
                &[
                    ("count", &selection.len().to_string()),
                    ("total", &content.items.len().to_string()),
                ],
            )
            .into()
        } else {
            SharedString::new()
        });
        model.set_current(
            content
                .items
                .iter()
                .position(|item| selection.contains(&item.id))
                .and_then(|at| i32::try_from(at).ok())
                .unwrap_or(-1),
        );
        model.set_service_only(service_only);

        // The ribbon: the chosen items' time, or the Default.
        let chosen: Vec<&LoopItem> = content
            .items
            .iter()
            .filter(|item| selection.contains(&item.id))
            .collect();
        let times: Vec<Option<f64>> = chosen
            .iter()
            .map(|item| {
                (!until_end(item))
                    .then(|| LoopContent::own_seconds(item).unwrap_or(default_seconds))
            })
            .collect();
        let first = times.first().copied().flatten();
        #[allow(clippy::cast_possible_truncation, reason = "seconds in an hour")]
        model.set_time(first.unwrap_or(default_seconds) as f32);
        model.set_time_mixed(times.windows(2).any(|pair| pair[0] != pair[1]));
        model.set_time_until_end(!times.is_empty() && times.iter().all(Option::is_none));
        model.set_until_end_allowed(
            !chosen.is_empty()
                && chosen
                    .iter()
                    .all(|item| fact(item).is_some_and(|f| f.kind.ends_by_itself())),
        );
        model.set_time_default(
            !chosen.is_empty()
                && chosen
                    .iter()
                    .all(|item| LoopContent::own_seconds(item).is_none()),
        );
        model.set_time_default_tip(
            text.text_with(
                "loop-editor-default-value",
                &[("value", &sec(default_seconds))],
            )
            .into(),
        );
        #[allow(clippy::cast_possible_truncation, reason = "seconds in an hour")]
        model.set_default_seconds(default_seconds as f32);
        let rounds = content.repeat.rounds();
        model.set_repeat_mode(i32::from(rounds.is_some()));
        model.set_repeat_times(i32::try_from(rounds.unwrap_or(3)).unwrap_or(3));
        model.set_then_index(then_index(&content.repeat.then()));

        // The transition gallery: the chosen items' kind, when they share
        // one of their own.
        let gallery = |selected: Option<&TransitionType>| -> Vec<GalleryItem> {
            theme::TRANSITIONS
                .iter()
                .enumerate()
                .map(|(slot, kind)| GalleryItem {
                    name: text.text(&format!("transition-{}", kind.as_str())).into(),
                    drawing: super::ribbon::transition_drawing(Some(kind)).into(),
                    selected: selected == Some(kind),
                    shown: true,
                    slot: i32::try_from(slot).unwrap_or(0),
                    ..GalleryItem::default()
                })
                .collect()
        };
        let owns: Vec<Option<&Transition>> =
            chosen.iter().map(|item| item.transition.as_ref()).collect();
        let shared_kind = owns
            .first()
            .copied()
            .flatten()
            .map(|t| &t.transition_type)
            .filter(|kind| {
                owns.iter()
                    .all(|own| own.is_some_and(|t| &t.transition_type == *kind))
            });
        model.set_transition_items(ModelRc::new(VecModel::from(gallery(shared_kind))));
        let shown_transition = owns
            .first()
            .copied()
            .flatten()
            .or(content.defaults.transition.as_ref());
        model.set_transition_set(shared_kind.is_some());
        model.set_transition_default(!owns.is_empty() && owns.iter().all(Option::is_none));
        model.set_transition_default_tip(
            text.text_with(
                "loop-editor-default-value",
                &[(
                    "value",
                    &transition_words(text, content.defaults.transition.as_ref()),
                )],
            )
            .into(),
        );
        let lengths: Vec<f64> = chosen
            .iter()
            .map(|item| {
                item.transition
                    .as_ref()
                    .or(content.defaults.transition.as_ref())
                    .and_then(|t| t.duration)
                    .unwrap_or(0.5)
            })
            .collect();
        model.set_transition_seconds_mixed(
            lengths
                .windows(2)
                .any(|pair| (pair[0] - pair[1]).abs() > 0.001),
        );
        #[allow(clippy::cast_possible_truncation, reason = "a few seconds")]
        model.set_transition_seconds(
            shown_transition.and_then(|t| t.duration).unwrap_or(0.5) as f32,
        );

        // The Defaults flyout: every item's time and transition.
        let defaults = content.defaults.transition.as_ref();
        let mut default_tiles = vec![GalleryItem {
            name: text.text("loop-editor-slides-own").into(),
            drawing: super::ribbon::transition_drawing(None).into(),
            selected: defaults.is_none(),
            shown: true,
            slot: 0,
            ..GalleryItem::default()
        }];
        for mut tile in gallery(defaults.map(|t| &t.transition_type)) {
            tile.slot += 1;
            default_tiles.push(tile);
        }
        model.set_default_transitions(ModelRc::new(VecModel::from(default_tiles)));
        model.set_default_transition_set(defaults.is_some());
        #[allow(clippy::cast_possible_truncation, reason = "a few seconds")]
        model.set_default_transition_seconds(
            defaults.and_then(|t| t.duration).unwrap_or(0.5) as f32,
        );

        // The preview's picture when nothing is chosen, and the title
        // bar's summary.
        if let Some(item) = content.items.first() {
            let thumb = self.thumb(&item.item.to_string(), 0, super::Operator::show_loop);
            if let Thumb::Ready(image) = thumb {
                model.set_preview(image);
            }
        }
        let lengths: Vec<Option<f64>> = content.items.iter().map(length_of).collect();
        let known: f64 = lengths.iter().flatten().sum();
        let round = if lengths.iter().any(Option::is_none) {
            text.text_with(
                "loop-editor-round-at-least",
                &[("length", &length_words(text, known))],
            )
        } else {
            length_words(text, known)
        };
        model.set_summary(
            text.text_with(
                "loop-editor-summary",
                &[
                    ("count", &content.items.len().to_string()),
                    ("length", &round),
                ],
            )
            .into(),
        );
        model.set_every_item(
            text.text_with(
                "loop-editor-every-item-value",
                &[
                    ("time", &sec(default_seconds)),
                    (
                        "transition",
                        &transition_words(text, content.defaults.transition.as_ref()),
                    ),
                ],
            )
            .into(),
        );

        // The open flyout's item.
        if let Some(item) = cell.as_deref().and_then(|id| content.item(id)) {
            let facts = fact(item);
            let kind = facts.as_ref().map_or("", |f| f.kind.name());
            model.set_cell_kind(kind.into());
            model.set_cell_time_mode(if until_end(item) {
                2
            } else {
                i32::from(LoopContent::own_seconds(item).is_some())
            });
            #[allow(clippy::cast_possible_truncation, reason = "seconds in an hour")]
            model
                .set_cell_seconds(LoopContent::own_seconds(item).unwrap_or(default_seconds) as f32);
            // The Default for a video or countdown is until it ends; the
            // Default choice is the loop's time.
            model.set_cell_default(sec(default_seconds).into());
            model.set_cell_length(
                facts
                    .as_ref()
                    .and_then(|f| f.until.clone().or_else(|| f.length.map(clock)))
                    .unwrap_or_default()
                    .into(),
            );
            model.set_cell_pages(
                item.pages
                    .clone()
                    .unwrap_or_default()
                    .replace('-', "–")
                    .into(),
            );
            model.set_cell_pages_of(
                text.text_with(
                    "loop-editor-pages-of",
                    &[("count", &facts.as_ref().map_or(1, |f| f.count).to_string())],
                )
                .into(),
            );
            model.set_cell_sound(item.sound.unwrap_or(true));
            model.set_cell_ends_loop(item.ends_loop);
            model.set_cell_transition_mode(i32::from(item.transition.is_some()));
            model.set_cell_transition_default(
                transition_words(text, content.defaults.transition.as_ref()).into(),
            );
            let own = item
                .transition
                .clone()
                .or_else(|| content.defaults.transition.clone());
            let cell_tiles = gallery(item.transition.as_ref().map(|t| &t.transition_type));
            model.set_cell_transitions(ModelRc::new(VecModel::from(cell_tiles)));
            #[allow(clippy::cast_possible_truncation, reason = "a few seconds")]
            model.set_cell_transition_seconds(own.and_then(|t| t.duration).unwrap_or(0.5) as f32);
        }
    }

    /// Asks the library about the loop's items it hasn't been asked about
    /// yet, and shows the loop again once it has answered.
    fn loop_ask_facts(&self, content: &LoopContent) {
        let wanted: Vec<ItemId> = {
            let mut view = self.editor.borrow_mut();
            let looping = &mut view.looping;
            let mut wanted: Vec<ItemId> = content
                .items
                .iter()
                .map(|item| item.item)
                .filter(|id| !looping.facts.contains_key(id) && !looping.asking.contains(id))
                .collect();
            wanted.dedup();
            looping.asking.extend(wanted.iter().copied());
            wanted
        };
        if wanted.is_empty() {
            return;
        }
        let operator = self.rc();
        spawn(async move {
            for id in wanted {
                let facts = operator.loop_facts_of(id).await;
                let mut view = operator.editor.borrow_mut();
                view.looping.asking.retain(|asked| *asked != id);
                if let Some(facts) = facts {
                    view.looping.facts.insert(id, facts);
                }
            }
            operator.show_loop();
        });
    }

    /// What the library says about item `id`: `Some(None)` when it isn't
    /// there (or can't be in a loop), `None` when it couldn't be asked.
    async fn loop_facts_of(&self, id: ItemId) -> Option<Option<Facts>> {
        match self.core.ask(GetItem { id: id.to_string() }).await {
            Ok(details) => {
                let bytes = serde_json::to_vec(&details.item).ok()?;
                let item = Item::from_slice(&bytes).ok()?.item;
                Some(Facts::of(&item))
            }
            Err(opal_api::ApiError::ItemNotFound { .. }) => Some(None),
            Err(_) => None,
        }
    }

    // Changes from the core ------------------------------------------------------

    /// Makes a `loop.*` change the core passed on to the loop open here.
    pub(super) fn loop_request(&self, request: &EditorRequest) {
        let Some(mut content) = self.draft_loop() else {
            return;
        };
        let before: Vec<String> = content.items.iter().map(|item| item.id.clone()).collect();
        // Items just added: their kinds come with the change.
        if let EditorRequest::LoopAddItems { items, .. } = request {
            let mut view = self.editor.borrow_mut();
            for choice in items {
                if let (Ok(id), Some(kind)) = (
                    choice.item.parse::<ItemId>(),
                    KINDS_BY_NAME.iter().find(|(name, _)| *name == choice.kind),
                ) {
                    view.looping.facts.entry(id).or_insert(Some(Facts {
                        kind: kind.1,
                        length: None,
                        until: None,
                        count: 1,
                    }));
                }
            }
        }
        let facts = self.editor.borrow().looping.facts.clone();
        let kind_of = |id: &ItemId| facts.get(id).cloned().flatten().map(|f| f.kind);
        if let Err(error) = opal_core::loops::edit_loop(&mut content, request, &kind_of) {
            self.show_message(&error.to_string(), true);
            return;
        }
        // Added items are asked about again for their length and pages.
        if let EditorRequest::LoopAddItems { items, .. } = request {
            let mut view = self.editor.borrow_mut();
            for choice in items {
                if let Ok(id) = choice.item.parse::<ItemId>()
                    && view.looping.facts.get(&id).is_some_and(|f| {
                        f.as_ref()
                            .is_some_and(|f| f.length.is_none() && f.count == 1)
                    })
                {
                    view.looping.facts.remove(&id);
                }
            }
            // What was added is chosen.
            let added: Vec<String> = content
                .items
                .iter()
                .map(|item| item.id.clone())
                .filter(|id| !before.contains(id))
                .collect();
            if !added.is_empty() {
                view.looping.anchor = added.first().cloned();
                view.looping.selection = added;
            }
        }
        self.edit(Shown::Status, |draft| {
            let mut item = draft.item().clone();
            if let Body::Loop {
                content: looped, ..
            } = &mut item.body
            {
                *looped = content;
            }
            draft.replace(item);
        });
        self.show_loop();
    }

    // Choosing items -------------------------------------------------------------

    fn loop_row_id(&self, index: i32) -> Option<String> {
        let content = self.draft_loop()?;
        let item = content.items.get(usize::try_from(index).ok()?)?;
        Some(item.id.clone())
    }

    fn loop_row_clicked(&self, index: i32, toggle: bool, extend: bool) {
        let Some(content) = self.draft_loop() else {
            return;
        };
        let Some(id) = self.loop_row_id(index) else {
            return;
        };
        {
            let mut view = self.editor.borrow_mut();
            let looping = &mut view.looping;
            if extend && let Some(anchor) = looping.anchor.clone() {
                let at = |id: &str| content.items.iter().position(|item| item.id == id);
                if let (Some(from), Some(to)) = (at(&anchor), at(&id)) {
                    let (low, high) = (from.min(to), from.max(to));
                    looping.selection = content.items[low..=high]
                        .iter()
                        .map(|item| item.id.clone())
                        .collect();
                }
            } else if toggle {
                if let Some(at) = looping.selection.iter().position(|chosen| *chosen == id) {
                    if looping.selection.len() > 1 {
                        looping.selection.remove(at);
                    }
                } else {
                    looping.selection.push(id.clone());
                }
                looping.anchor = Some(id);
            } else {
                looping.selection = vec![id.clone()];
                looping.anchor = Some(id);
            }
        }
        self.show_loop();
    }

    fn loop_select_all(&self) {
        let Some(content) = self.draft_loop() else {
            return;
        };
        {
            let mut view = self.editor.borrow_mut();
            view.looping.selection = content.items.iter().map(|item| item.id.clone()).collect();
        }
        self.show_loop();
    }

    /// The keyboard moves the selection `by` rows from the last chosen.
    fn loop_select_step(&self, by: i32, extend: bool) {
        let Some(content) = self.draft_loop() else {
            return;
        };
        if content.items.is_empty() {
            return;
        }
        let last = self
            .editor
            .borrow()
            .looping
            .selection
            .last()
            .and_then(|id| content.items.iter().position(|item| item.id == *id))
            .unwrap_or(0);
        let last = i32::try_from(last).unwrap_or(0);
        let count = i32::try_from(content.items.len()).unwrap_or(1);
        let to = (last.saturating_add(by)).clamp(0, count - 1);
        if extend {
            // Shift moves the far end; the anchor stays.
            self.loop_row_clicked(to, false, true);
            let id = self.loop_row_id(to);
            let mut view = self.editor.borrow_mut();
            if let Some(id) = id {
                view.looping.selection.retain(|chosen| *chosen != id);
                view.looping.selection.push(id);
            }
            drop(view);
            self.show_loop();
        } else {
            self.loop_row_clicked(to, false, false);
        }
    }

    /// The chosen items, in the loop's order.
    fn loop_chosen(&self) -> Vec<String> {
        let Some(content) = self.draft_loop() else {
            return Vec::new();
        };
        let view = self.editor.borrow();
        content
            .items
            .iter()
            .filter(|item| view.looping.selection.contains(&item.id))
            .map(|item| item.id.clone())
            .collect()
    }

    /// What a change applies to: the chosen items (never all: the
    /// Defaults flyout sets those).
    fn loop_targets(&self) -> (Vec<String>, bool) {
        (self.loop_chosen(), false)
    }

    // Commands ---------------------------------------------------------------------

    fn loop_remove(&self) {
        let items = self.loop_chosen();
        if !items.is_empty() {
            self.dispatch(Command::RemoveLoopItems(opal_api::RemoveLoopItems {
                items,
            }));
        }
    }

    fn loop_move(&self, by: i32) {
        let Some(content) = self.draft_loop() else {
            return;
        };
        let items = self.loop_chosen();
        let places: Vec<usize> = content
            .items
            .iter()
            .enumerate()
            .filter(|(_, item)| items.contains(&item.id))
            .map(|(at, _)| at)
            .collect();
        let (Some(&first), Some(&last)) = (places.first(), places.last()) else {
            return;
        };
        let to = if by < 0 {
            if first == 0 {
                return;
            }
            first - 1
        } else {
            if last + 1 >= content.items.len() {
                return;
            }
            first + 1
        };
        self.dispatch(Command::MoveLoopItems(opal_api::MoveLoopItems {
            items,
            to,
        }));
    }

    /// Row `from` dragged to before row `to`: it moves, with the rest of
    /// the selection when it is chosen.
    fn loop_dropped(&self, from: i32, to: i32) {
        let Some(content) = self.draft_loop() else {
            return;
        };
        let Some(id) = self.loop_row_id(from) else {
            return;
        };
        let chosen = self.loop_chosen();
        let items = if chosen.contains(&id) {
            chosen
        } else {
            vec![id]
        };
        let to = usize::try_from(to).unwrap_or(0).min(content.items.len());
        // Counted without the items that move.
        let before = content.items[..to]
            .iter()
            .filter(|item| items.contains(&item.id))
            .count();
        self.dispatch(Command::MoveLoopItems(opal_api::MoveLoopItems {
            items,
            to: to - before,
        }));
    }

    fn loop_time(&self, seconds: f64) {
        self.loop_timing(Some(seconds), false, false, false);
    }

    /// The chosen items' time (or, for `all`, the loop's Default): so
    /// many `seconds`, until they end, or the Default. One command, so
    /// one step to undo, however many items it changes.
    fn loop_timing(&self, seconds: Option<f64>, until_end: bool, default: bool, all: bool) {
        let items = if all { Vec::new() } else { self.loop_chosen() };
        if items.is_empty() && !all {
            return;
        }
        self.dispatch(Command::SetLoopTiming(opal_api::SetLoopTiming {
            items,
            all,
            seconds,
            until_end,
            default,
        }));
    }

    /// The chosen items take the loop's Default transition; for `all`,
    /// each slide keeps its own.
    fn loop_transition_default(&self, all: bool) {
        let items = if all { Vec::new() } else { self.loop_chosen() };
        if items.is_empty() && !all {
            return;
        }
        self.dispatch(Command::SetLoopTransition(opal_api::SetLoopTransition {
            items,
            all,
            transition: None,
            transition_seconds: None,
            transition_direction: None,
            default: true,
        }));
    }

    /// The Default transition: kind `index` (-1 for the one it has),
    /// taking `seconds`.
    fn loop_default_transition(&self, index: i32, seconds: Option<f64>) {
        let Some(content) = self.draft_loop() else {
            return;
        };
        let shown = content.defaults.transition.clone();
        let Some(kind) = transition_kind(index)
            .cloned()
            .or_else(|| shown.as_ref().map(|t| t.transition_type.clone()))
        else {
            return;
        };
        let seconds = seconds
            .or_else(|| shown.as_ref().and_then(|t| t.duration))
            .unwrap_or(0.5);
        let seconds = if kind == TransitionType::Cut {
            0.0
        } else {
            seconds
        };
        self.dispatch(Command::SetLoopTransition(opal_api::SetLoopTransition {
            items: Vec::new(),
            all: true,
            transition: Some(kind.as_str().to_owned()),
            transition_seconds: Some(theme::round(seconds, 2)),
            transition_direction: shown
                .filter(|t| t.transition_type == kind)
                .and_then(|t| t.direction)
                .map(|d| d.as_str().to_owned()),
            default: false,
        }));
    }

    /// Pointing at gallery choice `index` (-1: no longer) plays it in the
    /// preview, into the first chosen item. Nothing changes.
    fn loop_peek(&self, index: i32) {
        let Some(kind) = transition_kind(index) else {
            return;
        };
        let Some(content) = self.draft_loop() else {
            return;
        };
        let chosen = self.loop_chosen();
        let own = chosen
            .first()
            .and_then(|id| content.item(id))
            .and_then(|item| item.transition.clone())
            .or_else(|| content.defaults.transition.clone());
        let transition = Transition {
            transition_type: kind.clone(),
            duration: own.as_ref().and_then(|t| t.duration),
            direction: own
                .filter(|t| t.transition_type == *kind)
                .and_then(|t| t.direction),
            animate_footer: false,
            extra: opal_model::Extra::default(),
        };
        let (kind, direction, seconds) = play_of(Some(&transition));
        let model = self.loop_model();
        model.set_peek_kind(kind.into());
        model.set_peek_direction(direction.into());
        #[allow(clippy::cast_possible_truncation, reason = "a few seconds")]
        model.set_peek_seconds(seconds.max(0.0) as f32);
        model.set_peek_token(model.get_peek_token().wrapping_add(1));
    }

    fn loop_repeat(&self, mode: i32, times: i32, then: i32) {
        let times = (mode == 1).then(|| u32::try_from(times.clamp(1, 999)).unwrap_or(1));
        let then = usize::try_from(then)
            .ok()
            .and_then(|i| THENS.get(i).copied())
            .unwrap_or_default();
        self.dispatch(Command::SetLoopRepeat(opal_api::SetLoopRepeat {
            times,
            then,
        }));
    }

    /// Gallery choice `index` for the chosen items, or (-1) their shown
    /// transition again with `seconds`.
    fn loop_transition(&self, index: i32, seconds: Option<f64>) {
        let (items, all) = self.loop_targets();
        if items.is_empty() && !all {
            return;
        }
        let Some(content) = self.draft_loop() else {
            return;
        };
        let shown = items
            .first()
            .and_then(|id| content.item(id))
            .and_then(|item| item.transition.clone())
            .or_else(|| content.defaults.transition.clone());
        let kind = if index < 0 {
            shown.as_ref().map(|t| t.transition_type.clone())
        } else {
            transition_kind(index).cloned()
        };
        let Some(kind) = kind else {
            self.dispatch(Command::SetLoopTransition(opal_api::SetLoopTransition {
                items,
                all,
                transition: None,
                transition_seconds: None,
                transition_direction: None,
                default: true,
            }));
            return;
        };
        let seconds = seconds
            .or_else(|| shown.as_ref().and_then(|t| t.duration))
            .unwrap_or(0.5);
        let seconds = if kind == TransitionType::Cut {
            0.0
        } else {
            seconds
        };
        self.dispatch(Command::SetLoopTransition(opal_api::SetLoopTransition {
            items,
            all,
            transition: Some(kind.as_str().to_owned()),
            transition_seconds: Some(theme::round(seconds, 2)),
            transition_direction: shown
                .filter(|t| t.transition_type == kind)
                .and_then(|t| t.direction)
                .map(|d| d.as_str().to_owned()),
            default: false,
        }));
    }

    /// The open flyout's item.
    fn loop_cell(&self) -> Option<String> {
        self.editor.borrow().looping.cell.clone()
    }

    /// The flyout's time: 0 the Default, 1 `seconds`, 2 until it ends.
    fn loop_cell_time(&self, mode: i32, seconds: f64) {
        let Some(item) = self.loop_cell() else {
            return;
        };
        self.dispatch(Command::SetLoopTiming(opal_api::SetLoopTiming {
            items: vec![item],
            all: false,
            seconds: (mode == 1).then_some(seconds),
            until_end: mode == 2,
            default: mode == 0,
        }));
    }

    fn loop_cell_item(&self, pages: Option<String>, sound: Option<bool>, ends_loop: Option<bool>) {
        let Some(item) = self.loop_cell() else {
            return;
        };
        // Pages are typed with an en dash as shown, or a hyphen.
        let pages = pages.map(|typed| typed.replace(['–', '—'], "-").replace(' ', ""));
        self.dispatch(Command::SetLoopItem(opal_api::SetLoopItem {
            item,
            pages,
            sound,
            ends_loop,
        }));
    }

    /// The flyout's transition: 0 the Default; 1 the item's own, of kind
    /// `index` (-1 for the one it has, or the Default's), taking `seconds`.
    fn loop_cell_transition(&self, mode: i32, index: i32, seconds: f64) {
        let Some(id) = self.loop_cell() else {
            return;
        };
        let Some(content) = self.draft_loop() else {
            return;
        };
        if mode == 0 {
            self.dispatch(Command::SetLoopTransition(opal_api::SetLoopTransition {
                items: vec![id],
                all: false,
                transition: None,
                transition_seconds: None,
                transition_direction: None,
                default: true,
            }));
            return;
        }
        let shown = content.item(&id).and_then(|item| {
            item.transition
                .clone()
                .or_else(|| content.defaults.transition.clone())
        });
        let kind = usize::try_from(index)
            .ok()
            .and_then(|i| theme::TRANSITIONS.get(i).cloned())
            .or_else(|| shown.as_ref().map(|t| t.transition_type.clone()))
            .unwrap_or(TransitionType::Fade);
        let seconds = if kind == TransitionType::Cut {
            0.0
        } else {
            seconds
        };
        self.dispatch(Command::SetLoopTransition(opal_api::SetLoopTransition {
            items: vec![id],
            all: false,
            transition: Some(kind.as_str().to_owned()),
            transition_seconds: Some(theme::round(seconds, 2)),
            transition_direction: shown
                .and_then(|t| t.direction)
                .map(|d| d.as_str().to_owned()),
            default: false,
        }));
    }

    fn loop_menu(&self, action: &str) {
        let items = self.loop_chosen();
        let Some(content) = self.draft_loop() else {
            return;
        };
        match action {
            "edit" => {
                if let Some(item) = items.first().and_then(|id| content.item(id)) {
                    self.dispatch(Command::OpenEditor(opal_api::OpenEditor {
                        id: item.item.to_string(),
                        entry: None,
                    }));
                }
            }
            "replace" => {
                if let Some(id) = items.first() {
                    self.loop_add_opened(Some(id.clone()));
                    // Under the row's menu, as the menu was.
                    let flyouts = self.editor_window.global::<RibbonFlyouts<'_>>();
                    let at = self.loop_model().get_menu_anchor();
                    flyouts.set_anchor(at);
                    flyouts.set_anchor_width(0.0);
                    flyouts.set_anchor_height(0.0);
                    flyouts.set_open("loop-add".into());
                }
            }
            "duplicate" => {
                let last = content
                    .items
                    .iter()
                    .rposition(|item| items.contains(&item.id));
                let library: Vec<String> = content
                    .items
                    .iter()
                    .filter(|item| items.contains(&item.id))
                    .map(|item| item.item.to_string())
                    .collect();
                if let Some(last) = last {
                    self.dispatch(Command::AddLoopItems(opal_api::AddLoopItems {
                        items: library,
                        at: Some(last + 1),
                    }));
                }
            }
            "reset" if !items.is_empty() => {
                self.dispatch(Command::ResetLoopItems(opal_api::ResetLoopItems { items }));
            }
            "remove" => self.loop_remove(),
            _ => {}
        }
    }

    // Add… and Replace… ------------------------------------------------------------

    /// Add… opened (or Replace… for `replacing`): the search starts empty,
    /// listing the library's items a loop can hold.
    fn loop_add_opened(&self, replacing: Option<String>) {
        let model = self.loop_model();
        model.set_replacing(replacing.is_some());
        self.editor.borrow_mut().looping.replacing = replacing;
        model.set_search_text(SharedString::new());
        self.loop_search(String::new());
    }

    fn loop_search(&self, query: String) {
        let operator = self.rc();
        spawn(async move {
            let search = Search {
                query: query.clone(),
                kinds: KINDS.iter().map(|k| (*k).to_owned()).collect(),
                types: Vec::new(),
                fields: Vec::new(),
                favourites: false,
                tags: Vec::new(),
                folder: None,
                subfolders: false,
                sort: opal_api::SearchSort::Title,
                sort_field: None,
                descending: false,
                limit: Some(50),
                offset: 0,
            };
            let Ok(results) = operator.core.ask(search).await else {
                return;
            };
            let mut found = Vec::new();
            for hit in results.hits {
                let Ok(id) = hit.item.id.parse::<ItemId>() else {
                    continue;
                };
                // Media may be sound, which a loop can't hold: the item
                // says.
                let known = operator.editor.borrow().looping.facts.get(&id).cloned();
                let facts = if let Some(facts) = known {
                    facts
                } else {
                    let facts = operator.loop_facts_of(id).await.flatten();
                    operator
                        .editor
                        .borrow_mut()
                        .looping
                        .facts
                        .insert(id, facts.clone());
                    facts
                };
                if let Some(facts) = facts {
                    found.push((hit.item.id, hit.item.title, facts.kind));
                }
            }
            // A later search may have answered first.
            if operator.loop_model().get_search_text().as_str() != query {
                return;
            }
            operator.editor.borrow_mut().looping.found = found;
            operator.show_loop_found();
        });
    }

    fn show_loop_found(&self) {
        let found = self.editor.borrow().looping.found.clone();
        let rows: Vec<LoopFound> = found
            .iter()
            .map(|(id, title, kind)| {
                let thumb = self.thumb(id, 0, super::Operator::show_loop_found);
                LoopFound {
                    id: id.as_str().into(),
                    title: title.as_str().into(),
                    kind: self
                        .text
                        .text(&format!("loop-editor-kind-{}", kind.name()))
                        .into(),
                    has_thumb: matches!(thumb, Thumb::Ready(_)),
                    thumb: match thumb {
                        Thumb::Ready(image) => image,
                        _ => slint::Image::default(),
                    },
                }
            })
            .collect();
        self.loop_model()
            .set_found(ModelRc::new(VecModel::from(rows)));
    }

    /// A found item chosen: added at the end, or in place of the item
    /// Replace… is for.
    fn loop_found_chosen(&self, index: i32) {
        let Some((id, ..)) = usize::try_from(index)
            .ok()
            .and_then(|i| self.editor.borrow().looping.found.get(i).cloned())
        else {
            return;
        };
        let replacing = self.editor.borrow_mut().looping.replacing.take();
        let Some(replacing) = replacing else {
            self.dispatch(Command::AddLoopItems(opal_api::AddLoopItems {
                items: vec![id],
                at: None,
            }));
            return;
        };
        self.editor_window
            .global::<RibbonFlyouts<'_>>()
            .set_open(SharedString::new());
        let at = self
            .draft_loop()
            .and_then(|content| content.items.iter().position(|item| item.id == replacing));
        let operator = self.rc();
        let core = self.core.clone();
        spawn(async move {
            // One after the other: the new item goes in, then the old one
            // comes out.
            let added = core
                .dispatch(Command::AddLoopItems(opal_api::AddLoopItems {
                    items: vec![id],
                    at,
                }))
                .await;
            let result = match added {
                Ok(_) => {
                    core.dispatch(Command::RemoveLoopItems(opal_api::RemoveLoopItems {
                        items: vec![replacing],
                    }))
                    .await
                }
                Err(error) => Err(error),
            };
            if let Err(error) = result {
                operator.show_error(&error);
            }
        });
    }

    // Screenshots ---------------------------------------------------------------------

    /// Steps in the loop editor, for checking by screenshot: `pick:N`,
    /// `toggle:N` and `extend:N` click row N (with Ctrl, with Shift);
    /// `all` chooses every item; `defaults` opens the Defaults flyout;
    /// `peek:N` plays gallery choice N in the preview; `time:N`
    /// and `transition:N` open row N's flyout; `add` opens Add…; and
    /// `search:TEXT` searches in it.
    pub fn dev_loop(&self, steps: &str) {
        let model = self.loop_model();
        for step in steps.split(';') {
            let (name, value) = step.split_once(':').unwrap_or((step, ""));
            let row = value.parse::<i32>().unwrap_or(0);
            match name {
                "pick" => self.loop_row_clicked(row, false, false),
                "toggle" => self.loop_row_clicked(row, true, false),
                "extend" => self.loop_row_clicked(row, false, true),
                "all" => self.loop_select_all(),
                "defaults" => self
                    .editor_window
                    .global::<RibbonFlyouts<'_>>()
                    .set_requested("loop-defaults".into()),
                "peek" => self.loop_peek(row),
                "focus" => model.set_requested_focus(true),
                "time" | "transition" => {
                    model.set_requested_row(row);
                    model.set_requested_cell(name.into());
                }
                "add" => self
                    .editor_window
                    .global::<RibbonFlyouts<'_>>()
                    .set_requested("loop-add".into()),
                "search" => {
                    model.set_search_text(value.into());
                    self.loop_search(value.to_owned());
                }
                _ => {}
            }
        }
    }

    // Save to library ----------------------------------------------------------------

    /// Keeps a loop only in this service in the library, then edits the
    /// library's loop. Unsaved changes are kept in the service first.
    fn loop_save_to_library(&self) {
        let (entry, item) = {
            let view = self.editor.borrow();
            let Some(entry) = view.entry.clone() else {
                return;
            };
            let changed = view
                .draft
                .as_ref()
                .filter(|d| d.has_changes() && d.can_save());
            (entry, changed.map(crate::editing::draft::Draft::to_value))
        };
        let operator = self.rc();
        let core = self.core.clone();
        spawn(async move {
            if let Some(item) = item {
                let kept = core
                    .dispatch(opal_api::EditHere {
                        entry: entry.clone(),
                        item,
                    })
                    .await;
                if let Err(error) = kept {
                    operator.show_error(&error);
                    return;
                }
                if let Ok(receipt) = kept {
                    operator.editor.borrow_mut().saved_revision = receipt.revision;
                }
                operator.editor_load().await;
            }
            if let Err(error) = core
                .dispatch(Command::SaveLoopToLibrary(opal_api::SaveLoopToLibrary {
                    entry: entry.clone(),
                }))
                .await
            {
                operator.show_error(&error);
                return;
            }
            // The entry shows the library's loop now: edit that.
            let id = core
                .ask(opal_api::GetServiceState {})
                .await
                .ok()
                .and_then(|state| state.service)
                .and_then(|service| {
                    service
                        .entries
                        .into_iter()
                        .find(|found| found.id == entry)
                        .and_then(|found| found.item)
                });
            if let Some(id) = id
                && let Err(error) = core
                    .dispatch(Command::OpenEditor(opal_api::OpenEditor {
                        id,
                        entry: None,
                    }))
                    .await
            {
                operator.show_error(&error);
            }
        });
    }
}

/// Each kind's name in a loop, for the kinds `loop.add_items` reports.
const KINDS_BY_NAME: [(&str, LoopKind); 6] = [
    ("slides", LoopKind::Slides),
    ("picture", LoopKind::Picture),
    ("video", LoopKind::Video),
    ("presentation", LoopKind::Presentation),
    ("countdown", LoopKind::Countdown),
    ("web", LoopKind::Web),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_read_as_clocks() {
        assert_eq!(clock(42.0), "0:42");
        assert_eq!(clock(65.4), "1:05");
        assert_eq!(clock(3600.0), "1:00:00");
        assert_eq!(figure(8.0), "8");
        assert_eq!(figure(0.6), "0.6");
    }

    fn transition(value: serde_json::Value) -> Transition {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn transitions_are_named_with_their_length() {
        let text = crate::text::localiser();
        let push =
            transition(serde_json::json!({"type": "slide", "duration": 0.6, "direction": "left"}));
        let fade = transition(serde_json::json!({"type": "fade"}));
        let cut = transition(serde_json::json!({"type": "cut"}));
        // An item's own transition: its name, direction and length.
        assert_eq!(
            row_transition(&text, Some(&push), Some(&fade)),
            "Slide left · 0.6 sec"
        );
        assert_eq!(row_transition(&text, Some(&cut), None), "Cut");
        // The loop's: named as the Default.
        assert_eq!(row_transition(&text, None, Some(&fade)), "Default (Fade)");
        assert_eq!(row_transition(&text, None, None), "Per slide");
        assert_eq!(transition_words(&text, Some(&fade)), "Fade · 0.5 sec");
        // Every kind the gallery offers has a name.
        for kind in theme::TRANSITIONS {
            let name = transition_name(
                &text,
                &transition(serde_json::json!({"type": kind.as_str()})),
            );
            assert!(
                !name.is_empty() && !name.contains('-'),
                "{kind:?} reads {name}"
            );
        }
    }

    #[test]
    fn every_kind_has_words() {
        let text = crate::text::localiser();
        for (name, _) in KINDS_BY_NAME {
            let id = format!("loop-editor-kind-{name}");
            assert_ne!(text.text(&id), id, "{id} is missing");
        }
    }

    #[test]
    fn the_preview_finds_the_item_at_a_time() {
        // 6, 8 and 12 seconds: starting at 0, 6 and 14.
        let plays = [(6.0, 0.0), (8.0, 6.0), (12.0, 14.0)];
        assert_eq!(index_at(&plays, 0.0), 0);
        assert_eq!(index_at(&plays, 5.9), 0);
        assert_eq!(index_at(&plays, 6.0), 1);
        assert_eq!(index_at(&plays, 20.0), 2);
        assert_eq!(index_at(&[], 3.0), 0);
    }

    #[test]
    fn the_preview_plays_a_transition_with_a_direction() {
        assert_eq!(play_of(None), ("fade".to_owned(), String::new(), 0.5));
        let slide = transition(serde_json::json!({ "type": "slide", "duration": 0.6 }));
        assert_eq!(
            play_of(Some(&slide)),
            ("slide".to_owned(), "left".to_owned(), 0.6)
        );
        let cut = transition(serde_json::json!({ "type": "cut", "duration": 0.4 }));
        assert_eq!(play_of(Some(&cut)).2, 0.0);
        let zoom = transition(serde_json::json!({ "type": "zoom", "direction": "out" }));
        assert_eq!(play_of(Some(&zoom)).1, "out");
    }
}
