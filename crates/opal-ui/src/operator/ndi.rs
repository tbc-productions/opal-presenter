//! Settings › Integrations › NDI: turning NDI on, and whether this
//! computer has the NDI runtime. NDI is off until it is turned on, and can
//! only be turned on once the runtime is found.

use slint::{ComponentHandle, SharedString};

use super::{Operator, spawn};
use crate::SettingsModel;

/// Which system's way of getting GStreamer's NDI plugin to name: Linux
/// installs it apart from Opal.
const SYSTEM: &str = if cfg!(target_os = "linux") {
    "linux"
} else {
    "other"
};

impl Operator {
    /// The page's words and callbacks.
    pub(super) fn connect_ndi(&self) {
        let model = self.window.global::<SettingsModel<'_>>();
        let t = |id: &str| -> SharedString { self.text.text(id).into() };
        model.set_ndi_heading(t("settings-ndi"));
        model.set_ndi_help(t("settings-ndi-help"));
        model.set_ndi_website_text(t("settings-ndi-website"));
        model.set_ndi_on_text(t("settings-ndi-on"));
        model.set_ndi_on_detail(t("settings-ndi-on-detail"));
        model.set_ndi_runtime_label(t("settings-ndi-runtime"));
        model.set_ndi_download_text(t("settings-ndi-download"));

        let weak = self.this.clone();
        model.on_set_ndi_on(move |on| {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade() {
                    operator.set_integration_on(super::integrations::NDI_PAGE, on);
                }
            });
        });
        let weak = self.this.clone();
        model.on_open_ndi_website(move || {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade() {
                    operator.dispatch(
                        opal_api::OpenNdiWebsite {
                            page: opal_api::NdiPage::About,
                        }
                        .into(),
                    );
                }
            });
        });
        let weak = self.this.clone();
        model.on_download_ndi_runtime(move || {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade() {
                    operator.dispatch(
                        opal_api::OpenNdiWebsite {
                            page: opal_api::NdiPage::Runtime,
                        }
                        .into(),
                    );
                }
            });
        });
    }

    /// Shows whether NDI is on, then asks whether the runtime is there.
    pub(super) fn show_ndi(&self, settings: &opal_api::NdiSettings) {
        self.window
            .global::<SettingsModel<'_>>()
            .set_ndi_on(settings.on);
        opal_media::ndi::set_on(settings.on);
        self.offer_ndi_feeds();
        self.refresh_ndi_status();
    }

    /// Asks whether the runtime is installed (`ndi.status`), and shows it.
    /// Looking can take a moment the first time, so it is done off the
    /// interface's thread.
    pub(super) fn refresh_ndi_status(&self) {
        let operator = self.rc();
        spawn(async move {
            let Ok(status) = operator.core.ask(opal_api::GetNdiStatus {}).await else {
                return;
            };
            operator.show_ndi_status(&status);
        });
    }

    /// After `settings.set_ndi` from anywhere (an assistant, an import):
    /// the switch and the table follow.
    pub(super) fn ndi_settings_changed(&self) {
        let operator = self.rc();
        spawn(async move {
            if let Ok(settings) = operator.core.ask(opal_api::GetSettings {}).await {
                operator.show_ndi(&settings.ndi);
                operator.show_integrations();
            }
        });
    }

    fn show_ndi_status(&self, status: &opal_api::NdiStatus) {
        let model = self.window.global::<SettingsModel<'_>>();
        let text = &self.text;
        model.set_ndi_ready(status.ready);
        model.set_ndi_runtime(
            status
                .runtime
                .as_ref()
                .map_or_else(String::new, |version| {
                    text.text_with("settings-ndi-runtime-version", &[("version", version)])
                })
                .into(),
        );
        let (problem, detail) = match (&status.runtime, status.ready) {
            (None, _) => (
                text.text("settings-ndi-no-runtime"),
                text.text("settings-ndi-no-runtime-detail"),
            ),
            (Some(_), false) => (
                text.text("settings-ndi-unavailable"),
                text.text_with("settings-ndi-unavailable-detail", &[("system", SYSTEM)]),
            ),
            (Some(_), true) => (String::new(), String::new()),
        };
        model.set_ndi_problem(problem.into());
        model.set_ndi_problem_detail(detail.into());
    }
}
