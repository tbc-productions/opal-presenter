//! Settings › Shortcuts…: every command with its primary and alternate
//! keys. Changes are kept in the dialog until Save changes, which runs
//! `settings.set_shortcuts` for each command changed.

use std::collections::BTreeMap;

use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::Operator;
use crate::shortcuts::{KeyPress, display_notation};
use crate::{ShortcutRow, ShortcutsModel};

/// The dialog's own state.
#[derive(Default)]
pub(super) struct ShortcutsView {
    /// Changes made in the dialog, by command id: the new keys, or `None`
    /// to put back the defaults.
    changes: BTreeMap<String, Option<Vec<String>>>,
    /// The commands the table shows, in order.
    ids: Vec<&'static str>,
    /// What the search box holds.
    search: String,
}

/// The default keys of command (or list key) `id`.
fn defaults(id: &str) -> Vec<String> {
    let shortcuts = opal_api::registry().get(id).map_or_else(
        || opal_api::list_key(id).map_or(&[][..], |key| key.shortcuts),
        |d| d.meta().shortcuts,
    );
    shortcuts.iter().map(|s| s.as_str().to_owned()).collect()
}

/// Every command, then every list key, by id: what the table lists.
fn every_id() -> impl Iterator<Item = &'static str> {
    opal_api::registry()
        .commands()
        .map(|descriptor| descriptor.meta().id)
        .chain(opal_api::LIST_KEYS.iter().map(|key| key.id))
}

/// Whether `id` is a list key, whose keys work only in a list (so they
/// can be a command's keys too).
fn is_list_key(id: &str) -> bool {
    opal_api::list_key(id).is_some()
}

impl Operator {
    pub(super) fn set_shortcuts_texts(&self) {
        let model = self.window.global::<ShortcutsModel<'_>>();
        let t = |id: &str| -> SharedString { self.text.text(id).into() };
        model.set_heading(t("shortcuts-heading"));
        model.set_search_hint(t("shortcuts-search"));
        model.set_category_label(t("shortcuts-category"));
        model.set_action_label(t("shortcuts-action"));
        model.set_primary_label(t("shortcuts-primary"));
        model.set_alternate_label(t("shortcuts-alternate"));
        model.set_none_selected(t("shortcuts-none-selected"));
        model.set_press_text(t("shortcuts-press"));
        model.set_clear_text(t("shortcuts-clear"));
        model.set_clear_primary_label(t("shortcuts-clear-primary"));
        model.set_clear_alternate_label(t("shortcuts-clear-alternate"));
        model.set_restore_text(t("shortcuts-restore"));
        model.set_restore_all_text(t("shortcuts-restore-all"));
        model.set_cancel_text(t("settings-cancel"));
        model.set_save_text(t("shortcuts-save"));
    }

    pub(super) fn connect_shortcuts(&self) {
        let model = self.window.global::<ShortcutsModel<'_>>();
        let weak = self.this.clone();
        let with = move |f: &dyn Fn(&Operator)| {
            if let Some(operator) = weak.upgrade() {
                f(&operator);
            }
        };
        {
            let with = with.clone();
            model.on_search(move |text| {
                opal_crash::guard(|| {
                    let text = text.to_string();
                    with(&|o| {
                        o.shortcuts_view.borrow_mut().search.clone_from(&text);
                        o.window.global::<ShortcutsModel<'_>>().set_selected(-1);
                        o.show_shortcut_rows();
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_clear(move |which| opal_crash::guard(|| with(&|o| o.clear_keys(which))));
        }
        {
            let with = with.clone();
            model.on_restore(move || {
                opal_crash::guard(|| {
                    with(&|o| {
                        if let Some(id) = o.chosen_shortcut() {
                            o.shortcuts_view
                                .borrow_mut()
                                .changes
                                .insert(id.to_owned(), None);
                            o.show_shortcut_rows();
                        }
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_restore_all(move || {
                opal_crash::guard(|| {
                    with(&|o| {
                        o.ask_question(
                            super::app::Question::RestoreShortcuts,
                            &o.text.text("shortcuts-restore-all-heading"),
                            &o.text.text("shortcuts-restore-all-body"),
                            &o.text.text("shortcuts-restore-all-confirm"),
                            &o.text.text("library-panel-cancel"),
                        );
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_cancel(move || {
                opal_crash::guard(|| {
                    with(&|o| o.window.global::<ShortcutsModel<'_>>().set_open(false));
                });
            });
        }
        {
            let with = with.clone();
            model.on_save(move || opal_crash::guard(|| with(&Operator::save_shortcuts)));
        }
        let weak = self.this.clone();
        model.on_key_recorded(move |text, control, alt, shift, meta| {
            opal_crash::guard(|| {
                let press = KeyPress {
                    text: text.to_string(),
                    control,
                    alt,
                    shift,
                    meta,
                };
                // Modifier keys on their own wait for the rest.
                let Some(notation) = press.notation() else {
                    return false;
                };
                if let Some(operator) = weak.upgrade() {
                    operator.record_key(notation);
                }
                true
            })
        });
    }

    /// Settings › Shortcuts….
    pub(super) fn open_shortcuts(&self) {
        {
            let mut view = self.shortcuts_view.borrow_mut();
            view.changes.clear();
            view.search.clear();
        }
        let model = self.window.global::<ShortcutsModel<'_>>();
        model.set_selected(-1);
        model.set_capturing(0);
        model.set_note(SharedString::new());
        self.show_shortcut_rows();
        model.set_open(true);
    }

    /// For screenshots: Settings › Shortcuts… with the first row given the
    /// second row's key, so the note about the key moving shows.
    pub(super) fn dev_shortcut_conflict(&self) {
        self.open_shortcuts();
        let other = self.shortcuts_view.borrow().ids.get(1).copied();
        let Some(key) = other.and_then(|id| self.keys_now(id).into_iter().next()) else {
            return;
        };
        let model = self.window.global::<ShortcutsModel<'_>>();
        model.set_selected(0);
        model.set_capturing(1);
        self.record_key(key);
    }

    /// The command on the chosen row.
    fn chosen_shortcut(&self) -> Option<&'static str> {
        let row = self.window.global::<ShortcutsModel<'_>>().get_selected();
        usize::try_from(row)
            .ok()
            .and_then(|row| self.shortcuts_view.borrow().ids.get(row).copied())
    }

    /// Command `id`'s keys as the dialog has them: changed here, else this
    /// computer's, else the defaults.
    fn keys_now(&self, id: &str) -> Vec<String> {
        match self.shortcuts_view.borrow().changes.get(id) {
            Some(Some(keys)) => keys.clone(),
            Some(None) => defaults(id),
            None => self.keymap.borrow().keys_for(id).to_vec(),
        }
    }

    /// Gives the chosen command the key just pressed, as its primary or
    /// alternate shortcut, taking it from any command that had it.
    fn record_key(&self, notation: String) {
        let model = self.window.global::<ShortcutsModel<'_>>();
        let which = model.get_capturing();
        model.set_capturing(0);
        let Some(id) = self.chosen_shortcut() else {
            return;
        };
        let mut note = String::new();
        for other in every_id() {
            // A list key takes a key only from another list key, and a
            // command only from another command.
            if other == id || is_list_key(other) != is_list_key(id) {
                continue;
            }
            let mut keys = self.keys_now(other);
            if keys.contains(&notation) {
                keys.retain(|key| *key != notation);
                self.shortcuts_view
                    .borrow_mut()
                    .changes
                    .insert(other.to_owned(), Some(keys));
                note = self.text.text_with(
                    "shortcuts-moved",
                    &[
                        ("keys", &display_notation(&self.text, &notation)),
                        ("action", &self.shortcut_title(other)),
                    ],
                );
            }
        }
        let mut keys = self.keys_now(id);
        keys.retain(|key| *key != notation);
        if which == 2 {
            keys.truncate(1);
            keys.push(notation);
        } else {
            keys = std::iter::once(notation)
                .chain(keys.into_iter().skip(1))
                .collect();
        }
        self.shortcuts_view
            .borrow_mut()
            .changes
            .insert(id.to_owned(), Some(keys));
        model.set_note(note.into());
        self.show_shortcut_rows();
    }

    /// Takes away the chosen command's primary key (1), or every key after
    /// it (2).
    fn clear_keys(&self, which: i32) {
        let Some(id) = self.chosen_shortcut() else {
            return;
        };
        let mut keys = self.keys_now(id);
        if which == 2 {
            keys.truncate(1);
        } else if !keys.is_empty() {
            keys.remove(0);
        }
        self.shortcuts_view
            .borrow_mut()
            .changes
            .insert(id.to_owned(), Some(keys));
        self.show_shortcut_rows();
    }

    /// Runs `settings.set_shortcuts` for each command changed, then closes.
    fn save_shortcuts(&self) {
        let changes = std::mem::take(&mut self.shortcuts_view.borrow_mut().changes);
        self.window.global::<ShortcutsModel<'_>>().set_open(false);
        for (command, keys) in changes {
            // Keys the same as the defaults are kept as the defaults.
            let keys = keys.filter(|keys| *keys != defaults(&command));
            self.dispatch(opal_api::SetShortcuts { command, keys }.into());
        }
    }

    /// The title Settings › Shortcuts shows for command or list key `id`.
    fn shortcut_title(&self, id: &str) -> String {
        match opal_api::registry().get(id) {
            Some(descriptor) => crate::text::title(&self.text, descriptor.meta()),
            None => opal_api::list_key(id)
                .map_or_else(|| id.to_owned(), |key| self.text.text(key.fluent)),
        }
    }

    /// Fills the table with the commands matching the search.
    /// Puts every shortcut back to Opal's own, once the operator agrees.
    /// Like the rest of the dialog, nothing is kept until Save changes.
    pub(super) fn restore_all_shortcuts(&self) {
        {
            let mut view = self.shortcuts_view.borrow_mut();
            for id in every_id() {
                view.changes.insert(id.to_owned(), None);
            }
        }
        self.show_shortcut_rows();
    }

    pub(super) fn show_shortcut_rows(&self) {
        let search = self.shortcuts_view.borrow().search.to_lowercase();
        let mut ids = Vec::new();
        let mut rows = Vec::new();
        for id in every_id() {
            let title = self.shortcut_title(id);
            let area = if is_list_key(id) {
                "list"
            } else {
                id.split_once('.').map_or(id, |(area, _)| area)
            };
            let category = self.text.text(&format!("shortcuts-area-{area}"));
            let keys = self.keys_now(id);
            let shown: Vec<String> = keys
                .iter()
                .map(|key| display_notation(&self.text, key))
                .collect();
            let matches = search.is_empty()
                || title.to_lowercase().contains(&search)
                || category.to_lowercase().contains(&search)
                || shown.iter().any(|key| key.to_lowercase().contains(&search));
            if !matches {
                continue;
            }
            ids.push(id);
            rows.push(ShortcutRow {
                category: category.into(),
                title: title.into(),
                primary: shown.first().cloned().unwrap_or_default().into(),
                // Every key after the first.
                alternate: shown.get(1..).unwrap_or_default().join(", ").into(),
                changed: keys != defaults(id),
            });
        }
        self.shortcuts_view.borrow_mut().ids = ids;
        self.window
            .global::<ShortcutsModel<'_>>()
            .set_rows(ModelRc::new(VecModel::from(rows)));
    }
}
