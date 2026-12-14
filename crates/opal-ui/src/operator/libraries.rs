//! Settings › Advanced's table of libraries: every library this computer
//! knows (`library.list`), with Add, Open, Rename, Move, Remove, Export and
//! Import. Removing takes a library off the list only; its folder and
//! files stay. There is always one library, so the last can't be removed;
//! removing the open one opens another first.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use opal_api::{
    ApiError, Event, ForgetLibrary, GetLibraryStats, GetSettings, LibraryStats, ListLibraries,
    MoveLibrary, OpenLibrary, SetContributorName, SetLibraryHistory,
};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use super::library::folders::Asking;
use super::{Operator, spawn};
use crate::{LibrariesModel, LibraryEntry, TableColumn, TableRow, pickers};

/// How many characters of a folder show before it is shortened in the
/// middle (its tooltip has all of it).
const FOLDER_CHARS: usize = 44;

/// The table's columns after Name, in order.
const ITEMS: usize = 1;
const SIZE: usize = 2;
const FOLDER: usize = 3;

thread_local! {
    /// Each library's last counted items and size, by folder, so a refresh
    /// shows them at once while they are counted again.
    static STATS: RefCell<HashMap<String, LibraryStats>> = RefCell::new(HashMap::new());
    /// Which listing is showing: answers counted for an earlier one are
    /// remembered but not shown.
    static LISTING: Cell<u64> = const { Cell::new(0) };
}

impl Operator {
    /// Puts the words on Settings › Libraries.
    fn label_libraries(&self, model: &LibrariesModel<'_>) {
        let t = |id: &str| SharedString::from(self.text.text(id));
        model.set_name_heading(t("settings-library-name"));
        model.set_folder_heading(t("settings-library-folder"));
        model.set_current_text(t("settings-library-current"));
        model.set_missing_text(t("settings-library-missing"));
        model.set_add_text(t("settings-library-add"));
        model.set_switch_text(t("settings-library-open"));
        model.set_rename_text(t("settings-library-rename"));
        model.set_move_text(t("settings-library-move"));
        model.set_remove_text(t("settings-library-remove"));
        model.set_show_folder_text(
            self.text
                .text_with(
                    "library-panel-show-in-folder",
                    &[("system", super::library::SYSTEM)],
                )
                .into(),
        );
        model.set_export_text(t("settings-library-export"));
        model.set_import_text(t("settings-library-import"));
        model.set_rescan_text(t("menu-rescan"));
        model.set_contributor_label(t("settings-library-your-name"));
        model.set_computer_heading(t("settings-library-all"));
        model.set_contributor_help(t("settings-library-your-name-help"));
        model.set_shared_text(t("settings-library-shared"));
        model.set_shared_help(t("settings-library-shared-help"));
        model.set_versions_label(t("settings-library-versions"));
        model.set_versions_help(t("settings-library-versions-help"));
        model.set_require_name_text(t("settings-library-require-name"));
        model.set_columns(ModelRc::new(VecModel::from(vec![
            TableColumn {
                title: t("settings-library-name"),
                width: 200.0,
                ..TableColumn::default()
            },
            TableColumn {
                title: t("settings-library-items"),
                width: 80.0,
                right: true,
                ..TableColumn::default()
            },
            TableColumn {
                title: t("settings-library-size"),
                width: 80.0,
                right: true,
                ..TableColumn::default()
            },
            TableColumn {
                title: t("settings-library-folder"),
                tone: 1,
                ..TableColumn::default()
            },
        ])));
    }

    pub(super) fn connect_libraries(&self) {
        let model = self.window.global::<LibrariesModel<'_>>();
        self.label_libraries(&model);
        let weak = self.this.clone();
        let with = move |f: &dyn Fn(&Operator)| {
            if let Some(operator) = weak.upgrade() {
                f(&operator);
            }
        };
        {
            let with = with.clone();
            model.on_add(move || opal_crash::guard(|| with(&|o| o.choose_library(false))));
        }
        {
            let with = with.clone();
            model.on_switch(move |row| {
                opal_crash::guard(|| {
                    with(&|o| {
                        if let Some(path) = o.library_at(row) {
                            o.dispatch(OpenLibrary { path }.into());
                        }
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_rename(move |row| opal_crash::guard(|| with(&|o| o.rename_library(row))));
        }
        {
            let with = with.clone();
            model.on_move(move |row| opal_crash::guard(|| with(&|o| o.move_library(row))));
        }
        {
            let with = with.clone();
            model.on_show_folder(move |row| {
                opal_crash::guard(|| {
                    with(&|o| {
                        if let Some(path) = o.library_at(row) {
                            o.dispatch(opal_api::ShowLibraryFolder { path: Some(path) }.into());
                        }
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_remove(move |row| opal_crash::guard(|| with(&|o| o.forget_library(row))));
        }
        {
            let with = with.clone();
            model.on_export(move || opal_crash::guard(|| with(&Operator::export_library)));
        }
        {
            let with = with.clone();
            model.on_import(move || opal_crash::guard(|| with(&Operator::choose_pack)));
        }
        {
            let with = with.clone();
            model.on_set_contributor(move |name| {
                opal_crash::guard(|| {
                    with(&|o| {
                        let name = name.trim();
                        o.dispatch(
                            SetContributorName {
                                name: (!name.is_empty()).then(|| name.to_owned()),
                            }
                            .into(),
                        );
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_set_history(move |row, shared, keep, require| {
                opal_crash::guard(|| {
                    with(&|o| o.set_library_history(row, shared, keep, require));
                });
            });
        }
        model.on_rescan(move || {
            opal_crash::guard(|| with(&|o| o.dispatch(opal_api::Rescan {}.into())));
        });
    }

    /// Shows the libraries this computer knows.
    pub(super) fn refresh_libraries(&self) {
        let operator = self.rc();
        spawn(async move {
            let Ok(list) = operator.core.ask(ListLibraries {}).await else {
                return;
            };
            let contributor = operator
                .core
                .ask(GetSettings {})
                .await
                .ok()
                .and_then(|settings| settings.contributor_name)
                .unwrap_or_default();
            let model = operator.window.global::<LibrariesModel<'_>>();
            model.set_contributor(contributor.into());
            let chosen = operator.library_at(model.get_selected());
            let rows: Vec<LibraryEntry> = list
                .libraries
                .iter()
                .map(|library| LibraryEntry {
                    name: library.name.clone().unwrap_or_default().into(),
                    folder: shorten_middle(&library.path, FOLDER_CHARS).into(),
                    path: library.path.clone().into(),
                    open: library.open,
                    missing: library.name.is_none(),
                    shared: library.shared,
                    versions_to_keep: i32::try_from(library.versions_to_keep).unwrap_or(0),
                    require_name: library.require_contributor_name,
                })
                .collect();
            let selected = chosen
                .and_then(|path| list.libraries.iter().position(|l| l.path == path))
                .or_else(|| list.libraries.iter().position(|l| l.open))
                .unwrap_or(0);
            let missing = operator.text.text("settings-library-missing");
            let table: Vec<TableRow> = rows
                .iter()
                .map(|entry| TableRow {
                    cells: ModelRc::new(VecModel::from(vec![
                        if entry.missing {
                            SharedString::from(missing.as_str())
                        } else {
                            entry.name.clone()
                        },
                        SharedString::new(),
                        SharedString::new(),
                        entry.folder.clone(),
                    ])),
                    marked: entry.open,
                    muted: entry.missing,
                    tip: entry.path.clone(),
                    ..TableRow::default()
                })
                .collect();
            // Copy to library offers the others that can be reached.
            let targets: Vec<SharedString> = rows
                .iter()
                .filter(|entry| !entry.open && !entry.missing)
                .map(|entry| entry.name.clone())
                .collect();
            operator
                .window
                .global::<crate::LibraryModel<'_>>()
                .set_copy_targets(ModelRc::new(VecModel::from(targets)));
            // So does each History.
            for place in super::history::Place::BOTH {
                operator.show_copy_targets(place);
            }
            // File › Library › Recent libraries lists them too, by name.
            let names: Vec<SharedString> = rows
                .iter()
                .map(|entry| {
                    if entry.name.is_empty() {
                        entry.folder.clone()
                    } else {
                        entry.name.clone()
                    }
                })
                .collect();
            operator
                .window
                .global::<crate::MainMenu<'_>>()
                .set_libraries(ModelRc::new(VecModel::from(names)));
            model.set_libraries(ModelRc::new(VecModel::from(rows.clone())));
            model.set_rows(ModelRc::new(VecModel::from(table)));
            model.set_selected(i32::try_from(selected).unwrap_or(0));
            operator.count_libraries(&rows);
        });
    }

    /// Items and size take a walk through each folder: the last known
    /// show at once, and each is counted again in the background. A library
    /// that can't be reached shows neither.
    fn count_libraries(&self, rows: &[LibraryEntry]) {
        let listing = LISTING.with(|listing| {
            listing.set(listing.get() + 1);
            listing.get()
        });
        let known = STATS.with_borrow(Clone::clone);
        for entry in rows.iter().filter(|entry| !entry.missing) {
            let path = entry.path.to_string();
            if let Some(stats) = known.get(&path) {
                self.show_library_stats(&path, Some(*stats));
            }
            let operator = self.rc();
            spawn(async move {
                let stats = operator
                    .core
                    .ask(GetLibraryStats { path: path.clone() })
                    .await
                    .ok();
                STATS.with_borrow_mut(|known| match stats {
                    Some(stats) => known.insert(path.clone(), stats),
                    None => known.remove(&path),
                });
                if LISTING.with(Cell::get) == listing {
                    operator.show_library_stats(&path, stats);
                }
            });
        }
    }

    /// Fills in the items and size of the library at `path`, in whichever
    /// row it is now; blank when they couldn't be counted.
    fn show_library_stats(&self, path: &str, stats: Option<LibraryStats>) {
        let model = self.window.global::<LibrariesModel<'_>>();
        let Some(row) = model
            .get_libraries()
            .iter()
            .position(|entry| entry.path == path)
        else {
            return;
        };
        let rows = model.get_rows();
        let Some(mut table_row) = rows.row_data(row) else {
            return;
        };
        let mut cells: Vec<SharedString> = table_row.cells.iter().collect();
        if cells.len() <= FOLDER {
            return;
        }
        let (items, size) = stats.map_or_default(|stats| {
            (
                super::library::grouped(u64::from(stats.items)),
                super::compare_libraries::size_text(&self.text, stats.bytes),
            )
        });
        if cells[ITEMS] == items.as_str() && cells[SIZE] == size.as_str() {
            return;
        }
        cells[ITEMS] = items.into();
        cells[SIZE] = size.into();
        table_row.cells = ModelRc::new(VecModel::from(cells));
        rows.set_row_data(row, table_row);
    }

    /// Follows the list changing, and a move's progress.
    pub(super) fn libraries_event(&self, event: &Event) {
        match event {
            Event::LibraryMoveProgress { done, total, .. } => {
                #[allow(clippy::cast_precision_loss, reason = "a fraction for a bar")]
                let fraction = if *total == 0 {
                    0.0
                } else {
                    (*done as f32 / *total as f32).clamp(0.0, 1.0)
                };
                self.window
                    .global::<LibrariesModel<'_>>()
                    .set_moving(fraction);
            }
            _ => self.refresh_libraries(),
        }
    }

    /// The folder of the `n`th library Copy to library offers.
    pub(super) fn copy_target(&self, n: i32) -> Option<String> {
        let model = self.window.global::<LibrariesModel<'_>>();
        let n = usize::try_from(n).ok()?;
        slint::Model::iter(&model.get_libraries())
            .filter(|entry| !entry.open && !entry.missing)
            .nth(n)
            .map(|entry| entry.path.to_string())
    }

    /// The folder of the library in row `row`.
    /// Changes a library's history settings. Turning sharing or names off
    /// asks first, since everyone using the library loses something.
    fn set_library_history(&self, row: i32, shared: bool, keep: i32, require: bool) {
        let model = self.window.global::<LibrariesModel<'_>>();
        let Some(entry) = usize::try_from(row)
            .ok()
            .and_then(|row| slint::Model::row_data(&model.get_libraries(), row))
        else {
            return;
        };
        let path = entry.path.to_string();
        let versions_to_keep = u32::try_from(keep).unwrap_or(0);
        let (heading, body, confirm) = if entry.shared && !shared {
            (
                "library-stop-sharing-heading",
                "library-stop-sharing-body",
                "library-stop-sharing",
            )
        } else if entry.require_name && !require {
            (
                "library-allow-no-name-heading",
                "library-allow-no-name-body",
                "library-allow-no-name",
            )
        } else {
            self.dispatch(
                SetLibraryHistory {
                    path,
                    shared,
                    versions_to_keep,
                    require_contributor_name: require,
                }
                .into(),
            );
            return;
        };
        self.ask_question(
            super::app::Question::TurnOffForEveryone {
                path,
                shared,
                versions_to_keep,
                require_contributor_name: require,
            },
            &self.text.text(heading),
            &self.text.text(body),
            &self.text.text(confirm),
            &self.text.text("library-panel-cancel"),
        );
    }

    pub(super) fn library_at(&self, row: i32) -> Option<String> {
        let model = self.window.global::<LibrariesModel<'_>>();
        let row = usize::try_from(row).ok()?;
        slint::Model::row_data(&model.get_libraries(), row).map(|entry| entry.path.to_string())
    }

    fn rename_library(&self, row: i32) {
        let model = self.window.global::<LibrariesModel<'_>>();
        let Some(entry) = usize::try_from(row)
            .ok()
            .and_then(|row| slint::Model::row_data(&model.get_libraries(), row))
        else {
            return;
        };
        let heading = self.text.text("settings-library-rename");
        self.open_prompt(
            Asking::RenameLibrary {
                path: entry.path.to_string(),
            },
            &heading,
            entry.name.as_str(),
        );
    }

    /// Asks where to, then moves the library's folder there.
    fn move_library(&self, row: i32) {
        let Some(path) = self.library_at(row) else {
            return;
        };
        let operator = self.rc();
        spawn(async move {
            let title = operator.text.text("settings-library-move-title");
            let Some(folder) = pickers::folder(&operator.window, &title).await else {
                return;
            };
            let model = operator.window.global::<LibrariesModel<'_>>();
            model.set_message(SharedString::new());
            model.set_moving(0.0);
            let moved = operator
                .core
                .dispatch(MoveLibrary {
                    path,
                    into: folder.to_string_lossy().into_owned(),
                })
                .await;
            let model = operator.window.global::<LibrariesModel<'_>>();
            model.set_moving(-1.0);
            operator.library_message(moved.err().as_ref(), "settings-library-moved");
        });
    }

    /// Takes the library off the list, opening another first when it is
    /// the open one. Its folder and files stay.
    fn forget_library(&self, row: i32) {
        let model = self.window.global::<LibrariesModel<'_>>();
        let rows: Vec<LibraryEntry> = slint::Model::iter(&model.get_libraries()).collect();
        let Some(entry) = usize::try_from(row)
            .ok()
            .and_then(|row| rows.get(row))
            .cloned()
        else {
            return;
        };
        if rows.len() < 2 {
            return;
        }
        let other = rows
            .iter()
            .find(|other| other.path != entry.path && !other.missing)
            .map(|other| other.path.to_string());
        let operator = self.rc();
        spawn(async move {
            let core = &operator.core;
            let mut result = Ok(());
            if entry.open {
                result = match other {
                    Some(path) => core.dispatch(OpenLibrary { path }).await.map(drop),
                    None => Ok(()),
                };
            }
            if result.is_ok() {
                result = core
                    .dispatch(ForgetLibrary {
                        path: entry.path.to_string(),
                    })
                    .await
                    .map(drop);
            }
            operator.library_message(result.err().as_ref(), "settings-library-removed");
        });
    }

    /// Shows how a library action went, in the line under the table.
    fn library_message(&self, error: Option<&ApiError>, done: &str) {
        let model = self.window.global::<LibrariesModel<'_>>();
        if let Some(error) = error {
            model.set_message(crate::text::error(&self.text, error).into());
            model.set_message_is_error(true);
        } else {
            model.set_message(self.text.text(done).into());
            model.set_message_is_error(false);
        }
    }

    /// Asks where to save, then writes the whole open library as an Opal
    /// package.
    pub(super) fn export_library(&self) {
        let operator = self.rc();
        spawn(async move {
            let text = &operator.text;
            let name = operator
                .core
                .ask(opal_api::GetLibraryState {})
                .await
                .ok()
                .and_then(|state| state.library)
                .map_or_else(|| "Library".to_owned(), |library| library.name);
            let file_name = format!("{}.opal-pack", opal_model::slug::slug(&name));
            let Some(path) = pickers::save_file(
                &operator.window,
                &text.text("library-panel-export-title"),
                &text.text("library-panel-pack-files"),
                &["opal-pack"],
                &file_name,
            )
            .await
            else {
                return;
            };
            let exported = operator
                .core
                .dispatch(opal_api::ExportPack {
                    items: Vec::new(),
                    all: true,
                    path: path.to_string_lossy().into_owned(),
                })
                .await;
            operator.library_message(exported.err().as_ref(), "settings-library-exported");
        });
    }
}

/// `text` with its middle replaced by "…" when it is longer than `most`
/// characters, keeping more of its end (a folder's own name).
fn shorten_middle(text: &str, most: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= most || most < 5 {
        return text.to_owned();
    }
    let keep = most - 1;
    let head = keep * 2 / 5;
    let tail = keep - head;
    let mut out: String = chars[..head].iter().collect();
    out.push('…');
    out.extend(&chars[chars.len() - tail..]);
    out
}

#[cfg(test)]
mod tests {
    use super::shorten_middle;

    #[test]
    fn long_folders_are_shortened_in_the_middle() {
        assert_eq!(shorten_middle("/Users/me/Library", 44), "/Users/me/Library");
        let long = "/Users/someone/Library/Mobile Documents/Church Library";
        let short = shorten_middle(long, 20);
        assert_eq!(short.chars().count(), 20);
        assert!(short.starts_with("/Users/"));
        assert!(short.ends_with("urch Library"));
        assert!(short.contains('…'));
    }
}
