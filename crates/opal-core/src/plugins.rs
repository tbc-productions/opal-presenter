//! Installed plugins: the run-time registry beside the
//! static one. Plugins are read from the plugin folder when the core
//! starts and whenever one is added or removed; whether each is on, and its
//! settings, live in [`Settings::plugins`].
//!
//! A plugin's commands run as `plugin.run`: each declared step is parsed
//! by the static registry with the plugin's scope and dispatched like any
//! other command. Code (`plugin.wasm`) runs from phase 2.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{PoisonError, RwLock};

use opal_api::{
    ApiError, PluginCheck, PluginChoice, PluginCommand, PluginInfo, PluginList, PluginMenu,
    PluginPreset, Scope, Settings,
};
use opal_plugins::{Installed, Manifest, MenuPlace, PackageError, Step};
use serde_json::{Map, Value};

/// This Opal's version, which plugins name in their `opal` range.
const OPAL_VERSION: &str = env!("CARGO_PKG_VERSION");

/// The installed plugins.
#[derive(Debug, Default)]
pub(crate) struct Plugins {
    /// `plugins/` in the data folder; none keeps no plugins (tests).
    dir: Option<PathBuf>,
    installed: RwLock<Vec<Installed>>,
    problems: RwLock<Vec<String>>,
    /// Newer versions `plugin.check_updates` found, by plugin id.
    updates: RwLock<HashMap<String, opal_plugins::updates::Release>>,
}

/// A plugin command, found.
#[derive(Debug, Clone)]
pub(crate) struct Found {
    /// The plugin's id.
    pub(crate) plugin: String,
    /// The plugin's name.
    pub(crate) name: String,
    /// What its commands may do.
    pub(crate) scope: Scope,
    /// The steps, or none if the command needs code.
    pub(crate) steps: Option<Vec<Step>>,
    /// The plugin's settings schema.
    pub(crate) settings: Option<Value>,
}

fn not_added(name: &str, error: &PackageError) -> ApiError {
    match error {
        PackageError::Damaged(problem) => ApiError::PluginNotAdded {
            name: name.to_owned(),
            reason: "damaged".into(),
            problem: problem.clone(),
        },
        PackageError::NeedsOtherOpal { name, problem } => ApiError::PluginNotAdded {
            name: name.clone(),
            reason: "unsupported".into(),
            problem: problem.clone(),
        },
    }
}

impl Plugins {
    /// Reads the plugins installed in `dir`.
    pub(crate) fn load(dir: Option<PathBuf>) -> Self {
        let plugins = Self {
            dir,
            ..Self::default()
        };
        plugins.reload();
        plugins
    }

    /// Reads the plugin folder again.
    pub(crate) fn reload(&self) {
        let (found, problems) = self.dir.as_deref().map_or_default(Installed::load_all);
        for problem in &problems {
            eprintln!("[opal-core] plugin not loaded: {problem}");
        }
        *self
            .installed
            .write()
            .unwrap_or_else(PoisonError::into_inner) = found;
        *self
            .problems
            .write()
            .unwrap_or_else(PoisonError::into_inner) = problems;
    }

    fn installed(&self) -> Vec<Installed> {
        self.installed
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn get(&self, id: &str) -> Option<Installed> {
        self.installed
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .find(|plugin| plugin.manifest.id == id)
            .cloned()
    }

    /// The name of plugin `id`, in the interface's language, if it is
    /// installed.
    pub(crate) fn name(&self, id: &str) -> Option<String> {
        self.get(id)
            .map(|plugin| plugin.text(&plugin.manifest.name))
    }

    /// The folder of plugin `id`, if it is installed.
    pub(crate) fn folder(&self, id: &str) -> Option<PathBuf> {
        self.get(id).map(|plugin| plugin.folder)
    }

    /// The web page of plugin `id`, if it is installed.
    pub(crate) fn website(&self, id: &str) -> Option<String> {
        self.get(id).map(|plugin| plugin.manifest.website)
    }

    /// Whether `id` is an installed plugin.
    pub(crate) fn has(&self, id: &str) -> bool {
        self.get(id).is_some()
    }

    /// The plugin command `id`, whether its plugin is on or off.
    pub(crate) fn command(&self, id: &str) -> Option<Found> {
        let installed = self
            .installed
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        installed.iter().find_map(|plugin| {
            let command = plugin
                .manifest
                .contributes
                .commands
                .iter()
                .find(|command| command.id == id)?;
            Some(Found {
                plugin: plugin.manifest.id.clone(),
                name: plugin.text(&plugin.manifest.name),
                scope: plugin.manifest.permissions.commands,
                steps: command.run.clone(),
                settings: plugin.manifest.contributes.settings.clone(),
            })
        })
    }

    /// `plugin.list`.
    pub(crate) fn list(&self, settings: &Settings) -> PluginList {
        PluginList {
            plugins: self
                .installed()
                .iter()
                .map(|plugin| {
                    let mut info = info(plugin, settings.plugins.get(&plugin.manifest.id));
                    info.update = self
                        .update_for(plugin)
                        .map_or_default(|found| found.version);
                    info
                })
                .collect(),
            problems: self
                .problems
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .clone(),
        }
    }

    /// The newer version found for `plugin`, if it is still newer than
    /// the one installed.
    fn update_for(&self, plugin: &Installed) -> Option<opal_plugins::updates::Release> {
        self.updates
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&plugin.manifest.id)
            .filter(|found| {
                opal_plugins::version::compare(&found.version, &plugin.manifest.version).is_gt()
            })
            .cloned()
    }

    /// `plugin.check_updates`: reads every plugin's updates file. Blocks
    /// on the network.
    pub(crate) fn check_updates(&self) -> opal_api::PluginUpdates {
        let mut result = opal_api::PluginUpdates::default();
        let mut found = HashMap::new();
        for plugin in self.installed() {
            let manifest = &plugin.manifest;
            if manifest.updates.trim().is_empty() {
                continue;
            }
            let name = plugin.text(&manifest.name);
            match opal_plugins::updates::fetch(manifest.updates.trim()) {
                Ok(file) => {
                    if let Some(release) = file.newest(&manifest.version, OPAL_VERSION) {
                        result.updates.push(opal_api::PluginUpdate {
                            id: manifest.id.clone(),
                            name,
                            installed: manifest.version.clone(),
                            version: release.version.clone(),
                            notes: release.notes.clone(),
                        });
                        found.insert(manifest.id.clone(), release.clone());
                    }
                }
                Err(problem) => result.problems.push(format!("{name}: {problem}")),
            }
        }
        *self.updates.write().unwrap_or_else(PoisonError::into_inner) = found;
        result
    }

    /// `plugin.download_update`: downloads the newer version found for
    /// plugin `id` to a scratch folder. Blocks on the network.
    pub(crate) fn download_update(&self, id: &str) -> Result<opal_api::DownloadedPlugin, ApiError> {
        let plugin = self
            .get(id)
            .ok_or_else(|| ApiError::PluginNotFound { id: id.to_owned() })?;
        let name = plugin.text(&plugin.manifest.name);
        let failed = |problem: String| ApiError::PluginUpdateFailed {
            name: name.clone(),
            problem,
        };
        let release = self
            .update_for(&plugin)
            .ok_or_else(|| failed("no newer version was found; check for updates first".into()))?;
        let bytes = opal_plugins::updates::download(&release).map_err(&failed)?;
        let folder = std::env::temp_dir().join("opal-plugin-updates");
        let path = folder.join(format!("{id}-{}.opalplugin", release.version));
        std::fs::create_dir_all(&folder)
            .and_then(|()| std::fs::write(&path, bytes))
            .map_err(|error| failed(error.to_string()))?;
        Ok(opal_api::DownloadedPlugin {
            path: path.to_string_lossy().into_owned(),
        })
    }

    /// `plugin.inspect`: reads the file at `path`, unpacked into a
    /// scratch folder so its strings can be read, then thrown away.
    pub(crate) fn inspect(&self, path: &Path) -> Result<PluginCheck, ApiError> {
        let package = opal_plugins::package::read(path, OPAL_VERSION)
            .map_err(|error| not_added("", &error))?;
        let scratch = std::env::temp_dir().join(format!(
            "opal-plugin-inspect-{}-{}",
            std::process::id(),
            package.manifest.id
        ));
        let unpacked = opal_plugins::package::unpack(path, &scratch, &package.manifest.id)
            .and_then(|folder| Installed::load(&folder));
        let _ = std::fs::remove_dir_all(&scratch);
        let mut plugin = info(
            &unpacked.map_err(|error| not_added(&package.manifest.name, &error))?,
            None,
        );
        plugin.folder.clear();
        plugin.icon.clear();
        plugin.signed = package.signer.is_some();
        plugin.key_fingerprint = package
            .signer
            .as_ref()
            .map_or_default(|signer| signer.fingerprint.clone());
        plugin.key_owner = package
            .signer
            .as_ref()
            .and_then(|signer| signer.known_as.clone())
            .unwrap_or_default();
        let installed = self.get(&plugin.id);
        let key_changed = installed.as_ref().is_some_and(|old| {
            old.signer
                .as_ref()
                .is_some_and(|old| package.signer.as_ref().is_none_or(|new| new.key != old.key))
        });
        let new_permissions = installed
            .as_ref()
            .map_or_default(|old| new_permissions(&old.manifest, &package.manifest));
        Ok(PluginCheck {
            installed_version: installed.map(|old| old.manifest.version),
            plugin,
            new_permissions,
            key_changed,
        })
    }

    /// `plugin.install`: checks and unpacks the file at `path`, replacing
    /// an installed version, and reads the plugins again. Returns its id.
    pub(crate) fn install(&self, path: &Path) -> Result<String, ApiError> {
        let Some(dir) = &self.dir else {
            return Err(ApiError::Internal {
                problem: "this Opal keeps no plugins".into(),
            });
        };
        let package = opal_plugins::package::read(path, OPAL_VERSION)
            .map_err(|error| not_added("", &error))?;
        let id = package.manifest.id.clone();
        opal_plugins::package::unpack(path, dir, &id)
            .map_err(|error| not_added(&package.manifest.name, &error))?;
        self.reload();
        Ok(id)
    }

    /// `plugin.new`.
    pub(crate) fn new_plugin(
        folder: &Path,
        id: &str,
        name: &str,
        code: bool,
    ) -> Result<(), ApiError> {
        if !opal_plugins::manifest::is_reverse_dns(id) {
            return Err(ApiError::PluginInvalid {
                problems: format!("`{id}` must be reverse-DNS, such as `org.example.tools`"),
            });
        }
        opal_plugins::authoring::scaffold(folder, id, name.trim(), code).map_err(|error| {
            ApiError::FileError {
                path: folder.display().to_string(),
                problem: error.to_string(),
            }
        })
    }

    /// `plugin.validate`.
    pub(crate) fn validate(folder: &Path) -> opal_api::PluginValidation {
        opal_api::PluginValidation {
            problems: opal_plugins::authoring::validate(folder, OPAL_VERSION),
        }
    }

    /// `plugin.pack`, refusing a plugin with problems.
    pub(crate) fn pack(folder: &Path, file: &Path) -> Result<(), ApiError> {
        let problems = opal_plugins::authoring::validate(folder, OPAL_VERSION);
        if !problems.is_empty() {
            return Err(ApiError::PluginInvalid {
                problems: problems.join("; "),
            });
        }
        opal_plugins::authoring::pack(folder, file, None).map_err(|error| ApiError::FileError {
            path: file.display().to_string(),
            problem: error.to_string(),
        })
    }

    /// `plugin.load_folder`: packs the folder to a scratch file and adds
    /// that.
    pub(crate) fn load_folder(&self, folder: &Path) -> Result<String, ApiError> {
        let file = std::env::temp_dir().join(format!(
            "opal-plugin-folder-{}-{}.opalplugin",
            std::process::id(),
            folder
                .file_name()
                .map_or_default(|name| name.to_string_lossy().into_owned())
        ));
        Self::pack(folder, &file)?;
        let installed = self.install(&file);
        let _ = std::fs::remove_file(&file);
        installed
    }

    /// `plugin.log`.
    pub(crate) fn log(&self, id: &str) -> Result<opal_api::PluginLog, ApiError> {
        if self.get(id).is_none() {
            return Err(ApiError::PluginNotFound { id: id.to_owned() });
        }
        let text = self
            .dir
            .as_deref()
            .and_then(Path::parent)
            .and_then(|data| std::fs::read_to_string(opal_plugins::log_file(data, id)).ok())
            .unwrap_or_default();
        Ok(opal_api::PluginLog { text })
    }

    /// `plugin.remove`: deletes the plugin's folder.
    pub(crate) fn remove(&self, id: &str) -> Result<(), ApiError> {
        let plugin = self
            .get(id)
            .ok_or_else(|| ApiError::PluginNotFound { id: id.into() })?;
        std::fs::remove_dir_all(&plugin.folder).map_err(|error| ApiError::FileError {
            path: plugin.folder.display().to_string(),
            problem: error.to_string(),
        })?;
        self.reload();
        Ok(())
    }

    /// The plugin `id`'s settings schema, if it is installed.
    pub(crate) fn settings_schema(&self, id: &str) -> Result<Option<Value>, ApiError> {
        self.get(id)
            .map(|plugin| plugin.manifest.contributes.settings)
            .ok_or_else(|| ApiError::PluginNotFound { id: id.into() })
    }
}

/// What `new` may do that `old` may not.
fn new_permissions(old: &Manifest, new: &Manifest) -> Vec<String> {
    let mut found = Vec::new();
    if new.permissions.commands > old.permissions.commands {
        found.push("commands".to_owned());
    }
    for host in &new.permissions.network {
        if !old.permissions.network.contains(host) {
            found.push(format!("network:{host}"));
        }
    }
    if !new.permissions.files.is_empty() && old.permissions.files.is_empty() {
        found.push("files".to_owned());
    }
    found
}

/// A plugin as the bus describes it, its words looked up.
fn info(plugin: &Installed, choice: Option<&PluginChoice>) -> PluginInfo {
    let manifest = &plugin.manifest;
    let contributes = &manifest.contributes;
    let title_of = |command: &str| {
        contributes
            .commands
            .iter()
            .find(|found| found.id == command)
            .map_or_default(|found| plugin.text(&found.title))
    };
    let schema = contributes
        .settings
        .clone()
        .map_or(Value::Null, |schema| localise_schema(plugin, schema));
    PluginInfo {
        id: manifest.id.clone(),
        name: plugin.text(&manifest.name),
        description: plugin.text(&manifest.description),
        version: manifest.version.clone(),
        author: manifest
            .author
            .as_ref()
            .map_or_default(|author| plugin.text(&author.name)),
        author_url: manifest
            .author
            .as_ref()
            .map_or_default(|author| author.url.clone()),
        website: manifest.website.clone(),
        licence: manifest.licence.clone(),
        icon: if manifest.icon.is_empty() {
            String::new()
        } else {
            plugin.folder.join(&manifest.icon).display().to_string()
        },
        signed: plugin.signer.is_some(),
        key_fingerprint: plugin
            .signer
            .as_ref()
            .map_or_default(|signer| signer.fingerprint.clone()),
        key_owner: plugin
            .signer
            .as_ref()
            .and_then(|signer| signer.known_as.clone())
            .unwrap_or_default(),
        has_code: plugin.has_code,
        enabled: !choice.is_some_and(|choice| choice.off),
        folder: plugin.folder.display().to_string(),
        scope: manifest.permissions.commands,
        network: manifest.permissions.network.clone(),
        picked_files: !manifest.permissions.files.is_empty(),
        commands: contributes
            .commands
            .iter()
            .map(|command| PluginCommand {
                id: command.id.clone(),
                title: plugin.text(&command.title),
                description: plugin.text(&command.description),
                scope: manifest.permissions.commands,
                args: command.args.clone().unwrap_or(Value::Null),
                shortcut: command.shortcut.clone(),
            })
            .collect(),
        menus: contributes
            .menus
            .iter()
            .filter_map(|menu| {
                let place = match menu.place {
                    MenuPlace::Tools => "tools",
                    MenuPlace::FileImport => "file.import",
                    MenuPlace::FileExport => "file.export",
                    MenuPlace::View => "view",
                    MenuPlace::Unknown => return None,
                };
                Some(PluginMenu {
                    place: place.to_owned(),
                    command: menu.command.clone(),
                    title: if menu.title.is_empty() {
                        title_of(&menu.command)
                    } else {
                        plugin.text(&menu.title)
                    },
                })
            })
            .collect(),
        presets: contributes
            .presets
            .iter()
            .map(|preset| PluginPreset {
                id: preset.id.clone(),
                name: plugin.text(&preset.name),
                tree: preset.tree.clone(),
            })
            .collect(),
        events: contributes.events.clone(),
        update: String::new(),
        settings: settings_values(contributes.settings.as_ref(), choice),
        settings_schema: schema,
    }
}

/// The schema with its titles and descriptions looked up.
fn localise_schema(plugin: &Installed, mut schema: Value) -> Value {
    fn walk(plugin: &Installed, value: &mut Value) {
        match value {
            Value::Object(map) => {
                for (key, item) in map.iter_mut() {
                    if let ("title" | "description", Value::String(text)) =
                        (key.as_str(), &mut *item)
                    {
                        *text = plugin.text(text);
                    } else if let ("enumTitles", Value::Array(titles)) = (key.as_str(), &mut *item)
                    {
                        for title in titles {
                            if let Value::String(text) = title {
                                *text = plugin.text(text);
                            }
                        }
                    } else {
                        walk(plugin, item);
                    }
                }
            }
            Value::Array(items) => items.iter_mut().for_each(|item| walk(plugin, item)),
            _ => {}
        }
    }
    walk(plugin, &mut schema);
    schema
}

/// A plugin's settings: those set, then the schema's defaults.
pub(crate) fn settings_values(
    schema: Option<&Value>,
    choice: Option<&PluginChoice>,
) -> Map<String, Value> {
    let mut values = Map::new();
    if let Some(Value::Object(properties)) = schema.and_then(|schema| schema.get("properties")) {
        for (key, property) in properties {
            if let Some(default) = property.get("default") {
                values.insert(key.clone(), default.clone());
            }
        }
    }
    if let Some(choice) = choice {
        for (key, value) in &choice.settings {
            values.insert(key.clone(), value.clone());
        }
    }
    values
}

/// Checks `value` against the schema's property `key`. Null is always
/// fine: it goes back to the default.
pub(crate) fn check_setting(
    schema: Option<&Value>,
    key: &str,
    value: &Value,
) -> Result<(), ApiError> {
    let invalid = |problem: String| ApiError::InvalidArguments {
        command: "plugin.set_setting".into(),
        problem,
    };
    let Some(property) = schema
        .and_then(|schema| schema.get("properties"))
        .and_then(|properties| properties.get(key))
    else {
        return Err(invalid(format!("the plugin has no setting `{key}`")));
    };
    if value.is_null() {
        return Ok(());
    }
    if let Some(Value::Array(choices)) = property.get("enum")
        && !choices.contains(value)
    {
        return Err(invalid(format!(
            "`{key}` must be one of {}",
            Value::Array(choices.clone())
        )));
    }
    let fits = match property.get("type").and_then(Value::as_str) {
        Some("boolean") => value.is_boolean(),
        Some("string") => value.is_string(),
        Some("integer") => value.is_i64() || value.is_u64(),
        Some("number") => value.is_number(),
        _ => true,
    };
    if !fits {
        return Err(invalid(format!("`{key}` must be a {}", property["type"])));
    }
    let number = value.as_f64();
    if let (Some(v), Some(least)) = (number, property.get("minimum").and_then(Value::as_f64))
        && v < least
    {
        return Err(invalid(format!("`{key}` must be at least {least}")));
    }
    if let (Some(v), Some(most)) = (number, property.get("maximum").and_then(Value::as_f64))
        && v > most
    {
        return Err(invalid(format!("`{key}` must be at most {most}")));
    }
    Ok(())
}

/// A step's arguments with `{{args.name}}` and `{{settings.name}}`
/// replaced. A string that is only a placeholder becomes the value itself
/// (a number stays a number); a placeholder inside other words becomes
/// its text. A missing name becomes null, or nothing inside words.
pub(crate) fn fill(template: &Value, args: &Value, settings: &Map<String, Value>) -> Value {
    let lookup = |name: &str| -> Option<Value> {
        let name = name.trim();
        if let Some(key) = name.strip_prefix("args.") {
            args.get(key).cloned()
        } else if let Some(key) = name.strip_prefix("settings.") {
            settings.get(key).cloned()
        } else {
            None
        }
    };
    match template {
        Value::String(text) => {
            if let Some(name) = text
                .trim()
                .strip_prefix("{{")
                .and_then(|rest| rest.strip_suffix("}}"))
                .filter(|name| !name.contains("{{") && !name.contains("}}"))
            {
                return lookup(name).unwrap_or(Value::Null);
            }
            let mut out = String::new();
            let mut rest = text.as_str();
            while let Some(start) = rest.find("{{") {
                out.push_str(&rest[..start]);
                let Some(end) = rest[start..].find("}}") else {
                    break;
                };
                match lookup(&rest[start + 2..start + end]) {
                    Some(Value::String(found)) => out.push_str(&found),
                    Some(Value::Null) | None => {}
                    Some(found) => out.push_str(&found.to_string()),
                }
                rest = &rest[start + end + 2..];
            }
            out.push_str(rest);
            Value::String(out)
        }
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| fill(item, args, settings))
                .collect(),
        ),
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, item)| (key.clone(), fill(item, args, settings)))
                .collect(),
        ),
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn placeholders_are_filled() {
        let args = json!({ "scene": "Lobby", "count": 3 });
        let settings = Map::from_iter([("prefix".to_owned(), json!("Cam"))]);
        let filled = fill(
            &json!({ "scene": "{{args.scene}}", "n": "{{ args.count }}",
                     "label": "{{settings.prefix}} {{args.count}}{{args.none}}",
                     "list": ["{{args.missing}}", 4] }),
            &args,
            &settings,
        );
        assert_eq!(
            filled,
            json!({ "scene": "Lobby", "n": 3, "label": "Cam 3", "list": [null, 4] })
        );
    }

    #[test]
    fn settings_are_checked_against_the_schema() {
        let schema = json!({ "type": "object", "properties": {
            "on": { "type": "boolean", "default": true },
            "scene": { "type": "string", "enum": ["A", "B"] },
            "delay": { "type": "integer", "minimum": 0, "maximum": 10 }
        }});
        let schema = Some(&schema);
        assert!(check_setting(schema, "on", &json!(false)).is_ok());
        assert!(check_setting(schema, "on", &json!("yes")).is_err());
        assert!(check_setting(schema, "scene", &json!("C")).is_err());
        assert!(check_setting(schema, "delay", &json!(11)).is_err());
        assert!(check_setting(schema, "delay", &json!(1.5)).is_err());
        assert!(check_setting(schema, "delay", &Value::Null).is_ok());
        assert!(check_setting(schema, "other", &json!(1)).is_err());
        let choice = PluginChoice {
            off: false,
            settings: [("delay".to_owned(), json!(4))].into(),
        };
        assert_eq!(
            Value::Object(settings_values(schema, Some(&choice))),
            json!({ "on": true, "delay": 4 })
        );
    }
}
