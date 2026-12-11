//! Plugins as the bus describes them (`plugin.list`, `plugin.inspect`),
//! and what this computer keeps for each (`Settings::plugins`).

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::Scope;

/// A plugin, with its words already in the interface's language.
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is a separate fact about the plugin, as `plugin.list` reports it"
)]
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PluginInfo {
    /// Reverse-DNS, such as `org.example.planning-centre`.
    pub id: String,
    /// Its name.
    pub name: String,
    /// What it does.
    pub description: String,
    /// Its version, such as `1.2.0`.
    pub version: String,
    /// Who made it.
    pub author: String,
    /// The maker's web page.
    pub author_url: String,
    /// Its web page.
    pub website: String,
    /// Its licence, such as `MIT`.
    pub licence: String,
    /// Its icon file, inside its folder; empty if none.
    pub icon: String,
    /// Whether it is signed: its files match a signature made with its
    /// publisher key.
    pub signed: bool,
    /// The publisher key's short fingerprint, such as `4F2A 91C3 0B77
    /// E512`; empty when it isn't signed.
    pub key_fingerprint: String,
    /// Who the key belongs to, when Opal knows it (such as Opal
    /// Presenter); otherwise empty.
    pub key_owner: String,
    /// Whether it has code. Code runs from a later version of Opal; its
    /// declared parts work now.
    pub has_code: bool,
    /// Whether it is turned on (`plugin.set_enabled`).
    pub enabled: bool,
    /// Its folder on this computer; empty for a file not yet installed.
    pub folder: String,
    /// The most its commands may do.
    pub scope: Scope,
    /// The hosts its code may reach.
    pub network: Vec<String>,
    /// Whether it may open files the user chooses.
    pub picked_files: bool,
    /// The commands it adds.
    pub commands: Vec<PluginCommand>,
    /// The menu entries it adds.
    pub menus: Vec<PluginMenu>,
    /// The workspace layouts it adds.
    pub presets: Vec<PluginPreset>,
    /// The events its code asks for, by their API names.
    pub events: Vec<String>,
    /// A newer version `plugin.check_updates` found, such as `1.2.0`;
    /// empty if none was found.
    pub update: String,
    /// Its settings, as a JSON Schema object (with titles in the
    /// interface's language); null if it has none.
    pub settings_schema: Value,
    /// Its settings' values: those set, then the schema's defaults.
    pub settings: Map<String, Value>,
}

/// A command a plugin adds.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PluginCommand {
    /// Its id, under the plugin's.
    pub id: String,
    /// Its title.
    pub title: String,
    /// What it does.
    pub description: String,
    /// What it needs: the plugin's scope.
    pub scope: Scope,
    /// Its arguments, as a JSON Schema object; null if none.
    pub args: Value,
    /// Its default shortcut, such as `Ctrl+Shift+P`; empty if none.
    pub shortcut: String,
}

/// A menu entry a plugin adds.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PluginMenu {
    /// `tools`, `file.import`, `file.export` or `view`.
    pub place: String,
    /// The plugin command it runs.
    pub command: String,
    /// Its words.
    pub title: String,
}

/// A workspace layout a plugin adds.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PluginPreset {
    /// Its id, under the plugin's.
    pub id: String,
    /// Its name.
    pub name: String,
    /// The layout, as `layout.restore` takes it.
    pub tree: Value,
}

/// The answer to `plugin.list`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PluginList {
    /// The installed plugins, by id.
    pub plugins: Vec<PluginInfo>,
    /// Plugin folders that couldn't be read, in English.
    pub problems: Vec<String>,
}

/// The answer to `plugin.inspect`: a plugin file, before it is added.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PluginCheck {
    /// The plugin in the file.
    pub plugin: PluginInfo,
    /// The version installed now, if any.
    pub installed_version: Option<String>,
    /// What the file may do that the installed version may not, when it
    /// updates one: `commands` (a wider scope), `network:<host>` and
    /// `files`.
    pub new_permissions: Vec<String>,
    /// It updates a signed plugin, but isn't signed with the same key.
    pub key_changed: bool,
}

/// What this computer keeps for one plugin.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PluginChoice {
    /// Turned off (`plugin.set_enabled`). Plugins start on.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub off: bool,
    /// Its settings, by key (`plugin.set_setting`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub settings: BTreeMap<String, Value>,
}

/// What `plugin.check_updates` found.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PluginUpdates {
    /// The plugins with a newer version that works with this Opal.
    pub updates: Vec<PluginUpdate>,
    /// Plugins whose updates file couldn't be read, each as “name: what
    /// went wrong”, in English.
    pub problems: Vec<String>,
}

/// A newer version of an installed plugin.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PluginUpdate {
    /// The plugin's id.
    pub id: String,
    /// Its name.
    pub name: String,
    /// The installed version.
    pub installed: String,
    /// The newer version.
    pub version: String,
    /// What is new, from its updates file; empty if it says nothing.
    pub notes: String,
}

/// A plugin file `plugin.download_update` downloaded.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DownloadedPlugin {
    /// Where it is, as a full path.
    pub path: String,
}

/// What `plugin.validate` found.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PluginValidation {
    /// What is wrong, in English; empty if nothing.
    pub problems: Vec<String>,
}

/// A plugin's log (`plugin.log`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PluginLog {
    /// One line per entry: seconds since 1970, the level, then the text.
    pub text: String,
}

/// The commands for making plugins. The command palette and MCP offer them
/// only in developer mode (Settings › General).
pub const DEVELOPER_COMMANDS: &[&str] = &[
    "plugin.new",
    "plugin.load_folder",
    "plugin.validate",
    "plugin.pack",
    "plugin.log",
];
