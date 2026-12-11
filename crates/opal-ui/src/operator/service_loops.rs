//! Loops in the Service panel, its + menu and the service's own details.
//!
//! A loop is one entry: a loop only in this service, or a library loop.
//! Expanded, it lists its items with their times, the one showing live
//! marked. Its menu makes loops from chosen entries, adds entries to one,
//! keeps a service's loop in the library, and edits a library loop there
//! or for this service only. Removing a loop always asks first. The +
//! menu opens the search limited to one kind of item (`palette.open`),
//! adds a heading, or a new loop. Service properties changes the
//! service's title, date and start time (`service.set_details`). Every
//! action is a command on the bus.

use opal_api::{Command, EntryInfo, EntryLoop, LoopItemInfo, ServiceInfo};
use opal_i18n::Localiser;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::{Operator, spawn};
use crate::{AddChoice, ServiceModel, ServiceRow};

/// Where the rows of a loop's items start among an entry's "slides" in the
/// list's rows: far past any real slide, so the keys can rest on an item
/// without it being taken for a slide to show.
pub(super) const LOOP_ITEM: usize = 1 << 32;

/// The kinds of item in the + menu, in order: each kind's `palette.open`
/// scope (`bible` for a Bible passage) and its words.
pub(super) const ADD_KINDS: &[(&str, &str)] = &[
    ("song", "service-add-song"),
    ("bible", "service-add-bible"),
    ("slides", "service-add-slides"),
    ("media", "service-add-media"),
    ("presentation", "service-add-presentation"),
    ("countdown", "service-add-countdown"),
    ("web", "service-add-web"),
];

/// The loop item a row's "slide" stands for, if it is one.
pub(super) fn loop_item_index(slide: Option<usize>) -> Option<usize> {
    slide.and_then(|slide| slide.checked_sub(LOOP_ITEM))
}

/// A row's slide as a slide to show: none for one of a loop's items, which
/// shows the loop from its start.
pub(super) fn shown_slide(slide: Option<usize>) -> Option<usize> {
    slide.filter(|slide| *slide < LOOP_ITEM)
}

/// What kind of loop an entry is: 0 none, 1 only in this service, 2 a
/// library loop.
pub(super) fn loop_kind(entry: &EntryInfo) -> i32 {
    if entry.kind == "loop" {
        1
    } else if entry.item_kind.as_deref() == Some("loop") {
        2
    } else {
        0
    }
}

/// Whether an entry's item can be in a loop: custom slides, media,
/// presentations and PDFs, countdowns and web pages.
pub(super) fn can_loop(entry: &EntryInfo) -> bool {
    entry.kind == "item"
        && matches!(
            entry.item_kind.as_deref(),
            Some("slides" | "media" | "presentation" | "countdown" | "web")
        )
}

/// A number of seconds as words count them: whole, or to a tenth.
fn seconds_figure(seconds: f64) -> String {
    let tenths = (seconds * 10.0).round() / 10.0;
    if tenths.fract() == 0.0 {
        format!("{tenths:.0}")
    } else {
        format!("{tenths:.1}")
    }
}

/// An item's time on screen: "8 sec", or "Until it ends".
pub(super) fn item_time(text: &Localiser, looping: &EntryLoop, item: &LoopItemInfo) -> String {
    if item.until_end {
        return text.text("service-loop-until-end");
    }
    let seconds = item.seconds.unwrap_or(looping.default_seconds);
    text.text_with(
        "service-loop-seconds",
        &[("seconds", &seconds_figure(seconds))],
    )
}

/// How long one of a loop's slides shows, beside it in Live and Preview:
/// "8 sec", or "Until it ends".
pub(super) fn slide_time(text: &Localiser, time: &opal_api::LoopSlideTime) -> String {
    match time.seconds {
        Some(seconds) if !time.until_end => text.text_with(
            "service-loop-seconds",
            &[("seconds", &seconds_figure(seconds))],
        ),
        _ => text.text("service-loop-until-end"),
    }
}

/// A length in minutes and seconds, as words: "2 min 34 sec", "45 sec".
pub(super) fn length_words(text: &Localiser, seconds: f64) -> String {
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a loop's round lasts minutes, and is never negative"
    )]
    let total = seconds.max(0.0).round() as u64;
    let (minutes, seconds) = (total / 60, total % 60);
    if minutes == 0 {
        text.text_with("service-loop-seconds", &[("seconds", &seconds.to_string())])
    } else if seconds == 0 {
        text.text_with("service-loop-minutes", &[("minutes", &minutes.to_string())])
    } else {
        text.text_with(
            "service-loop-minutes-seconds",
            &[
                ("minutes", &minutes.to_string()),
                ("seconds", &seconds.to_string()),
            ],
        )
    }
}

/// How long a round of the loop takes, in seconds: `None` while an item
/// shows until it ends (its length isn't known here). A presentation's
/// time is for each of its pages, which aren't counted here either.
fn round_length(looping: &EntryLoop) -> Option<f64> {
    looping
        .items
        .iter()
        .filter(|item| !item.missing)
        .map(|item| {
            if item.until_end {
                None
            } else {
                Some(item.seconds.unwrap_or(looping.default_seconds))
            }
        })
        .sum()
}

/// A loop's line under its title: "6 items · 2 min 34 sec", or the items
/// alone when a round's length isn't known.
pub(super) fn loop_summary(text: &Localiser, looping: &EntryLoop) -> String {
    let count = looping.items.len().to_string();
    let items = text.text_with("service-loop-items", &[("count", &count)]);
    match round_length(looping).filter(|_| looping.items.iter().any(|i| !i.missing)) {
        Some(length) => text.text_with(
            "service-loop-summary",
            &[("items", &items), ("length", &length_words(text, length))],
        ),
        None => items,
    }
}

/// The colour and icon index (see `KindColours` and `Icons.kind`) for a
/// loop item's kind: each kind its own.
pub(super) fn item_colour(kind: Option<&str>) -> i32 {
    match kind {
        Some("slides") => 1,
        Some("countdown") => 2,
        Some("video" | "media") => 4,
        Some("picture") => 8,
        Some("presentation") => 5,
        _ => 6,
    }
}

/// The rows of an expanded loop's items: each one's title and time, the
/// one showing live (`playing`, among them all) marked.
pub(super) fn loop_item_rows(
    text: &Localiser,
    entry: &str,
    looping: &EntryLoop,
    playing: Option<usize>,
) -> Vec<ServiceRow> {
    looping
        .items
        .iter()
        .enumerate()
        .map(|(index, item)| ServiceRow {
            id: entry.into(),
            title: item.title.as_str().into(),
            slide: true,
            loop_item: true,
            time: item_time(text, looping, item).into(),
            playing: playing == Some(index),
            kind: item_colour(item.kind.as_deref()),
            problem: if item.missing {
                text.text("service-loop-item-missing").into()
            } else {
                SharedString::new()
            },
            ..ServiceRow::default()
        })
        .collect()
}

/// The loops of `service` that entries can go into, other than those
/// `chosen`: their ids and titles, in running order.
fn loops_to_add_to(service: &ServiceInfo, chosen: &[String]) -> Vec<(String, String)> {
    service
        .entries
        .iter()
        .filter(|e| loop_kind(e) != 0 && !chosen.contains(&e.id))
        .map(|e| (e.id.clone(), e.title.clone()))
        .collect()
}

/// Typed date as `YYYY-MM-DD`, if it is a real day.
fn parse_date(typed: &str) -> Option<String> {
    let parts: Vec<&str> = typed.trim().split('-').collect();
    let [year, month, day] = parts.as_slice() else {
        return None;
    };
    let (year, month, day): (i32, u32, u32) = (
        year.trim().parse().ok()?,
        month.trim().parse().ok()?,
        day.trim().parse().ok()?,
    );
    if !(1..=12).contains(&month) || day == 0 || !(1000..=9999).contains(&year) {
        return None;
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    (day <= days).then(|| format!("{year:04}-{month:02}-{day:02}"))
}

/// A typed time of day as `HH:MM` (24-hour): `10:30`, `18:00`, `7pm`,
/// `9:30 am`. Empty is `Some("")`, which takes the time away.
fn parse_time_of_day(typed: &str) -> Option<String> {
    let typed = typed.trim().to_lowercase();
    if typed.is_empty() {
        return Some(String::new());
    }
    let (clock, half) = if let Some(rest) = typed.strip_suffix("am") {
        (rest.trim().trim_end_matches('.'), Some(false))
    } else if let Some(rest) = typed.strip_suffix("pm") {
        (rest.trim().trim_end_matches('.'), Some(true))
    } else {
        (typed.as_str(), None)
    };
    let (hours, minutes) = match clock.split_once([':', '.']) {
        Some((h, m)) => (h.trim().parse::<u32>().ok()?, m.trim().parse::<u32>().ok()?),
        None => (clock.parse::<u32>().ok()?, 0),
    };
    let hours = match half {
        Some(_) if !(1..=12).contains(&hours) => return None,
        Some(false) => hours % 12,
        Some(true) => hours % 12 + 12,
        None => hours,
    };
    (hours < 24 && minutes < 60).then(|| format!("{hours:02}:{minutes:02}"))
}

impl Operator {
    pub(super) fn set_service_loop_texts(&self) {
        let t = |id: &str| -> SharedString { self.text.text(id).into() };
        let model = self.window.global::<ServiceModel<'_>>();
        model.set_add_text(t("service-panel-add"));
        model.set_heading_text(t("service-add-heading"));
        model.set_new_loop_text(t("service-add-loop"));
        model.set_details_text(t("service-details-heading"));
        model.set_date_label(t("service-details-date"));
        model.set_date_hint(t("service-details-date-hint"));
        model.set_time_label(t("service-details-time"));
        model.set_go_live_text(t("service-panel-go-live"));
        model.set_add_to_loop_text(t("service-panel-add-to-loop"));
        model.set_save_loop_text(t("service-panel-save-loop"));
        model.set_edit_loop_text(t("service-panel-edit-loop"));
        model.set_library_loop_text(t("service-panel-library-loop"));
        self.show_add_choices(&[]);
    }

    pub(super) fn connect_service_loops(&self) {
        let weak = self.this.clone();
        let with = move |f: &dyn Fn(&Operator)| {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade() {
                    f(&operator);
                }
            });
        };
        let model = self.window.global::<ServiceModel<'_>>();
        {
            let with = with.clone();
            model.on_add_chosen(move |scope| {
                let scope = scope.to_string();
                with(&|o| {
                    o.dispatch(Command::OpenPalette(opal_api::OpenPalette {
                        scope: Some(scope.clone()),
                    }));
                });
            });
        }
        {
            let with = with.clone();
            model.on_add_heading(move || with(&Operator::add_service_heading));
        }
        {
            let with = with.clone();
            model.on_new_loop(move || with(&|o| o.new_service_loop(Vec::new())));
        }
        {
            let with = with.clone();
            model.on_new_loop_from_chosen(move || {
                with(&|o| {
                    if let Some((first, mut others)) = o.chosen_entries() {
                        others.insert(0, first);
                        o.new_service_loop(others);
                    }
                });
            });
        }
        {
            let with = with.clone();
            model.on_add_to_loop(move |index| with(&|o| o.add_chosen_to_loop(index)));
        }
        {
            let with = with.clone();
            model.on_save_loop(move |index| {
                with(&|o| {
                    if let Some((entry, _)) = o.service_row(index) {
                        o.dispatch(Command::SaveLoopToLibrary(opal_api::SaveLoopToLibrary {
                            entry,
                        }));
                    }
                });
            });
        }
        {
            let with = with.clone();
            model.on_details(move || with(&Operator::open_service_details));
        }
        model.on_details_accepted(move || with(&Operator::service_details_accepted));
    }

    /// Whether the open service's entry `id` is a loop (only in this
    /// service, or from the library).
    pub(super) fn service_entry_loops(&self, id: &str) -> bool {
        self.service
            .borrow()
            .service
            .as_ref()
            .is_some_and(|s| s.entries.iter().any(|e| e.id == id && e.looping.is_some()))
    }

    /// The live loop's item showing, among all of `looping`'s items (the
    /// player counts only those it shows, leaving out missing ones).
    pub(super) fn live_loop_item(&self, looping: &EntryLoop) -> Option<usize> {
        let status = (*self.live_loop.borrow())?;
        looping
            .items
            .iter()
            .enumerate()
            .filter(|(_, item)| !item.missing)
            .nth(status.item)
            .map(|(index, _)| index)
    }

    /// The menu's loop choices for the entries `chosen`: whether they can
    /// all be in a loop, "New loop from 3 items", and the loops to add
    /// them to.
    pub(super) fn show_loop_choices(&self, service: &ServiceInfo, chosen: &[String]) {
        let model = self.window.global::<ServiceModel<'_>>();
        let entries: Vec<&EntryInfo> = service
            .entries
            .iter()
            .filter(|e| chosen.contains(&e.id))
            .collect();
        model.set_chosen_can_loop(!entries.is_empty() && entries.iter().all(|e| can_loop(e)));
        model.set_new_loop_from_text(
            self.text
                .text_with(
                    "service-panel-new-loop-from",
                    &[("count", &entries.len().to_string())],
                )
                .into(),
        );
        let loops: Vec<SharedString> = loops_to_add_to(service, chosen)
            .into_iter()
            .map(|(_, title)| title.into())
            .collect();
        model.set_loops(ModelRc::new(VecModel::from(loops)));
    }

    /// The + menu's kinds of item, those the library has none of dimmed.
    /// `have` lists the kinds it has (empty until the library answers:
    /// then every kind is offered).
    pub(super) fn show_add_choices(&self, have: &[&str]) {
        let choices: Vec<AddChoice> = ADD_KINDS
            .iter()
            .map(|(scope, words)| AddChoice {
                title: self.text.text(words).into(),
                scope: (*scope).into(),
                enabled: have.is_empty() || have.contains(scope),
            })
            .collect();
        self.window
            .global::<ServiceModel<'_>>()
            .set_add_choices(ModelRc::new(VecModel::from(choices)));
    }

    /// Which kinds of item the library has (and whether there is a Bible),
    /// for the + menu.
    pub(super) async fn refresh_add_choices(&self) {
        let mut have: Vec<&str> = Vec::new();
        for (scope, _) in ADD_KINDS {
            let any = if *scope == "bible" {
                self.core
                    .ask(opal_api::ListBibles {})
                    .await
                    .is_ok_and(|bibles| !bibles.bibles.is_empty())
            } else {
                self.core
                    .ask(opal_api::Search {
                        query: String::new(),
                        kinds: vec![(*scope).to_owned()],
                        types: Vec::new(),
                        fields: Vec::new(),
                        favourites: false,
                        tags: Vec::new(),
                        folder: None,
                        subfolders: false,
                        sort: opal_api::SearchSort::Title,
                        sort_field: None,
                        descending: false,
                        limit: Some(1),
                        offset: 0,
                    })
                    .await
                    .is_ok_and(|found| !found.hits.is_empty())
            };
            if any {
                have.push(scope);
            }
        }
        // With nothing at all (no library), every kind stays offered: the
        // search says what to do.
        if have.is_empty() {
            have.push("none");
        }
        self.show_add_choices(&have);
    }

    /// Where something added from the panel goes: after the entry chosen,
    /// or at the end.
    fn place_after_selected(&self) -> Option<usize> {
        let view = self.service.borrow();
        let service = view.service.as_ref()?;
        let selected = view.selected.as_ref()?;
        service
            .entries
            .iter()
            .position(|e| &e.id == selected)
            .map(|at| at + 1)
    }

    /// The ids of the open service's entries.
    fn entry_ids(&self) -> Vec<String> {
        self.service
            .borrow()
            .service
            .as_ref()
            .map_or_else(Vec::new, |s| {
                s.entries.iter().map(|e| e.id.clone()).collect()
            })
    }

    /// Adds a heading after the entry chosen, and starts renaming it.
    fn add_service_heading(&self) {
        let at = self.place_after_selected();
        let before = self.entry_ids();
        let title = self.text.text("service-add-heading-title");
        let operator = self.rc();
        spawn(async move {
            let result = operator
                .core
                .dispatch(opal_api::AddServiceHeading { title, at })
                .await;
            if let Err(error) = result {
                operator.show_error(&error);
                return;
            }
            operator.refresh_service().await;
            if let Some(row) = operator.new_entry_row(&before) {
                operator.service_select(row);
                operator.service_rename(row);
            }
        });
    }

    /// The row of the entry the service has now and didn't in `before`.
    fn new_entry_row(&self, before: &[String]) -> Option<i32> {
        let view = self.service.borrow();
        let added = view
            .service
            .as_ref()?
            .entries
            .iter()
            .find(|e| !before.contains(&e.id))?
            .id
            .clone();
        let row = view
            .rows
            .iter()
            .position(|(id, slide)| *id == added && slide.is_none())?;
        i32::try_from(row).ok()
    }

    /// Makes a loop only in this service: of `entries`, in the first one's
    /// place, or (with none) an empty one after the entry chosen, opened in
    /// the editor to fill in.
    pub(super) fn new_service_loop(&self, entries: Vec<String>) {
        let empty = entries.is_empty();
        let at = if empty {
            self.place_after_selected()
        } else {
            None
        };
        let before = self.entry_ids();
        let operator = self.rc();
        spawn(async move {
            let result = operator
                .core
                .dispatch(opal_api::NewLoop {
                    entries,
                    title: None,
                    at,
                })
                .await;
            if let Err(error) = result {
                operator.show_error(&error);
                return;
            }
            operator.refresh_service().await;
            let Some(row) = operator.new_entry_row(&before) else {
                return;
            };
            operator.service_select(row);
            if empty {
                operator.service_edit(row, true);
            }
        });
    }

    /// Moves the chosen entries into the service's loop `index` (of those
    /// the menu lists).
    fn add_chosen_to_loop(&self, index: i32) {
        let Some((first, mut others)) = self.chosen_entries() else {
            return;
        };
        others.insert(0, first);
        let target = {
            let view = self.service.borrow();
            view.service.as_ref().and_then(|service| {
                loops_to_add_to(service, &view.chosen)
                    .into_iter()
                    .nth(usize::try_from(index).ok()?)
                    .map(|(id, _)| id)
            })
        };
        if let Some(loop_entry) = target {
            self.dispatch(Command::AddToLoop(opal_api::AddToLoop {
                loop_entry,
                entries: others,
            }));
        }
    }

    /// Asks before removing entries when any is a loop, whatever the
    /// settings say; `true` when it asked (the confirmation removes them).
    pub(super) fn ask_to_remove_loops(&self, entry: &str, others: &[String]) -> bool {
        let (heading, body) = {
            let view = self.service.borrow();
            let Some(service) = &view.service else {
                return false;
            };
            let chosen: Vec<&EntryInfo> = service
                .entries
                .iter()
                .filter(|e| e.id == entry || others.contains(&e.id))
                .collect();
            let loops: Vec<&EntryInfo> = chosen
                .iter()
                .copied()
                .filter(|e| loop_kind(e) != 0)
                .collect();
            if loops.is_empty() {
                return false;
            }
            let service_only = loops.iter().filter(|e| loop_kind(e) == 1).count();
            if let ([only], 1) = (loops.as_slice(), chosen.len()) {
                let heading = self
                    .text
                    .text_with("service-remove-loop-heading", &[("title", &only.title)]);
                let body = if service_only == 1 {
                    let count = only
                        .looping
                        .as_ref()
                        .map_or(0, |l| l.items.len())
                        .to_string();
                    self.text
                        .text_with("service-remove-loop-body", &[("count", &count)])
                } else {
                    self.text.text("service-remove-loop-library")
                };
                (heading, body)
            } else {
                let heading = self.text.text_with(
                    "service-remove-entries-heading",
                    &[("count", &chosen.len().to_string())],
                );
                let body = if service_only > 0 {
                    self.text.text_with(
                        "service-remove-loops-body",
                        &[("count", &service_only.to_string())],
                    )
                } else {
                    self.text.text("service-remove-loops-library")
                };
                (heading, body)
            }
        };
        self.ask_question(
            super::app::Question::RemoveEntries {
                entry: entry.to_owned(),
                others: others.to_vec(),
            },
            &heading,
            &body,
            &self.text.text("service-remove-confirm"),
            &self.text.text("library-panel-cancel"),
        );
        true
    }

    /// Opens Service properties with the service's title, date and time.
    pub(super) fn open_service_details(&self) {
        let Some((title, date, time)) = self.service.borrow().service.as_ref().map(|s| {
            (
                s.title.clone(),
                s.date.clone().unwrap_or_default(),
                s.time.clone().unwrap_or_default(),
            )
        }) else {
            return;
        };
        let model = self.window.global::<ServiceModel<'_>>();
        model.set_details_title(title.into());
        model.set_details_date(date.into());
        model.set_details_time_seconds(parse_time_of_day(&time).map_or(-1, |t| {
            let (hours, minutes) = t.split_once(':').unwrap_or_default();
            hours.parse::<i32>().unwrap_or(0) * 3600 + minutes.parse::<i32>().unwrap_or(0) * 60
        }));
        model.set_details_problem(SharedString::new());
        model.set_details_open(true);
    }

    /// Service properties' OK: checks the date and time, then changes
    /// what changed.
    fn service_details_accepted(&self) {
        let model = self.window.global::<ServiceModel<'_>>();
        let Some((title, date, time)) = self.service.borrow().service.as_ref().map(|s| {
            (
                s.title.clone(),
                s.date.clone().unwrap_or_default(),
                s.time.clone().unwrap_or_default(),
            )
        }) else {
            model.set_details_open(false);
            return;
        };
        let typed_date = model.get_details_date().trim().to_owned();
        let new_date = if typed_date.is_empty() {
            None
        } else {
            let Some(date) = parse_date(&typed_date) else {
                model.set_details_problem(self.text.text("service-details-date-problem").into());
                return;
            };
            Some(date)
        };
        let new_time = match model.get_details_time_seconds() {
            seconds if seconds >= 0 => {
                format!("{:02}:{:02}", seconds / 3600 % 24, seconds / 60 % 60)
            }
            _ => String::new(),
        };
        let typed_title = model.get_details_title().trim().to_owned();
        let change = opal_api::SetServiceDetails {
            title: (!typed_title.is_empty() && typed_title != title).then_some(typed_title),
            date: new_date.filter(|d| *d != date),
            time: (new_time != time).then_some(new_time),
        };
        model.set_details_open(false);
        if change.title.is_some() || change.date.is_some() || change.time.is_some() {
            self.dispatch(Command::SetServiceDetails(change));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_loop_item_kind_has_its_own_icon() {
        let kinds = [
            "slides",
            "picture",
            "video",
            "presentation",
            "countdown",
            "web",
        ];
        let icons: Vec<i32> = kinds.iter().map(|kind| item_colour(Some(kind))).collect();
        assert_eq!(icons, [1, 8, 4, 5, 2, 6]);
    }

    #[test]
    fn dates_read_as_real_days() {
        assert_eq!(parse_date("2026-12-07").as_deref(), Some("2026-12-07"));
        assert_eq!(parse_date(" 2026-2-9 ").as_deref(), Some("2026-02-09"));
        assert_eq!(parse_date("2026-02-29"), None);
        assert_eq!(parse_date("2028-02-29").as_deref(), Some("2028-02-29"));
        assert_eq!(parse_date("7/12/2026"), None);
    }

    #[test]
    fn times_read_in_either_clock() {
        assert_eq!(parse_time_of_day("10:30").as_deref(), Some("10:30"));
        assert_eq!(parse_time_of_day("7pm").as_deref(), Some("19:00"));
        assert_eq!(parse_time_of_day("9.30 am").as_deref(), Some("09:30"));
        assert_eq!(parse_time_of_day("12 am").as_deref(), Some("00:00"));
        assert_eq!(parse_time_of_day("12pm").as_deref(), Some("12:00"));
        assert_eq!(parse_time_of_day("").as_deref(), Some(""));
        assert_eq!(parse_time_of_day("25:00"), None);
        assert_eq!(parse_time_of_day("13pm"), None);
    }

    #[test]
    fn seconds_show_whole_or_to_a_tenth() {
        assert_eq!(seconds_figure(8.0), "8");
        assert_eq!(seconds_figure(2.5), "2.5");
        assert_eq!(seconds_figure(2.04), "2");
    }

    fn item(seconds: Option<f64>, until_end: bool, missing: bool) -> LoopItemInfo {
        LoopItemInfo {
            seconds,
            until_end,
            missing,
            sound: true,
            ..LoopItemInfo::default()
        }
    }

    #[test]
    fn a_round_is_known_only_without_items_that_run_to_their_end() {
        let mut looping = EntryLoop {
            default_seconds: 8.0,
            items: vec![item(None, false, false), item(Some(12.0), false, false)],
            ..EntryLoop::default()
        };
        assert_eq!(round_length(&looping), Some(20.0));
        looping.items.push(item(None, false, true));
        assert_eq!(round_length(&looping), Some(20.0));
        looping.items.push(item(None, true, false));
        assert_eq!(round_length(&looping), None);
    }

    #[test]
    fn only_items_a_loop_can_hold_can_loop() {
        let entry = |kind: &str, item: Option<&str>| EntryInfo {
            kind: kind.into(),
            item_kind: item.map(Into::into),
            ..serde_json::from_value::<EntryInfo>(serde_json::json!({
                "id": "e", "kind": "item", "item": null, "title": "",
                "variation": null, "notes": null, "length": null, "planned_start": 0.0
            }))
            .expect("an entry")
        };
        assert!(can_loop(&entry("item", Some("media"))));
        assert!(can_loop(&entry("item", Some("slides"))));
        assert!(!can_loop(&entry("item", Some("song"))));
        assert!(!can_loop(&entry("passage", None)));
        assert!(!can_loop(&entry("loop", None)));
        assert_eq!(loop_kind(&entry("loop", None)), 1);
        assert_eq!(loop_kind(&entry("item", Some("loop"))), 2);
        assert_eq!(loop_item_index(Some(LOOP_ITEM + 2)), Some(2));
        assert_eq!(shown_slide(Some(LOOP_ITEM)), None);
        assert_eq!(shown_slide(Some(3)), Some(3));
    }
}
