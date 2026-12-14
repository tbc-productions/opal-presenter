//! Drag and drop inside the operator window: library rows, the Bible
//! panel's passage and service entries, dropped on the service, Preview or
//! Live. Each drop runs the same commands as the menus and shortcuts. A
//! drop between two rows places what is dragged there; one on the middle
//! of a service entry a loop can show makes a loop with it (or, on a loop,
//! joins it).

use std::rc::Rc;

use opal_api::Command;
use slint::{ComponentHandle, DataTransfer, SharedString};

use super::library::DraggedItem;
use super::{Operator, spawn};
use crate::{DragInfo, DragModel};

/// What a drag carries. It never leaves the window, so it is kept as Rust
/// data rather than text or files.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Payload {
    /// A library item, from tab `tab`.
    Library { tab: i32, id: String },
    /// Several library items chosen together in tab `tab`, in the tab's
    /// order. They go in the service, or in a folder, but not on Preview
    /// or Live.
    Several { tab: i32, ids: Vec<String> },
    /// An entry of the open service.
    Entry { id: String },
    /// The Bible panel's passage, as chosen when it is dropped.
    Passage { reference: String },
}

fn transfer(payload: Payload) -> DataTransfer {
    let mut data = DataTransfer::default();
    data.set_user_data(Rc::new(payload));
    data
}

fn payload(data: &DataTransfer) -> Option<Payload> {
    data.user_data()?.downcast_ref::<Payload>().cloned()
}

/// The colour index (see `KindColours` in the theme) for a library kind.
fn kind_colour(kind: Option<&str>) -> i32 {
    match kind {
        Some("song") => 0,
        Some("slides") => 1,
        Some("countdown") => 2,
        Some("media" | "camera") => 4,
        Some("presentation") => 5,
        _ => 6,
    }
}

/// Where in the service a drop goes, by the row it goes before: the place
/// of that row's entry, or the end.
fn entry_place(
    rows: &[(String, Option<usize>)],
    entries: &[opal_api::EntryInfo],
    gap: usize,
) -> usize {
    rows.get(gap)
        .and_then(|(id, _)| entries.iter().position(|e| &e.id == id))
        .unwrap_or(entries.len())
}

/// The new place for something at `from` dropped before place `place`, once
/// it has left its old place.
const fn moved_to(from: usize, place: usize) -> usize {
    if place > from { place - 1 } else { place }
}

/// What is dragged onto a service entry to make a loop with it, or to
/// join it.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Loopable {
    /// Entries of the open service, by id, in running order.
    Entries(Vec<String>),
    /// Library items, by id, in their tab's order.
    Items(Vec<String>),
}

/// A drop on a service entry that makes a loop or adds to one, and what
/// it says while the drag is over the row.
#[derive(Debug, Clone, PartialEq, Eq)]
struct LoopDrop {
    dragged: Loopable,
    /// The entry dropped on: a loop (to join) or an item a loop can show.
    id: String,
    place: usize,
    is_loop: bool,
    hint: String,
}

/// Where a picture, video or live feed dropped on Preview or Live goes
/// behind the words.
#[derive(Debug, Clone, PartialEq, Eq)]
enum BackgroundTarget {
    /// The service entry shown: its background for this service.
    Entry(String),
    /// What is shown, straight from the library: for now only.
    Shown,
}

impl Operator {
    #[allow(clippy::too_many_lines, reason = "one handler for each drag callback")]
    pub(super) fn connect_drag(&self) {
        let model = self.window.global::<DragModel<'_>>();
        model.set_preview_hint(self.text.text("drag-preview-hint").into());
        model.set_live_hint(self.text.text("drag-live-hint").into());
        model.set_theme_preview_hint(self.text.text("drag-theme-preview-hint").into());
        model.set_theme_live_hint(self.text.text("drag-theme-live-hint").into());
        model.set_background_hint(self.text.text("drag-background-hint").into());
        {
            let weak = self.this.clone();
            model.on_library_data(move |tab, id| {
                opal_crash::guard(|| {
                    // One of several chosen: they all go.
                    let ids = weak
                        .upgrade()
                        .map_or_else(Vec::new, |operator| operator.chosen_ids(tab));
                    if ids.len() > 1 && ids.iter().any(|chosen| chosen == id.as_str()) {
                        return transfer(Payload::Several { tab, ids });
                    }
                    transfer(Payload::Library {
                        tab,
                        id: id.to_string(),
                    })
                })
            });
        }
        model.on_entry_data(|id| {
            opal_crash::guard(|| transfer(Payload::Entry { id: id.to_string() }))
        });
        model.on_passage_data(|reference| {
            opal_crash::guard(|| {
                transfer(Payload::Passage {
                    reference: reference.to_string(),
                })
            })
        });
        {
            let weak = self.this.clone();
            model.on_describe(move |data| {
                opal_crash::guard(|| {
                    // A field text box's pill (Settings' templates): its
                    // words, with no icon, and nowhere to go but a text.
                    if let Some(field) = data.user_data().and_then(|any| {
                        any.downcast_ref::<opal_fluent::fields::FieldDrag>()
                            .cloned()
                    }) {
                        return DragInfo {
                            title: field.label.into(),
                            kind: -1,
                            from: -1,
                            to: -1,
                            library_tab: -1,
                            ..DragInfo::default()
                        };
                    }
                    weak.upgrade()
                        .zip(payload(&data))
                        .map_or_else(DragInfo::default, |(operator, payload)| {
                            operator.describe_drag(&payload)
                        })
                })
            });
        }
        {
            let weak = self.this.clone();
            model.on_dropped_in_folder(move |data, tab, folder| {
                opal_crash::guard(|| match (weak.upgrade(), payload(&data)) {
                    (Some(operator), Some(Payload::Library { tab: from, id })) => {
                        operator.drop_in_folder(from, vec![id], tab, folder);
                    }
                    (Some(operator), Some(Payload::Several { tab: from, ids })) => {
                        operator.drop_in_folder(from, ids, tab, folder);
                    }
                    _ => {}
                });
            });
        }
        {
            let weak = self.this.clone();
            model.on_loop_hint(move |data, row| {
                opal_crash::guard(|| {
                    weak.upgrade()
                        .zip(payload(&data))
                        .and_then(|(operator, payload)| operator.loop_drop(&payload, row))
                        .map_or_else(SharedString::default, |drop| drop.hint.into())
                })
            });
        }
        {
            let weak = self.this.clone();
            model.on_dropped(move |data, target, at| {
                opal_crash::guard(|| {
                    if let (Some(operator), Some(payload)) = (weak.upgrade(), payload(&data)) {
                        operator.drop_payload(payload, target.as_str(), at);
                    }
                });
            });
        }
    }

    /// What is being dragged, and where it may go.
    #[allow(clippy::too_many_lines, reason = "one arm for each kind of drag")]
    fn describe_drag(&self, payload: &Payload) -> DragInfo {
        let none = DragInfo {
            kind: -1,
            from: -1,
            to: -1,
            library_tab: -1,
            ..DragInfo::default()
        };
        match payload {
            Payload::Library { tab, id } => {
                let Some(item) = self.dragged_item(*tab, id) else {
                    return none;
                };
                DragInfo {
                    title: item.title.into(),
                    kind: kind_colour(Some(&item.kind)),
                    background: item.background,
                    preview_background: item.background && self.background_target(true).is_some(),
                    live_background: item.background && self.background_target(false).is_some(),
                    theme: item.kind == "theme",
                    service: !matches!(item.kind.as_str(), "theme" | "style" | "service"),
                    preview: item.live,
                    live: item.live,
                    library_tab: *tab,
                    ..none
                }
            }
            Payload::Several { tab, ids } => {
                let items: Vec<DraggedItem> = ids
                    .iter()
                    .filter_map(|id| self.dragged_item(*tab, id))
                    .collect();
                DragInfo {
                    title: self
                        .text
                        .text_with(
                            "library-panel-items-dragged",
                            &[("count", &ids.len().to_string())],
                        )
                        .into(),
                    service: !items.is_empty()
                        && items.iter().all(|item| {
                            !matches!(item.kind.as_str(), "theme" | "style" | "service")
                        }),
                    library_tab: *tab,
                    ..none
                }
            }
            Payload::Passage { reference } => DragInfo {
                title: reference.into(),
                kind: 3,
                service: true,
                live: true,
                ..none
            },
            Payload::Entry { id } => {
                let Ok(view) = self.service.try_borrow() else {
                    return none;
                };
                let Some(entry) = view
                    .service
                    .as_ref()
                    .and_then(|s| s.entries.iter().find(|e| &e.id == id))
                else {
                    return none;
                };
                let heading = entry.kind == "heading";
                // Its rows: its own, and the one after its slides.
                let from = view
                    .rows
                    .iter()
                    .position(|(row, slide)| row == id && slide.is_none());
                let to = from.map(|from| {
                    view.rows
                        .iter()
                        .skip(from + 1)
                        .position(|(_, slide)| slide.is_none())
                        .map_or(view.rows.len(), |n| from + 1 + n)
                });
                let row =
                    |row: Option<usize>| row.and_then(|r| i32::try_from(r).ok()).unwrap_or(-1);
                // Several chosen go together.
                let group = view.chosen.len() > 1 && view.chosen.contains(id);
                if group {
                    return DragInfo {
                        title: self
                            .text
                            .text_with(
                                "service-panel-entries-dragged",
                                &[("count", &view.chosen.len().to_string())],
                            )
                            .into(),
                        kind: -1,
                        service: true,
                        entry: true,
                        ..none
                    };
                }
                DragInfo {
                    title: entry.title.as_str().into(),
                    kind: if heading {
                        -1
                    } else {
                        match entry.kind.as_str() {
                            "passage" => 3,
                            _ => kind_colour(entry.item_kind.as_deref()),
                        }
                    },
                    service: true,
                    preview: !heading,
                    live: !heading,
                    entry: true,
                    from: row(from),
                    to: row(to),
                    ..none
                }
            }
        }
    }

    /// Runs a drop on `target`: "service" before row `at`, "preview" or
    /// "live".
    fn drop_payload(&self, payload: Payload, target: &str, at: i32) {
        let at = usize::try_from(at).ok();
        match (target, payload) {
            // A theme dropped on Preview, Live or a service entry shows
            // them with it.
            ("preview" | "live" | "theme", Payload::Library { tab, id })
                if self
                    .dragged_item(tab, &id)
                    .is_some_and(|item| item.kind == "theme") =>
            {
                self.drop_theme(target, id, at);
            }
            ("loop", payload) => {
                if let Some(drop) = self.loop_drop(
                    &payload,
                    at.map_or(-1, |row| i32::try_from(row).unwrap_or(-1)),
                ) {
                    self.drop_in_loop(drop);
                }
            }
            ("service", payload) => self.drop_in_service(payload, at.unwrap_or(usize::MAX)),
            // A picture, video or live feed on an entry: that entry's
            // background.
            ("background", Payload::Library { id, .. }) => {
                let entry = at.and_then(|row| {
                    self.service
                        .borrow()
                        .rows
                        .get(row)
                        .map(|(id, _)| id.clone())
                });
                if let Some(entry) = entry {
                    self.dispatch(Command::SetEntryBackground(opal_api::SetEntryBackground {
                        entry,
                        item: id,
                    }));
                }
            }
            // On Preview or Live: the background of the entry they show,
            // or of what they show from the library, for now.
            ("preview-background" | "live-background", Payload::Library { id, .. }) => {
                let preview = target == "preview-background";
                let command = match self.background_target(preview) {
                    Some(BackgroundTarget::Entry(entry)) => {
                        Command::SetEntryBackground(opal_api::SetEntryBackground {
                            entry,
                            item: id,
                        })
                    }
                    Some(BackgroundTarget::Shown) if preview => {
                        Command::SetPreviewBackground(opal_api::SetPreviewBackground { item: id })
                    }
                    Some(BackgroundTarget::Shown) => {
                        Command::SetLiveBackground(opal_api::SetLiveBackground { item: id })
                    }
                    None => return,
                };
                self.dispatch(command);
            }
            ("preview", Payload::Library { tab, id }) => {
                if let Some(item) = self.dragged_item(tab, &id) {
                    self.dispatch(Command::PreviewItem(opal_api::PreviewItem {
                        path: item.path,
                        variation: None,
                        languages: None,
                    }));
                }
            }
            ("preview", Payload::Entry { id }) => self.preview_entry(id, None),
            ("live", Payload::Library { tab, id }) => {
                if let Some(item) = self.dragged_item(tab, &id) {
                    self.dispatch(Command::LoadItem(opal_api::LoadItem {
                        path: item.path,
                        variation: None,
                        languages: None,
                    }));
                }
            }
            ("live", Payload::Entry { id }) => {
                self.dispatch(Command::GoToEntry(opal_api::GoToEntry { entry: id }));
            }
            ("live", Payload::Passage { .. }) => self.bible_show(),
            _ => {}
        }
    }

    /// The service entries Preview and Live show, if they show one.
    fn shown_entries(&self) -> (Option<String>, Option<String>) {
        let preview = self.preview_view.borrow().entry.clone();
        let live = self
            .service
            .try_borrow()
            .ok()
            .and_then(|view| view.service.as_ref()?.live_entry.clone());
        (preview, live)
    }

    /// Where a picture, video or live feed dropped on Preview (or Live)
    /// goes behind the words: the service entry it shows, or what it shows
    /// straight from the library. None when what it shows can't take one
    /// (a picture, video, presentation, web page, feed or loop) or it shows
    /// nothing.
    fn background_target(&self, preview: bool) -> Option<BackgroundTarget> {
        let (preview_entry, live_entry) = self.shown_entries();
        let entry = if preview { preview_entry } else { live_entry };
        if let Some(entry) = entry {
            return self
                .entry_takes_background(&entry)
                .then_some(BackgroundTarget::Entry(entry));
        }
        let shown = if preview {
            self.core.preview_item()
        } else {
            self.core.live_item()
        };
        let takes = shown
            .borrow()
            .as_ref()
            .is_some_and(|shown| shown.takes_background());
        takes.then_some(BackgroundTarget::Shown)
    }

    /// Whether service entry `entry` can take a dropped background: a
    /// song, custom slides, a countdown or a Bible passage.
    fn entry_takes_background(&self, entry: &str) -> bool {
        let Ok(view) = self.service.try_borrow() else {
            return false;
        };
        view.service
            .as_ref()
            .and_then(|service| service.entries.iter().find(|e| e.id == entry))
            .is_some_and(super::service::takes_background)
    }

    /// Theme `theme` dropped on Preview, Live, or the service entry at
    /// row `at`.
    fn drop_theme(&self, target: &str, theme: String, at: Option<usize>) {
        match target {
            "preview" => self.dispatch(Command::SetPreviewTheme(opal_api::SetPreviewTheme {
                theme: Some(theme),
            })),
            "live" => self.dispatch(Command::SetLiveTheme(opal_api::SetLiveTheme {
                theme: Some(theme),
            })),
            _ => {
                let entry = at.and_then(|row| {
                    self.service
                        .borrow()
                        .rows
                        .get(row)
                        .map(|(id, _)| id.clone())
                });
                if let Some(entry) = entry {
                    self.dispatch(Command::SetServiceEntry(opal_api::SetServiceEntry {
                        entry,
                        theme: Some(theme),
                        ..opal_api::SetServiceEntry::default()
                    }));
                }
            }
        }
    }

    /// What dragging `payload` over the Service panel's row `row` would do
    /// to make a loop. None when the drop would not loop (the drag then
    /// goes between rows as before).
    fn loop_drop(&self, payload: &Payload, row: i32) -> Option<LoopDrop> {
        let dragged = self.loopable_payload(payload)?;
        let row = usize::try_from(row).ok()?;
        let view = self.service.borrow();
        let (id, slide) = view.rows.get(row)?;
        if slide.is_some() {
            return None;
        }
        let entries = &view.service.as_ref()?.entries;
        let place = entries.iter().position(|e| &e.id == id)?;
        let entry = &entries[place];
        let is_loop = super::service_loops::loop_kind(entry) > 0;
        if !is_loop && !super::service_loops::can_loop(entry) {
            return None;
        }
        if matches!(&dragged, Loopable::Entries(ids) if ids.contains(id)) {
            return None;
        }
        let hint = self.text.text_with(
            if is_loop {
                "drag-loop-add"
            } else {
                "drag-loop-make"
            },
            &[("title", &entry.title)],
        );
        Some(LoopDrop {
            dragged,
            id: id.clone(),
            place,
            is_loop,
            hint,
        })
    }

    /// The entries or library items a drag carries, when a loop can show
    /// every one of them.
    fn loopable_payload(&self, payload: &Payload) -> Option<Loopable> {
        match payload {
            Payload::Library { tab, id } => self
                .dragged_item(*tab, id)
                .filter(|item| item.loopable)
                .map(|item| Loopable::Items(vec![item.id])),
            Payload::Several { tab, ids } => {
                let items: Option<Vec<String>> = ids
                    .iter()
                    .map(|id| {
                        self.dragged_item(*tab, id)
                            .filter(|item| item.loopable)
                            .map(|item| item.id)
                    })
                    .collect();
                items.filter(|items| !items.is_empty()).map(Loopable::Items)
            }
            Payload::Entry { id } => {
                // One of several chosen: they all go.
                let ids = match self.chosen_entries() {
                    Some((first, mut rest))
                        if !rest.is_empty() && (&first == id || rest.contains(id)) =>
                    {
                        rest.insert(0, first);
                        rest
                    }
                    _ => vec![id.clone()],
                };
                let view = self.service.borrow();
                let entries = &view.service.as_ref()?.entries;
                ids.iter()
                    .all(|id| {
                        entries
                            .iter()
                            .any(|e| &e.id == id && super::service_loops::can_loop(e))
                    })
                    .then_some(Loopable::Entries(ids))
            }
            Payload::Passage { .. } => None,
        }
    }

    /// Runs a drop that makes a loop or adds to one: a loop only in this
    /// service (`service.new_loop`) or the loop the drop is on
    /// (`service.add_to_loop`); library items go in the service after the
    /// entry first (`service.add`).
    fn drop_in_loop(&self, drop: LoopDrop) {
        let operator = self.rc();
        let core = self.core.clone();
        spawn(async move {
            let LoopDrop {
                dragged,
                id,
                place,
                is_loop,
                ..
            } = drop;
            let entries = match dragged {
                Loopable::Entries(entries) => entries,
                Loopable::Items(items) => match added_entries(&core, items, place + 1).await {
                    Ok(entries) => entries,
                    Err(error) => {
                        operator.show_error(&error);
                        return;
                    }
                },
            };
            let result = if is_loop {
                core.dispatch(opal_api::AddToLoop {
                    loop_entry: id,
                    entries,
                })
                .await
            } else {
                let mut all = vec![id];
                all.extend(entries);
                core.dispatch(opal_api::NewLoop {
                    entries: all,
                    title: None,
                    at: None,
                })
                .await
            };
            if let Err(error) = result {
                operator.show_error(&error);
            }
        });
    }

    /// A drop in the service, before row `gap` (past the last row: the end).
    fn drop_in_service(&self, payload: Payload, gap: usize) {
        let (place, from) = {
            let view = self.service.borrow();
            let entries = view.service.as_ref().map_or(&[][..], |s| &s.entries[..]);
            let from = match &payload {
                Payload::Entry { id } => entries.iter().position(|e| &e.id == id),
                _ => None,
            };
            (entry_place(&view.rows, entries, gap), from)
        };
        match payload {
            Payload::Library { tab, id } => {
                if let Some(item) = self.dragged_item(tab, &id) {
                    self.add_to_service_at(item.id, Some(place));
                }
            }
            Payload::Several { ids, .. } => {
                let mut ids = ids;
                if !ids.is_empty() {
                    let first = ids.remove(0);
                    self.add_items_to_service(first, ids, Some(place));
                }
            }
            Payload::Passage { .. } => self.bible_add_to_service_at(Some(place)),
            Payload::Entry { id } => {
                // One of several chosen: they all go, together.
                let places = self.chosen_places();
                if places.len() > 1 && self.service.borrow().chosen.contains(&id) {
                    let to = place - places.iter().filter(|&&at| at < place).count();
                    let together = places
                        .last()
                        .is_some_and(|last| last - places[0] + 1 == places.len());
                    if together && to == places[0] {
                        return;
                    }
                    if let Some((entry, others)) = self.chosen_entries() {
                        self.dispatch(Command::MoveInService(opal_api::MoveInService {
                            entry,
                            to,
                            others,
                        }));
                    }
                    return;
                }
                let Some(from) = from else { return };
                let to = moved_to(from, place);
                if to != from {
                    self.dispatch(Command::MoveInService(opal_api::MoveInService {
                        entry: id,
                        to,
                        others: Vec::new(),
                    }));
                }
            }
        }
    }
}

/// Adds library items to the service at place `at` (`service.add`), and
/// gives the new entries' ids, in order.
async fn added_entries(
    core: &opal_core::CoreHandle,
    items: Vec<String>,
    at: usize,
) -> Result<Vec<String>, opal_api::ApiError> {
    let mut items = items.into_iter();
    let Some(first) = items.next() else {
        return Ok(Vec::new());
    };
    let count = items.len() + 1;
    core.dispatch(opal_api::AddToService {
        item: first,
        variation: None,
        at: Some(at),
        others: items.collect(),
    })
    .await?;
    let state = core.ask(opal_api::GetServiceState {}).await?;
    Ok(state.service.map_or_else(Vec::new, |service| {
        service
            .entries
            .into_iter()
            .skip(at)
            .take(count)
            .map(|entry| entry.id)
            .collect()
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str) -> opal_api::EntryInfo {
        serde_json::from_value(serde_json::json!({
            "id": id,
            "kind": "item",
            "title": id,
            "planned_start": 0.0,
        }))
        .unwrap()
    }

    #[test]
    fn drops_land_before_the_row_under_the_line() {
        let entries = [entry("a"), entry("b"), entry("c")];
        // "b" shows two slides under it.
        let rows: Vec<(String, Option<usize>)> = vec![
            ("a".into(), None),
            ("b".into(), None),
            ("b".into(), Some(0)),
            ("b".into(), Some(1)),
            ("c".into(), None),
        ];
        assert_eq!(entry_place(&rows, &entries, 0), 0);
        assert_eq!(entry_place(&rows, &entries, 1), 1);
        assert_eq!(entry_place(&rows, &entries, 4), 2);
        assert_eq!(entry_place(&rows, &entries, 5), 3);
        assert_eq!(entry_place(&rows, &entries, usize::MAX), 3);
        // Moving "a" down past "b" lands it at place 1; up stays put.
        assert_eq!(moved_to(0, 2), 1);
        assert_eq!(moved_to(2, 0), 0);
        assert_eq!(moved_to(1, 1), 1);
        assert_eq!(moved_to(1, 2), 1);
    }

    #[test]
    fn payloads_come_back_out() {
        let data = transfer(Payload::Entry { id: "e1".into() });
        assert_eq!(payload(&data), Some(Payload::Entry { id: "e1".into() }));
        assert_eq!(payload(&DataTransfer::default()), None);
    }
}
