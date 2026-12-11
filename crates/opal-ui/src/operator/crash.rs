//! What went wrong when a bug stopped something: a panic Opal caught and
//! kept running after (`opal_crash::guard`), shown as it happens, and the
//! reports nobody has seen yet, shown at start (`app.crash_reports`).
//! Showing a report's file is `app.show_crash_report`; closing the dialog
//! after start dismisses what it showed (`app.dismiss_crash_reports`).

use std::time::Duration;

use opal_api::{DismissCrashReports, ListCrashReports, ShowCrashReport};
use slint::{ComponentHandle, SharedString};

use super::{Operator, spawn};
use crate::CrashModel;

/// Finder on macOS, File Explorer on Windows, the file manager elsewhere.
const SYSTEM: &str = if cfg!(target_os = "macos") {
    "macos"
} else if cfg!(target_os = "windows") {
    "windows"
} else {
    "other"
};

/// The report showing.
#[derive(Default)]
pub(super) struct CrashView {
    /// The report whose file Show in Finder shows; empty for none.
    shown: String,
    /// Whether closing the dialog dismisses the reports: those found at
    /// start.
    dismiss: bool,
}

/// What the dialog shows: a heading and body, then one report.
struct Shown {
    heading: String,
    body: String,
    details: String,
    /// The report's id, when it has a file.
    id: Option<String>,
    dismiss: bool,
}

impl Operator {
    pub(super) fn connect_crash(&self) {
        let t = |id: &str| SharedString::from(self.text.text(id));
        let model = self.window.global::<CrashModel<'_>>();
        model.set_details_label(t("crash-details"));
        model.set_copy_text(t("crash-copy"));
        model.set_copied_text(t("crash-copied"));
        model.set_show_text(
            self.text
                .text_with("crash-show", &[("system", SYSTEM)])
                .into(),
        );
        model.set_close_text(t("crash-close"));

        let weak = self.this.clone();
        model.on_show_report(move || {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade() {
                    let id = operator.crash.borrow().shown.clone();
                    if !id.is_empty() {
                        operator.dispatch(ShowCrashReport { id }.into());
                    }
                }
            });
        });
        let weak = self.this.clone();
        model.on_closed(move || {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade() {
                    operator.close_crash();
                }
            });
        });

        // A panic caught on this thread is shown once whatever was running
        // has finished unwinding, outside its borrows.
        let weak = self.this.clone();
        opal_crash::on_caught(move |report| {
            let weak = weak.clone();
            slint::Timer::single_shot(Duration::ZERO, move || {
                opal_crash::guard(|| {
                    if let Some(operator) = weak.upgrade() {
                        operator.show_caught(report);
                    }
                });
            });
        });
    }

    /// Shows a panic caught just now. While a report is showing, it stays:
    /// the first problem is the one that matters, and one that repeats
    /// (every frame, say) mustn't keep reopening the dialog.
    fn show_caught(&self, report: opal_crash::Report) {
        if self.window.global::<CrashModel<'_>>().get_open() {
            return;
        }
        let has_file = report.path.is_some() && !report.id.is_empty();
        self.show_crash(Shown {
            heading: self.text.text("crash-caught-heading"),
            body: self.text.text("crash-caught-body"),
            details: report.text,
            id: has_file.then_some(report.id),
            dismiss: false,
        });
    }

    /// Shows the reports nobody has seen, if there are any: the newest,
    /// and how many there are.
    pub fn show_unread_crash_reports(&self) {
        let operator = self.rc();
        spawn(async move {
            let Ok(list) = operator.core.ask(ListCrashReports {}).await else {
                return;
            };
            // Help › Crash reports… shows while there are some to read.
            operator
                .window
                .global::<crate::MainMenu<'_>>()
                .set_has_crash_reports(!list.reports.is_empty());
            let Some(newest) = list.reports.first() else {
                return;
            };
            if operator.window.global::<CrashModel<'_>>().get_open() {
                return;
            }
            let count = list.reports.len().to_string();
            let count = [("count", count.as_str())];
            operator.show_crash(Shown {
                heading: operator.text.text("crash-earlier-heading"),
                body: operator.text.text_with("crash-earlier-body", &count),
                details: newest.details.clone(),
                id: Some(newest.id.clone()),
                dismiss: true,
            });
        });
    }

    fn show_crash(&self, shown: Shown) {
        let model = self.window.global::<CrashModel<'_>>();
        model.set_heading(shown.heading.into());
        model.set_body(shown.body.into());
        model.set_details(shown.details.into());
        model.set_can_show(shown.id.is_some());
        *self.crash.borrow_mut() = CrashView {
            shown: shown.id.unwrap_or_default(),
            dismiss: shown.dismiss,
        };
        model.set_open(true);
        // It may have happened in the editor, over this window.
        self.bring_to_front();
    }

    fn close_crash(&self) {
        self.window.global::<CrashModel<'_>>().set_open(false);
        if std::mem::take(&mut self.crash.borrow_mut().dismiss) {
            self.window
                .global::<crate::MainMenu<'_>>()
                .set_has_crash_reports(false);
            self.dispatch(DismissCrashReports {}.into());
        }
    }
}
