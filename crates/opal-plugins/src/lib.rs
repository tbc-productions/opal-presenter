//! Opal plugin files: their manifests, checking, unpacking and strings
//! (`docs/plugins/`).
//!
//! This crate only reads and writes files. The core decides what an
//! installed plugin may do and runs its commands.

pub mod authoring;
pub mod manifest;
pub mod package;
pub mod signing;
pub mod updates;
pub mod version;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub use manifest::{
    CommandContribution, Contributes, Manifest, MenuContribution, MenuPlace, Permissions,
    PresetContribution, Step,
};
pub use package::{Package, PackageError};

/// The interface's locale: plugin strings are looked up in it first, then
/// in `en-AU`.
const LOCALE: &str = "en-AU";

/// An installed plugin, read from its folder.
#[derive(Debug, Clone)]
pub struct Installed {
    /// Its manifest.
    pub manifest: Manifest,
    /// Its folder: `plugins/<id>/`.
    pub folder: PathBuf,
    /// Whether it has code, run from phase 2.
    pub has_code: bool,
    /// Who signed it, from its publisher key (checked when it was added).
    pub signer: Option<signing::Signer>,
    /// Its `@key` strings, looked up.
    strings: BTreeMap<String, String>,
}

impl Installed {
    /// Reads the plugin in `folder`.
    pub fn load(folder: &Path) -> Result<Self, PackageError> {
        let text = std::fs::read_to_string(folder.join("manifest.json")).map_err(|error| {
            PackageError::Damaged(format!("manifest.json can't be read: {error}"))
        })?;
        let manifest = package::parse_manifest(&text)?;
        let problems = manifest.problems();
        if !problems.is_empty() {
            return Err(PackageError::Damaged(problems.join("; ")));
        }
        let strings = strings(folder, &serde_json::to_value(&manifest).unwrap_or_default());
        Ok(Self {
            has_code: folder.join(package::CODE_FILE).is_file(),
            signer: std::fs::read_to_string(folder.join(signing::PUBLIC_KEY_FILE))
                .ok()
                .and_then(|key| signing::Signer::from_public_key(&key).ok()),
            folder: folder.to_path_buf(),
            manifest,
            strings,
        })
    }

    /// Reads every plugin installed in `plugins`, sorted by id. Folders
    /// that can't be read are returned as problems, in English.
    #[must_use]
    pub fn load_all(plugins: &Path) -> (Vec<Self>, Vec<String>) {
        let mut found = Vec::new();
        let mut problems = Vec::new();
        let Ok(entries) = std::fs::read_dir(plugins) else {
            return (found, problems);
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name();
            if !path.is_dir() || name.to_string_lossy().starts_with('.') {
                continue;
            }
            match Self::load(&path) {
                Ok(plugin) if plugin.manifest.id == *name.to_string_lossy() => found.push(plugin),
                Ok(plugin) => problems.push(format!(
                    "{} holds plugin {}, not {}",
                    path.display(),
                    plugin.manifest.id,
                    name.to_string_lossy()
                )),
                Err(error) => problems.push(format!("{}: {error}", path.display())),
            }
        }
        found.sort_by(|a, b| a.manifest.id.cmp(&b.manifest.id));
        (found, problems)
    }

    /// `text`, or the string it names when it is `@key`.
    #[must_use]
    pub fn text(&self, text: &str) -> String {
        localise(&self.strings, text)
    }
}

/// Looks up `@key` texts in `strings`; other texts are returned as they are.
#[must_use]
pub fn localise(strings: &BTreeMap<String, String>, text: &str) -> String {
    match text.strip_prefix('@') {
        Some(key) => strings.get(key).cloned().unwrap_or_else(|| key.to_owned()),
        None => text.to_owned(),
    }
}

/// Looks up every `@key` in `manifest` in the plugin's Fluent files.
fn strings(folder: &Path, manifest: &serde_json::Value) -> BTreeMap<String, String> {
    let mut keys = Vec::new();
    collect_keys(manifest, &mut keys);
    let mut found = BTreeMap::new();
    if keys.is_empty() {
        return found;
    }
    // The interface's locale first, then en-AU.
    for locale in [LOCALE, "en-AU"] {
        let sources: Vec<String> = std::fs::read_dir(folder.join("i18n").join(locale))
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "ftl"))
            .filter_map(|path| std::fs::read_to_string(path).ok())
            .collect();
        let sources: Vec<&str> = sources.iter().map(String::as_str).collect();
        let Ok(localiser) = opal_i18n::Localiser::new(locale, &sources) else {
            continue;
        };
        for key in &keys {
            if !found.contains_key(key) && localiser.has(key) {
                found.insert(key.clone(), localiser.text(key));
            }
        }
    }
    found
}

fn collect_keys(value: &serde_json::Value, keys: &mut Vec<String>) {
    match value {
        serde_json::Value::String(text) => {
            if let Some(key) = text.strip_prefix('@')
                && !key.is_empty()
            {
                keys.push(key.to_owned());
            }
        }
        serde_json::Value::Array(items) => items.iter().for_each(|item| collect_keys(item, keys)),
        serde_json::Value::Object(map) => map.values().for_each(|item| collect_keys(item, keys)),
        _ => {}
    }
}

/// Plugin `id`'s log, written by its code, in Opal's data folder `data`.
#[must_use]
pub fn log_file(data: &Path, id: &str) -> PathBuf {
    data.join("plugin-logs").join(format!("{id}.log"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::package::tests::{GOOD, folder, plugin_file};

    #[test]
    fn installed_plugins_are_loaded_with_their_strings() {
        let dir = folder("installed");
        let path = plugin_file(
            &dir,
            &[
                ("manifest.json", GOOD),
                (
                    "i18n/en-AU/plugin.ftl",
                    "name = Stream tools\nblank = Blank the stream\n",
                ),
            ],
        );
        let plugins = dir.join("plugins");
        package::unpack(&path, &plugins, "org.example.stream").unwrap();
        std::fs::create_dir_all(plugins.join("org.example.broken")).unwrap();
        let (found, problems) = Installed::load_all(&plugins);
        assert_eq!(found.len(), 1);
        assert_eq!(problems.len(), 1);
        let plugin = &found[0];
        assert_eq!(plugin.text(&plugin.manifest.name), "Stream tools");
        assert_eq!(plugin.text("@blank"), "Blank the stream");
        assert_eq!(plugin.text("@missing"), "missing");
        assert_eq!(plugin.text("Plain"), "Plain");
    }
}
