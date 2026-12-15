//! What's new (the status bar's people icon, `library.show_changes`): what
//! others changed in this computer's shared libraries since it last looked,
//! sorted by title, with the chosen item previewed beside the table.
//! Opening it marks the library shown as seen; its rows stay until it
//! closes, so nothing vanishes while it is being read.

use std::collections::BTreeSet;

use opal_api::{
    CopyItems, GetItemPreview, GetThumbnail, ItemPreview, ListLibraries, ListSharedChanges,
    MarkSharedSeen, OpenLibrary, SharedChange,
};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::history::Place;
use super::{Operator, spawn};
use crate::{TableColumn, TableRow, WhatsNewModel};

/// The open What's new.
#[derive(Default)]
pub(super) struct WhatsNewView {
    /// Each shared library's changes, as they were when it opened.
    libraries: Vec<opal_api::SharedLibraryChanges>,
    /// The open library's folder and name, to copy into.
    mine: Option<(String, String)>,
    /// The kinds the selector bar offers after "All".
    kinds: Vec<String>,
    /// The rows shown, in order.
    shown: Vec<SharedChange>,
    /// The chosen row's item and what it shows, once read.
    preview: Option<(String, ItemPreview)>,
    /// The slide shown (from 0).
    slide: usize,
    /// The item being copied, until the copy is done.
    copying: Option<String>,
    /// Items copied while the window is open, by id.
    copied: BTreeSet<String>,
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
                        o.mark_shown_library_seen();
                        o.show_whats_new(true);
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
                        o.show_whats_new(true);
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_choose(move |row| {
                opal_crash::guard(|| with(&|o| o.choose_whats_new(row)));
            });
        }
        {
            let with = with.clone();
            model.on_step(move |by| {
                opal_crash::guard(|| {
                    with(&|o| {
                        {
                            let mut view = o.whats_new.borrow_mut();
                            view.slide = view.slide.saturating_add_signed(by as isize);
                        }
                        o.show_whats_new_preview();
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
            model.on_history(move || {
                opal_crash::guard(|| {
                    with(&|o| {
                        let id = o.chosen_whats_new().map(|row| row.id);
                        let library = o.shown_shared_library().map(|library| library.path);
                        if let (Some(id), Some(library)) = (id, library) {
                            o.show_history_in(Place::Dialog, id, Some(library));
                        }
                    });
                });
            });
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
        model.set_library_label(t("whats-new-library"));
        model.set_kind_label(t("whats-new-kind"));
        model.set_close_text(t("history-close"));
        model.set_history_text(t("whats-new-history"));
        model.set_back_text(t("whats-new-back"));
        model.set_forward_text(t("whats-new-forward"));
        let column = |title: &str, width: f32, tone: i32, right: bool| TableColumn {
            title: t(title),
            width,
            tone,
            right,
            ..TableColumn::default()
        };
        model.set_columns(ModelRc::new(VecModel::from(vec![
            column("library-column-title", 0.0, 0, false),
            column("library-column-type", 110.0, 1, false),
            column("library-column-size", 72.0, 1, true),
            column("whats-new-change", 140.0, 4, false),
            column("whats-new-by", 120.0, 0, false),
            column("whats-new-when", 140.0, 1, false),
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
            operator.show_whats_new(true);
        });
    }

    fn shown_shared_library(&self) -> Option<opal_api::SharedLibraryChanges> {
        let n = self.window.global::<WhatsNewModel<'_>>().get_library();
        usize::try_from(n)
            .ok()
            .and_then(|n| self.whats_new.borrow().libraries.get(n).cloned())
    }

    fn chosen_whats_new(&self) -> Option<SharedChange> {
        let row = self.window.global::<WhatsNewModel<'_>>().get_selected();
        usize::try_from(row)
            .ok()
            .and_then(|row| self.whats_new.borrow().shown.get(row).cloned())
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

    /// Shows the rows for the chosen library and kind, sorted by title;
    /// `fresh` chooses the first of them.
    fn show_whats_new(&self, fresh: bool) {
        let t = &self.text;
        let model = self.window.global::<WhatsNewModel<'_>>();
        let Some(library) = self.shown_shared_library() else {
            return;
        };
        model.set_heading(
            t.text_with("whats-new-heading", &[("library", &library.name)])
                .into(),
        );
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
        let mut shown: Vec<SharedChange> = library
            .changes
            .iter()
            .filter(|row| kind.as_ref().is_none_or(|kind| &row.kind == kind))
            .cloned()
            .collect();
        shown.sort_by_cached_key(sort_key);
        let now = jiff::ZonedDateTime::now();
        let table: Vec<TableRow> = shown
            .iter()
            .map(|row| self.whats_new_row(row, &now))
            .collect();
        model.set_empty_text(t.text("whats-new-nothing").into());
        model.set_count_text(
            t.text_with("whats-new-count", &[("count", &shown.len().to_string())])
                .into(),
        );
        model.set_open_text(
            t.text_with("whats-new-open", &[("library", &library.name)])
                .into(),
        );
        model.set_can_open(true);
        model.set_rows(ModelRc::new(VecModel::from(table)));
        let count = shown.len();
        {
            let mut view = self.whats_new.borrow_mut();
            view.shown = shown;
            view.kinds = kinds;
        }
        if fresh || usize::try_from(model.get_selected()).map_or(true, |row| row >= count) {
            self.choose_whats_new(if count == 0 { -1 } else { 0 });
        }
    }

    fn whats_new_row(&self, row: &SharedChange, now: &jiff::ZonedDateTime) -> TableRow {
        let t = &self.text;
        let title = match &row.arrangement {
            Some(name) => format!("{} › {name}", row.title),
            None => row.title.clone(),
        };
        let change = t.text(match row.change.as_str() {
            "new" | "arrangement" => "whats-new-new",
            _ => "whats-new-updated",
        });
        let kind = if row.arrangement.is_some() {
            t.text("compare-arrangement")
        } else {
            super::library::kind_label(t, &row.kind)
        };
        TableRow {
            cells: ModelRc::new(VecModel::from(vec![
                SharedString::from(title.as_str()),
                kind.into(),
                super::compare_libraries::size_text(t, row.size).into(),
                change.into(),
                row.by.clone().unwrap_or_default().into(),
                super::history::when_text(t, &row.when, now).into(),
            ])),
            accent: row.change != "updated",
            tip: title.into(),
            ..TableRow::default()
        }
    }

    /// Chooses row `row` (none when -1) and reads its preview.
    pub(super) fn choose_whats_new(&self, row: i32) {
        let model = self.window.global::<WhatsNewModel<'_>>();
        model.set_selected(row);
        {
            let mut view = self.whats_new.borrow_mut();
            view.preview = None;
            view.slide = 0;
        }
        let (Some(chosen), Some(library)) = (self.chosen_whats_new(), self.shown_shared_library())
        else {
            model.set_selected(-1);
            return;
        };
        model.set_preview_title(preview_title(&chosen).into());
        model.set_preview_words(SharedString::new());
        model.set_has_picture(false);
        model.set_preview_length(SharedString::new());
        model.set_position(SharedString::new());
        self.show_whats_new_buttons();
        let operator = self.rc();
        spawn(async move {
            let preview = operator
                .core
                .ask(GetItemPreview {
                    id: chosen.id.clone(),
                    library: Some(library.path),
                    arrangement: chosen.arrangement.clone(),
                })
                .await;
            // Another row may have been chosen meanwhile.
            if operator.chosen_whats_new().map(|row| row.id) != Some(chosen.id.clone()) {
                return;
            }
            match preview {
                Ok(preview) => {
                    operator.whats_new.borrow_mut().preview = Some((chosen.id, preview));
                    operator.show_whats_new_preview();
                }
                Err(error) => operator.show_error(&error),
            }
        });
    }

    /// Shows the chosen item's slide (its words, or its picture once
    /// drawn) and where it is among them.
    fn show_whats_new_preview(&self) {
        let t = &self.text;
        let model = self.window.global::<WhatsNewModel<'_>>();
        let (id, preview, slide) = {
            let mut view = self.whats_new.borrow_mut();
            let Some((id, preview)) = view.preview.clone() else {
                return;
            };
            let count = slide_count(&preview);
            view.slide = view.slide.min(count.saturating_sub(1));
            (id, preview, view.slide)
        };
        let count = slide_count(&preview);
        model.set_position(if count > 1 {
            t.text_with(
                "whats-new-position",
                &[
                    ("at", &(slide + 1).to_string()),
                    ("count", &count.to_string()),
                ],
            )
            .into()
        } else {
            SharedString::new()
        });
        model.set_can_back(slide > 0);
        model.set_can_forward(slide + 1 < count);
        model.set_preview_length(
            preview
                .duration
                .map_or_else(SharedString::new, |seconds| length_text(seconds).into()),
        );
        model.set_preview_words(
            preview
                .slides
                .get(slide)
                .cloned()
                .unwrap_or_default()
                .into(),
        );
        model.set_has_picture(false);
        self.show_whats_new_buttons();
        if preview.pictures == 0 {
            return;
        }
        let Some(library) = self.shown_shared_library() else {
            return;
        };
        let operator = self.rc();
        spawn(async move {
            let index = u32::try_from(slide).unwrap_or(0);
            let drawn = operator
                .core
                .ask(GetThumbnail {
                    id: id.clone(),
                    index: Some(index),
                    library: Some(library.path),
                })
                .await;
            let pixels = match drawn.ok().and_then(|thumbnail| thumbnail.path) {
                Some(path) => super::thumbs::decode(path.into()).await,
                None => None,
            };
            let still = {
                let view = operator.whats_new.borrow();
                view.preview.as_ref().map(|(shown, _)| shown) == Some(&id) && view.slide == slide
            };
            if !still {
                return;
            }
            let model = operator.window.global::<WhatsNewModel<'_>>();
            match pixels {
                Some(pixels) => {
                    model.set_preview_picture(slint::Image::from_rgba8(pixels));
                    model.set_has_picture(true);
                }
                None => {
                    model.set_preview_words(operator.text.text("whats-new-no-picture").into());
                }
            }
        });
    }

    /// Copy and History for the chosen item.
    fn show_whats_new_buttons(&self) {
        let t = &self.text;
        let model = self.window.global::<WhatsNewModel<'_>>();
        let chosen = self.chosen_whats_new();
        let view = self.whats_new.borrow();
        let Some((_, name)) = &view.mine else {
            model.set_copy_text(t.text("whats-new-copy").into());
            model.set_can_copy(false);
            model.set_can_history(chosen.is_some());
            return;
        };
        let copied = chosen
            .as_ref()
            .is_some_and(|row| view.copied.contains(&row.id));
        let key = match (
            copied,
            chosen.as_ref().and_then(|row| row.arrangement.as_ref()),
        ) {
            (true, _) => "whats-new-copied",
            (false, Some(_)) => "whats-new-copy-arrangement",
            (false, None) => "whats-new-copy-to",
        };
        model.set_copy_text(t.text_with(key, &[("library", name)]).into());
        model.set_can_copy(chosen.is_some() && !copied && view.copying.is_none());
        model.set_can_history(chosen.is_some());
    }

    pub(super) fn copy_whats_new(&self) {
        let (Some(chosen), Some(library)) = (self.chosen_whats_new(), self.shown_shared_library())
        else {
            return;
        };
        let Some((mine, _)) = self.whats_new.borrow().mine.clone() else {
            return;
        };
        self.whats_new.borrow_mut().copying = Some(chosen.id.clone());
        self.show_whats_new_buttons();
        self.dispatch(
            CopyItems {
                items: vec![chosen.id],
                to: mine,
                from: Some(library.path),
                add_anyway: false,
                version: None,
                arrangements: Vec::new(),
            }
            .into(),
        );
        // Asking about lookalikes or arrangements, or failing, leaves it
        // uncopied: Copy is offered again once the copy has had its turn.
        let operator = self.rc();
        slint::Timer::single_shot(std::time::Duration::from_millis(400), move || {
            opal_crash::guard(|| {
                operator.whats_new.borrow_mut().copying = None;
                operator.show_whats_new_buttons();
            });
        });
    }

    /// Items were copied into `library` (a name): marks the one What's new
    /// was copying as copied.
    pub(super) fn whats_new_copied(&self, library: &str) {
        {
            let mut view = self.whats_new.borrow_mut();
            let into_mine = view.mine.as_ref().is_some_and(|(_, name)| name == library);
            match view.copying.take() {
                Some(id) if into_mine => {
                    view.copied.insert(id);
                }
                other => view.copying = other,
            }
        }
        self.show_whats_new_buttons();
    }
}

/// How rows sort: by title, then arrangement, ignoring case.
fn sort_key(row: &SharedChange) -> (String, String) {
    (
        row.title.to_lowercase(),
        row.arrangement
            .as_deref()
            .unwrap_or_default()
            .to_lowercase(),
    )
}

/// The preview's title: "Amazing Grace › Youth band" for an arrangement.
fn preview_title(row: &SharedChange) -> String {
    match &row.arrangement {
        Some(name) => format!("{} › {name}", row.title),
        None => row.title.clone(),
    }
}

/// How many slides the preview steps through.
fn slide_count(preview: &ItemPreview) -> usize {
    if preview.pictures > 0 {
        usize::try_from(preview.pictures).unwrap_or(1)
    } else {
        preview.slides.len().max(1)
    }
}

/// A video's length as "0:48" or "1:02:03".
fn length_text(seconds: f64) -> String {
    // Whole seconds; a video is never anywhere near u64's limit.
    let total = std::time::Duration::try_from_secs_f64(seconds.max(0.0).round())
        .map_or(0, |length| length.as_secs());
    let (hours, minutes, seconds) = (total / 3600, total / 60 % 60, total % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}
