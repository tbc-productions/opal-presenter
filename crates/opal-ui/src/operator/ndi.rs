//! Settings › Integrations › NDI: turning NDI on, and whether this
//! computer has the NDI runtime. NDI is off until it is turned on, and can
//! only be turned on once the runtime is found.

use opal_api::{NdiFrameRate, NdiResolution, NdiStream, OutputId};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::{Operator, spawn};
use crate::SettingsModel;

/// The sizes offered for a stream, in the list's order.
const RESOLUTIONS: [NdiResolution; 4] = [
    NdiResolution::Screen,
    NdiResolution::Hd720,
    NdiResolution::Hd1080,
    NdiResolution::Uhd2160,
];

/// The frame rates offered for a stream, in the list's order.
const FRAME_RATES: [(NdiFrameRate, &str); 6] = [
    (NdiFrameRate::Fps25, "25"),
    (NdiFrameRate::Fps29_97, "29.97"),
    (NdiFrameRate::Fps30, "30"),
    (NdiFrameRate::Fps50, "50"),
    (NdiFrameRate::Fps59_94, "59.94"),
    (NdiFrameRate::Fps60, "60"),
];

/// How long after a change to look again whether the streams are sent.
const STREAM_START: std::time::Duration = std::time::Duration::from_secs(1);

/// The streams, in the page's order: the audience, then the stage display.
fn stream_output(stream: usize) -> OutputId {
    if stream == 0 {
        OutputId::ndi_audience()
    } else {
        OutputId::ndi_stage()
    }
}

/// A stream's settings as the page shows them, to tell what changed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct StreamDraft {
    name: String,
    /// Its place in [`RESOLUTIONS`].
    resolution: i32,
    /// Its place in [`FRAME_RATES`].
    frame_rate: i32,
    transparent: bool,
    sound: bool,
}

impl StreamDraft {
    pub(super) fn from_settings(stream: &NdiStream) -> Self {
        let place = |found: Option<usize>| found.and_then(|i| i32::try_from(i).ok()).unwrap_or(0);
        Self {
            name: stream.name.clone(),
            resolution: place(RESOLUTIONS.iter().position(|r| *r == stream.resolution)),
            frame_rate: place(
                FRAME_RATES
                    .iter()
                    .position(|(r, _)| *r == stream.frame_rate),
            ),
            transparent: stream.transparent,
            sound: stream.sound,
        }
    }

    /// The command that changes `opened` to this, if anything changed. An
    /// empty name keeps the old one.
    pub(super) fn command(&self, stream: usize, opened: &Self) -> Option<opal_api::Command> {
        let name = self.name.trim();
        let name = (!name.is_empty() && name != opened.name).then(|| name.to_owned());
        let pick = |index: i32, before: i32| {
            (index != before)
                .then(|| usize::try_from(index).ok())
                .flatten()
        };
        let resolution =
            pick(self.resolution, opened.resolution).and_then(|i| RESOLUTIONS.get(i).copied());
        let frame_rate = pick(self.frame_rate, opened.frame_rate)
            .and_then(|i| FRAME_RATES.get(i).map(|(rate, _)| *rate));
        let transparent = (self.transparent != opened.transparent).then_some(self.transparent);
        let sound = (self.sound != opened.sound).then_some(self.sound);
        if name.is_none()
            && resolution.is_none()
            && frame_rate.is_none()
            && transparent.is_none()
            && sound.is_none()
        {
            return None;
        }
        Some(
            opal_api::SetNdiStream {
                output: Some(stream_output(stream)),
                on: None,
                name,
                resolution,
                frame_rate,
                transparent,
                sound,
            }
            .into(),
        )
    }
}

/// Shows the streams' settings in the page's fields.
pub(super) fn show_stream_drafts(model: &SettingsModel<'_>, drafts: &[StreamDraft; 2]) {
    let [audience, stage] = drafts;
    model.set_ndi_audience_name(audience.name.as_str().into());
    model.set_ndi_audience_resolution(audience.resolution);
    model.set_ndi_audience_frame_rate(audience.frame_rate);
    model.set_ndi_audience_transparent(audience.transparent);
    model.set_ndi_audience_sound(audience.sound);
    model.set_ndi_stage_name(stage.name.as_str().into());
    model.set_ndi_stage_resolution(stage.resolution);
    model.set_ndi_stage_frame_rate(stage.frame_rate);
    model.set_ndi_stage_transparent(stage.transparent);
    model.set_ndi_stage_sound(stage.sound);
}

/// The streams' settings as the page's fields show them now.
pub(super) fn stream_drafts(model: &SettingsModel<'_>) -> [StreamDraft; 2] {
    [
        StreamDraft {
            name: model.get_ndi_audience_name().to_string(),
            resolution: model.get_ndi_audience_resolution(),
            frame_rate: model.get_ndi_audience_frame_rate(),
            transparent: model.get_ndi_audience_transparent(),
            sound: model.get_ndi_audience_sound(),
        },
        StreamDraft {
            name: model.get_ndi_stage_name().to_string(),
            resolution: model.get_ndi_stage_resolution(),
            frame_rate: model.get_ndi_stage_frame_rate(),
            transparent: model.get_ndi_stage_transparent(),
            sound: model.get_ndi_stage_sound(),
        },
    ]
}

/// What other apps list this computer's NDI streams under: its name in
/// capitals, without a network domain.
fn computer_name() -> String {
    let name = gethostname::gethostname().to_string_lossy().into_owned();
    name.split('.').next().unwrap_or_default().to_uppercase()
}

/// Which system's way of getting GStreamer's NDI plugin to name: Linux
/// installs it apart from Opal.
/// Why NDI can't be used once the runtime is there: this copy can't play
/// video at all, or (on Linux) GStreamer's NDI plugin is missing, or
/// otherwise Opal's own copy of it is.
const SYSTEM: &str = if !opal_media::plays_media() {
    "no-video"
} else if cfg!(target_os = "linux") {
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
        model.set_ndi_check_text(t("settings-ndi-check"));
        model.set_ndi_download_text(t("settings-ndi-download"));
        let list = |items: Vec<SharedString>| ModelRc::new(VecModel::from(items));
        model.set_ndi_stream_headings(list(vec![
            t("settings-ndi-audience-stream"),
            t("settings-ndi-stage-stream"),
        ]));
        model.set_ndi_send_texts(list(vec![
            t("settings-ndi-send-audience"),
            t("settings-ndi-send-stage"),
        ]));
        model.set_ndi_computer(computer_name().into());
        model.set_ndi_name_label(t("settings-ndi-name"));
        model.set_ndi_resolution_label(t("settings-ndi-resolution"));
        model.set_ndi_frame_rate_label(t("settings-ndi-frame-rate"));
        model.set_ndi_transparent_text(t("settings-ndi-transparent"));
        model.set_ndi_transparent_detail(t("settings-ndi-transparent-detail"));
        model.set_ndi_sound_text(t("settings-ndi-sound"));
        model.set_ndi_sound_detail(t("settings-ndi-sound-detail"));
        model.set_ndi_resolutions(list(
            RESOLUTIONS
                .iter()
                .map(|resolution| match resolution.size() {
                    Some((width, height)) => format!("{width} × {height}").into(),
                    None => t("settings-ndi-same-as-screen"),
                })
                .collect(),
        ));
        model.set_ndi_frame_rates(list(
            FRAME_RATES.iter().map(|(_, text)| (*text).into()).collect(),
        ));
        let weak = self.this.clone();
        model.on_set_ndi_stream_on(move |stream, on| {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade() {
                    let stream = usize::try_from(stream).unwrap_or(0);
                    operator.dispatch(
                        opal_api::SetNdiStream {
                            output: Some(stream_output(stream)),
                            on: Some(on),
                            name: None,
                            resolution: None,
                            frame_rate: None,
                            transparent: None,
                            sound: None,
                        }
                        .into(),
                    );
                }
            });
        });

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
        self.connect_ndi_runtime();
    }

    /// The runtime's buttons: Check again and Download NDI runtime.
    fn connect_ndi_runtime(&self) {
        let model = self.window.global::<SettingsModel<'_>>();
        let weak = self.this.clone();
        model.on_check_ndi_runtime(move || {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade() {
                    operator.ask_ndi_status();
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
        let model = self.window.global::<SettingsModel<'_>>();
        model.set_ndi_on(settings.on);
        model.set_ndi_audience_on(settings.audience.on);
        model.set_ndi_stage_on(settings.stage.on);
        opal_media::ndi::set_on(settings.on);
        self.offer_ndi_feeds();
        self.refresh_ndi_status();
    }

    /// Asks whether the runtime is installed (`ndi.status`), and shows it.
    /// Looking can take a moment the first time, so it is done off the
    /// interface's thread.
    pub(super) fn refresh_ndi_status(&self) {
        self.ask_ndi_status();
        // A stream starts a moment after it is turned on: look again.
        let weak = self.this.clone();
        slint::Timer::single_shot(STREAM_START, move || {
            if let Some(operator) = weak.upgrade() {
                operator.ask_ndi_status();
            }
        });
    }

    fn ask_ndi_status(&self) {
        let operator = self.rc();
        spawn(async move {
            if let Ok(status) = operator.core.ask(opal_api::GetNdiStatus {}).await {
                operator.show_ndi_status(&status);
            }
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
        let sending = status.sending.contains(&OutputId::ndi_audience());
        if self.ndi_sending.replace(sending) != sending {
            self.show_blank();
        }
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
