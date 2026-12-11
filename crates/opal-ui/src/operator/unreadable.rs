//! Files the library can't read, in a dialog of their own: the Library
//! panel's notice and the status bar's warning open it. Each file is shown
//! with its problem, and can be shown in the file manager
//! (`library.show_files`) or moved to the library's trash
//! (`library.trash_unreadable`, after asking); Check again looks at the
//! library's files afresh (`library.rescan`).

use opal_api::FileIssue;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use super::app::Question;
use super::ccli::column;
use super::{Operator, spawn};
use crate::{TableRow, UnreadableModel};

impl Operator {
    pub(super) fn set_unreadable_texts(&self) {
        let t = |id: &str| SharedString::from(self.text.text(id));
        let model = self.window.global::<UnreadableModel<'_>>();
        model.set_columns(ModelRc::new(VecModel::from(vec![
            column(t("unreadable-file"), 260.0, false, 0),
            column(t("unreadable-problem"), 0.0, false, 1),
        ])));
        model.set_widths(ModelRc::new(VecModel::from(vec![0.0_f32; 2])));
        model.set_table_label(t("unreadable-table"));
        model.set_empty_text(t("unreadable-none"));
        model.set_show_text(
            self.text
                .text_with(
                    "library-panel-show-in-folder",
                    &[("system", super::library::SYSTEM)],
                )
                .into(),
        );
        model.set_trash_text(t("unreadable-trash"));
        model.set_copy_text(t("unreadable-copy"));
        model.set_check_text(t("unreadable-check"));
        model.set_close_text(t("unreadable-close"));
    }

    pub(super) fn connect_unreadable(&self) {
        let weak = self.this.clone();
        let with = move |f: &dyn Fn(&Operator)| {
            if let Some(operator) = weak.upgrade() {
                f(&operator);
            }
        };
        let model = self.window.global::<UnreadableModel<'_>>();
        {
            let with = with.clone();
            model.on_close(move || opal_crash::guard(|| with(&Operator::close_unreadable)));
        }
        {
            let with = with.clone();
            model.on_show_in_folder(move || {
                opal_crash::guard(|| with(&Operator::show_unreadable_file));
            });
        }
        {
            let with = with.clone();
            model.on_trash(move || opal_crash::guard(|| with(&Operator::ask_trash_unreadable)));
        }
        {
            let with = with.clone();
            model.on_copy_list(move || opal_crash::guard(|| with(&Operator::copy_unreadable)));
        }
        {
            let with = with.clone();
            model.on_check_again(move || {
                opal_crash::guard(|| {
                    with(&|o| o.after_library_change(opal_api::Rescan {}.into()));
                });
            });
        }
        let library = self.window.global::<crate::LibraryModel<'_>>();
        library.on_open_unreadable(move || opal_crash::guard(|| with(&Operator::open_unreadable)));
    }

    /// Opens the dialog on the files as the library last listed them.
    pub(super) fn open_unreadable(&self) {
        let issues = self
            .library
            .borrow()
            .info()
            .map_or_else(Vec::new, |info| info.unreadable);
        let model = self.window.global::<UnreadableModel<'_>>();
        model.set_selected(if issues.is_empty() { -1 } else { 0 });
        model.set_open(true);
        self.show_unreadable(&issues);
    }

    pub(super) fn close_unreadable(&self) {
        self.window.global::<UnreadableModel<'_>>().set_open(false);
    }

    /// Shows the library's files that can't be read, in the dialog.
    pub(super) fn show_unreadable(&self, issues: &[FileIssue]) {
        let model = self.window.global::<UnreadableModel<'_>>();
        model.set_heading(
            self.text
                .text_with(
                    "unreadable-heading",
                    &[("count", &issues.len().to_string())],
                )
                .into(),
        );
        let rows: Vec<TableRow> = issues
            .iter()
            .map(|issue| {
                let problem = crate::text::problem(&self.text, &issue.problem);
                TableRow {
                    cells: ModelRc::new(VecModel::from(vec![
                        SharedString::from(issue.path.as_str()),
                        SharedString::from(problem.as_str()),
                    ])),
                    tip: format!("{}\n{problem}", issue.path).into(),
                    ..TableRow::default()
                }
            })
            .collect();
        let chosen = model.get_selected();
        let count = i32::try_from(rows.len()).unwrap_or(i32::MAX);
        model.set_rows(ModelRc::new(VecModel::from(rows)));
        if chosen >= count {
            model.set_selected(count - 1);
        }
    }

    /// The chosen file's place in the library, else the first's.
    fn chosen_unreadable(&self) -> Option<String> {
        let model = self.window.global::<UnreadableModel<'_>>();
        let rows = model.get_rows();
        let at = usize::try_from(model.get_selected()).unwrap_or(0);
        rows.row_data(at)
            .or_else(|| rows.row_data(0))
            .and_then(|row| row.cells.row_data(0))
            .map(|path| path.to_string())
    }

    fn show_unreadable_file(&self) {
        if let Some(path) = self.chosen_unreadable() {
            self.dispatch(opal_api::ShowLibraryFiles { paths: vec![path] }.into());
        }
    }

    /// Move to trash… asks first.
    fn ask_trash_unreadable(&self) {
        let Some(path) = self.chosen_unreadable() else {
            return;
        };
        self.ask_question(
            Question::TrashUnreadable(path.clone()),
            &self.text.text("unreadable-trash-heading"),
            &self
                .text
                .text_with("unreadable-trash-body", &[("file", &path)]),
            &self.text.text("unreadable-trash-confirm"),
            &self.text.text("library-panel-cancel"),
        );
    }

    pub(super) fn trash_unreadable_now(&self, path: String) {
        self.after_library_change(opal_api::TrashUnreadableFiles { paths: vec![path] }.into());
    }

    /// Runs a command that changes which files can be read, then shows the
    /// library as it is now.
    fn after_library_change(&self, command: opal_api::Command) {
        let operator = self.rc();
        spawn(async move {
            match operator.core.dispatch(command).await {
                Ok(_) => operator.refresh_library().await,
                Err(error) => operator.show_error(&error),
            }
        });
    }

    /// Copy list: every file and its problem, a line each.
    fn copy_unreadable(&self) {
        let rows = self.window.global::<UnreadableModel<'_>>().get_rows();
        let list: Vec<String> = rows
            .iter()
            .map(|row| {
                row.cells
                    .iter()
                    .map(|cell| cell.to_string())
                    .collect::<Vec<_>>()
                    .join("\t")
            })
            .collect();
        let copied = arboard::Clipboard::new()
            .and_then(|mut clipboard| clipboard.set_text(list.join("\n")))
            .is_ok();
        if copied {
            self.show_message(&self.text.text("unreadable-copied"), false);
        }
    }
}
