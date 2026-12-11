//! Making plugins: a new plugin's folder, checking a folder, and packing it
//! into a plugin file. Opal's developer commands (`plugin.new`,
//! `plugin.validate`, `plugin.pack`, `plugin.load_folder`) and
//! `cargo opal-plugin` both use it.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use crate::package::{self, CODE_FILE};
use crate::signing::{Digest, PUBLIC_KEY_FILE, SIGNATURE_FILE};

/// Where a plugin's Rust code gets the SDK from.
pub const SDK_SOURCE: &str = r#"{ git = "https://github.com/tbc-productions/opal-presenter" }"#;

/// Whether `name` (one part of a path in the folder) stays out of the
/// plugin file: hidden files, the Rust project, its build and other plugin
/// files.
fn left_out(name: &str, top: bool) -> bool {
    name.starts_with('.')
        || std::path::Path::new(name)
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("opalplugin"))
        || (top
            && matches!(
                name,
                "target" | "src" | "Cargo.toml" | "Cargo.lock" | PUBLIC_KEY_FILE | SIGNATURE_FILE
            ))
}

/// The files of the plugin in `folder` that go in its plugin file, by
/// their names in it (`/` between folders), sorted.
///
/// # Errors
///
/// When the folder can't be read.
pub fn package_files(folder: &Path) -> std::io::Result<Vec<(String, PathBuf)>> {
    fn walk(
        folder: &Path,
        prefix: &str,
        found: &mut Vec<(String, PathBuf)>,
    ) -> std::io::Result<()> {
        for entry in std::fs::read_dir(folder)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if left_out(&name, prefix.is_empty()) {
                continue;
            }
            let path = entry.path();
            let inside = format!("{prefix}{name}");
            if entry.file_type()?.is_dir() {
                walk(&path, &format!("{inside}/"), found)?;
            } else {
                found.push((inside, path));
            }
        }
        Ok(())
    }
    let mut found = Vec::new();
    walk(folder, "", &mut found)?;
    found.sort();
    Ok(found)
}

/// The content digest of the plugin in `folder`, which a signature signs.
///
/// # Errors
///
/// When a file can't be read.
pub fn digest(folder: &Path) -> std::io::Result<Digest> {
    let mut digest = Digest::default();
    for (name, path) in package_files(folder)? {
        digest.add(&name, std::fs::File::open(path)?)?;
    }
    Ok(digest)
}

/// What is wrong with the plugin in `folder`, in English: empty if
/// nothing.
#[must_use]
pub fn validate(folder: &Path, opal_version: &str) -> Vec<String> {
    let text = match std::fs::read_to_string(folder.join("manifest.json")) {
        Ok(text) => text,
        Err(error) => return vec![format!("manifest.json can't be read: {error}")],
    };
    let manifest = match package::parse_manifest(&text) {
        Ok(manifest) => manifest,
        Err(error) => return vec![error.to_string()],
    };
    let mut problems = manifest.problems();
    if let Err(error) = package::check_manifest(&manifest, opal_version)
        && !problems.contains(&error.to_string())
    {
        problems.push(error.to_string());
    }
    let needs_code = manifest.has_code_commands() || !manifest.contributes.events.is_empty();
    if needs_code && !folder.join(CODE_FILE).is_file() {
        problems.push(format!(
            "`{CODE_FILE}` is missing: build the plugin's code first (`cargo opal-plugin build`)"
        ));
    }
    problems
}

/// Packs the plugin in `folder` into a plugin file at `file`, with
/// `signature` (its public key and signature text) if given.
///
/// # Errors
///
/// When the folder can't be read or the file written.
pub fn pack(folder: &Path, file: &Path, signature: Option<(&str, &str)>) -> std::io::Result<()> {
    let files = package_files(folder)?;
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    let mut zip = zip::ZipWriter::new(std::fs::File::create(file)?);
    for (name, path) in files {
        zip.start_file(name, options)
            .map_err(std::io::Error::other)?;
        zip.write_all(&std::fs::read(path)?)?;
    }
    if let Some((public_key, signature)) = signature {
        zip.start_file(PUBLIC_KEY_FILE, options)
            .map_err(std::io::Error::other)?;
        zip.write_all(public_key.as_bytes())?;
        zip.start_file(SIGNATURE_FILE, options)
            .map_err(std::io::Error::other)?;
        zip.write_all(signature.as_bytes())?;
    }
    zip.finish().map_err(std::io::Error::other)?;
    Ok(())
}

/// Makes a new plugin in `folder`, which must be empty or not exist: a
/// manifest with one command and its English strings. With `code`, also a
/// Rust project for its code, using the SDK.
///
/// # Errors
///
/// When the folder isn't empty, or can't be written.
pub fn scaffold(folder: &Path, id: &str, name: &str, code: bool) -> std::io::Result<()> {
    if folder
        .read_dir()
        .is_ok_and(|mut entries| entries.next().is_some())
    {
        return Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            "the folder isn't empty",
        ));
    }
    let short = id.rsplit('.').next().unwrap_or(id);
    let command = format!("{id}.hello");
    let run = if code {
        String::new()
    } else {
        r#",
        "run": [{ "command": "live.blank", "args": { "mode": "black" } }]"#
            .to_owned()
    };
    let manifest = format!(
        r#"{{
  "format": "opal.plugin",
  "formatVersion": 1,
  "id": "{id}",
  "version": "0.1.0",
  "name": "@name",
  "description": "@description",
  "opal": ">=0.1",
  "permissions": {{ "commands": "{scope}" }},
  "contributes": {{
    "commands": [
      {{
        "id": "{command}",
        "title": "@hello"{run}
      }}
    ],
    "menus": [{{ "place": "tools", "command": "{command}" }}]
  }}
}}
"#,
        scope = if code { "read" } else { "control" },
    );
    let strings = format!(
        "name = {name}\ndescription = What {name} does, in a sentence.\nhello = {}\n",
        if code {
            "Say hello"
        } else {
            "Blank the screen"
        }
    );
    std::fs::create_dir_all(folder.join("i18n/en-AU"))?;
    std::fs::write(folder.join("manifest.json"), manifest)?;
    std::fs::write(folder.join(format!("i18n/en-AU/{short}.ftl")), strings)?;
    if code {
        let crate_name = id.replace('.', "-");
        std::fs::create_dir_all(folder.join("src"))?;
        std::fs::write(
            folder.join("Cargo.toml"),
            format!(
                "[package]\nname = \"{crate_name}\"\nversion = \"0.1.0\"\nedition = \"2024\"\npublish = false\n\n[lib]\ncrate-type = [\"cdylib\"]\n\n[dependencies]\nopal-plugin = {SDK_SOURCE}\n\n[workspace]\n"
            ),
        )?;
        std::fs::write(
            folder.join("src/lib.rs"),
            format!(
                r#"//! {name}: an Opal plugin.

use opal_plugin::{{Value, json}};

struct Plugin;

impl opal_plugin::Plugin for Plugin {{
    fn run_command(command: &str, _args: Value) -> Result<(), String> {{
        match command {{
            "{command}" => {{
                let state = opal_plugin::run("service.state", &json!({{}}))?;
                let title = state["service"]["title"].as_str().unwrap_or("no service");
                opal_plugin::notify(&format!("Hello from {name}: {{title}}."));
                Ok(())
            }}
            other => Err(format!("{name} has no command {{other}}.")),
        }}
    }}
}}

opal_plugin::plugin!(Plugin);
"#
            ),
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "opal-plugins-authoring-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn a_new_plugin_is_valid_and_packs() {
        let dir = folder("new");
        scaffold(&dir, "org.example.hello", "Hello", false).unwrap();
        assert_eq!(validate(&dir, "0.1.0"), Vec::<String>::new());
        assert!(scaffold(&dir, "org.example.hello", "Hello", false).is_err());

        // The Rust project stays out; hidden files too.
        std::fs::write(dir.join("Cargo.toml"), "").unwrap();
        std::fs::write(dir.join(".DS_Store"), "").unwrap();
        let names: Vec<String> = package_files(&dir)
            .unwrap()
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(names, ["i18n/en-AU/hello.ftl", "manifest.json"]);

        let file = dir.join("hello.opalplugin");
        pack(&dir, &file, None).unwrap();
        let package = package::read(&file, "0.1.0").unwrap();
        assert_eq!(package.manifest.id, "org.example.hello");
        assert!(package.signer.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn code_must_be_built() {
        let dir = folder("code");
        scaffold(&dir, "org.example.code", "Code", true).unwrap();
        let problems = validate(&dir, "0.1.0");
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].contains("plugin.wasm"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
