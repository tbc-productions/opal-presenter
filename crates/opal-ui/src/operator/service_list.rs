//! The Service panel's list with the keyboard and the pointer: choosing
//! several entries, the list keys (`opal_api::LIST_KEYS`), renaming in
//! place, and finding an entry by typing the start of its title.
//!
//! Moving through the list is the list's own business; whatever changes
//! the service runs a command (`service.move`, `service.remove`,
//! `service.set_entry`, `service.expand` …).

use std::time::{Duration, Instant};

use opal_api::{Command, SetServiceEntry};
use slint::ComponentHandle;

use super::Operator;
use crate::ServiceModel;
use crate::shortcuts::KeyPress;

/// How long a pause in typing starts a new title to find.
const TYPING_PAUSE: Duration = Duration::from_millis(1000);

/// The entry to land on when typing `typed`: the first, from row `from`
/// on and round to the start, whose title starts with it (ignoring case).
/// `rows` is each row's entry title, or `None` for a slide row.
pub(super) fn find_typed(rows: &[Option<&str>], from: usize, typed: &str) -> Option<usize> {
    let typed = typed.to_lowercase();
    let count = rows.len();
    (0..count).map(|step| (from + step) % count).find(|&row| {
        rows[row].is_some_and(|title| title.trim_start().to_lowercase().starts_with(&typed))
    })
}

/// The row to land on for `typed` (whose last letter is `key`), with the
/// keys on row `cursor`: a first letter looks past that row, and more
/// letters keep to it while it still matches; when they no longer match
/// anything, the last letter starts again.
fn typed_row(
    rows: &[Option<&str>],
    cursor: Option<usize>,
    typed: &str,
    key: char,
) -> Option<usize> {
    let count = rows.len();
    if count == 0 {
        return None;
    }
    let next = cursor.map_or(0, |row| row + 1) % count;
    let from = if typed.chars().count() == 1 {
        next
    } else {
        cursor.unwrap_or(0) % count
    };
    find_typed(rows, from, typed).or_else(|| {
        (typed.chars().count() > 1)
            .then(|| find_typed(rows, next, &key.to_string()))
            .flatten()
    })
}

impl Operator {
    /// The list's rows: how many, and the row the keys are on.
    fn service_cursor(&self) -> (usize, Option<usize>) {
        let model = self.window.global::<ServiceModel<'_>>();
        let count = self.service.borrow().rows.len();
        (
            count,
            usize::try_from(model.get_selected())
                .ok()
                .filter(|&row| row < count),
        )
    }

    /// Puts the keys on row `row` (an entry, or a slide), choosing its entry
    /// alone, without showing it anywhere.
    fn service_point(&self, row: usize) {
        self.flush_notes();
        let Some((entry, slide)) = self.service.borrow().rows.get(row).cloned() else {
            return;
        };
        {
            let mut view = self.service.borrow_mut();
            view.selected = Some(entry.clone());
            view.slide = slide;
            view.chosen = vec![entry.clone()];
            view.anchor = Some(entry);
        }
        self.show_service();
        let operator = self.rc();
        super::spawn(async move { operator.refresh_entry_theme().await });
    }

    /// Chooses the entry at row `index` with Shift (`extend`: every entry
    /// from the last one chosen alone) or Command/Ctrl (`toggle`: adds it,
    /// or takes it out).
    pub(super) fn service_choose(&self, index: i32, extend: bool, toggle: bool) {
        self.flush_notes();
        let Some((entry, _)) = self.service_row(index) else {
            return;
        };
        {
            let mut view = self.service.borrow_mut();
            let ids: Vec<String> = view.service.as_ref().map_or_else(Vec::new, |s| {
                s.entries.iter().map(|e| e.id.clone()).collect()
            });
            let place = |id: &str| ids.iter().position(|e| e == id);
            if extend {
                let from = view
                    .anchor
                    .as_deref()
                    .and_then(place)
                    .or_else(|| place(&entry))
                    .unwrap_or(0);
                let to = place(&entry).unwrap_or(from);
                let (low, high) = (from.min(to), from.max(to));
                view.chosen = ids[low..=high].to_vec();
                view.selected = Some(entry);
            } else if toggle {
                if let Some(at) = view.chosen.iter().position(|id| *id == entry) {
                    view.chosen.remove(at);
                    if view.selected.as_ref() == Some(&entry) {
                        view.selected = view.chosen.last().cloned();
                    }
                } else {
                    view.chosen.push(entry.clone());
                    view.selected = Some(entry.clone());
                }
                view.anchor = Some(entry);
            }
            view.slide = None;
        }
        self.show_service();
        let operator = self.rc();
        super::spawn(async move { operator.refresh_entry_theme().await });
    }

    /// Adds the entry above (or below) the keys' entry to those chosen, as
    /// Shift with the arrow keys does.
    fn service_extend(&self, forward: bool) {
        let rows = self.service.borrow().rows.clone();
        let (_, cursor) = self.service_cursor();
        let Some(cursor) = cursor else {
            if !rows.is_empty() {
                self.service_point(0);
            }
            return;
        };
        // The next entry row, past any slides.
        let next = if forward {
            (cursor + 1..rows.len()).find(|&row| rows[row].1.is_none())
        } else {
            (0..cursor).rev().find(|&row| rows[row].1.is_none())
        };
        if let Some(next) = next.and_then(|row| i32::try_from(row).ok()) {
            self.service_choose(next, true, false);
        }
    }

    /// A key pressed while the Service panel's list has the keyboard.
    /// Returns whether the list took it; what it doesn't take goes on to
    /// the window's shortcuts.
    #[allow(clippy::too_many_lines, reason = "one arm for each list key")]
    pub(super) fn service_list_key(&self, press: &KeyPress) -> bool {
        let Some(notation) = press.notation() else {
            return false;
        };
        let model = self.window.global::<ServiceModel<'_>>();
        if model.get_renaming() >= 0 {
            return false;
        }
        // Select all is the system's key, ahead of any list key.
        if press.is_select_all() {
            self.service_select_all();
            return true;
        }
        let (count, cursor) = self.service_cursor();
        let found = self.keymap.borrow().lookup_list(&notation);
        let Some(key) = found else {
            return self.service_typed(&notation);
        };
        if count == 0 && key.id != "list.leave" {
            return false;
        }
        let at = |row: usize| i32::try_from(row).unwrap_or(-1);
        let entry_row = |row: usize| {
            let rows = &self.service.borrow().rows;
            let entry = rows.get(row).map(|(entry, _)| entry.clone());
            rows.iter()
                .position(|(e, slide)| Some(e) == entry.as_ref() && slide.is_none())
        };
        match key.id {
            "list.previous" => self.service_point(cursor.map_or(0, |row| row.saturating_sub(1))),
            "list.next" => self.service_point(cursor.map_or(0, |row| (row + 1).min(count - 1))),
            "list.extend_previous" => self.service_extend(false),
            "list.extend_next" => self.service_extend(true),
            "list.first" => self.service_point(0),
            "list.last" => self.service_point(count - 1),
            "list.expand" => {
                let Some(row) = cursor else { return true };
                let (entry, slide, shown) = {
                    let view = self.service.borrow();
                    let (entry, slide) = view.rows[row].clone();
                    let shown = view.expanded.contains_key(&entry);
                    (entry, slide, shown)
                };
                let heading = self.service.borrow().service.as_ref().is_some_and(|s| {
                    s.entries
                        .iter()
                        .any(|e| e.id == entry && e.kind == "heading")
                });
                if slide.is_some() || heading {
                    return true;
                }
                if shown {
                    // Into its slides, as in a tree.
                    if row + 1 < count {
                        self.service_point(row + 1);
                    }
                } else {
                    self.service_expand(entry, true);
                }
            }
            "list.collapse" => {
                let Some(row) = cursor else { return true };
                let (entry, slide, shown) = {
                    let view = self.service.borrow();
                    let (entry, slide) = view.rows[row].clone();
                    let shown = view.expanded.contains_key(&entry);
                    (entry, slide, shown)
                };
                if slide.is_some() {
                    if let Some(parent) = entry_row(row) {
                        self.service_point(parent);
                    }
                    self.service_expand(entry, false);
                } else if shown {
                    self.service_expand(entry, false);
                }
            }
            "list.preview" => {
                if let Some((entry, slide)) = cursor.and_then(|row| self.service_row(at(row))) {
                    self.preview_entry(entry, slide);
                }
            }
            "list.show" => {
                if let Some(row) = cursor {
                    self.service_activate(at(row));
                }
            }
            "list.rename" => {
                if let Some(row) = cursor.and_then(entry_row) {
                    self.service_rename(at(row));
                }
            }
            "list.properties" => {
                if let Some(row) = cursor {
                    self.open_properties(at(row));
                }
            }
            "list.remove" => self.service_remove(),
            "list.move_up" => model.invoke_move(-1),
            "list.move_down" => model.invoke_move(1),
            "list.move_to_top" => model.invoke_move_to(false),
            "list.move_to_bottom" => model.invoke_move_to(true),
            "list.leave" => {
                model.set_leave_requests(model.get_leave_requests().wrapping_add(1));
            }
            _ => return false,
        }
        true
    }

    /// A key typed to find a title in a list: what has been typed so far
    /// (letters typed close together go together), or `None` when the key
    /// isn't for finding: not a letter or digit, a shortcut, or a key that
    /// jumps to a section of the live song. Live comes first.
    fn typed_key(&self, notation: &str) -> Option<(String, char)> {
        let mut chars = notation.chars();
        let (Some(key), None) = (chars.next(), chars.next()) else {
            return None;
        };
        if !key.is_ascii_alphanumeric() || self.keymap.borrow().lookup(notation).is_some() {
            return None;
        }
        let sections = self
            .view
            .borrow()
            .live
            .as_ref()
            .and_then(|live| live.item.as_ref())
            .is_some_and(|item| !item.sections.is_empty());
        if sections && (super::jump::LETTERS.contains(key) || key.is_ascii_digit()) {
            return None;
        }
        let mut view = self.service.borrow_mut();
        let now = Instant::now();
        let going = view
            .typed
            .1
            .is_some_and(|at| now.duration_since(at) < TYPING_PAUSE);
        if !going {
            view.typed.0.clear();
        }
        view.typed.0.push(key);
        view.typed.1 = Some(now);
        Some((view.typed.0.clone(), key))
    }

    /// Typing the start of a title moves the keys to the next entry with
    /// it.
    fn service_typed(&self, notation: &str) -> bool {
        let Some((typed, key)) = self.typed_key(notation) else {
            return false;
        };
        let (count, cursor) = self.service_cursor();
        if count == 0 {
            return false;
        }
        let found = {
            let view = self.service.borrow();
            let titles: Vec<Option<&str>> = view
                .rows
                .iter()
                .map(|(id, slide)| {
                    if slide.is_some() {
                        return None;
                    }
                    view.service
                        .as_ref()
                        .and_then(|s| s.entries.iter().find(|e| &e.id == id))
                        .map(|e| e.title.as_str())
                })
                .collect();
            typed_row(&titles, cursor, &typed, key)
        };
        if let Some(row) = found {
            self.service_point(row);
        }
        true
    }

    /// Chooses every entry of the service.
    pub(super) fn service_select_all(&self) {
        {
            let mut view = self.service.borrow_mut();
            view.chosen = view.service.as_ref().map_or_else(Vec::new, |s| {
                s.entries.iter().map(|e| e.id.clone()).collect()
            });
        }
        self.show_service();
    }

    /// A key pressed in library tab `tab`'s table: Select all (the
    /// system's key) chooses every row the table shows. Returns whether the
    /// table took it.
    pub(super) fn library_list_key(&self, tab: i32, press: &KeyPress) -> bool {
        if !press.is_select_all() {
            return false;
        }
        self.library_select_all(tab);
        true
    }

    /// Typing the start of a title in library tab `tab`'s table: the row
    /// to choose, or -1 when the key isn't for finding a title.
    pub(super) fn library_typed(&self, tab: i32, press: &KeyPress) -> i32 {
        let Some(notation) = press.notation() else {
            return -1;
        };
        let Some((typed, key)) = self.typed_key(&notation) else {
            return -1;
        };
        let (titles, selected) = self.library.borrow().titles(tab);
        let titles: Vec<Option<&str>> = titles.iter().map(|t| Some(t.as_str())).collect();
        typed_row(&titles, selected, &typed, key)
            .or(selected)
            .and_then(|row| i32::try_from(row).ok())
            .unwrap_or(-1)
    }

    /// Moments in the Service panel for checking by screenshot (with
    /// `--dialog`), a second after the window opens: `service-keys:Down,
    /// Shift+Down` gives the list the keyboard and presses those keys;
    /// `choose:0,2` chooses rows 0 and 2; `rename:N` starts renaming row
    /// N; `service-menu:N` opens row N's menu. Returns whether `name` was
    /// one.
    pub(super) fn dev_service_moment(&self, name: &str) -> bool {
        let Some((moment, value)) = name.split_once(':') else {
            return false;
        };
        if !matches!(
            moment,
            "service-keys"
                | "choose"
                | "rename"
                | "service-menu"
                | "service-remove"
                | "service-add"
                | "service-details"
        ) {
            return false;
        }
        let (moment, value) = (moment.to_owned(), value.to_owned());
        let weak = self.this.clone();
        slint::Timer::single_shot(Duration::from_millis(1000), move || {
            opal_crash::guard(|| {
                let Some(operator) = weak.upgrade() else {
                    return;
                };
                let model = operator.window.global::<ServiceModel<'_>>();
                let rows = value
                    .split(',')
                    .filter_map(|row| row.trim().parse::<i32>().ok());
                match moment.as_str() {
                    "service-keys" => {
                        model.set_keys_requests(model.get_keys_requests().wrapping_add(1));
                        for notation in value.split(',') {
                            let shift = notation.starts_with("Shift+");
                            let key = notation.trim_start_matches("Shift+");
                            let text = match key {
                                "Up" => slint::platform::Key::UpArrow.into(),
                                "Down" => slint::platform::Key::DownArrow.into(),
                                "Left" => slint::platform::Key::LeftArrow.into(),
                                "Right" => slint::platform::Key::RightArrow.into(),
                                other => slint::SharedString::from(other.to_lowercase()),
                            };
                            operator.service_list_key(&KeyPress {
                                text: text.to_string(),
                                shift,
                                ..KeyPress::default()
                            });
                        }
                    }
                    "choose" => {
                        for (at, row) in rows.enumerate() {
                            if at == 0 {
                                operator.service_select(row);
                            } else {
                                operator.service_choose(row, false, true);
                            }
                        }
                    }
                    "rename" => {
                        for row in rows {
                            operator.service_rename(row);
                        }
                    }
                    // Removes the chosen rows, as the Delete key does (a loop
                    // asks first).
                    "service-remove" => {
                        for (at, row) in rows.enumerate() {
                            if at == 0 {
                                operator.service_select(row);
                            } else {
                                operator.service_choose(row, false, true);
                            }
                        }
                        operator.service_remove();
                    }
                    "service-add" => {
                        model.set_add_requests(model.get_add_requests().wrapping_add(1));
                    }
                    "service-details" => operator.open_service_details(),
                    _ => {
                        for row in rows {
                            operator.service_select(row);
                            model.set_menu_row(row);
                            model.set_menu_requests(model.get_menu_requests().wrapping_add(1));
                        }
                    }
                }
            });
        });
        true
    }

    /// Starts renaming the entry at row `index` in place.
    pub(super) fn service_rename(&self, index: i32) {
        let Some((entry, _)) = self.service_row(index) else {
            return;
        };
        let row = self
            .service
            .borrow()
            .rows
            .iter()
            .position(|(e, slide)| *e == entry && slide.is_none());
        let Some(row) = row else { return };
        self.service_point(row);
        self.window
            .global::<ServiceModel<'_>>()
            .set_renaming(i32::try_from(row).unwrap_or(-1));
    }

    /// Finishes renaming the entry at row `index` with `text`: its own
    /// title for this service, or its item's again when empty.
    pub(super) fn service_renamed(&self, index: i32, text: &str) {
        let model = self.window.global::<ServiceModel<'_>>();
        if model.get_renaming() != index {
            return;
        }
        model.set_renaming(-1);
        model.set_keys_requests(model.get_keys_requests().wrapping_add(1));
        let Some((entry, _)) = self.service_row(index) else {
            return;
        };
        self.set_entry_title(entry, text);
    }

    /// Gives entry `entry` the title `text` for this service, or its
    /// item's again when `text` is empty.
    pub(super) fn set_entry_title(&self, entry: String, text: &str) {
        // Cleared: the item's title as the library has it now (or, for
        // a heading, nothing changes).
        let title = {
            let view = self.service.borrow();
            let Some(found) = view
                .service
                .as_ref()
                .and_then(|s| s.entries.iter().find(|e| e.id == entry))
            else {
                return;
            };
            let typed = text.trim();
            let title = if typed.is_empty() {
                found.original_title.clone().unwrap_or_default()
            } else {
                typed.to_owned()
            };
            if title.is_empty() || title == found.title {
                return;
            }
            title
        };
        self.dispatch(Command::SetServiceEntry(SetServiceEntry {
            entry,
            title: Some(title),
            ..super::service::entry_change()
        }));
    }

    /// Opens the Service item properties dialog for the entry at row
    /// `index` (or the entry a slide row belongs to), choosing it.
    pub(super) fn open_properties(&self, index: i32) {
        let Some((entry, _)) = self.service_row(index) else {
            return;
        };
        let row = self
            .service
            .borrow()
            .rows
            .iter()
            .position(|(e, slide)| *e == entry && slide.is_none());
        let Some(row) = row else { return };
        self.properties_steps.set(0);
        // Its arrangements are read afresh.
        self.service.borrow_mut().arrangements = None;
        self.window
            .global::<ServiceModel<'_>>()
            .set_properties_open(true);
        self.service_point(row);
    }

    /// Whether a window that Cancel can take back is open (the service
    /// entry's properties, Clean up library): its changes are counted.
    pub(super) fn properties_open(&self) -> bool {
        self.window
            .global::<ServiceModel<'_>>()
            .get_properties_open()
            || self.window.global::<crate::TidyModel<'_>>().get_open()
    }

    /// Notes a change made while such a window is open.
    pub(super) fn note_step(&self) {
        self.properties_steps
            .set(self.properties_steps.get().saturating_add(1));
    }

    /// Undoes the changes counted since such a window opened.
    pub(super) fn undo_steps(&self) {
        let steps = self.properties_steps.replace(0);
        if steps == 0 {
            return;
        }
        let operator = self.rc();
        super::spawn(async move {
            for _ in 0..steps {
                if let Err(error) = operator.core.dispatch(opal_api::Undo {}).await {
                    operator.show_error(&error);
                    return;
                }
            }
        });
    }

    /// The properties flyout's Cancel: closes it, forgets notes not yet
    /// sent, and undoes the changes made while it was open.
    pub(super) fn cancel_properties(&self) {
        self.service.borrow_mut().pending_notes = None;
        let model = self.window.global::<ServiceModel<'_>>();
        model.set_properties_open(false);
        model.set_keys_requests(model.get_keys_requests().wrapping_add(1));
        self.undo_steps();
    }

    /// Closes the properties dialog: notes still waiting go now, and the
    /// list has the keyboard again.
    pub(super) fn close_properties(&self) {
        self.flush_notes();
        let model = self.window.global::<ServiceModel<'_>>();
        model.set_properties_open(false);
        model.set_keys_requests(model.get_keys_requests().wrapping_add(1));
    }

    /// Opens the song, custom slides or loop at row `index` in the editor:
    /// the library's, or (`here`) the entry's own copy for this service
    /// only. A loop only in this service opens as it is, and one of a
    /// loop's items opens in its own editor.
    pub(super) fn service_edit(&self, index: i32, here: bool) {
        let Some((entry, slide)) = self.service_row(index) else {
            return;
        };
        let request = self.service.borrow().service.as_ref().and_then(|s| {
            s.entries
                .iter()
                .find(|e| e.id == entry)
                .and_then(|e| edit_request(e, slide, here))
        });
        if let Some(request) = request {
            self.dispatch(Command::OpenEditor(request));
        }
    }

    /// The entry at row `index` shows its library item's words again.
    pub(super) fn service_library_words(&self, index: i32) {
        if let Some((entry, _)) = self.service_row(index) {
            self.dispatch(Command::UseLibraryCopy(opal_api::UseLibraryCopy { entry }));
        }
    }
}

/// What opens in the editor for `entry`'s row showing `slide`: one of a
/// loop's items opens itself, never the loop; a loop only in this service
/// opens by its entry; anything else opens its library item, or (`here`)
/// the entry's own copy.
fn edit_request(
    entry: &opal_api::EntryInfo,
    slide: Option<usize>,
    here: bool,
) -> Option<opal_api::OpenEditor> {
    if let Some(index) = super::service_loops::loop_item_index(slide) {
        let item = entry.looping.as_ref()?.items.get(index)?;
        return (!item.missing).then(|| opal_api::OpenEditor {
            id: item.item.clone(),
            entry: None,
        });
    }
    if entry.kind == "loop" {
        return Some(opal_api::OpenEditor {
            id: String::new(),
            entry: Some(entry.id.clone()),
        });
    }
    Some(opal_api::OpenEditor {
        id: entry.item.clone()?,
        entry: here.then(|| entry.id.clone()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_loops_item_opens_in_its_own_editor() {
        let entry: opal_api::EntryInfo = serde_json::from_value(serde_json::json!({
            "id": "e1",
            "kind": "item",
            "title": "Before the service",
            "item": "loop-id",
            "variation": null,
            "notes": null,
            "length": null,
            "planned_start": 0.0,
            "looping": {
                "default_seconds": 8.0,
                "items": [
                    {"id": "i1", "item": "welcome-id", "title": "Welcome"},
                    {"id": "i2", "item": "gone-id", "title": "Gone", "missing": true}
                ]
            }
        }))
        .unwrap();
        let open = |slide, here| edit_request(&entry, slide, here).map(|o| (o.id, o.entry));
        // The loop's own row opens the loop.
        assert_eq!(open(None, false), Some(("loop-id".into(), None)));
        // One of its items opens that item, never the loop.
        let item = super::super::service_loops::LOOP_ITEM;
        assert_eq!(open(Some(item), false), Some(("welcome-id".into(), None)));
        assert_eq!(open(Some(item), true), Some(("welcome-id".into(), None)));
        // An item the library no longer has opens nothing.
        assert_eq!(open(Some(item + 1), false), None);
    }

    #[test]
    fn typing_finds_the_next_title_that_starts_so() {
        let rows = [
            Some("Amazing Grace"),
            None,
            Some("Be Thou My Vision"),
            Some("amazing love"),
            Some("Blessed Be"),
        ];
        assert_eq!(find_typed(&rows, 0, "a"), Some(0));
        assert_eq!(find_typed(&rows, 1, "a"), Some(3));
        // Round to the start.
        assert_eq!(find_typed(&rows, 4, "a"), Some(0));
        assert_eq!(find_typed(&rows, 0, "bl"), Some(4));
        assert_eq!(find_typed(&rows, 0, "z"), None);
    }
}
