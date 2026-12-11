//! The CCLI usage report (library menu › CCLI report…): the songs with CCLI
//! numbers shown on this computer between two days (`ccli.usage_report`),
//! saved as a CSV file for the licence report (`ccli.export_usage`).

use opal_api::{CcliUsage, CcliUsageReport, ExportCcliUsage};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::{Operator, spawn};
use crate::{CcliModel, TableColumn, TableRow, pickers, text};

impl Operator {
    pub(super) fn set_ccli_texts(&self) {
        let t = |id: &str| SharedString::from(self.text.text(id));
        let model = self.window.global::<CcliModel<'_>>();
        model.set_dialog_label(t("ccli-dialog"));
        model.set_heading(t("ccli-heading"));
        model.set_ok_text(t("service-properties-ok"));
        model.set_cancel_text(t("library-panel-cancel"));
        model.set_table_label(t("ccli-dialog"));
        model.set_columns(ModelRc::new(VecModel::from(vec![
            column(t("ccli-column-song"), 0.0, false, 3),
            column(t("ccli-column-number"), 120.0, false, 1),
            column(t("ccli-column-authors"), 220.0, false, 1),
            TableColumn {
                editable: true,
                ..column(t("ccli-column-uses"), 80.0, true, 0)
            },
        ])));
        model.set_widths(ModelRc::new(VecModel::from(vec![0.0_f32; 4])));
        model.set_first_label(t("ccli-first-day"));
        model.set_last_label(t("ccli-last-day"));
        model.set_first_placeholder(t("ccli-first-placeholder"));
        model.set_last_placeholder(t("ccli-last-placeholder"));
        model.set_empty_text(t("ccli-empty"));
        model.set_export_text(t("ccli-export"));
        model.set_tracking_text(t("ccli-tracking"));
        model.set_delete_label(t("ccli-delete-label"));
        model.set_delete_placeholder(t("ccli-first-placeholder"));
        model.set_delete_text(t("ccli-delete"));
        model.set_delete_older_text(t("ccli-delete-older"));
    }

    pub(super) fn connect_ccli(&self) {
        let weak = self.this.clone();
        let with = move |f: &dyn Fn(&Operator)| {
            if let Some(operator) = weak.upgrade() {
                f(&operator);
            }
        };
        let model = self.window.global::<CcliModel<'_>>();
        {
            let with = with.clone();
            model.on_close(move || {
                opal_crash::guard(|| {
                    with(&|o| o.window.global::<CcliModel<'_>>().set_open(false));
                });
            });
        }
        {
            let with = with.clone();
            model.on_accepted(move || opal_crash::guard(|| with(&Operator::ccli_accepted)));
        }
        {
            let with = with.clone();
            model.on_times_edited(move |row, typed| {
                opal_crash::guard(|| {
                    with(&|o| o.ccli_times_edited(row, &typed));
                });
            });
        }
        {
            let with = with.clone();
            model.on_show(move || opal_crash::guard(|| with(&Operator::load_ccli)));
        }
        {
            let with = with.clone();
            model.on_export(move || opal_crash::guard(|| with(&Operator::export_ccli)));
        }
        {
            let with = with.clone();
            model.on_delete(move || opal_crash::guard(|| with(&Operator::delete_usage)));
        }
    }

    /// Opens the report for everything logged so far.
    pub(super) fn open_ccli(&self) {
        let model = self.window.global::<CcliModel<'_>>();
        model.set_open(true);
        model.set_delete_before(slint::SharedString::new());
        let operator = self.rc();
        spawn(async move {
            if let Ok(settings) = operator.core.ask(opal_api::GetSettings {}).await {
                operator.ccli_tracking.set(!settings.usage_off);
                operator
                    .window
                    .global::<CcliModel<'_>>()
                    .set_tracking(!settings.usage_off);
            }
        });
        self.load_ccli();
    }

    /// A song's times were typed: a whole number, or it goes back to what
    /// it was. It is what Save as CSV… reports; 0 leaves the song out.
    fn ccli_times_edited(&self, row: i32, typed: &str) {
        use slint::Model;
        let model = self.window.global::<CcliModel<'_>>();
        let rows = model.get_rows();
        let Some(index) = usize::try_from(row).ok() else {
            return;
        };
        let Some(mut found) = rows.row_data(index) else {
            return;
        };
        let mut cells: Vec<SharedString> = found.cells.iter().collect();
        if let (Some(cell), Ok(times)) = (cells.get_mut(3), typed.trim().parse::<usize>()) {
            *cell = times.to_string().into();
        }
        found.cells = ModelRc::new(VecModel::from(cells));
        rows.set_row_data(index, found);
    }

    /// The times shown in the table, by CCLI number, as Save as CSV…
    /// reports them.
    fn ccli_times(&self) -> Vec<opal_api::CcliTimes> {
        use slint::Model;
        self.window
            .global::<CcliModel<'_>>()
            .get_rows()
            .iter()
            .filter_map(|row| {
                let ccli = row.cells.row_data(1)?.to_string();
                let times = row.cells.row_data(3)?.parse().ok()?;
                Some(opal_api::CcliTimes { ccli, times })
            })
            .collect()
    }

    /// OK: keeps the log setting if it changed, and closes.
    fn ccli_accepted(&self) {
        let model = self.window.global::<CcliModel<'_>>();
        let on = model.get_tracking();
        if on != self.ccli_tracking.get() {
            self.dispatch(opal_api::SetUsageTracking { on: Some(on) }.into());
        }
        model.set_open(false);
    }

    /// Deletes the log's entries before the day typed, then shows the
    /// report again.
    fn delete_usage(&self) {
        let before = self
            .window
            .global::<CcliModel<'_>>()
            .get_delete_before()
            .trim()
            .to_owned();
        let operator = self.rc();
        spawn(async move {
            match operator
                .core
                .dispatch(opal_api::DeleteUsage { before })
                .await
            {
                Ok(_) => operator.load_ccli(),
                Err(error) => operator.show_error(&error),
            }
        });
    }

    /// The days asked for, empty ones as null.
    fn ccli_days(&self) -> (Option<String>, Option<String>) {
        let model = self.window.global::<CcliModel<'_>>();
        let day = |text: SharedString| {
            let text = text.trim().to_owned();
            (!text.is_empty()).then_some(text)
        };
        (day(model.get_first_day()), day(model.get_last_day()))
    }

    fn load_ccli(&self) {
        let (first_day, last_day) = self.ccli_days();
        let operator = self.rc();
        let core = self.core.clone();
        spawn(async move {
            let report = core
                .ask(CcliUsageReport {
                    first_day,
                    last_day,
                })
                .await;
            let model = operator.window.global::<CcliModel<'_>>();
            match report {
                Ok(report) => {
                    model.set_problem(SharedString::new());
                    operator.show_ccli(&report);
                }
                Err(error) => {
                    model.set_problem(text::error(&operator.text, &error).into());
                }
            }
        });
    }

    fn show_ccli(&self, report: &CcliUsage) {
        let text = &self.text;
        let model = self.window.global::<CcliModel<'_>>();
        model.set_licence(
            report
                .licence
                .as_deref()
                .map_or_else(
                    || text.text("ccli-no-licence"),
                    |licence| text.text_with("ccli-licence", &[("licence", licence)]),
                )
                .into(),
        );
        let uses: usize = report.songs.iter().map(|song| song.times).sum();
        model.set_summary(
            text.text_with(
                "ccli-summary",
                &[
                    ("songs", &report.songs.len().to_string()),
                    ("uses", &uses.to_string()),
                ],
            )
            .into(),
        );
        let rows: Vec<TableRow> = report
            .songs
            .iter()
            .map(|song| TableRow {
                cells: ModelRc::new(VecModel::from(vec![
                    SharedString::from(song.title.as_str()),
                    SharedString::from(song.ccli.as_str()),
                    SharedString::from(song.authors.join(", ")),
                    SharedString::from(song.times.to_string()),
                ])),
                children: ModelRc::default(),
                open: false,
                ..TableRow::default()
            })
            .collect();
        model.set_rows(ModelRc::new(VecModel::from(rows)));
    }

    /// Asks where to save the report, then writes it.
    fn export_ccli(&self) {
        let (first_day, last_day) = self.ccli_days();
        let times = self.ccli_times();
        let operator = self.rc();
        spawn(async move {
            let text = &operator.text;
            let name = format!(
                "ccli-report-{}.csv",
                last_day.as_deref().unwrap_or("to-today")
            );
            let Some(path) = pickers::save_file(
                &operator.window,
                &text.text("ccli-export-title"),
                &text.text("ccli-export-kind"),
                &["csv"],
                &name,
            )
            .await
            else {
                return;
            };
            let exported = operator
                .core
                .dispatch(ExportCcliUsage {
                    path: path.to_string_lossy().into_owned(),
                    first_day,
                    last_day,
                    times,
                })
                .await;
            match exported {
                Ok(_) => {
                    let file = path
                        .file_name()
                        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                    operator
                        .show_message(&text.text_with("ccli-exported", &[("file", &file)]), false);
                }
                Err(error) => operator.show_error(&error),
            }
        });
    }
}

/// A table column.
pub(super) fn column(title: SharedString, width: f32, right: bool, tone: i32) -> TableColumn {
    TableColumn {
        title,
        width,
        right,
        tone,
        editable: false,
    }
}
