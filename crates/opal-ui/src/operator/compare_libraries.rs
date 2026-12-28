//! Compare libraries (Tools menu, and Settings › Libraries): what another
//! library on this computer has that the open one hasn't, or the other way
//! round, with ticks to copy items across.

use std::collections::BTreeSet;

use opal_api::{CompareLibraries, CopyItems, LibraryComparison, LibraryDifference, ListLibraries};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::{Operator, spawn};
use crate::{CompareLibrariesModel, TableColumn, TableRow};

/// The open comparison.
#[derive(Default)]
pub(super) struct CompareView {
    /// The other libraries offered, by folder, in the list's order.
    others: Vec<String>,
    /// The open library's folder.
    mine: String,
    comparison: Option<LibraryComparison>,
    /// The ticked items, by id.
    ticked: BTreeSet<String>,
    /// The kinds the kind list offers after "All".
    kinds: Vec<String>,
    /// The rows shown, in order.
    shown: Vec<LibraryDifference>,
}

impl Operator {
    /// Puts the words on Compare libraries.
    fn label_compare_libraries(&self, model: &CompareLibrariesModel<'_>) {
        let t = |id: &str| SharedString::from(self.text.text(id));
        model.set_heading(t("compare-heading"));
        model.set_search_placeholder(t("compare-search"));
        model.set_close_text(t("history-close"));
        model.set_columns(ModelRc::new(VecModel::from(vec![
            TableColumn {
                title: t("library-column-title"),
                width: 0.0,
                ..TableColumn::default()
            },
            TableColumn {
                title: t("library-column-type"),
                width: 110.0,
                tone: 1,
                ..TableColumn::default()
            },
            TableColumn {
                title: t("library-column-size"),
                width: 80.0,
                right: true,
                tone: 1,
                ..TableColumn::default()
            },
            TableColumn {
                title: t("compare-added-by"),
                width: 130.0,
                tone: 1,
                ..TableColumn::default()
            },
            TableColumn {
                title: t("compare-changed"),
                width: 110.0,
                tone: 1,
                ..TableColumn::default()
            },
        ])));
    }

    pub(super) fn connect_compare_libraries(&self) {
        let model = self.window.global::<CompareLibrariesModel<'_>>();
        self.label_compare_libraries(&model);
        let weak = self.this.clone();
        let with = move |f: &dyn Fn(&Operator)| {
            if let Some(operator) = weak.upgrade() {
                f(&operator);
            }
        };
        {
            let with = with.clone();
            model.on_choose_other(move |n| {
                opal_crash::guard(|| {
                    with(&|o| {
                        o.window.global::<CompareLibrariesModel<'_>>().set_other(n);
                        o.load_comparison_of_libraries();
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_choose_direction(move |n| {
                opal_crash::guard(|| {
                    with(&|o| {
                        let model = o.window.global::<CompareLibrariesModel<'_>>();
                        model.set_direction(n);
                        model.set_kind(0);
                        o.compare.borrow_mut().ticked.clear();
                        o.show_compared();
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_choose_kind(move |n| {
                opal_crash::guard(|| {
                    with(&|o| {
                        o.window.global::<CompareLibrariesModel<'_>>().set_kind(n);
                        o.show_compared();
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_search(move |text| {
                opal_crash::guard(|| {
                    with(&|o| {
                        o.window
                            .global::<CompareLibrariesModel<'_>>()
                            .set_query(text.clone());
                        o.show_compared();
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
                            o.compare.borrow().shown.get(row).map(|r| r.id.clone())
                        });
                        if let Some(id) = id {
                            let mut view = o.compare.borrow_mut();
                            if !view.ticked.remove(&id) {
                                view.ticked.insert(id);
                            }
                        }
                        o.show_compared();
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_copy(move || opal_crash::guard(|| with(&Operator::copy_compared)));
        }
        model.on_close(move || {
            opal_crash::guard(|| {
                with(&|o| {
                    *o.compare.borrow_mut() = CompareView::default();
                    o.window
                        .global::<CompareLibrariesModel<'_>>()
                        .set_open(false);
                });
            });
        });
    }

    /// Opens Compare libraries, with library `with` (a folder) chosen, or
    /// the first other library.
    pub(super) fn open_compare_libraries(&self, with: Option<String>) {
        let operator = self.rc();
        spawn(async move {
            let Ok(list) = operator.core.ask(ListLibraries {}).await else {
                return;
            };
            let mut names = Vec::new();
            let mut others = Vec::new();
            let mut mine = String::new();
            for library in list.libraries {
                if library.open {
                    mine = library.path;
                } else if let Some(name) = library.name {
                    names.push(SharedString::from(name));
                    others.push(library.path);
                }
            }
            if others.is_empty() || mine.is_empty() {
                operator.show_message(&operator.text.text("compare-no-other"), true);
                return;
            }
            let chosen = with
                .and_then(|with| others.iter().position(|path| *path == with))
                .unwrap_or(0);
            {
                let mut view = operator.compare.borrow_mut();
                *view = CompareView::default();
                view.others = others;
                view.mine = mine;
            }
            let model = operator.window.global::<CompareLibrariesModel<'_>>();
            model.set_others(ModelRc::new(VecModel::from(names)));
            model.set_other(i32::try_from(chosen).unwrap_or(0));
            model.set_direction(0);
            model.set_kind(0);
            model.set_query(SharedString::new());
            model.set_rows(ModelRc::default());
            model.set_count_text(SharedString::new());
            model.set_can_copy(false);
            model.set_open(true);
            operator.load_comparison_of_libraries();
        });
    }

    /// Follows a copy: the comparison is read again.
    pub(super) fn compare_libraries_event(&self) {
        if self.window.global::<CompareLibrariesModel<'_>>().get_open() {
            self.compare.borrow_mut().ticked.clear();
            self.load_comparison_of_libraries();
        }
    }

    fn other_library(&self) -> Option<String> {
        let n = self
            .window
            .global::<CompareLibrariesModel<'_>>()
            .get_other();
        usize::try_from(n)
            .ok()
            .and_then(|n| self.compare.borrow().others.get(n).cloned())
    }

    fn load_comparison_of_libraries(&self) {
        let Some(with) = self.other_library() else {
            return;
        };
        let operator = self.rc();
        self.window
            .global::<CompareLibrariesModel<'_>>()
            .set_busy(true);
        spawn(async move {
            let answer = operator
                .core
                .ask(CompareLibraries { with: with.clone() })
                .await;
            let model = operator.window.global::<CompareLibrariesModel<'_>>();
            model.set_busy(false);
            match answer {
                Ok(comparison) if operator.other_library().as_deref() == Some(with.as_str()) => {
                    operator.compare.borrow_mut().comparison = Some(comparison);
                    operator.show_compared();
                }
                Ok(_) => {}
                Err(error) => operator.show_error(&error),
            }
        });
    }

    /// Shows the rows for the chosen way round, kind and search.
    fn show_compared(&self) {
        let t = &self.text;
        let model = self.window.global::<CompareLibrariesModel<'_>>();
        let direction = model.get_direction();
        let query = model.get_query().to_lowercase();
        let mut view = self.compare.borrow_mut();
        let Some(comparison) = view.comparison.clone() else {
            return;
        };
        let (rows, target) = if direction == 0 {
            (&comparison.only_theirs, &comparison.mine)
        } else {
            (&comparison.only_mine, &comparison.theirs)
        };
        model.set_directions(ModelRc::new(VecModel::from(vec![
            SharedString::from(
                t.text_with("compare-only-theirs", &[("library", &comparison.theirs)]),
            ),
            SharedString::from(t.text_with("compare-only-mine", &[("library", &comparison.mine)])),
        ])));
        model.set_with_label(
            t.text_with("compare-with", &[("library", &comparison.mine)])
                .into(),
        );
        // The kinds present, for the kind list.
        let mut kinds: Vec<String> = rows.iter().map(|row| row.kind.clone()).collect();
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
        let shown: Vec<LibraryDifference> = rows
            .iter()
            .filter(|row| kind.as_ref().is_none_or(|kind| &row.kind == kind))
            .filter(|row| {
                query.is_empty()
                    || row.title.to_lowercase().contains(&query)
                    || row
                        .arrangement
                        .as_ref()
                        .is_some_and(|name| name.to_lowercase().contains(&query))
            })
            .cloned()
            .collect();
        let table: Vec<TableRow> = shown
            .iter()
            .map(|row| compared_row(t, row, view.ticked.contains(&row.id)))
            .collect();
        let ticked: Vec<&LibraryDifference> = rows
            .iter()
            .filter(|row| view.ticked.contains(&row.id) && row.arrangement.is_none())
            .collect();
        let count = view.ticked.len();
        let bytes: u64 = ticked.iter().map(|row| row.size).sum();
        model.set_empty_text(
            t.text(if rows.is_empty() {
                "compare-nothing"
            } else {
                "compare-no-match"
            })
            .into(),
        );
        model.set_count_text(if count == 0 {
            SharedString::new()
        } else {
            t.text_with(
                "compare-count",
                &[
                    ("count", &count.to_string()),
                    ("size", &size_text(t, bytes)),
                ],
            )
            .into()
        });
        model.set_copy_text(
            t.text_with(
                "compare-copy",
                &[("count", &count.max(1).to_string()), ("library", target)],
            )
            .into(),
        );
        model.set_can_copy(count > 0);
        model.set_rows(ModelRc::new(VecModel::from(table)));
        view.shown = shown;
        view.kinds = kinds;
    }

    fn copy_compared(&self) {
        let model = self.window.global::<CompareLibrariesModel<'_>>();
        let Some(other) = self.other_library() else {
            return;
        };
        let (items, mine) = {
            let view = self.compare.borrow();
            (
                view.ticked.iter().cloned().collect::<Vec<_>>(),
                view.mine.clone(),
            )
        };
        if items.is_empty() {
            return;
        }
        let command = if model.get_direction() == 0 {
            CopyItems {
                items,
                to: mine,
                from: Some(other),
                add_anyway: false,
                version: None,
                arrangements: Vec::new(),
            }
        } else {
            CopyItems {
                items,
                to: other,
                from: None,
                add_anyway: false,
                version: None,
                arrangements: Vec::new(),
            }
        };
        self.dispatch(command.into());
    }
}

/// One row of the table.
fn compared_row(t: &opal_i18n::Localiser, row: &LibraryDifference, ticked: bool) -> TableRow {
    let title = match &row.arrangement {
        Some(name) => format!("{} › {name}", row.title),
        None => row.title.clone(),
    };
    let kind = if row.arrangement.is_some() {
        t.text("compare-arrangement")
    } else {
        super::library::kind_label(t, &row.kind)
    };
    TableRow {
        cells: ModelRc::new(VecModel::from(vec![
            SharedString::from(title.as_str()),
            kind.into(),
            size_text(t, row.size).into(),
            row.by.clone().unwrap_or_default().into(),
            row.changed.as_deref().map_or_default(date_text).into(),
        ])),
        marked: ticked,
        tip: title.into(),
        ..TableRow::default()
    }
}

/// A size as people read it: "3 KB", "24 MB", "1.4 GB".
pub(super) fn size_text(text: &opal_i18n::Localiser, bytes: u64) -> String {
    if bytes < 1_000_000 {
        let kilobytes = bytes.div_ceil(1000).max(1);
        text.text_with("size-kilobytes", &[("size", &kilobytes.to_string())])
    } else {
        super::language_model::size(text, bytes)
    }
}

/// A file time as a date: "8 Dec 2026".
pub(super) fn date_text(at: &str) -> String {
    at.parse::<jiff::Timestamp>().map_or_else(
        |_| at.chars().take(10).collect(),
        |stamp| {
            stamp
                .to_zoned_datetime(jiff::tz::TimeZone::system())
                .strftime("%-d %b %Y")
                .to_string()
        },
    )
}
