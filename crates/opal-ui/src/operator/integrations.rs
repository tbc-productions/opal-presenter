//! Settings › Integrations: every integration in a table, sorted by name,
//! each with a page of its own under Integrations in the page list. NDI,
//! OBS and Remote access come with Opal: they can be turned off and
//! configured, not removed, and show Opal's version.

use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::settings_search::INTEGRATION_PAGES;
use super::{Operator, spawn};
use crate::pickers;
use crate::{AccessModel, IntegrationEntry, SettingsModel, TableColumn, TableRow};

/// OBS's page.
pub(super) const OBS_PAGE: i32 = 10;
/// Remote access's page.
pub(super) const REMOTE_PAGE: i32 = 11;
/// NDI's page.
pub(super) const NDI_PAGE: i32 = 12;

/// One integration, before it is sorted and shown.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Integration {
    page: usize,
    name: String,
    description: String,
    version: String,
    on: bool,
    built_in: bool,
    /// An added plugin's id; empty for one built in.
    plugin: String,
}

/// The integrations in the table's order: by name, ignoring case.
fn sorted(mut integrations: Vec<Integration>) -> Vec<Integration> {
    integrations.sort_by_cached_key(|integration| integration.name.to_lowercase());
    integrations
}

impl Operator {
    /// The table's words and columns, and its callbacks.
    pub(super) fn connect_integrations(&self) {
        let model = self.window.global::<SettingsModel<'_>>();
        let t = |id: &str| -> SharedString { self.text.text(id).into() };
        model.set_integrations_heading(t("settings-page-integrations"));
        model.set_configure_text(t("integrations-configure"));
        model.set_show_folder_text(
            self.text
                .text_with(
                    "library-panel-show-in-folder",
                    &[("system", super::library::SYSTEM)],
                )
                .into(),
        );
        model.set_built_in_folder_text(t("integrations-built-in-folder"));
        model.set_remove_integration_text(t("integrations-remove"));
        model.set_add_plugin_text(t("integrations-add-plugin"));
        self.connect_plugin_pages();
        self.connect_plugin_install();
        model.set_turn_on_text(t("integrations-turn-on"));
        model.set_turn_off_text(t("integrations-turn-off"));
        model.set_built_in_remove_text(t("integrations-built-in-remove"));
        model.set_obs_help(t("settings-obs-help"));
        model.set_obs_on_text(t("settings-obs-on"));
        model.set_obs_on_detail(t("settings-obs-on-detail"));
        model.set_obs_source_help(t("settings-obs-source-help"));
        model.set_obs_scenes_heading(t("settings-obs-scenes"));
        model.set_obs_scenes_help(t("settings-obs-scenes-help"));
        model.set_obs_scene_labels(ModelRc::new(VecModel::from(
            [
                "settings-obs-scene-song",
                "settings-obs-scene-scripture",
                "settings-obs-scene-slides",
                "settings-obs-scene-media",
                "settings-obs-scene-presentation",
                "settings-obs-scene-blank",
            ]
            .map(t)
            .to_vec(),
        )));
        let weak = self.this.clone();
        model.on_obs_scene_edited(move |moment, scene| {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade()
                    && let Ok(row) = usize::try_from(moment)
                {
                    let scenes = operator
                        .window
                        .global::<SettingsModel<'_>>()
                        .get_obs_scenes();
                    if row < slint::Model::row_count(&scenes) {
                        slint::Model::set_row_data(&scenes, row, scene);
                    }
                }
            });
        });
        let column = |title: &str, width: f32, tone: i32| TableColumn {
            title: t(title),
            width,
            tone,
            ..TableColumn::default()
        };
        model.set_integration_columns(ModelRc::new(VecModel::from(vec![
            column("integrations-name", 150.0, 3),
            column("integrations-description", 0.0, 1),
            column("integrations-version", 110.0, 1),
            column("integrations-state", 60.0, 0),
        ])));

        let weak = self.this.clone();
        model.on_add_plugin(move || {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade() {
                    operator.add_plugin();
                }
            });
        });
        let weak = self.this.clone();
        model.on_set_obs_on(move |on| {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade() {
                    operator.set_integration_on(OBS_PAGE, on);
                }
            });
        });
        self.connect_plugin_rows();
    }

    /// Asks for a plugin file, then adds it with `plugin.install`.
    fn add_plugin(&self) {
        let operator = self.rc();
        spawn(async move {
            let text = &operator.text;
            let Some(path) = pickers::open_file(
                &operator.window,
                &text.text("integrations-plugin-picker"),
                &text.text("integrations-plugin-kind"),
                &["opalplugin"],
            )
            .await
            else {
                return;
            };
            operator.inspect_plugin(path.to_string_lossy().into_owned());
        });
    }

    /// The table's Turn on/off, and Show in folder and Remove for plugins.
    fn connect_plugin_rows(&self) {
        let model = self.window.global::<SettingsModel<'_>>();
        let weak = self.this.clone();
        model.on_integration_toggled(move |row, on| {
            opal_crash::guard(|| {
                let Some(operator) = weak.upgrade() else {
                    return;
                };
                match operator.integration(row) {
                    Some(entry) if !entry.plugin.is_empty() => operator.dispatch(
                        opal_api::SetPluginEnabled {
                            id: entry.plugin.to_string(),
                            enabled: on,
                        }
                        .into(),
                    ),
                    Some(entry) => operator.set_integration_on(entry.page, on),
                    None => {}
                }
            });
        });
        let weak = self.this.clone();
        model.on_show_integration_folder(move |row| {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade()
                    && let Some(entry) = operator.integration(row)
                    && !entry.plugin.is_empty()
                {
                    operator.dispatch(
                        opal_api::ShowPluginFolder {
                            id: entry.plugin.to_string(),
                        }
                        .into(),
                    );
                }
            });
        });
        let weak = self.this.clone();
        model.on_remove_integration(move |row| {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade()
                    && let Some(entry) = operator.integration(row)
                    && !entry.plugin.is_empty()
                {
                    operator.ask_to_remove_plugin(&entry.plugin, &entry.name);
                }
            });
        });
    }

    /// The integration in row `row` of the table.
    fn integration(&self, row: i32) -> Option<IntegrationEntry> {
        let model = self.window.global::<SettingsModel<'_>>();
        usize::try_from(row)
            .ok()
            .and_then(|row| slint::Model::row_data(&model.get_integrations(), row))
    }

    /// Turns an integration on or off at once, as its switch shows.
    pub(super) fn set_integration_on(&self, page: i32, on: bool) {
        match page {
            OBS_PAGE => {
                self.window.global::<SettingsModel<'_>>().set_obs_on(on);
                self.dispatch(opal_api::SetObsEnabled { enabled: on }.into());
            }
            REMOTE_PAGE => {
                self.window.global::<AccessModel<'_>>().set_enabled(on);
                self.dispatch(opal_api::SetRemoteControl { enabled: on }.into());
            }
            NDI_PAGE => {
                let model = self.window.global::<SettingsModel<'_>>();
                // NDI can't be turned on without the runtime: its page says
                // what to install.
                if on && !model.get_ndi_ready() {
                    model.set_page(NDI_PAGE);
                    return;
                }
                model.set_ndi_on(on);
                self.dispatch(opal_api::SetNdi { on }.into());
            }
            _ => return,
        }
        self.show_integrations();
    }

    /// Fills the table from what the switches show now.
    pub(super) fn show_integrations(&self) {
        let model = self.window.global::<SettingsModel<'_>>();
        let text = &self.text;
        let version = env!("CARGO_PKG_VERSION").to_owned();
        let list = sorted(
            [
                Integration {
                    page: INTEGRATION_PAGES[0],
                    name: text.text("settings-obs"),
                    description: text.text("settings-obs-on-detail"),
                    version: version.clone(),
                    on: model.get_obs_on(),
                    built_in: true,
                    plugin: String::new(),
                },
                Integration {
                    page: INTEGRATION_PAGES[1],
                    name: text.text("settings-remote"),
                    description: text.text("settings-remote-hint"),
                    version: version.clone(),
                    on: self.window.global::<AccessModel<'_>>().get_enabled(),
                    built_in: true,
                    plugin: String::new(),
                },
                Integration {
                    page: INTEGRATION_PAGES[2],
                    name: text.text("settings-page-ndi"),
                    description: text.text("settings-ndi-on-detail"),
                    version,
                    on: model.get_ndi_on(),
                    built_in: true,
                    plugin: String::new(),
                },
            ]
            .into_iter()
            .chain(
                self.plugin_list()
                    .plugins
                    .into_iter()
                    .enumerate()
                    .map(|(at, plugin)| Integration {
                        page: super::settings_search::PLUGIN_PAGES + at,
                        name: plugin.name,
                        description: plugin.description,
                        version: plugin.version,
                        on: plugin.enabled,
                        built_in: false,
                        plugin: plugin.id,
                    }),
            )
            .collect(),
        );
        let on = text.text("integrations-on");
        let off = text.text("integrations-off");
        let rows: Vec<TableRow> = list
            .iter()
            .map(|integration| TableRow {
                cells: ModelRc::new(VecModel::from(vec![
                    SharedString::from(integration.name.as_str()),
                    SharedString::from(integration.description.as_str()),
                    SharedString::from(integration.version.as_str()),
                    SharedString::from(if integration.on { &on } else { &off }.as_str()),
                ])),
                muted: !integration.on,
                tip: integration.description.as_str().into(),
                ..TableRow::default()
            })
            .collect();
        let entries: Vec<IntegrationEntry> = list
            .iter()
            .map(|integration| IntegrationEntry {
                page: i32::try_from(integration.page).unwrap_or(0),
                name: integration.name.as_str().into(),
                description: integration.description.as_str().into(),
                on: integration.on,
                built_in: integration.built_in,
                plugin: integration.plugin.as_str().into(),
            })
            .collect();
        model.set_integration_rows(ModelRc::new(VecModel::from(rows)));
        model.set_integrations(ModelRc::new(VecModel::from(entries)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(name: &str) -> Integration {
        Integration {
            page: 0,
            name: name.into(),
            description: String::new(),
            version: String::new(),
            on: true,
            built_in: false,
            plugin: String::new(),
        }
    }

    #[test]
    fn integrations_are_sorted_by_name_ignoring_case() {
        let names: Vec<String> = sorted(vec![
            named("Remote access"),
            named("planning Centre"),
            named("OBS"),
        ])
        .into_iter()
        .map(|integration| integration.name)
        .collect();
        assert_eq!(names, ["OBS", "planning Centre", "Remote access"]);
    }
}
