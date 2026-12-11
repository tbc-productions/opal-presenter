//! Import song (`library.prepare_song`) and the optional language model
//! (`language_model.*`). Reading documents, downloads and the model all
//! take a while, so they happen here, off the actor.

use std::path::PathBuf;
use std::sync::Arc;

use opal_api::{
    ApiError, CopyrightSeparator, Event, LanguageModelSettings, LanguageModelStatus, SongDraft,
};
use opal_import::document::DocumentKind;

use super::{CoreHandle, Message};

thread_local! {
    /// The language model's default instructions, in the interface's
    /// language.
    static TEXT: Option<opal_i18n::Localiser> = opal_i18n::Localiser::new(
        opal_i18n::DEFAULT_LOCALE,
        &[include_str!("../../../../i18n/en-AU/language-model.ftl")],
    )
    .ok();
}

/// Fluent's marks around a placeable, which aren't wanted in a prompt.
fn without_isolation(text: &str) -> String {
    text.replace(['\u{2068}', '\u{2069}'], "")
}

/// The language model's default instructions, with `{language}` where the
/// language goes, as people see and edit them.
#[must_use]
pub fn default_instructions() -> String {
    TEXT.with(|text| {
        text.as_ref().map_or_else(String::new, |text| {
            without_isolation(
                &text.text_with("language-model-instructions", &[("language", "{language}")]),
            )
        })
    })
}

/// `instructions` (or the default) with the interface's language filled
/// in.
fn instructions_for(settings: &LanguageModelSettings) -> String {
    let language = TEXT.with(|text| {
        text.as_ref()
            .map_or_else(String::new, |text| text.text("language-model-language"))
    });
    settings
        .instructions
        .clone()
        .unwrap_or_else(default_instructions)
        .replace("{language}", &without_isolation(&language))
}

fn failed(command: &str, error: &opal_lm::Error) -> ApiError {
    match error {
        opal_lm::Error::Network(_) | opal_lm::Error::Corrupt => ApiError::DownloadFailed {
            problem: error.to_string(),
        },
        _ => ApiError::InvalidArguments {
            command: command.into(),
            problem: error.to_string(),
        },
    }
}

impl CoreHandle {
    async fn language_settings(&self) -> Result<LanguageModelSettings, ApiError> {
        self.read(|state| state.settings().language_model).await
    }

    fn task_failed(error: &tokio::task::JoinError) -> ApiError {
        ApiError::Internal {
            problem: format!("the language model task failed: {error}"),
        }
    }

    /// `language_model.status`: of the chosen model, or of `model` (the
    /// built-in one, or a file) when given.
    pub(super) async fn language_status(
        &self,
        model: Option<String>,
    ) -> Result<LanguageModelStatus, ApiError> {
        let mut settings = self.language_settings().await?;
        match model.as_deref().map(str::trim) {
            Some("built-in") => settings.custom_file = None,
            Some(file) if !file.is_empty() => settings.custom_file = Some(file.to_owned()),
            _ => {}
        }
        let model = Arc::clone(&self.language_model);
        self.runtime
            .spawn_blocking(move || model.status(&settings))
            .await
            .map_err(|error| Self::task_failed(&error))
    }

    /// `language_model.download`: announces its progress as it goes.
    pub(super) async fn download_language_model(&self) -> Result<(), ApiError> {
        let settings = self.language_settings().await?;
        let model = Arc::clone(&self.language_model);
        let requests = self.requests.clone();
        self.runtime
            .spawn_blocking(move || {
                model.download(&settings, &|status| {
                    let event = Event::LanguageModelStatusChanged { status };
                    let _ = requests.try_send(Message::Announce(vec![event]));
                })
            })
            .await
            .map_err(|error| Self::task_failed(&error))?
            .or_else(|error| match error {
                // Stopped on purpose: what was finished stays.
                opal_lm::Error::Cancelled => Ok(()),
                error => Err(failed("language_model.download", &error)),
            })
    }

    /// `language_model.cancel`.
    pub(super) fn cancel_language_model(&self) {
        self.language_model.cancel();
    }

    /// `language_model.remove`.
    pub(super) async fn remove_language_model(&self) -> Result<(), ApiError> {
        let model = Arc::clone(&self.language_model);
        self.runtime
            .spawn_blocking(move || model.remove())
            .await
            .map_err(|error| Self::task_failed(&error))?
            .map_err(|error| failed("language_model.remove", &error))?;
        self.announce_language_status().await
    }

    /// Announces the language model's state, after its settings changed.
    pub(super) async fn announce_language_status(&self) -> Result<(), ApiError> {
        let status = self.language_status(None).await?;
        let _ = self
            .requests
            .send(Message::Announce(vec![Event::LanguageModelStatusChanged {
                status,
            }]))
            .await;
        Ok(())
    }

    /// Stops the language model's engine once it has been idle a while.
    pub(super) fn stop_idle_language_model(&self) {
        let model = Arc::clone(&self.language_model);
        self.runtime.spawn(async move {
            let mut ticks = tokio::time::interval(std::time::Duration::from_secs(60));
            loop {
                ticks.tick().await;
                let model = Arc::clone(&model);
                let _ = tokio::task::spawn_blocking(move || model.stop_if_idle()).await;
            }
        });
    }

    /// `library.prepare_song`.
    pub(super) async fn prepare_song(
        &self,
        text: Option<String>,
        path: Option<String>,
    ) -> Result<SongDraft, ApiError> {
        const COMMAND: &str = "library.prepare_song";
        let text = match (text, path) {
            (Some(text), _) if !text.trim().is_empty() => text,
            (_, Some(path)) if !path.trim().is_empty() => {
                let path = PathBuf::from(path.trim());
                let thumbnails = Arc::clone(&self.ports.thumbnails);
                let shown = path.to_string_lossy().into_owned();
                self.runtime
                    .spawn_blocking(move || match DocumentKind::of(&path) {
                        DocumentKind::Pdf => thumbnails.pdf_text(&path),
                        _ => opal_import::document::text(&path),
                    })
                    .await
                    .map_err(|error| Self::task_failed(&error))?
                    .map_err(|problem| ApiError::FileError {
                        path: shown,
                        problem,
                    })?
            }
            _ => {
                return Err(ApiError::InvalidArguments {
                    command: COMMAND.into(),
                    problem: "give the copied text, or a file to read".into(),
                });
            }
        };
        let settings = self.language_settings().await?;
        let separator = settings.copyright_separator;
        // The GPU stays with the slides while something is live.
        let gpu = self.live_item.borrow().is_none();
        let model = Arc::clone(&self.language_model);
        let mut song = self
            .runtime
            .spawn_blocking(move || {
                if !settings.on {
                    return opal_import::copied::read(&text);
                }
                let instructions = instructions_for(&settings);
                match model.tidy(&settings, &instructions, &text, gpu) {
                    Ok(song) => song,
                    Err(opal_lm::Error::NotReady | opal_lm::Error::Cancelled) => {
                        opal_import::copied::read(&text)
                    }
                    Err(error) => {
                        let mut song = opal_import::copied::read(&text);
                        song.model_problem = Some(error.to_string());
                        song
                    }
                }
            })
            .await
            .map_err(|error| Self::task_failed(&error))?;
        if separator == CopyrightSeparator::Bar
            && let Some(copyright) = &song.copyright
        {
            song.copyright = Some(opal_import::copied::bar_separated(copyright));
        }
        Ok(song)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_instructions_name_the_language_once_filled() {
        let instructions = default_instructions();
        assert!(instructions.contains("{language}"), "{instructions}");
        assert!(!instructions.contains('\u{2068}'));
        let filled = instructions_for(&LanguageModelSettings::default());
        assert!(filled.contains("Australian English"), "{filled}");
        let own = instructions_for(&LanguageModelSettings {
            instructions: Some("Spell for {language}.".into()),
            ..LanguageModelSettings::default()
        });
        assert_eq!(own, "Spell for Australian English.");
    }
}
