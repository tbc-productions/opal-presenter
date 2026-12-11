//! `manifest.json`: what a plugin is and what it adds, as
//! `docs/plugins/manifest.md` describes it. Unknown fields are kept, so a
//! manifest written for a newer Opal reads and writes back unchanged.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use opal_api::Scope;

/// The manifest's `format`.
pub const FORMAT: &str = "opal.plugin";
/// The newest manifest format version this Opal reads.
pub const FORMAT_VERSION: u32 = 1;

/// A plugin's manifest.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    /// Always `opal.plugin`.
    pub format: String,
    /// The manifest format version: 1.
    pub format_version: u32,
    /// Reverse-DNS, such as `org.example.planning-centre`. Never changes.
    pub id: String,
    /// Its version, such as `1.2.0`.
    pub version: String,
    /// Its name, or `@key` for a string in its Fluent files.
    pub name: String,
    /// What it does, in a sentence, or `@key`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Who made it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<Author>,
    /// Its web page.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub website: String,
    /// Its licence, as an SPDX expression such as `MIT`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub licence: String,
    /// Its icon: an SVG in the package, such as `icons/plan.svg`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub icon: String,
    /// The Opal versions it was made for, such as `>=0.2, <2`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub opal: String,
    /// The code interface its code expects, such as `opal:plugin/host@1.0`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub host: String,
    /// What it may do.
    #[serde(default)]
    pub permissions: Permissions,
    /// An HTTPS JSON file listing its versions, for updates.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub updates: String,
    /// What it adds to Opal.
    #[serde(default)]
    pub contributes: Contributes,
    /// Fields this Opal doesn't know, kept as they are.
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

/// Who made a plugin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Author {
    /// A person's or an organisation's name.
    pub name: String,
    /// Their web page.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub url: String,
    /// Fields this Opal doesn't know.
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

/// What a plugin may do. Nothing that isn't listed is granted.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Permissions {
    /// The most its commands may do: `read`, `control` or `edit`.
    #[serde(default)]
    pub commands: Scope,
    /// The hosts its code may reach, over HTTPS.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub network: Vec<String>,
    /// `picked`: files the user chooses in a dialog Opal shows.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub files: String,
    /// Fields this Opal doesn't know.
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

/// What a plugin adds. Kinds this Opal doesn't know are kept in `other`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Contributes {
    /// Commands.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commands: Vec<CommandContribution>,
    /// Menu entries.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub menus: Vec<MenuContribution>,
    /// Workspace layouts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub presets: Vec<PresetContribution>,
    /// Its settings, as a JSON Schema object.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings: Option<Value>,
    /// The events its code wants, by their API names (such as
    /// `live_slide_changed`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub events: Vec<String>,
    /// Kinds of contribution this Opal doesn't know.
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

/// A command a plugin adds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CommandContribution {
    /// Under the plugin's id, such as `org.example.planning-centre.sync`.
    pub id: String,
    /// Its title, or `@key`.
    pub title: String,
    /// What it does, or `@key`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// An SVG in the package.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub icon: String,
    /// Its arguments, as a JSON Schema object.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<Value>,
    /// A default shortcut, such as `Ctrl+Shift+P`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub shortcut: String,
    /// Opal commands to run, in order. Without it, the plugin's code
    /// handles the command.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<Vec<Step>>,
    /// Fields this Opal doesn't know.
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

/// One Opal command in a plugin command's `run`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Step {
    /// An Opal command id, such as `live.blank`.
    pub command: String,
    /// Its arguments. Strings may hold `{{args.name}}` and
    /// `{{settings.name}}`.
    #[serde(default = "empty_object")]
    pub args: Value,
}

fn empty_object() -> Value {
    Value::Object(Map::new())
}

/// Where a plugin's menu entry goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MenuPlace {
    /// A submenu with the plugin's name at the end of Tools.
    #[serde(rename = "tools")]
    Tools,
    /// The end of File › Import.
    #[serde(rename = "file.import")]
    FileImport,
    /// The end of File › Export.
    #[serde(rename = "file.export")]
    FileExport,
    /// The end of View.
    #[serde(rename = "view")]
    View,
    /// A place this Opal doesn't know: the entry isn't shown.
    #[serde(other)]
    Unknown,
}

/// A menu entry a plugin adds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MenuContribution {
    /// One of the plugin's commands.
    pub command: String,
    /// Where it goes.
    pub place: MenuPlace,
    /// Its words, or `@key`; the command's title if empty.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// Fields this Opal doesn't know.
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

/// A workspace layout a plugin adds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PresetContribution {
    /// Under the plugin's id.
    pub id: String,
    /// Its name, or `@key`.
    pub name: String,
    /// The layout, as `layout.restore` takes it.
    pub tree: Value,
    /// Fields this Opal doesn't know.
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

impl Manifest {
    /// Every problem that stops this Opal using the manifest, in English.
    #[must_use]
    pub fn problems(&self) -> Vec<String> {
        let mut problems = Vec::new();
        if self.format != FORMAT {
            problems.push(format!("`format` is `{}`, not `{FORMAT}`", self.format));
        }
        if self.format_version == 0 || self.format_version > FORMAT_VERSION {
            problems.push(format!(
                "`formatVersion` {} is not one this Opal reads (it reads {FORMAT_VERSION})",
                self.format_version
            ));
        }
        if !is_reverse_dns(&self.id) {
            problems.push(format!(
                "`id` `{}` must be reverse-DNS, such as `org.example.tool`",
                self.id
            ));
        }
        if crate::version::parse(&self.version).is_none() {
            problems.push(format!("`version` `{}` is not a version", self.version));
        }
        if self.name.trim().is_empty() {
            problems.push("`name` is empty".into());
        }
        if !self.opal.is_empty() && crate::version::Range::parse(&self.opal).is_none() {
            problems.push(format!("`opal` `{}` is not a version range", self.opal));
        }
        let own = |id: &str| {
            id.strip_prefix(self.id.as_str())
                .and_then(|rest| rest.strip_prefix('.'))
                .is_some_and(|rest| !rest.is_empty() && is_id_part(rest))
        };
        let mut seen = std::collections::BTreeSet::new();
        for command in &self.contributes.commands {
            if !own(&command.id) {
                problems.push(format!(
                    "command `{}` must be named under `{}.`",
                    command.id, self.id
                ));
            }
            if !seen.insert(command.id.as_str()) {
                problems.push(format!("command `{}` is listed twice", command.id));
            }
            if command.title.trim().is_empty() {
                problems.push(format!("command `{}` has no title", command.id));
            }
            for step in command.run.iter().flatten() {
                if step.command.starts_with("plugin.") {
                    problems.push(format!(
                        "command `{}` runs `{}`; plugin commands can't run plugin commands",
                        command.id, step.command
                    ));
                }
            }
        }
        for menu in &self.contributes.menus {
            if !seen.contains(menu.command.as_str()) {
                problems.push(format!(
                    "a menu entry runs `{}`, which the plugin doesn't add",
                    menu.command
                ));
            }
        }
        let mut presets = std::collections::BTreeSet::new();
        for preset in &self.contributes.presets {
            if !own(&preset.id) || !presets.insert(preset.id.as_str()) {
                problems.push(format!(
                    "layout `{}` must be named once, under `{}.`",
                    preset.id, self.id
                ));
            }
        }
        problems
    }

    /// Whether the plugin brings code, which runs from phase 2.
    #[must_use]
    pub fn has_code_commands(&self) -> bool {
        self.contributes
            .commands
            .iter()
            .any(|command| command.run.is_none())
    }
}

/// Whether `id` is reverse-DNS: two or more dot-separated parts of
/// lowercase letters, digits and dashes.
#[must_use]
pub fn is_reverse_dns(id: &str) -> bool {
    id.split('.').count() >= 2 && id.split('.').all(is_id_part) && id.len() <= 128
}

fn is_id_part(part: &str) -> bool {
    !part.is_empty()
        && part.len() <= 64
        && part
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
        && !part.starts_with('-')
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn sample() -> Manifest {
        serde_json::from_value(serde_json::json!({
            "format": "opal.plugin", "formatVersion": 1,
            "id": "org.example.stream", "version": "1.0.0", "name": "Stream",
            "permissions": { "commands": "control" },
            "contributes": {
                "commands": [{ "id": "org.example.stream.blank", "title": "Blank stream",
                    "run": [{ "command": "live.blank_to_black" }] }],
                "menus": [{ "command": "org.example.stream.blank", "place": "tools" },
                          { "command": "org.example.stream.blank", "place": "service.entry" }],
                "panels": [{ "id": "later" }]
            },
            "future": { "kept": true }
        }))
        .unwrap()
    }

    #[test]
    fn a_good_manifest_has_no_problems() {
        let manifest = sample();
        assert_eq!(manifest.problems(), Vec::<String>::new());
        assert_eq!(manifest.permissions.commands, Scope::Control);
        assert_eq!(manifest.contributes.menus[1].place, MenuPlace::Unknown);
        assert!(!manifest.has_code_commands());
    }

    #[test]
    fn unknown_fields_are_kept() {
        let manifest = sample();
        let back = serde_json::to_value(&manifest).unwrap();
        assert_eq!(back["future"]["kept"], true);
        assert_eq!(back["contributes"]["panels"][0]["id"], "later");
    }

    #[test]
    fn contributions_must_be_named_under_the_plugin() {
        let mut manifest = sample();
        manifest.contributes.commands[0].id = "org.other.blank".into();
        manifest.contributes.commands[0].run = Some(vec![Step {
            command: "plugin.run".into(),
            args: empty_object(),
        }]);
        let problems = manifest.problems().join("\n");
        assert!(problems.contains("named under"), "{problems}");
        assert!(problems.contains("plugin commands can't"), "{problems}");
        assert!(problems.contains("doesn't add"), "{problems}");
    }

    #[test]
    fn ids_are_reverse_dns() {
        assert!(is_reverse_dns("org.example.planning-centre"));
        for id in ["example", "Org.example", "org..x", "org.ex ample", "org.-x"] {
            assert!(!is_reverse_dns(id), "{id}");
        }
    }
}
