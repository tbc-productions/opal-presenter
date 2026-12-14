//! What plugins add to the operator window: their
//! commands in the palette and on shortcuts, their menu entries (Tools,
//! File › Import, File › Export and View), their layouts in View › Layout,
//! and their rows in Settings › Integrations. Everything is rebuilt from
//! `plugin.list` when plugins change. A plugin turned off adds nothing.

use std::collections::HashMap;

use opal_api::{PluginInfo, PluginList, Settings};
use slint::{ComponentHandle, ModelRc, VecModel};

use super::{Operator, spawn};
use crate::palette::Entry;
use crate::{MainMenu, MenuChoice, shortcuts};

/// A menu id that runs a plugin command.
const RUN: &str = "plugin:";
/// A menu id that applies a plugin's layout.
const LAYOUT: &str = "plugin-layout:";
/// Tools holds four submenus at most: Opal's Library one,
/// and three for plugins with several entries.
const TOOLS_SUBMENUS: usize = 3;

/// What the window knows of the plugins.
#[derive(Debug, Default)]
pub(super) struct PluginsView {
    /// The installed plugins, on and off.
    pub(super) list: PluginList,
    /// Each plugin command's keys, by key, the way the keymap writes them.
    keys: HashMap<String, String>,
    /// The file the install dialog asks about.
    adding: Option<String>,
}

impl Operator {
    /// Reads the plugins and this computer's settings, and shows them.
    pub(super) fn refresh_plugins(&self) {
        let operator = self.rc();
        spawn(async move {
            let (Ok(list), Ok(settings)) = (
                operator.core.ask(opal_api::ListPlugins {}).await,
                operator.core.ask(opal_api::GetSettings {}).await,
            ) else {
                return;
            };
            operator.show_plugins(list, &settings);
        });
    }

    fn show_plugins(&self, list: PluginList, settings: &Settings) {
        let on: Vec<&PluginInfo> = list
            .plugins
            .iter()
            .filter(|plugin| plugin.enabled)
            .collect();
        self.show_plugin_commands(&on);
        let keys = self.plugin_keys(&on, settings);
        self.show_plugin_menus(&on, &keys);
        let mut view = self.plugins.borrow_mut();
        view.keys = keys;
        view.list = list;
        drop(view);
        self.show_integrations();
        self.show_plugin_pages();
        self.show_settings_nav();
    }

    /// The palette's plugin entries: one per command of a plugin that is
    /// on. Commands needing code are left out until code runs.
    fn show_plugin_commands(&self, on: &[&PluginInfo]) {
        let Some(descriptor) = opal_api::registry().get("plugin.run") else {
            return;
        };
        let mut palette = self.palette.borrow_mut();
        palette.entries.retain(|entry| entry.plugin.is_none());
        for plugin in on {
            for command in &plugin.commands {
                palette.entries.push(Entry {
                    descriptor,
                    title: command.title.clone(),
                    description: if command.description.is_empty() {
                        plugin.name.clone()
                    } else {
                        command.description.clone()
                    },
                    shortcut: if command.shortcut.is_empty() {
                        String::new()
                    } else {
                        shortcuts::display_notation(&self.text, &command.shortcut)
                    },
                    prompts: Vec::new(),
                    opens: None,
                    listed: true,
                    plugin: Some(command.id.clone()),
                });
            }
        }
    }

    /// The keys for plugin commands: those set on this computer, else the
    /// plugin's own, unless Opal or another plugin already has that key.
    fn plugin_keys(&self, on: &[&PluginInfo], settings: &Settings) -> HashMap<String, String> {
        let keymap = self.keymap.borrow();
        let mut keys = HashMap::new();
        for plugin in on {
            for command in &plugin.commands {
                let chosen = settings
                    .shortcuts
                    .get(&command.id)
                    .cloned()
                    .unwrap_or_else(|| {
                        vec![command.shortcut.clone()]
                            .into_iter()
                            .filter(|key| !key.is_empty())
                            .collect()
                    });
                for key in chosen {
                    let notation = key.trim().to_owned();
                    if notation.is_empty() {
                        continue;
                    }
                    if keymap.lookup(&notation).is_none() {
                        keys.entry(notation).or_insert_with(|| command.id.clone());
                    }
                }
            }
        }
        keys
    }

    /// The menu lines for each place.
    fn show_plugin_menus(&self, on: &[&PluginInfo], keys: &HashMap<String, String>) {
        let key_of = |command: &str| {
            keys.iter()
                .find(|(_, id)| id.as_str() == command)
                .and_then(|(notation, _)| shortcuts::menu_keys(notation))
                .unwrap_or_default()
        };
        let entry = |command: &str, title: &str, level: i32| MenuChoice {
            id: format!("{RUN}{command}").into(),
            text: title.into(),
            shortcut: key_of(command),
            level,
            ..MenuChoice::default()
        };
        let separator = |level: i32| MenuChoice {
            separator: true,
            level,
            ..MenuChoice::default()
        };
        let at = |place: &str, level: i32| -> Vec<MenuChoice> {
            let lines: Vec<MenuChoice> = on
                .iter()
                .flat_map(|plugin| plugin.menus.iter())
                .filter(|menu| menu.place == place)
                .map(|menu| entry(&menu.command, &menu.title, level))
                .collect();
            if lines.is_empty() {
                lines
            } else {
                std::iter::once(separator(level)).chain(lines).collect()
            }
        };
        let mut tools = Vec::new();
        let mut submenus = 0;
        for plugin in on {
            let menus: Vec<_> = plugin
                .menus
                .iter()
                .filter(|menu| menu.place == "tools")
                .collect();
            match menus.as_slice() {
                [] => {}
                // One entry needs no submenu of its own.
                [menu] => tools.push(entry(&menu.command, &menu.title, 1)),
                menus if submenus < TOOLS_SUBMENUS => {
                    submenus += 1;
                    tools.push(MenuChoice {
                        id: format!("tools.plugin:{}", plugin.id).into(),
                        text: plugin.name.as_str().into(),
                        level: 1,
                        ..MenuChoice::default()
                    });
                    tools.extend(
                        menus
                            .iter()
                            .map(|menu| entry(&menu.command, &menu.title, 2)),
                    );
                }
                // Past the menu's limit, each entry is named with its plugin.
                menus => tools.extend(menus.iter().map(|menu| {
                    entry(
                        &menu.command,
                        &format!("{} › {}", plugin.name, menu.title),
                        1,
                    )
                })),
            }
        }
        if !tools.is_empty() {
            tools.insert(0, separator(1));
        }
        let layouts: Vec<MenuChoice> = on
            .iter()
            .flat_map(|plugin| plugin.presets.iter())
            .map(|preset| MenuChoice {
                id: format!("{LAYOUT}{}", preset.id).into(),
                text: preset.name.as_str().into(),
                level: 2,
                ..MenuChoice::default()
            })
            .collect();
        let layouts = if layouts.is_empty() {
            layouts
        } else {
            std::iter::once(separator(2)).chain(layouts).collect()
        };
        let model = |lines: Vec<MenuChoice>| ModelRc::new(VecModel::from(lines));
        let menu = self.window.global::<MainMenu<'_>>();
        menu.set_plugin_import(model(at("file.import", 2)));
        menu.set_plugin_export(model(at("file.export", 2)));
        menu.set_plugin_view(model(at("view", 1)));
        menu.set_plugin_tools(model(tools));
        menu.set_plugin_layouts(model(layouts));
    }

    /// Runs a plugin's menu entry: its command, or its layout. False if
    /// `id` isn't a plugin's.
    pub(super) fn plugin_menu_chosen(&self, id: &str) -> bool {
        if let Some(command) = id.strip_prefix(RUN) {
            self.run_plugin_command(command);
            return true;
        }
        if let Some(preset) = id.strip_prefix(LAYOUT) {
            let tree = self
                .plugins
                .borrow()
                .list
                .plugins
                .iter()
                .flat_map(|plugin| &plugin.presets)
                .find(|found| found.id == preset)
                .map(|found| found.tree.clone());
            if let Some(tree) = tree {
                self.dispatch(opal_api::RestoreLayout { tree }.into());
            }
            return true;
        }
        false
    }

    /// Runs the plugin command on `notation`, if one has it.
    pub(super) fn plugin_key(&self, notation: &str) -> bool {
        let command = self.plugins.borrow().keys.get(notation).cloned();
        command.is_some_and(|command| {
            self.run_plugin_command(&command);
            true
        })
    }

    /// Runs a plugin command, as the operator.
    pub(super) fn run_plugin_command(&self, command: &str) {
        self.dispatch(
            opal_api::RunPlugin {
                command: command.to_owned(),
                args: serde_json::json!({}),
            }
            .into(),
        );
    }

    /// The installed plugins, for Settings.
    pub(super) fn plugin_list(&self) -> PluginList {
        self.plugins.borrow().list.clone()
    }
}

/// A plugin's settings as its page's rows, from its schema: in the order
/// of the schema's `order` list, then by title.
fn setting_rows(plugin: &PluginInfo) -> Vec<crate::PluginSetting> {
    use serde_json::Value;
    let Some(properties) = plugin
        .settings_schema
        .get("properties")
        .and_then(Value::as_object)
    else {
        return Vec::new();
    };
    let order: Vec<&str> = plugin
        .settings_schema
        .get("order")
        .and_then(Value::as_array)
        .map_or_default(|keys| keys.iter().filter_map(Value::as_str).collect());
    let text = |property: &Value, key: &str| {
        property
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    let mut rows: Vec<(usize, String, crate::PluginSetting)> = Vec::new();
    for (key, property) in properties {
        let title = {
            let title = text(property, "title");
            if title.is_empty() { key.clone() } else { title }
        };
        let value = plugin.settings.get(key).cloned().unwrap_or(Value::Null);
        let kind = property.get("type").and_then(Value::as_str).unwrap_or("");
        let choices: Option<Vec<String>> =
            property.get("enum").and_then(Value::as_array).map(|list| {
                let titles = property.get("enumTitles").and_then(Value::as_array);
                list.iter()
                    .enumerate()
                    .map(|(at, choice)| {
                        titles
                            .and_then(|titles| titles.get(at))
                            .and_then(Value::as_str)
                            .map_or_else(
                                || {
                                    choice
                                        .as_str()
                                        .map_or_else(|| choice.to_string(), str::to_owned)
                                },
                                str::to_owned,
                            )
                    })
                    .collect()
            });
        let mut row = crate::PluginSetting {
            key: key.as_str().into(),
            title: title.as_str().into(),
            help: text(property, "description").into(),
            ..crate::PluginSetting::default()
        };
        match (kind, choices) {
            (_, Some(choices)) => {
                let values = property["enum"].as_array().cloned().unwrap_or_default();
                row.kind = "choice".into();
                row.chosen = values
                    .iter()
                    .position(|choice| *choice == value)
                    .and_then(|at| i32::try_from(at).ok())
                    .unwrap_or(-1);
                row.choices = ModelRc::new(VecModel::from(
                    choices
                        .into_iter()
                        .map(Into::into)
                        .collect::<Vec<slint::SharedString>>(),
                ));
            }
            ("boolean", None) => {
                row.kind = "toggle".into();
                row.on = value.as_bool().unwrap_or(false);
            }
            ("string", None) => {
                row.kind = "text".into();
                row.text = value.as_str().unwrap_or_default().into();
            }
            ("integer" | "number", None) => {
                row.kind = "number".into();
                #[allow(clippy::cast_possible_truncation, reason = "a setting's number fits")]
                let number = |field: &str, or: f64| {
                    property.get(field).and_then(Value::as_f64).unwrap_or(or) as f32
                };
                row.number = value.as_f64().map_or(0.0, |v| {
                    #[allow(clippy::cast_possible_truncation, reason = "a setting's number fits")]
                    let v = v as f32;
                    v
                });
                row.minimum = number("minimum", -1_000_000.0);
                row.maximum = number("maximum", 1_000_000.0);
                row.decimals = if kind == "integer" { 0 } else { 2 };
            }
            // Other kinds of setting wait for a later version of Opal.
            _ => continue,
        }
        let place = order.iter().position(|k| k == key).unwrap_or(usize::MAX);
        rows.push((place, title.to_lowercase(), row));
    }
    rows.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    rows.into_iter().map(|(_, _, row)| row).collect()
}

/// A plugin's settings rows in runs, in order: each run of switches is
/// drawn in one card, and each run of other settings as rows.
fn setting_groups(rows: &[crate::PluginSetting]) -> Vec<crate::PluginSettingGroup> {
    let mut groups: Vec<crate::PluginSettingGroup> = Vec::new();
    for (at, row) in rows.iter().enumerate() {
        let toggles = row.kind == "toggle";
        match groups.last_mut() {
            Some(group) if group.toggles == toggles => group.count += 1,
            _ => groups.push(crate::PluginSettingGroup {
                toggles,
                start: i32::try_from(at).unwrap_or(i32::MAX),
                count: 1,
            }),
        }
    }
    groups
}

/// A row's value as the plugin's settings hold it.
fn row_value(plugin: &PluginInfo, row: &crate::PluginSetting) -> serde_json::Value {
    use serde_json::Value;
    match row.kind.as_str() {
        "toggle" => Value::Bool(row.on),
        "text" => Value::String(row.text.to_string()),
        "choice" => plugin
            .settings_schema
            .get("properties")
            .and_then(|properties| properties.get(row.key.as_str()))
            .and_then(|property| property.get("enum"))
            .and_then(Value::as_array)
            .and_then(|list| list.get(usize::try_from(row.chosen).ok()?).cloned())
            .unwrap_or(Value::Null),
        "number" => {
            let integer =
                plugin.settings_schema["properties"][row.key.as_str()]["type"] == "integer";
            if integer {
                #[allow(clippy::cast_possible_truncation, reason = "a whole number fits")]
                let whole = f64::from(row.number).round() as i64;
                Value::from(whole)
            } else {
                serde_json::Number::from_f64(f64::from(row.number))
                    .map_or(Value::Null, Value::Number)
            }
        }
        _ => Value::Null,
    }
}

impl Operator {
    /// Each plugin's page in Settings, with its settings as saved.
    pub(super) fn show_plugin_pages(&self) {
        let list = self.plugin_list();
        let pages: Vec<crate::PluginPage> = list
            .plugins
            .iter()
            .map(|plugin| {
                let mut details = vec![
                    self.text
                        .text_with("plugin-version", &[("version", &plugin.version)]),
                ];
                if !plugin.author.is_empty() {
                    details.push(plugin.author.clone());
                }
                if !plugin.licence.is_empty() {
                    details.push(plugin.licence.clone());
                }
                details.push(signed_text(&self.text, plugin));
                let rows = setting_rows(plugin);
                crate::PluginPage {
                    id: plugin.id.as_str().into(),
                    name: plugin.name.as_str().into(),
                    on_text: self
                        .text
                        .text_with("plugin-on", &[("name", &plugin.name)])
                        .into(),
                    description: plugin.description.as_str().into(),
                    icon: plugin_icon(plugin).unwrap_or_default(),
                    has_icon: plugin_icon(plugin).is_some(),
                    on: plugin.enabled,
                    details: details.join(" · ").into(),
                    website: plugin.website.as_str().into(),
                    update: if plugin.update.is_empty() {
                        slint::SharedString::new()
                    } else {
                        self.text
                            .text_with("plugin-update-available", &[("version", &plugin.update)])
                            .into()
                    },
                    groups: ModelRc::new(VecModel::from(setting_groups(&rows))),
                    settings: ModelRc::new(VecModel::from(rows)),
                }
            })
            .collect();
        self.window
            .global::<crate::SettingsModel<'_>>()
            .set_plugin_pages(ModelRc::new(VecModel::from(pages)));
    }

    /// The plugin pages' words and callbacks.
    pub(super) fn connect_plugin_pages(&self) {
        let model = self.window.global::<crate::SettingsModel<'_>>();
        model.set_plugin_settings_heading(self.text.text("plugin-settings").into());
        model.set_plugin_website_text(self.text.text("plugin-website").into());
        model.set_check_plugin_updates_label(self.text.text("plugin-check-updates").into());
        model.set_plugin_update_action_text(self.text.text("plugin-update-action").into());
        let weak = self.this.clone();
        model.on_check_plugin_updates_now(move || {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade() {
                    operator.check_plugin_updates(true);
                }
            });
        });
        let page_id = |operator: &Operator, page: i32| -> Option<String> {
            let pages = operator
                .window
                .global::<crate::SettingsModel<'_>>()
                .get_plugin_pages();
            usize::try_from(page)
                .ok()
                .and_then(|page| slint::Model::row_data(&pages, page))
                .map(|page| page.id.to_string())
        };
        let weak = self.this.clone();
        model.on_plugin_toggled(move |page, on| {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade()
                    && let Some(id) = page_id(&operator, page)
                {
                    operator.dispatch(opal_api::SetPluginEnabled { id, enabled: on }.into());
                }
            });
        });
        let weak = self.this.clone();
        model.on_plugin_update(move |page| {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade()
                    && let Some(id) = page_id(&operator, page)
                {
                    operator.download_plugin_update(id);
                }
            });
        });
        let weak = self.this.clone();
        model.on_plugin_website(move |page| {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade()
                    && let Some(id) = page_id(&operator, page)
                {
                    operator.dispatch(opal_api::OpenPluginWebsite { id }.into());
                }
            });
        });
        // Edits change the page's rows; OK saves them.
        let weak = self.this.clone();
        model.on_plugin_setting_on(move |page, row, on| {
            if let Some(operator) = weak.upgrade() {
                operator.edit_plugin_setting(page, row, |setting| setting.on = on);
            }
        });
        let weak = self.this.clone();
        model.on_plugin_setting_text(move |page, row, text| {
            if let Some(operator) = weak.upgrade() {
                operator.edit_plugin_setting(page, row, |setting| setting.text = text);
            }
        });
        let weak = self.this.clone();
        model.on_plugin_setting_choice(move |page, row, index| {
            if let Some(operator) = weak.upgrade() {
                operator.edit_plugin_setting(page, row, |setting| setting.chosen = index);
            }
        });
        let weak = self.this.clone();
        model.on_plugin_setting_number(move |page, row, value| {
            if let Some(operator) = weak.upgrade() {
                operator.edit_plugin_setting(page, row, |setting| setting.number = value);
            }
        });
    }

    fn edit_plugin_setting(
        &self,
        page: i32,
        row: i32,
        change: impl FnOnce(&mut crate::PluginSetting),
    ) {
        let pages = self
            .window
            .global::<crate::SettingsModel<'_>>()
            .get_plugin_pages();
        let (Ok(page), Ok(row)) = (usize::try_from(page), usize::try_from(row)) else {
            return;
        };
        let Some(shown) = slint::Model::row_data(&pages, page) else {
            return;
        };
        if let Some(mut setting) = slint::Model::row_data(&shown.settings, row) {
            change(&mut setting);
            slint::Model::set_row_data(&shown.settings, row, setting);
        }
    }

    /// The commands that save the plugin settings changed in the dialog.
    pub(super) fn plugin_setting_changes(&self) -> Vec<opal_api::Command> {
        let list = self.plugin_list();
        let pages = self
            .window
            .global::<crate::SettingsModel<'_>>()
            .get_plugin_pages();
        let mut commands = Vec::new();
        for page in slint::Model::iter(&pages) {
            let Some(plugin) = list
                .plugins
                .iter()
                .find(|plugin| plugin.id == page.id.as_str())
            else {
                continue;
            };
            for row in slint::Model::iter(&page.settings) {
                let value = row_value(plugin, &row);
                let saved = plugin
                    .settings
                    .get(row.key.as_str())
                    .cloned()
                    .unwrap_or_default();
                if value != saved && !value.is_null() {
                    commands.push(
                        opal_api::SetPluginSetting {
                            id: plugin.id.clone(),
                            key: row.key.to_string(),
                            value,
                        }
                        .into(),
                    );
                }
            }
        }
        commands
    }
}

/// A plugin's own icon, if it has one that can be read. (Without one,
/// the page shows a puzzle piece.)
fn plugin_icon(plugin: &PluginInfo) -> Option<slint::Image> {
    if plugin.icon.is_empty() {
        return None;
    }
    slint::Image::load_from_path(std::path::Path::new(&plugin.icon)).ok()
}

impl Operator {
    /// Asks before removing plugin `id`, called `name`.
    pub(super) fn ask_to_remove_plugin(&self, id: &str, name: &str) {
        self.ask_question(
            super::app::Question::RemovePlugin(id.to_owned()),
            &self
                .text
                .text_with("plugin-remove-heading", &[("name", name)]),
            &self.text.text("plugin-remove-body"),
            &self.text.text("plugin-remove-confirm"),
            &self.text.text("settings-cancel"),
        );
    }
}

/// Whether a plugin is signed, and by whom: “Signed by Opal Presenter”,
/// “Signed · 4F2A 91C3 0B77 E512” or “Not signed”.
fn signed_text(text: &opal_i18n::Localiser, plugin: &PluginInfo) -> String {
    if !plugin.key_owner.is_empty() {
        text.text_with("plugin-signed-by", &[("owner", &plugin.key_owner)])
    } else if plugin.signed {
        text.text_with("plugin-signed-key", &[("key", &plugin.key_fingerprint)])
    } else {
        text.text("plugin-not-signed")
    }
}

/// What a plugin can do, in plain words: everything when it is added, only
/// what is new (`new`, as `plugin.inspect` lists it) when it updates.
fn permission_lines(
    text: &opal_i18n::Localiser,
    plugin: &PluginInfo,
    new: Option<&[String]>,
) -> Vec<String> {
    let shown = |what: &str| new.is_none_or(|new| new.iter().any(|item| item == what));
    let mut lines = Vec::new();
    if shown("commands") {
        let keys: &[&str] = match plugin.scope {
            opal_api::Scope::Read => &["plugin-can-read"],
            opal_api::Scope::Control => &["plugin-can-control"],
            opal_api::Scope::Edit => &["plugin-can-control", "plugin-can-edit"],
        };
        lines.extend(keys.iter().map(|key| text.text(key)));
    }
    for host in &plugin.network {
        if shown(&format!("network:{host}")) {
            lines.push(text.text_with("plugin-can-network", &[("host", host)]));
        }
    }
    if plugin.picked_files && shown("files") {
        lines.push(text.text("plugin-can-files"));
    }
    lines
}

impl Operator {
    /// Looks for newer versions of the plugins. Asked for (`said`), it
    /// says what it found; on its own (the daily check), it speaks only
    /// when there is an update.
    pub(super) fn check_plugin_updates(&self, said: bool) {
        let operator = self.rc();
        spawn(async move {
            let found = operator.core.ask(opal_api::CheckPluginUpdates {}).await;
            operator.refresh_plugins();
            let text = &operator.text;
            match found {
                Ok(found) if !found.updates.is_empty() => {
                    let count = found.updates.len().to_string();
                    operator.show_message(
                        &text.text_with("plugin-updates-found", &[("count", &count)]),
                        false,
                    );
                }
                Ok(found) if said && !found.problems.is_empty() => {
                    operator.show_message(&text.text("plugin-updates-unchecked"), true);
                }
                Ok(_) if said => {
                    operator.show_message(&text.text("plugin-updates-none"), false);
                }
                Err(error) if said => operator.show_error(&error),
                _ => {}
            }
        });
    }

    /// Downloads plugin `id`'s newer version, then asks whether to add it,
    /// as for any plugin file.
    fn download_plugin_update(&self, id: String) {
        let operator = self.rc();
        spawn(async move {
            match operator
                .core
                .ask(opal_api::DownloadPluginUpdate { id })
                .await
            {
                Ok(downloaded) => operator.inspect_plugin(downloaded.path),
                Err(error) => operator.show_error(&error),
            }
        });
    }

    /// Checks for plugin updates a little after start and then once a
    /// day, while Settings › General says to.
    pub(super) fn check_plugin_updates_daily(&self) {
        const DAY: std::time::Duration = std::time::Duration::from_hours(24);
        const START: std::time::Duration = std::time::Duration::from_secs(20);
        let check = {
            let weak = self.this.clone();
            move || {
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
                            .is_ok_and(|settings| settings.general.check_plugin_updates);
                        if on {
                            operator.check_plugin_updates(false);
                        }
                    });
                });
            }
        };
        slint::Timer::single_shot(START, check.clone());
        let timer = slint::Timer::default();
        timer.start(slint::TimerMode::Repeated, DAY, check);
        *self.plugin_update_timer.borrow_mut() = Some(timer);
    }

    /// Reads the plugin file at `path` and asks whether to add it.
    pub(super) fn inspect_plugin(&self, path: String) {
        let operator = self.rc();
        spawn(async move {
            let check = match operator
                .core
                .ask(opal_api::InspectPlugin { path: path.clone() })
                .await
            {
                Ok(check) => check,
                Err(error) => {
                    operator.show_error(&error);
                    return;
                }
            };
            operator.ask_to_add_plugin(&check, path);
        });
    }

    fn ask_to_add_plugin(&self, check: &opal_api::PluginCheck, path: String) {
        let text = &self.text;
        let plugin = &check.plugin;
        let update = check.installed_version.is_some();
        let model = self.window.global::<crate::PluginInstallModel<'_>>();
        let heading = if update {
            "plugin-update-heading"
        } else {
            "plugin-add-heading"
        };
        model.set_heading(text.text_with(heading, &[("name", &plugin.name)]).into());
        let icon = plugin_icon(plugin);
        model.set_has_icon(icon.is_some());
        model.set_icon(icon.unwrap_or_default());
        let mut details = if plugin.author.is_empty() {
            text.text_with("plugin-version", &[("version", &plugin.version)])
        } else {
            text.text_with(
                "plugin-by",
                &[("version", &plugin.version), ("author", &plugin.author)],
            )
        };
        if !plugin.licence.is_empty() {
            details = format!("{details} · {}", plugin.licence);
        }
        model.set_details(details.into());
        model.set_replaces(
            check
                .installed_version
                .as_ref()
                .map_or_default(|version| {
                    text.text_with("plugin-replaces", &[("version", version)])
                })
                .into(),
        );
        model.set_signed_text(signed_text(text, plugin).into());
        model.set_key_changed(check.key_changed);
        model.set_key_changed_text(text.text("plugin-key-changed").into());
        model.set_can_heading(text.text("plugin-can").into());
        let lines = permission_lines(
            text,
            plugin,
            update.then_some(check.new_permissions.as_slice()),
        );
        model.set_permissions(ModelRc::new(VecModel::from(
            lines
                .into_iter()
                .map(Into::into)
                .collect::<Vec<slint::SharedString>>(),
        )));
        model.set_confirm_text(
            text.text(if update {
                "plugin-update"
            } else {
                "plugin-add"
            })
            .into(),
        );
        model.set_cancel_text(text.text("settings-cancel").into());
        self.plugins.borrow_mut().adding = Some(path);
        model.set_open(true);
    }

    /// The install dialog's buttons.
    pub(super) fn connect_plugin_install(&self) {
        let model = self.window.global::<crate::PluginInstallModel<'_>>();
        let weak = self.this.clone();
        model.on_accepted(move || {
            opal_crash::guard(|| {
                let Some(operator) = weak.upgrade() else {
                    return;
                };
                operator
                    .window
                    .global::<crate::PluginInstallModel<'_>>()
                    .set_open(false);
                if let Some(path) = operator.plugins.borrow_mut().adding.take() {
                    operator.dispatch(opal_api::InstallPlugin { path }.into());
                }
            });
        });
        let weak = self.this.clone();
        model.on_cancelled(move || {
            if let Some(operator) = weak.upgrade() {
                operator
                    .window
                    .global::<crate::PluginInstallModel<'_>>()
                    .set_open(false);
                operator.plugins.borrow_mut().adding = None;
            }
        });
    }
}
