//! Tidying the library (library menu › Tidy the library…): songs that are
//! probably duplicates (`library.find_duplicates`, then `library.open_editor`
//! or `library.delete_item`), and the authors and topics songs
//! use (`library.list_shared_values`), renamed or merged with
//! `library.rename_shared_value`. Every change can be undone.

use opal_api::{
    DeleteItem, DuplicateSongs, FindDuplicates, ListSharedValues, OpenEditor, RenameSharedValue,
    SharedField, SharedValue, Undo,
};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::{Operator, spawn, strings};
use crate::{TableRow, TidyGroup, TidyModel, TidySong};

/// What the dialog last loaded.
#[derive(Default)]
pub(super) struct TidyView {
    groups: Vec<DuplicateSongs>,
    values: Vec<SharedValue>,
}

/// The views, in order: duplicates, then each shared field.
const FIELDS: [SharedField; 2] = [SharedField::Authors, SharedField::Topics];

impl Operator {
    pub(super) fn set_tidy_texts(&self) {
        let t = |id: &str| SharedString::from(self.text.text(id));
        let model = self.window.global::<TidyModel<'_>>();
        model.set_dialog_label(t("tidy-dialog"));
        model.set_heading(t("tidy-heading"));
        model.set_ok_text(t("service-properties-ok"));
        model.set_cancel_text(t("library-panel-cancel"));
        model.set_value_columns(ModelRc::new(VecModel::from(vec![
            super::ccli::column(t("tidy-column-name"), 0.0, false, 0),
            super::ccli::column(t("tidy-column-similar"), 220.0, false, 2),
            super::ccli::column(t("tidy-column-songs"), 80.0, true, 1),
        ])));
        model.set_value_widths(ModelRc::new(VecModel::from(vec![0.0_f32; 3])));
        model.set_views(strings(
            [
                "tidy-view-duplicates",
                "tidy-view-authors",
                "tidy-view-topics",
            ]
            .map(|id| self.text.text(id))
            .to_vec(),
        ));
        model.set_song_heading(t("tidy-column-song"));
        model.set_open_text(t("tidy-open"));
        model.set_delete_text(t("tidy-delete"));
        model.set_rename_text(t("tidy-rename"));
        model.set_merge_text(t("tidy-merge"));
    }

    pub(super) fn connect_tidy(&self) {
        let weak = self.this.clone();
        let with = move |f: &dyn Fn(&Operator)| {
            if let Some(operator) = weak.upgrade() {
                f(&operator);
            }
        };
        let model = self.window.global::<TidyModel<'_>>();
        {
            let with = with.clone();
            model.on_close(move || {
                opal_crash::guard(|| {
                    with(&|o| o.window.global::<TidyModel<'_>>().set_open(false));
                });
            });
        }
        {
            let with = with.clone();
            model.on_cancelled(move || opal_crash::guard(|| with(&Operator::cancel_tidy)));
        }
        {
            let with = with.clone();
            model.on_show_view(move |view| opal_crash::guard(|| with(&|o| o.show_tidy_view(view))));
        }
        {
            let with = with.clone();
            model.on_open_song(move |group, song| {
                opal_crash::guard(|| with(&|o| o.tidy_song(group, song, false)));
            });
        }
        {
            let with = with.clone();
            model.on_delete_song(move |group, song| {
                opal_crash::guard(|| with(&|o| o.tidy_song(group, song, true)));
            });
        }
        {
            let with = with.clone();
            model.on_select_value(move |row| {
                opal_crash::guard(|| with(&|o| o.select_tidy_value(row)));
            });
        }
        {
            let with = with.clone();
            model.on_rename(move |row, to| {
                opal_crash::guard(|| with(&|o| o.rename_tidy_value(row, to.trim())));
            });
        }
        {
            let weak = self.this.clone();
            model.on_is_existing(move |to| {
                opal_crash::guard(|| {
                    weak.upgrade().is_some_and(|operator| {
                        let to = to.trim();
                        let selected = operator.window.global::<TidyModel<'_>>().get_selected();
                        operator
                            .tidy
                            .borrow()
                            .values
                            .iter()
                            .enumerate()
                            .any(|(i, v)| v.value == to && i32::try_from(i).ok() != Some(selected))
                    })
                })
            });
        }
    }

    /// Opens the dialog on the duplicates.
    pub(super) fn open_tidy(&self) {
        self.open_tidy_on(0);
    }

    /// Opens the dialog on a view: 0 is the duplicates, then authors,
    /// topics and songbooks.
    pub(super) fn open_tidy_on(&self, view: i32) {
        let model = self.window.global::<TidyModel<'_>>();
        self.properties_steps.set(0);
        model.set_open(true);
        self.show_tidy_view(view);
    }

    /// Cancel: closes the dialog and undoes what was changed in it.
    fn cancel_tidy(&self) {
        self.window.global::<TidyModel<'_>>().set_open(false);
        self.undo_steps();
    }

    fn show_tidy_view(&self, view: i32) {
        let model = self.window.global::<TidyModel<'_>>();
        model.set_view(view);
        model.set_selected(-1);
        self.load_tidy();
    }

    /// Asks the library for the current view's contents.
    fn load_tidy(&self) {
        let model = self.window.global::<TidyModel<'_>>();
        let view = model.get_view();
        model.set_loading(true);
        let operator = self.rc();
        let core = self.core.clone();
        spawn(async move {
            let field = usize::try_from(view - 1)
                .ok()
                .and_then(|i| FIELDS.get(i).copied());
            let loaded = match field {
                None => core.ask(FindDuplicates {}).await.map(|found| {
                    operator.tidy.borrow_mut().groups = found.groups;
                }),
                Some(field) => core.ask(ListSharedValues { field }).await.map(|found| {
                    operator.tidy.borrow_mut().values = found.values;
                }),
            };
            let model = operator.window.global::<TidyModel<'_>>();
            // The user may have moved to another view meanwhile.
            if model.get_view() != view {
                return;
            }
            model.set_loading(false);
            match loaded {
                Ok(()) => operator.show_tidy(),
                Err(error) => operator.show_error(&error),
            }
        });
    }

    fn show_tidy(&self) {
        let model = self.window.global::<TidyModel<'_>>();
        let view = self.tidy.borrow();
        let text = &self.text;
        if model.get_view() == 0 {
            let groups: Vec<TidyGroup> = view
                .groups
                .iter()
                .map(|group| TidyGroup {
                    reason: reason(text, group).into(),
                    songs: ModelRc::new(VecModel::from(
                        group
                            .songs
                            .iter()
                            .map(|song| TidySong {
                                title: song.title.clone().into(),
                                detail: song.path.clone().into(),
                            })
                            .collect::<Vec<_>>(),
                    )),
                })
                .collect();
            model.set_empty_text(text.text("tidy-no-duplicates").into());
            model.set_groups(ModelRc::new(VecModel::from(groups)));
        } else {
            let values: Vec<TableRow> = view
                .values
                .iter()
                .map(|value| TableRow {
                    cells: ModelRc::new(VecModel::from(vec![
                        SharedString::from(value.value.as_str()),
                        SharedString::from(similar(&view.values, &value.value).join(", ")),
                        SharedString::from(
                            text.text_with("tidy-songs", &[("count", &value.songs.to_string())]),
                        ),
                    ])),
                    children: ModelRc::new(VecModel::from(
                        value
                            .song_titles
                            .iter()
                            .map(|title| SharedString::from(title.as_str()))
                            .collect::<Vec<_>>(),
                    )),
                    open: false,
                    ..TableRow::default()
                })
                .collect();
            model.set_empty_text(text.text("tidy-no-values").into());
            model.set_values(ModelRc::new(VecModel::from(values)));
        }
    }

    fn select_tidy_value(&self, row: i32) {
        let model = self.window.global::<TidyModel<'_>>();
        model.set_selected(row);
        if let Some(value) = usize::try_from(row)
            .ok()
            .and_then(|row| self.tidy.borrow().values.get(row).cloned())
        {
            model.set_rename_label(
                self.text
                    .text_with("tidy-rename-label", &[("value", &value.value)])
                    .into(),
            );
        }
    }

    fn rename_tidy_value(&self, row: i32, to: &str) {
        let model = self.window.global::<TidyModel<'_>>();
        let Some(field) = usize::try_from(model.get_view() - 1)
            .ok()
            .and_then(|i| FIELDS.get(i).copied())
        else {
            return;
        };
        let Some(from) = usize::try_from(row)
            .ok()
            .and_then(|row| self.tidy.borrow().values.get(row).map(|v| v.value.clone()))
        else {
            return;
        };
        if to.is_empty() || to == from {
            return;
        }
        let operator = self.rc();
        let core = self.core.clone();
        let to = to.to_owned();
        spawn(async move {
            let renamed = core
                .dispatch(RenameSharedValue {
                    field,
                    name: from.clone(),
                    new_name: to.clone(),
                })
                .await;
            match renamed {
                Ok(receipt) => {
                    if receipt.changed() {
                        operator.note_step();
                    }
                    let message = operator
                        .text
                        .text_with("tidy-renamed", &[("from", &from), ("to", &to)]);
                    operator.show_message_with_action(
                        &message,
                        &operator.text.text("tidy-undo"),
                        Undo {}.into(),
                    );
                    operator.window.global::<TidyModel<'_>>().set_selected(-1);
                    operator.load_tidy();
                }
                Err(error) => operator.show_error(&error),
            }
        });
    }

    /// Opens a duplicate in the editor, or deletes it (which can be
    /// undone).
    fn tidy_song(&self, group: i32, song: i32, delete: bool) {
        let found = usize::try_from(group)
            .ok()
            .zip(usize::try_from(song).ok())
            .and_then(|(g, s)| self.tidy.borrow().groups.get(g)?.songs.get(s).cloned());
        let Some(song) = found else {
            return;
        };
        let operator = self.rc();
        let core = self.core.clone();
        spawn(async move {
            if !delete {
                operator.window.global::<TidyModel<'_>>().set_open(false);
                if let Err(error) = core
                    .dispatch(OpenEditor {
                        id: song.id,
                        entry: None,
                    })
                    .await
                {
                    operator.show_error(&error);
                }
                return;
            }
            match core
                .dispatch(DeleteItem {
                    id: song.id,
                    others: Vec::new(),
                })
                .await
            {
                Ok(receipt) => {
                    if receipt.changed() {
                        operator.note_step();
                    }
                    let message = operator
                        .text
                        .text_with("tidy-deleted", &[("title", &song.title)]);
                    operator.show_message_with_action(
                        &message,
                        &operator.text.text("tidy-undo"),
                        Undo {}.into(),
                    );
                    operator.load_tidy();
                }
                Err(error) => operator.show_error(&error),
            }
        });
    }
}

/// Why a group's songs look like the same song.
fn reason(text: &opal_i18n::Localiser, group: &DuplicateSongs) -> String {
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a share between 0 and 1"
    )]
    let percent = (group.words * 100.0).round().clamp(0.0, 100.0) as u32;
    let percent = percent.to_string();
    if group.same_ccli {
        text.text("tidy-reason-ccli")
    } else if group.same_title {
        text.text_with("tidy-reason-title", &[("percent", &percent)])
    } else {
        text.text_with("tidy-reason-words", &[("percent", &percent)])
    }
}

/// A value's letters and digits, lowercase.
fn plain(value: &str) -> String {
    value
        .chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// The other values that are probably the same name: the same apart
/// from capitals, spaces and punctuation; the same words in another order
/// ("Newton, John"); or the same but for an initial standing for a word
/// ("J. Newton" and "John Newton"). Two people who share a surname and an
/// initial ("Keith Getty", "Kristyn Getty") are not alike.
fn similar<'a>(values: &'a [SharedValue], value: &str) -> Vec<&'a str> {
    let mine = plain(value);
    values
        .iter()
        .map(|v| v.value.as_str())
        .filter(|other| *other != value && alike(&mine, &plain(other)))
        .collect()
}

/// Whether two plain names (see [`plain`]) are probably the same, also
/// with one written surname first ("Newton, John").
fn alike(a: &str, b: &str) -> bool {
    if alike_in_order(a, b) {
        return true;
    }
    let mut turned: Vec<&str> = b.split(' ').collect();
    if turned.len() < 2 {
        return false;
    }
    turned.rotate_left(1);
    alike_in_order(a, &turned.join(" "))
}

/// Whether two plain names are probably the same, word by word.
fn alike_in_order(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let mut a_words: Vec<&str> = a.split(' ').collect();
    let mut b_words: Vec<&str> = b.split(' ').collect();
    if a_words.len() != b_words.len() {
        return false;
    }
    // The same words in another order.
    let (mut a_sorted, mut b_sorted) = (a_words.clone(), b_words.clone());
    a_sorted.sort_unstable();
    b_sorted.sort_unstable();
    if a_words.len() > 1 && a_sorted == b_sorted {
        return true;
    }
    // Word by word: the same, or one an initial of the other, with at
    // least one initial and at least one whole word the same.
    let mut initials = 0;
    let mut same = 0;
    for (x, y) in a_words.iter_mut().zip(b_words.iter_mut()) {
        if x == y {
            same += 1;
            continue;
        }
        let initial = |short: &str, long: &str| {
            short.chars().count() == 1 && long.chars().count() > 1 && long.starts_with(short)
        };
        if initial(x, y) || initial(y, x) {
            initials += 1;
        } else {
            return false;
        }
    }
    initials > 0 && same > 0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(names: &[&str]) -> Vec<SharedValue> {
        names
            .iter()
            .map(|name| SharedValue {
                value: (*name).to_owned(),
                songs: 1,
                song_titles: Vec::new(),
            })
            .collect()
    }

    #[test]
    fn finds_likely_spellings() {
        let list = values(&[
            "J. Newton",
            "John Newton",
            "Newton, John",
            "grace",
            "Grace",
            "Isaac Watts",
            "Keith Getty",
            "Kristyn Getty",
        ]);
        assert_eq!(
            similar(&list, "J. Newton"),
            vec!["John Newton", "Newton, John"]
        );
        assert_eq!(
            similar(&list, "John Newton"),
            vec!["J. Newton", "Newton, John"]
        );
        assert_eq!(similar(&list, "grace"), vec!["Grace"]);
        assert_eq!(similar(&list, "Isaac Watts"), Vec::<&str>::new());
        assert_eq!(similar(&list, "Keith Getty"), Vec::<&str>::new());
        assert_eq!(similar(&list, "Kristyn Getty"), Vec::<&str>::new());
    }
}
