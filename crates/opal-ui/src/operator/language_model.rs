//! Settings › Language model: the optional language model that tidies
//! imported songs. It is off until someone turns it on, and nothing is
//! downloaded until they choose Download. The switch, model, instructions
//! and separator are part of the Settings draft (`settings.set_language_model`
//! on OK); Download, Cancel and Remove act at once
//! (`language_model.download`, `.cancel`, `.remove`).

use opal_api::{CopyrightSeparator, Event, LanguageModelSettings, LanguageModelStatus};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::{Operator, spawn};
use crate::SettingsModel;
use crate::pickers;

/// What the operator window knows of the language model, for the sparkle
/// on commands that use it.
#[derive(Debug, Default)]
pub(super) struct LanguageView {
    /// Whether it is turned on.
    pub on: bool,
    /// Whether it is turned on and ready to run.
    pub ready: bool,
}

/// Fluent's marks around a placeable, which don't belong in text people
/// edit.
fn without_isolation(text: &str) -> String {
    text.replace(['\u{2068}', '\u{2069}'], "")
}

/// `bytes` as people read a download's size: "2.5 GB", "24 MB".
pub(super) fn size(text: &opal_i18n::Localiser, bytes: u64) -> String {
    #[allow(
        clippy::cast_precision_loss,
        reason = "a size shown to one decimal place"
    )]
    let bytes = bytes as f64;
    if bytes >= 1e9 {
        text.text_with(
            "size-gigabytes",
            &[("size", &format!("{:.1}", bytes / 1e9))],
        )
    } else {
        let megabytes = (bytes / 1e6).ceil().max(1.0);
        text.text_with("size-megabytes", &[("size", &format!("{megabytes:.0}"))])
    }
}

/// The settings a draft on the page stands for: `instructions` as typed.
pub(super) fn draft_settings(model: &SettingsModel<'_>) -> LanguageModelSettings {
    let file = model.get_lm_custom_file().to_string();
    LanguageModelSettings {
        on: model.get_lm_on(),
        custom_file: (model.get_lm_model() == 1 && !file.trim().is_empty()).then_some(file),
        instructions: Some(model.get_lm_instructions().to_string()),
        copyright_separator: if model.get_lm_separator() == 1 {
            CopyrightSeparator::Bar
        } else {
            CopyrightSeparator::AsWritten
        },
    }
}

impl Operator {
    /// The default instructions, with `{language}` where Opal's language
    /// goes.
    pub(super) fn default_instructions(&self) -> String {
        without_isolation(
            &self
                .text
                .text_with("language-model-instructions", &[("language", "{language}")]),
        )
    }

    pub(super) fn set_language_model_texts(&self) {
        let model = self.window.global::<SettingsModel<'_>>();
        let t = |key: &str| SharedString::from(self.text.text(key));
        model.set_lm_heading(t("settings-page-language-model"));
        model.set_lm_use_text(t("language-model-use"));
        model.set_lm_use_help(t("language-model-use-help"));
        model.set_lm_model_label(t("language-model-model"));
        model.set_lm_models(ModelRc::new(VecModel::from(vec![
            SharedString::from("Phi-4-mini"),
            t("language-model-custom"),
        ])));
        model.set_lm_choose_text(t("language-model-choose"));
        model.set_lm_download_text(t("language-model-download"));
        model.set_lm_cancel_text(t("language-model-cancel"));
        model.set_lm_remove_text(t("language-model-remove"));
        model.set_lm_import_heading(t("language-model-import-song"));
        model.set_lm_instructions_label(t("language-model-instructions-label"));
        model.set_lm_reset_text(t("language-model-reset"));
        model.set_lm_spelling_label(t("language-model-spelling"));
        model.set_lm_spelling_help(t("language-model-spelling-help"));
        model.set_lm_separator_label(t("language-model-separator"));
        model.set_lm_separators(ModelRc::new(VecModel::from(vec![
            t("language-model-separator-as-written"),
            t("language-model-separator-bar"),
        ])));
        model.set_lm_language(t("language-model-language"));
        model.set_lm_default_instructions(self.default_instructions().into());
    }

    pub(super) fn connect_language_model(&self) {
        let model = self.window.global::<SettingsModel<'_>>();
        let weak = self.this.clone();
        let with = move |f: &dyn Fn(&Operator)| {
            if let Some(operator) = weak.upgrade() {
                f(&operator);
            }
        };
        {
            let with = with.clone();
            model.on_lm_model_chosen(move |_| {
                opal_crash::guard(|| with(&Operator::refresh_language_status));
            });
        }
        {
            let with = with.clone();
            model.on_lm_choose_file(move || {
                opal_crash::guard(|| with(&Operator::choose_language_model_file));
            });
        }
        {
            let with = with.clone();
            model.on_lm_download(move || {
                opal_crash::guard(|| with(&Operator::download_language_model));
            });
        }
        {
            let with = with.clone();
            model.on_lm_cancel(move || {
                opal_crash::guard(|| {
                    with(&|o| o.dispatch(opal_api::CancelLanguageModel {}.into()));
                });
            });
        }
        model.on_lm_remove(move || {
            opal_crash::guard(|| {
                with(&|o| o.dispatch(opal_api::RemoveLanguageModel {}.into()));
            });
        });
    }

    /// Puts `settings` on the page, as the draft.
    pub(super) fn show_language_settings(&self, settings: &LanguageModelSettings) {
        let model = self.window.global::<SettingsModel<'_>>();
        model.set_lm_on(settings.on);
        model.set_lm_model(i32::from(settings.custom_file.is_some()));
        let file = settings.custom_file.clone().unwrap_or_default();
        model.set_lm_custom_name(file_name(&file).into());
        model.set_lm_custom_file(file.into());
        model.set_lm_instructions(
            settings
                .instructions
                .clone()
                .unwrap_or_else(|| self.default_instructions())
                .into(),
        );
        model.set_lm_separator(i32::from(
            settings.copyright_separator == CopyrightSeparator::Bar,
        ));
        self.refresh_language_status();
    }

    /// Asks how the model chosen on the page stands, and shows it.
    pub(super) fn refresh_language_status(&self) {
        let operator = self.rc();
        spawn(async move {
            let model = operator.window.global::<SettingsModel<'_>>();
            let choice = if model.get_lm_model() == 1 {
                let file = model.get_lm_custom_file().to_string();
                if file.is_empty() {
                    model.set_lm_status(operator.text.text("language-model-no-file").into());
                    model.set_lm_problem(false);
                    model.set_lm_can_download(false);
                    model.set_lm_can_remove(false);
                    return;
                }
                file
            } else {
                "built-in".to_owned()
            };
            if let Ok(status) = operator
                .core
                .ask(opal_api::GetLanguageModelStatus {
                    model: Some(choice),
                })
                .await
            {
                operator.show_language_status(&status);
            }
        });
    }

    fn show_language_status(&self, status: &LanguageModelStatus) {
        let model = self.window.global::<SettingsModel<'_>>();
        let text = &self.text;
        let custom = model.get_lm_model() == 1;
        if let Some((done, total)) = status.downloading {
            model.set_lm_downloading(true);
            #[allow(clippy::cast_precision_loss, reason = "a fraction for a bar")]
            let fraction = if total == 0 {
                0.0
            } else {
                done as f32 / total as f32
            };
            model.set_lm_progress(fraction);
            model.set_lm_progress_text(
                text.text_with(
                    "language-model-downloading",
                    &[("done", &size(text, done)), ("total", &size(text, total))],
                )
                .into(),
            );
            return;
        }
        model.set_lm_downloading(false);
        let (status_text, problem) = if let Some(problem) = &status.problem {
            let key = if custom {
                "language-model-file-problem"
            } else {
                "language-model-problem"
            };
            (text.text_with(key, &[("problem", problem)]), true)
        } else if status.ready {
            let bytes = status.bytes.map_or_default(|bytes| size(text, bytes));
            let words = match &status.same_as {
                Some(same) => text.text_with(
                    "language-model-ready-same-as",
                    &[("size", &bytes), ("model", same)],
                ),
                None => text.text_with("language-model-ready", &[("size", &bytes)]),
            };
            (words, false)
        } else if custom {
            (
                text.text_with(
                    "language-model-runner-download",
                    &[("size", &size(text, status.download_bytes))],
                ),
                false,
            )
        } else {
            (
                text.text_with(
                    "language-model-to-download",
                    &[("size", &size(text, status.download_bytes))],
                ),
                false,
            )
        };
        model.set_lm_status(status_text.into());
        model.set_lm_problem(problem);
        model.set_lm_can_download(status.problem.is_none() && status.download_bytes > 0);
        model.set_lm_can_remove(!custom && status.file.is_some());
    }

    fn choose_language_model_file(&self) {
        let operator = self.rc();
        spawn(async move {
            let text = &operator.text;
            let Some(path) = pickers::open_file(
                &operator.window,
                &text.text("language-model-choose-title"),
                &text.text("language-model-file-kind"),
                &["gguf"],
            )
            .await
            else {
                return;
            };
            let model = operator.window.global::<SettingsModel<'_>>();
            let path = path.to_string_lossy().into_owned();
            model.set_lm_custom_name(file_name(&path).into());
            model.set_lm_custom_file(path.into());
            operator.refresh_language_status();
        });
    }

    /// Downloads what the model chosen on the page needs. Choosing the
    /// built-in model and downloading it is a choice made: it is kept
    /// even if Settings is then cancelled.
    fn download_language_model(&self) {
        let operator = self.rc();
        spawn(async move {
            let model = operator.window.global::<SettingsModel<'_>>();
            let draft = draft_settings(&model);
            let saved = operator.core.ask(opal_api::GetSettings {}).await.ok();
            if let Some(saved) = saved.map(|settings| settings.language_model)
                && saved.custom_file != draft.custom_file
            {
                let change = opal_api::SetLanguageModel {
                    on: saved.on,
                    custom_file: draft.custom_file.clone(),
                    instructions: saved.instructions,
                    copyright_separator: saved.copyright_separator,
                };
                if let Err(error) = operator.core.dispatch(change).await {
                    operator.show_error(&error);
                    return;
                }
            }
            model.set_lm_downloading(true);
            model.set_lm_progress(0.0);
            model.set_lm_progress_text(SharedString::new());
            if let Err(error) = operator
                .core
                .dispatch(opal_api::DownloadLanguageModel {})
                .await
            {
                operator.show_error(&error);
            }
            operator.refresh_language_status();
        });
    }

    /// The command OK runs for the page, if anything on it changed.
    pub(super) fn language_model_change(
        &self,
        opened: &LanguageModelSettings,
    ) -> Option<opal_api::Command> {
        let model = self.window.global::<SettingsModel<'_>>();
        let draft = draft_settings(&model);
        if &draft == opened {
            return None;
        }
        let default = self.default_instructions();
        let instructions = draft
            .instructions
            .filter(|text| text.trim() != default.trim() && !text.trim().is_empty());
        Some(
            opal_api::SetLanguageModel {
                on: draft.on,
                custom_file: draft.custom_file,
                instructions,
                copyright_separator: draft.copyright_separator,
            }
            .into(),
        )
    }

    /// The draft as the page opened with it.
    pub(super) fn opened_language_settings(
        &self,
        settings: &LanguageModelSettings,
    ) -> LanguageModelSettings {
        LanguageModelSettings {
            instructions: Some(
                settings
                    .instructions
                    .clone()
                    .unwrap_or_else(|| self.default_instructions()),
            ),
            ..settings.clone()
        }
    }

    /// Follows the language model's events: the page, and the sparkle on
    /// the commands that use it.
    pub(super) fn language_model_event(&self, event: &Event) {
        match event {
            Event::LanguageModelChanged { settings } => {
                self.language.borrow_mut().on = settings.on;
                self.refresh_language_ready();
            }
            Event::LanguageModelStatusChanged { status } => {
                {
                    let mut view = self.language.borrow_mut();
                    view.ready = view.on && status.ready;
                }
                self.show_language_ready();
                if self.window.global::<SettingsModel<'_>>().get_open() {
                    if status.downloading.is_some() {
                        self.show_language_status(status);
                    } else {
                        self.refresh_language_status();
                    }
                }
            }
            _ => {}
        }
    }

    /// Learns whether the language model is on and ready, at start and
    /// once its settings change.
    pub(super) fn refresh_language_ready(&self) {
        let operator = self.rc();
        spawn(async move {
            let on = match operator.core.ask(opal_api::GetSettings {}).await {
                Ok(settings) => settings.language_model.on,
                Err(_) => return,
            };
            let ready = on
                && operator
                    .core
                    .ask(opal_api::GetLanguageModelStatus { model: None })
                    .await
                    .is_ok_and(|status| status.ready);
            *operator.language.borrow_mut() = LanguageView { on, ready };
            operator.show_language_ready();
        });
    }

    /// The sparkle on Import song, while the model is on and ready.
    fn show_language_ready(&self) {
        let ready = self.language.borrow().ready;
        self.window
            .global::<crate::MainMenu<'_>>()
            .set_language_model_ready(ready);
        self.editor_window
            .global::<crate::EditorModel<'_>>()
            .set_language_model_ready(ready);
    }
}

/// A path's file name, without its folders.
fn file_name(path: &str) -> String {
    std::path::Path::new(path).file_name().map_or_else(
        || path.to_owned(),
        |name| name.to_string_lossy().into_owned(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_read_as_people_expect() {
        let text = crate::text::localiser();
        assert_eq!(size(&text, 2_491_874_272), "2.5 GB");
        assert_eq!(size(&text, 17_079_039), "18 MB");
        assert_eq!(size(&text, 10), "1 MB");
    }
}
