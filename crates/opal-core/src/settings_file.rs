//! This computer's settings in a file of their own, for Settings › Export
//! Settings… and Import Settings… (`settings.export`, `settings.import`,
//! `settings.check_import`). The file is described in
//! `docs/format/settings.md`.
//!
//! A few settings belong to this computer alone (the library and service
//! open last, the logo picture, whether setup was done): they are never
//! written, and importing keeps this computer's. Secrets are kept apart
//! from the settings already (the OBS password, MCP tokens), so they never
//! reach the file.

use std::collections::BTreeSet;
use std::path::Path;

use opal_api::{ApiError, Event, LibraryTab, ObsSettings, OutputId, Settings, SoundRole};
use serde_json::{Map, Value, json};

/// What a settings file says it is.
const FORMAT: &str = "opal-settings";

/// The version of the file this Opal writes. Newer files are refused.
const VERSION: u64 = 1;

/// Settings that stay on this computer: left out of the file, and kept as
/// they are on import.
pub(crate) const LOCAL: [&str; 9] = [
    "bible_choice",
    "contributor_name",
    "last_library",
    "libraries",
    "last_service",
    "logo",
    "logo_name",
    "recent_services",
    "setup_done",
];

/// The settings as the file holds them.
pub(crate) fn exported(settings: &Settings) -> Value {
    let mut fields = fields(settings);
    for key in LOCAL {
        fields.remove(key);
    }
    // Whether this computer has an OBS password means nothing elsewhere.
    if let Some(Value::Object(obs)) = fields.get_mut("obs") {
        obs.remove("password_set");
    }
    // Whether NDI and each stream are on stays here.
    if let Some(Value::Object(ndi)) = fields.get_mut("ndi") {
        ndi.remove("on");
        for stream in ["audience", "stage"] {
            if let Some(Value::Object(stream)) = ndi.get_mut(stream) {
                stream.remove("on");
            }
        }
        if ndi.is_empty() {
            fields.remove("ndi");
        }
    }
    // A model file is on this computer only.
    if let Some(Value::Object(model)) = fields.get_mut("language_model") {
        model.remove("custom_file");
    }
    // Plugin settings travel; whether each is on stays here.
    if let Some(Value::Object(plugins)) = fields.get_mut("plugins") {
        for choice in plugins.values_mut() {
            if let Value::Object(choice) = choice {
                choice.remove("off");
            }
        }
        plugins.retain(|_, choice| choice.as_object().is_some_and(|c| !c.is_empty()));
    }
    json!({ "format": FORMAT, "version": VERSION, "settings": fields })
}

/// Writes the settings to `path`.
pub(crate) fn export(settings: &Settings, path: &Path) -> Result<(), ApiError> {
    let bytes =
        serde_json::to_vec_pretty(&exported(settings)).map_err(|error| ApiError::Internal {
            problem: format!("the settings could not be written out: {error}"),
        })?;
    std::fs::write(path, bytes).map_err(|error| ApiError::FileError {
        path: path.display().to_string(),
        problem: error.to_string(),
    })
}

/// Reads the settings in the file at `path`. Settings the file leaves out
/// take their defaults.
pub(crate) fn read(path: &Path) -> Result<Settings, ApiError> {
    let invalid = |problem: String| ApiError::InvalidSettingsFile {
        path: path.display().to_string(),
        problem,
    };
    let bytes = std::fs::read(path).map_err(|error| ApiError::FileError {
        path: path.display().to_string(),
        problem: error.to_string(),
    })?;
    let value: Value = serde_json::from_slice(&bytes)
        .map_err(|error| invalid(format!("the file is not valid JSON: {error}")))?;
    let Value::Object(mut file) = value else {
        return Err(invalid("the file is not a JSON object".into()));
    };
    if file.get("format").and_then(Value::as_str) != Some(FORMAT) {
        return Err(invalid(format!("it has no `\"format\": \"{FORMAT}\"`")));
    }
    let version = file
        .get("version")
        .and_then(Value::as_u64)
        .ok_or_else(|| invalid("it has no version".into()))?;
    if version > VERSION {
        return Err(invalid(format!(
            "it was made by a newer version of Opal (file version {version})"
        )));
    }
    let settings = file
        .remove("settings")
        .unwrap_or_else(|| Value::Object(Map::new()));
    serde_json::from_value(settings)
        .map_err(|error| invalid(format!("its settings can't be read: {error}")))
}

/// This computer's settings once `imported` replaces them, keeping what
/// belongs to this computer alone.
pub(crate) fn merged(current: &Settings, imported: Settings) -> Settings {
    let plugins = merged_plugins(current, &imported);
    Settings {
        bible_choice: current.bible_choice.clone(),
        last_library: current.last_library.clone(),
        last_service: current.last_service.clone(),
        recent_services: current.recent_services.clone(),
        logo: current.logo.clone(),
        logo_name: current.logo_name.clone(),
        setup_done: current.setup_done,
        obs: ObsSettings {
            password_set: current.obs.password_set,
            ..imported.obs
        },
        // Whether NDI and each stream are on stays as it is here.
        ndi: opal_api::NdiSettings {
            on: current.ndi.on,
            audience: opal_api::NdiStream {
                on: current.ndi.audience.on,
                ..imported.ndi.audience
            },
            stage: opal_api::NdiStream {
                on: current.ndi.stage.on,
                ..imported.ndi.stage
            },
        },
        language_model: opal_api::LanguageModelSettings {
            custom_file: current.language_model.custom_file.clone(),
            ..imported.language_model
        },
        plugins,
        ..imported
    }
}

/// The imported plugin settings, with each plugin on or off as it is here.
fn merged_plugins(
    current: &Settings,
    imported: &Settings,
) -> std::collections::BTreeMap<String, opal_api::PluginChoice> {
    let mut plugins = imported.plugins.clone();
    for choice in plugins.values_mut() {
        choice.off = false;
    }
    for (id, choice) in &current.plugins {
        if choice.off {
            plugins.entry(id.clone()).or_default().off = true;
        }
    }
    plugins
}

/// The names of the settings that differ between `current` and `next`, as
/// `settings.get` names them, in alphabetical order.
pub(crate) fn changes(current: &Settings, next: &Settings) -> Vec<String> {
    let (before, after) = (fields(current), fields(next));
    let names: BTreeSet<&String> = before.keys().chain(after.keys()).collect();
    names
        .into_iter()
        .filter(|name| before.get(*name) != after.get(*name))
        .cloned()
        .collect()
}

/// The events announcing the change from `current` to `next`: the same
/// ones each setting's own command sends, so outputs, integrations and the
/// interface follow an import as they follow any other change.
#[allow(clippy::too_many_lines, reason = "one arm for each setting")]
pub(crate) fn events(current: &Settings, next: &Settings) -> Vec<Event> {
    let mut events = Vec::new();
    let mut logo_changed = false;
    for name in changes(current, next) {
        match name.as_str() {
            "ccli_licence" => events.push(Event::CcliLicenceChanged {
                licence: next.ccli_licence.clone(),
            }),
            "start_empty" => events.push(Event::ReopenChanged {
                reopen: !next.start_empty,
            }),
            "outputs" => {
                let ids: BTreeSet<_> = current.outputs.keys().chain(next.outputs.keys()).collect();
                for id in ids {
                    if current.outputs.get(id) != next.outputs.get(id) {
                        events.push(Event::OutputSettingsChanged {
                            output: id.clone(),
                            settings: next.outputs.get(id).cloned().unwrap_or_default(),
                        });
                    }
                }
            }
            "library_columns" => {
                for tab in LibraryTab::ALL {
                    let columns = next.columns(tab);
                    if current.columns(tab) != columns {
                        events.push(Event::LibraryColumnsChanged { tab, columns });
                    }
                }
            }
            "library_views" => {
                for tab in LibraryTab::ALL {
                    let view = next.library_views.get(&tab).copied().unwrap_or_default();
                    if current.library_views.get(&tab).copied().unwrap_or_default() != view {
                        events.push(Event::LibraryViewChanged { tab, view });
                    }
                }
            }
            "defaults" => events.push(Event::DefaultsChanged {
                defaults: next.defaults.clone(),
            }),
            "sound_output" => events.push(Event::SoundOutputChanged {
                device: next.sound_output.clone(),
                role: SoundRole::Live,
            }),
            "preview_sound_output" => events.push(Event::SoundOutputChanged {
                device: next.preview_sound_output.clone(),
                role: SoundRole::Preview,
            }),
            "shortcuts" => {
                let commands: BTreeSet<&String> = current
                    .shortcuts
                    .keys()
                    .chain(next.shortcuts.keys())
                    .collect();
                for command in commands {
                    if current.shortcuts.get(command) != next.shortcuts.get(command) {
                        events.push(Event::ShortcutsChanged {
                            command: command.clone(),
                        });
                    }
                }
            }
            "section_colours" => events.push(Event::SectionColoursChanged {
                colours: next.section_colours.clone(),
            }),
            "logo_fit" | "logo_background" if !logo_changed => {
                logo_changed = true;
                events.push(Event::LogoChanged {
                    logo: next.logo.clone(),
                });
            }
            "plugins" => events.push(Event::PluginsChanged {}),
            "appearance" => events.push(Event::AppearanceChanged {
                appearance: next.appearance,
            }),
            "theme_level" => events.push(Event::ThemeLevelChanged {
                level: next.theme_level,
            }),
            "service_times_hidden" => events.push(Event::ServiceTimesChanged {
                shown: !next.service_times_hidden,
            }),
            "sections_unnumbered" => events.push(Event::SectionNumberingChanged {
                on: !next.sections_unnumbered,
            }),
            "chords" => events.push(Event::ChordsChanged {
                chords: next.chords,
            }),
            "usage_off" => events.push(Event::UsageTrackingChanged {
                on: !next.usage_off,
            }),
            "obs" => events.push(Event::ObsSettingsChanged {}),
            "ndi" => {
                if current.ndi.on != next.ndi.on {
                    events.push(Event::NdiSettingsChanged { on: next.ndi.on });
                }
                for (output, before, after) in [
                    (
                        OutputId::ndi_audience(),
                        &current.ndi.audience,
                        &next.ndi.audience,
                    ),
                    (OutputId::ndi_stage(), &current.ndi.stage, &next.ndi.stage),
                ] {
                    if before != after {
                        events.push(Event::NdiStreamChanged {
                            output,
                            stream: after.clone(),
                        });
                    }
                }
            }
            "live" => events.push(Event::LiveBehaviourChanged {
                behaviour: next.live,
            }),
            "alerts" => events.push(Event::AlertsChanged {
                alerts: next.alerts.clone(),
            }),
            "alert_style" => events.push(Event::AlertStyleChanged {
                style: next.alert_style.clone(),
            }),
            "general" => events.push(Event::GeneralSettingsChanged {
                general: next.general,
            }),
            "spelling" => events.push(Event::SpellingChanged {
                spelling: next.spelling.clone(),
            }),
            "panels_unlocked" => events.push(Event::PanelsLockedChanged {
                locked: !next.panels_unlocked,
            }),
            "remote_control" => events.push(Event::RemoteControlChanged {
                enabled: next.remote_control,
            }),
            "pointer_free" => events.push(Event::KeepPointerOffChanged {
                on: !next.pointer_free,
            }),
            "editor_splits" => events.push(Event::EditorSplitsChanged {
                splits: next.editor_splits.clone(),
            }),
            "theme_shapes" => events.push(Event::ThemeShapesChanged {
                shapes: next.theme_shapes.clone(),
            }),
            "presentations" => events.push(Event::PresentationSettingsChanged {
                presentations: next.presentations.clone(),
            }),
            "language_model" => events.push(Event::LanguageModelChanged {
                settings: next.language_model.clone(),
            }),
            // This computer's own, which an import keeps.
            _ => {}
        }
    }
    events
}

/// The settings' fields, as `settings.get` and the settings file name them.
fn fields(settings: &Settings) -> Map<String, Value> {
    match serde_json::to_value(settings) {
        Ok(Value::Object(fields)) => fields,
        // Settings are plain data and always an object.
        _ => Map::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn changed() -> Settings {
        let mut settings = Settings {
            ccli_licence: Some("123456".into()),
            logo: Some("/Users/me/logo.png".into()),
            last_library: Some("/Users/me/Library".into()),
            setup_done: true,
            start_empty: true,
            appearance: opal_api::Appearance::Dark,
            panels_unlocked: true,
            chords: opal_api::ChordSettings {
                notation: opal_api::ChordNotation::German,
                hidden_in_editor: true,
            },
            ..Settings::default()
        };
        settings.obs.address = Some("127.0.0.1:4455".into());
        settings.obs.password_set = true;
        settings.language_model.on = true;
        settings.language_model.custom_file = Some("/Users/me/phi.gguf".into());
        settings.general.recent_services = 4;
        settings
            .shortcuts
            .insert("live.blank".into(), vec!["B".into()]);
        settings
            .editor_splits
            .insert(opal_api::EditorSplit::LibraryFolders, 400);
        settings
    }

    #[test]
    fn the_file_leaves_out_this_computers_own_settings() {
        let file = exported(&changed());
        let fields = file["settings"].as_object().unwrap();
        for key in LOCAL {
            assert!(!fields.contains_key(key), "{key} was written");
        }
        assert!(file["settings"]["obs"].get("password_set").is_none());
        assert_eq!(file["settings"]["language_model"]["on"], true);
        assert!(
            file["settings"]["language_model"]
                .get("custom_file")
                .is_none()
        );
        assert_eq!(file["format"], "opal-settings");
        assert_eq!(file["settings"]["shortcuts"]["live.blank"][0], "B");
        assert_eq!(file["settings"]["general"]["recent_services"], 4);
    }

    #[test]
    fn importing_keeps_this_computers_own_settings() {
        let here = Settings {
            last_library: Some("/here".into()),
            logo: Some("/here/logo.png".into()),
            setup_done: true,
            ..Settings::default()
        };
        let mut there = changed();
        there.obs.password_set = false;
        let next = merged(&here, there);
        assert_eq!(next.last_library.as_deref(), Some("/here"));
        assert_eq!(next.logo.as_deref(), Some("/here/logo.png"));
        assert!(next.setup_done);
        assert!(!next.obs.password_set);
        assert!(next.language_model.on);
        assert_eq!(next.language_model.custom_file, None);
        assert_eq!(next.ccli_licence.as_deref(), Some("123456"));
        assert!(next.panels_unlocked);
    }

    #[test]
    fn whether_ndi_is_on_stays_here() {
        let mut there = Settings::default();
        there.ndi.on = true;
        let file = exported(&there);
        assert!(file["settings"]["ndi"].get("on").is_none(), "{file}");
        let here = Settings::default();
        assert!(!merged(&here, there.clone()).ndi.on);
        let mut on_here = Settings::default();
        on_here.ndi.on = true;
        assert!(merged(&on_here, Settings::default()).ndi.on);
        assert!(events(&here, &there).contains(&Event::NdiSettingsChanged { on: true }));
    }

    #[test]
    fn ndi_stream_settings_travel_but_on_or_off_stays_here() {
        let mut there = Settings::default();
        there.ndi.audience.on = true;
        there.ndi.audience.name = "Foyer".into();
        let file = exported(&there);
        let audience = &file["settings"]["ndi"]["audience"];
        assert_eq!(audience["name"], "Foyer");
        assert!(audience.get("on").is_none());
        let here = Settings::default();
        let next = merged(&here, there);
        assert_eq!(next.ndi.audience.name, "Foyer");
        assert!(!next.ndi.audience.on);
        assert!(events(&here, &next).iter().any(|event| matches!(
            event,
            Event::NdiStreamChanged { stream, .. } if stream.name == "Foyer"
        )));
    }

    #[test]
    fn plugin_settings_travel_but_on_or_off_stays_here() {
        let choice = |off: bool, value: &str| opal_api::PluginChoice {
            off,
            settings: [("message".to_owned(), serde_json::json!(value))].into(),
        };
        let mut there = Settings::default();
        there
            .plugins
            .insert("org.example.a".into(), choice(true, "Back soon"));
        there.plugins.insert(
            "org.example.b".into(),
            opal_api::PluginChoice {
                off: true,
                ..Default::default()
            },
        );
        let file = exported(&there);
        assert_eq!(
            file["settings"]["plugins"],
            serde_json::json!({ "org.example.a": { "settings": { "message": "Back soon" } } })
        );

        let mut here = Settings::default();
        here.plugins
            .insert("org.example.c".into(), choice(true, "Here"));
        let next = merged(&here, there);
        assert!(!next.plugins["org.example.a"].off);
        assert_eq!(
            next.plugins["org.example.a"].settings["message"],
            "Back soon"
        );
        assert!(next.plugins["org.example.c"].off);
        assert!(events(&here, &next).contains(&Event::PluginsChanged {}));
    }

    #[test]
    fn changes_name_each_setting_and_announce_it() {
        let here = Settings::default();
        let next = merged(&here, changed());
        assert_eq!(
            changes(&here, &next),
            [
                "appearance",
                "ccli_licence",
                "chords",
                "editor_splits",
                "general",
                "language_model",
                "obs",
                "panels_unlocked",
                "shortcuts",
                "start_empty"
            ]
        );
        let events = events(&here, &next);
        assert!(events.contains(&Event::ShortcutsChanged {
            command: "live.blank".into()
        }));
        assert!(events.contains(&Event::EditorSplitsChanged {
            splits: next.editor_splits.clone()
        }));
        assert!(events.contains(&Event::PanelsLockedChanged { locked: false }));
        assert!(events.contains(&Event::ReopenChanged { reopen: false }));
        assert!(events.contains(&Event::ChordsChanged {
            chords: next.chords
        }));
        assert_eq!(events.len(), 10);
    }
}
