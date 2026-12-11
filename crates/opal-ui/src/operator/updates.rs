//! Checking for a newer version of Opal (`app.check_for_updates`): from
//! About Opal Presenter, from Help › Check for updates…, and once a few
//! seconds after start when Settings › General says to. Nothing is
//! downloaded; the download link opens the release's page in the browser
//! (`app.open_download_page`).

use std::time::Duration;

use opal_api::{ApiError, CheckForUpdates, OpenDownloadPage, UpdateCheck};
use slint::{ComponentHandle, SharedString};

use super::{Operator, spawn};
use crate::{AboutModel, InfoSeverity};

/// How long after start the check waits, so it doesn't compete with
/// opening the library and service.
const START_DELAY: Duration = Duration::from_secs(5);

impl Operator {
    /// Connects the About dialog's check and download link.
    pub(super) fn connect_updates(&self) {
        let about = self.window.global::<AboutModel<'_>>();
        let weak = self.this.clone();
        about.on_check(move || {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade() {
                    operator.check_for_updates();
                }
            });
        });
        let weak = self.this.clone();
        about.on_download(move || {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade() {
                    operator.dispatch(OpenDownloadPage {}.into());
                }
            });
        });
    }

    /// Help › Check for updates…: About Opal Presenter, checking.
    pub(super) fn open_update_check(&self) {
        self.open_about();
        self.check_for_updates();
    }

    /// Asks for the newest version and shows what was found in the About
    /// dialog.
    fn check_for_updates(&self) {
        let about = self.window.global::<AboutModel<'_>>();
        if about.get_checking() {
            return;
        }
        about.set_checking(true);
        self.show_update(
            &self.text.text("about-checking"),
            InfoSeverity::Informational,
            false,
        );
        let operator = self.rc();
        spawn(async move {
            let result = operator.core.ask(CheckForUpdates {}).await;
            operator
                .window
                .global::<AboutModel<'_>>()
                .set_checking(false);
            match result {
                Ok(check) => operator.show_update_found(&check),
                Err(error) => {
                    let message = match error {
                        ApiError::UpdateCheckFailed { .. } => {
                            operator.text.text("about-check-failed")
                        }
                        other => crate::text::error(&operator.text, &other),
                    };
                    operator.show_update(&message, InfoSeverity::Error, false);
                }
            }
        });
    }

    /// Checks once, a few seconds after start, if Settings › General says
    /// to. Only a newer version is mentioned: in the status bar, with a
    /// link to its download page. Being up to date, offline or unable to
    /// check says nothing.
    pub(super) fn check_for_updates_at_start(&self) {
        let weak = self.this.clone();
        slint::Timer::single_shot(START_DELAY, move || {
            opal_crash::guard(|| {
                let Some(operator) = weak.upgrade() else {
                    return;
                };
                let operator = operator.rc();
                spawn(async move {
                    let on = operator
                        .core
                        .ask(opal_api::GetSettings {})
                        .await
                        .is_ok_and(|settings| settings.general.check_for_updates);
                    if !on {
                        return;
                    }
                    let Ok(check) = operator.core.ask(CheckForUpdates {}).await else {
                        return;
                    };
                    if !check.newer {
                        return;
                    }
                    // About shows it too, if opened later.
                    operator.show_update_found(&check);
                    let text = &operator.text;
                    operator.show_message_with_action(
                        &text.text_with("update-available", &[("version", &check.latest)]),
                        &text.text("update-download"),
                        OpenDownloadPage {}.into(),
                    );
                });
            });
        });
    }

    /// Shows what a check found in the About dialog.
    fn show_update_found(&self, check: &UpdateCheck) {
        if check.newer {
            self.show_update(
                &self
                    .text
                    .text_with("about-newer", &[("version", &check.latest)]),
                InfoSeverity::Informational,
                true,
            );
        } else {
            self.show_update(
                &self.text.text("about-up-to-date"),
                InfoSeverity::Success,
                false,
            );
        }
    }

    /// Puts `text` under the About dialog's licence, with the link to the
    /// download page when `download`.
    fn show_update(&self, text: &str, severity: InfoSeverity, download: bool) {
        let about = self.window.global::<AboutModel<'_>>();
        about.set_update_text(text.into());
        about.set_update_severity(severity);
        about.set_update_action(if download {
            self.text.text("about-download").into()
        } else {
            SharedString::new()
        });
    }
}
