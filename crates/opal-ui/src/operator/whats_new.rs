//! What's new (the status bar's people icon, `library.show_changes`): what
//! others changed in this computer's shared libraries since it last looked.
//! Opening it marks the library shown as seen; its rows stay until it
//! closes, so nothing vanishes while it is being read.

use std::collections::BTreeSet;

use opal_api::{
    CopyItems, ListLibraries, ListSharedChanges, MarkSharedSeen, OpenLibrary, SharedChange,
};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::{Operator, spawn};
use crate::{TableColumn, TableRow, WhatsNewModel};

/// The open What's new.
#[derive(Default)]
pub(super) struct WhatsNewView {
    /// Each shared library's changes, as they were when it opened.
    libraries: Vec<opal_api::SharedLibraryChanges>,
    /// The open library's folder and name, to copy into.
    mine: Option<(String, String)>,
    /// The kinds the kind list offers after "All types".
    kinds: Vec<String>,
    /// The rows shown, in order.
    shown: Vec<SharedChange>,
    /// The ticked items, by id.
    ticked: BTreeSet<String>,
}

impl Operator {
    pub(super) fn connect_whats_new(&self) {
        self.label_whats_new();
        let model = self.window.global::<WhatsNewModel<'_>>();
        let weak = self.this.clone();
        let with = move |f: &dyn Fn(&Operator)| {
            if let Some(operator) = weak.upgrade() {
                f(&operator);
            }
        };
        {
            let with = with.clone();
            model.on_choose_library(move |n| {
                opal_crash::guard(|| {
                    with(&|o| {
                        let model = o.window.global::<WhatsNewModel<'_>>();
                        model.set_library(n);
                        model.set_kind(0);
                        o.whats_new.borrow_mut().ticked.clear();
                        o.mark_shown_library_seen();
                        o.show_whats_new();
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_choose_kind(move |n| {
                opal_crash::guard(|| {
                    with(&|o| {
                        o.window.global::<WhatsNewModel<'_>>().set_kind(n);
                        o.show_whats_new();
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_tick(move |row| {
                opal_crash::guard(|| {
                    with(&|o| {
                        let id = usize::try_from(row).ok().and_then(|row| {
                            o.whats_new.borrow().shown.get(row).map(|r| r.id.clone())
                        });
                        if let Some(id) = id {
                            let mut view = o.whats_new.borrow_mut();
                            if !view.ticked.remove(&id) {
                                view.ticked.insert(id);
                            }
                        }
                        o.show_whats_new();
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_copy(move || opal_crash::guard(|| with(&Operator::copy_whats_new)));
        }
        {
            let with = with.clone();
            model.on_open_library(move || {
                opal_crash::guard(|| {
                    with(&|o| {
                        if let Some(path) = o.shown_shared_library().map(|library| library.path) {
                            o.close_whats_new();
                            o.dispatch(OpenLibrary { path }.into());
                        }
                    });
                });
            });
        }
        model.on_close(move || opal_crash::guard(|| with(&Operator::close_whats_new)));
    }

    /// Puts the words on What's new.
    fn label_whats_new(&self) {
        let t = |id: &str| SharedString::from(self.text.text(id));
        let model = self.window.global::<WhatsNewModel<'_>>();
        model.set_heading(t("whats-new-heading"));
        model.set_library_label(t("whats-new-library"));
        model.set_kind_label(t("whats-new-kind"));
        model.set_close_text(t("history-close"));
        let column = |title: &str, width: f32, tone: i32, right: bool| TableColumn {
            title: t(title),
            width,
            tone,
            right,
            ..TableColumn::default()
        };
        model.set_columns(ModelRc::new(VecModel::from(vec![
            column("library-column-title", 0.0, 0, false),
            column("library-column-type", 100.0, 1, false),
            column("library-column-size", 72.0, 1, true),
            column("whats-new-change", 130.0, 3, false),
            column("whats-new-by", 130.0, 1, false),
            column("whats-new-when", 130.0, 1, false),
        ])));
    }

    fn close_whats_new(&self) {
        *self.whats_new.borrow_mut() = WhatsNewView::default();
        self.window.global::<WhatsNewModel<'_>>().set_open(false);
    }

    /// Counts the shared libraries' changes, for the status bar.
    pub(super) async fn refresh_shared_counts(&self) {
        if let Ok(changes) = self.core.ask(ListSharedChanges { library: None }).await {
            self.status.borrow_mut().shared = changes
                .libraries
                .iter()
                .map(|library| opal_api::SharedCount {
                    path: library.path.clone(),
                    name: library.name.clone(),
                    count: u32::try_from(library.changes.len()).unwrap_or(u32::MAX),
                })
                .collect();
            self.show_status_bar();
        }
    }

    /// Opens What's new on library `library` (a folder), or the first with
    /// changes.
    pub(super) fn open_whats_new(&self, library: Option<String>) {
        let operator = self.rc();
        spawn(async move {
            let Ok(changes) = operator.core.ask(ListSharedChanges { library: None }).await else {
                return;
            };
            if changes.libraries.is_empty() {
                operator.show_message(&operator.text.text("whats-new-no-shared"), false);
                return;
            }
            let mine = operator
                .core
                .ask(ListLibraries {})
                .await
                .ok()
                .and_then(|list| {
                    list.libraries
                        .into_iter()
                        .find(|library| library.open)
                        .map(|library| (library.path, library.name.unwrap_or_default()))
                });
            let chosen = library
                .and_then(|path| changes.libraries.iter().position(|l| l.path == path))
                .or_else(|| changes.libraries.iter().position(|l| !l.changes.is_empty()))
                .unwrap_or(0);
            let names: Vec<SharedString> = changes
                .libraries
                .iter()
                .map(|library| {
                    operator
                        .text
                        .text_with(
                            "whats-new-library-count",
                            &[
                                ("library", &library.name),
                                ("count", &library.changes.len().to_string()),
                            ],
                        )
                        .into()
                })
                .collect();
            {
                let mut view = operator.whats_new.borrow_mut();
                *view = WhatsNewView::default();
                view.libraries = changes.libraries;
                view.mine = mine;
            }
            let model = operator.window.global::<WhatsNewModel<'_>>();
            model.set_libraries(ModelRc::new(VecModel::from(names)));
            model.set_library(i32::try_from(chosen).unwrap_or(0));
            model.set_kind(0);
            model.set_open(true);
            operator.mark_shown_library_seen();
            operator.show_whats_new();
        });
    }

    fn shown_shared_library(&self) -> Option<opal_api::SharedLibraryChanges> {
        let n = self.window.global::<WhatsNewModel<'_>>().get_library();
        usize::try_from(n)
            .ok()
            .and_then(|n| self.whats_new.borrow().libraries.get(n).cloned())
    }

    fn mark_shown_library_seen(&self) {
        if let Some(library) = self.shown_shared_library() {
            self.dispatch(
                MarkSharedSeen {
                    library: library.path,
                }
                .into(),
            );
        }
    }

    /// Shows the rows for the chosen library and kind.
    fn show_whats_new(&self) {
        let t = &self.text;
        let model = self.window.global::<WhatsNewModel<'_>>();
        let Some(library) = self.shown_shared_library() else {
            return;
        };
        let mut view = self.whats_new.borrow_mut();
        let mut kinds: Vec<String> = library.changes.iter().map(|row| row.kind.clone()).collect();
        kinds.sort();
        kinds.dedup();
        let mut labels = vec![SharedString::from(t.text("compare-all-kinds"))];
        labels.extend(
            kinds
                .iter()
                .map(|kind| SharedString::from(super::library::kind_label(t, kind))),
        );
        model.set_kinds(ModelRc::new(VecModel::from(labels)));
        let kind = usize::try_from(model.get_kind())
            .ok()
            .and_then(|n| n.checked_sub(1))
            .and_then(|n| kinds.get(n).cloned());
        let shown: Vec<SharedChange> = library
            .changes
            .iter()
            .filter(|row| kind.as_ref().is_none_or(|kind| &row.kind == kind))
            .cloned()
            .collect();
        let now = jiff::ZonedDateTime::now();
        let table: Vec<TableRow> = shown
            .iter()
            .map(|row| self.whats_new_row(row, view.ticked.contains(&row.id), &now))
            .collect();
        let ticked = view.ticked.len();
        model.set_empty_text(t.text("whats-new-nothing").into());
        model.set_count_text(
            if ticked > 0 {
                t.text_with("whats-new-chosen", &[("count", &ticked.to_string())])
            } else {
                t.text_with(
                    "whats-new-count",
                    &[("count", &library.changes.len().to_string())],
                )
            }
            .into(),
        );
        if let Some((_, name)) = &view.mine {
            model.set_copy_text(
                t.text_with(
                    "compare-copy",
                    &[("count", &ticked.max(1).to_string()), ("library", name)],
                )
                .into(),
            );
            model.set_can_copy(ticked > 0);
        } else {
            model.set_copy_text(t.text("whats-new-copy").into());
            model.set_can_copy(false);
        }
        model.set_open_text(
            t.text_with("whats-new-open", &[("library", &library.name)])
                .into(),
        );
        model.set_can_open(true);
        model.set_rows(ModelRc::new(VecModel::from(table)));
        view.shown = shown;
        view.kinds = kinds;
    }

    fn whats_new_row(
        &self,
        row: &SharedChange,
        ticked: bool,
        now: &jiff::ZonedDateTime,
    ) -> TableRow {
        let t = &self.text;
        let title = match &row.arrangement {
            Some(name) => format!("{} › {name}", row.title),
            None => row.title.clone(),
        };
        let change = t.text(match row.change.as_str() {
            "new" => "whats-new-new",
            "arrangement" => "whats-new-arrangement",
            _ => "whats-new-updated",
        });
        TableRow {
            cells: ModelRc::new(VecModel::from(vec![
                SharedString::from(title.as_str()),
                super::library::kind_label(t, &row.kind).into(),
                super::compare_libraries::size_text(t, row.size).into(),
                change.into(),
                row.by.clone().unwrap_or_default().into(),
                super::history::when_text(t, &row.when, now).into(),
            ])),
            marked: ticked,
            tip: title.into(),
            ..TableRow::default()
        }
    }

    fn copy_whats_new(&self) {
        let Some(library) = self.shown_shared_library() else {
            return;
        };
        let (items, mine) = {
            let view = self.whats_new.borrow();
            (
                view.ticked.iter().cloned().collect::<Vec<_>>(),
                view.mine.clone(),
            )
        };
        let Some((mine, _)) = mine else {
            return;
        };
        if items.is_empty() {
            return;
        }
        self.whats_new.borrow_mut().ticked.clear();
        self.show_whats_new();
        self.dispatch(
            CopyItems {
                items,
                to: mine,
                from: Some(library.path),
                add_anyway: false,
                version: None,
            }
            .into(),
        );
    }
}
