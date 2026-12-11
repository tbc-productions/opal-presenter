//! Reading, checking and unpacking plugin files (`.opalplugin`: a zip with
//! `manifest.json` at its root).

use std::io::Read;
use std::path::{Path, PathBuf};

use crate::manifest::Manifest;
use crate::signing::{self, Digest, PUBLIC_KEY_FILE, SIGNATURE_FILE, Signer};
use crate::version::{self, Range};

/// The most a manifest may take up.
const MANIFEST_LIMIT: u64 = 1024 * 1024;
/// The most files a plugin may hold.
const FILE_LIMIT: usize = 4096;
/// The most a plugin may take up, unpacked.
const SIZE_LIMIT: u64 = 256 * 1024 * 1024;
/// The code, run from phase 2.
pub const CODE_FILE: &str = "plugin.wasm";

/// Why a plugin file can't be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PackageError {
    /// Not a plugin file, damaged, or unsafe. Says why, in English.
    Damaged(String),
    /// Made for another version of Opal.
    NeedsOtherOpal {
        /// The plugin's name, as its manifest gives it.
        name: String,
        /// Why, in English.
        problem: String,
    },
}

impl std::fmt::Display for PackageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Damaged(problem) | Self::NeedsOtherOpal { problem, .. } => f.write_str(problem),
        }
    }
}

impl std::error::Error for PackageError {}

fn damaged(problem: impl Into<String>) -> PackageError {
    PackageError::Damaged(problem.into())
}

/// A plugin file, read and checked.
#[derive(Debug, Clone)]
pub struct Package {
    /// Its manifest.
    pub manifest: Manifest,
    /// Whether it has code (`plugin.wasm`).
    pub has_code: bool,
    /// Who signed it, its signature checked; `None` when it isn't signed.
    pub signer: Option<Signer>,
}

/// Reads and checks the plugin file at `path` for this `opal_version`.
pub fn read(path: &Path, opal_version: &str) -> Result<Package, PackageError> {
    let mut archive = open(path)?;
    let names = check_entries(&mut archive)?;
    let manifest = read_manifest(&mut archive)?;
    check_manifest(&manifest, opal_version)?;
    let signer = check_signature(&mut archive)?;
    Ok(Package {
        has_code: names.iter().any(|name| name == Path::new(CODE_FILE)),
        signer,
        manifest,
    })
}

/// The most a publisher key or signature may take up.
const SIGNATURE_LIMIT: u64 = 64 * 1024;

/// Checks a plugin's signature against its files: who signed it, or
/// `None` when it isn't signed. A key without a signature, a signature
/// without a key, or a signature that doesn't match makes it damaged.
fn check_signature(
    archive: &mut zip::ZipArchive<std::fs::File>,
) -> Result<Option<Signer>, PackageError> {
    let mut digest = Digest::default();
    let (mut key, mut signature) = (None, None);
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|error| damaged(format!("the file is damaged: {error}")))?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().unwrap_or_default().to_string();
        let read_small = |entry: &mut zip::read::ZipFile<'_, std::fs::File>| {
            let mut text = String::new();
            entry
                .take(SIGNATURE_LIMIT)
                .read_to_string(&mut text)
                .map(|_| text)
                .map_err(|error| damaged(format!("{name} can't be read: {error}")))
        };
        if name == PUBLIC_KEY_FILE {
            key = Some(read_small(&mut entry)?);
        } else if name == SIGNATURE_FILE {
            signature = Some(read_small(&mut entry)?);
        } else {
            digest
                .add(&name, &mut entry)
                .map_err(|error| damaged(format!("{name} can't be read: {error}")))?;
        }
    }
    match (key, signature) {
        (None, None) => Ok(None),
        (Some(key), Some(signature)) => signing::verify(&key, &signature, &digest)
            .map(Some)
            .map_err(|problem| damaged(format!("its signature can't be trusted: {problem}"))),
        (Some(_), None) => Err(damaged(format!(
            "it has {PUBLIC_KEY_FILE} but no {SIGNATURE_FILE}"
        ))),
        (None, Some(_)) => Err(damaged(format!(
            "it has {SIGNATURE_FILE} but no {PUBLIC_KEY_FILE}"
        ))),
    }
}

/// Checks a manifest: its problems, then the Opal versions it was made for.
pub fn check_manifest(manifest: &Manifest, opal_version: &str) -> Result<(), PackageError> {
    if manifest.format_version > crate::manifest::FORMAT_VERSION
        && manifest.format == crate::manifest::FORMAT
    {
        return Err(PackageError::NeedsOtherOpal {
            name: manifest.name.clone(),
            problem: format!(
                "the manifest is format version {}, newer than this Opal reads",
                manifest.format_version
            ),
        });
    }
    let problems = manifest.problems();
    if !problems.is_empty() {
        return Err(damaged(format!(
            "manifest.json has problems: {}",
            problems.join("; ")
        )));
    }
    if let (Some(range), Some(opal)) = (Range::parse(&manifest.opal), version::parse(opal_version))
        && !range.contains(opal)
    {
        return Err(PackageError::NeedsOtherOpal {
            name: manifest.name.clone(),
            problem: format!(
                "it was made for Opal {}, and this is Opal {opal_version}",
                manifest.opal
            ),
        });
    }
    Ok(())
}

/// Unpacks the plugin file at `path` into `plugins/<id>/`, replacing an
/// installed version. Returns the folder. Read and check it first.
pub fn unpack(path: &Path, plugins: &Path, id: &str) -> Result<PathBuf, PackageError> {
    let mut archive = open(path)?;
    check_entries(&mut archive)?;
    let target = plugins.join(id);
    let incoming = plugins.join(format!(".incoming-{id}-{}", std::process::id()));
    let failed =
        |error: std::io::Error| damaged(format!("the plugin couldn't be unpacked: {error}"));
    let _ = std::fs::remove_dir_all(&incoming);
    std::fs::create_dir_all(&incoming).map_err(failed)?;
    let unpacked = (|| -> Result<(), PackageError> {
        for index in 0..archive.len() {
            let mut entry = archive
                .by_index(index)
                .map_err(|error| damaged(format!("the file is damaged: {error}")))?;
            let Some(name) = entry.enclosed_name() else {
                continue;
            };
            let out = incoming.join(name);
            if entry.is_dir() {
                std::fs::create_dir_all(&out).map_err(failed)?;
                continue;
            }
            if let Some(parent) = out.parent() {
                std::fs::create_dir_all(parent).map_err(failed)?;
            }
            let mut file = std::fs::File::create(&out).map_err(failed)?;
            std::io::copy(&mut (&mut entry).take(SIZE_LIMIT), &mut file).map_err(failed)?;
        }
        Ok(())
    })();
    if let Err(error) = unpacked {
        let _ = std::fs::remove_dir_all(&incoming);
        return Err(error);
    }
    if target.exists() {
        std::fs::remove_dir_all(&target).map_err(failed)?;
    }
    std::fs::rename(&incoming, &target).map_err(failed)?;
    Ok(target)
}

fn open(path: &Path) -> Result<zip::ZipArchive<std::fs::File>, PackageError> {
    let file = std::fs::File::open(path)
        .map_err(|error| damaged(format!("{} can't be opened: {error}", path.display())))?;
    zip::ZipArchive::new(file)
        .map_err(|error| damaged(format!("{} is not a plugin file: {error}", path.display())))
}

/// Checks every entry is safe and the whole is within the limits, and
/// returns the entries' names.
fn check_entries(
    archive: &mut zip::ZipArchive<std::fs::File>,
) -> Result<Vec<PathBuf>, PackageError> {
    if archive.len() > FILE_LIMIT {
        return Err(damaged(format!(
            "the plugin has more than {FILE_LIMIT} files"
        )));
    }
    let mut total = 0_u64;
    let mut names = Vec::with_capacity(archive.len());
    for index in 0..archive.len() {
        let entry = archive
            .by_index_raw(index)
            .map_err(|error| damaged(format!("the file is damaged: {error}")))?;
        let Some(name) = entry.enclosed_name() else {
            return Err(damaged(format!(
                "the plugin has an unsafe name: {}",
                entry.name().unwrap_or_default()
            )));
        };
        if entry.is_symlink() {
            return Err(damaged(format!(
                "the plugin has a link: {}",
                entry.name().unwrap_or_default()
            )));
        }
        total = total.saturating_add(entry.size());
        if total > SIZE_LIMIT {
            return Err(damaged("the plugin is too big"));
        }
        names.push(name);
    }
    Ok(names)
}

fn read_manifest(archive: &mut zip::ZipArchive<std::fs::File>) -> Result<Manifest, PackageError> {
    let entry = archive
        .by_name("manifest.json")
        .map_err(|_| damaged("the file has no manifest.json"))?;
    let mut text = String::new();
    entry
        .take(MANIFEST_LIMIT + 1)
        .read_to_string(&mut text)
        .map_err(|error| damaged(format!("manifest.json can't be read: {error}")))?;
    if text.len() as u64 > MANIFEST_LIMIT {
        return Err(damaged("manifest.json is too big"));
    }
    parse_manifest(&text)
}

/// Reads a manifest's text. Doesn't check it.
pub fn parse_manifest(text: &str) -> Result<Manifest, PackageError> {
    let value: serde_json::Value = serde_json::from_str(text)
        .map_err(|error| damaged(format!("manifest.json is not valid JSON: {error}")))?;
    if value.get("format").and_then(serde_json::Value::as_str) != Some(crate::manifest::FORMAT) {
        return Err(damaged("manifest.json is not an Opal plugin manifest"));
    }
    serde_json::from_value(value)
        .map_err(|error| damaged(format!("manifest.json can't be used: {error}")))
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::Write;

    use super::*;

    /// A new, empty folder for one test.
    pub(crate) fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("opal-plugins-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A plugin file holding `files`.
    pub(crate) fn plugin_file(dir: &Path, files: &[(&str, &str)]) -> PathBuf {
        let path = dir.join("test.opalplugin");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        for (name, text) in files {
            zip.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
        path
    }

    pub(crate) const GOOD: &str = r#"{
        "format": "opal.plugin", "formatVersion": 1,
        "id": "org.example.stream", "version": "1.2.0", "name": "@name",
        "opal": ">=0.1, <2", "future": true,
        "contributes": { "commands": [{ "id": "org.example.stream.blank",
            "title": "@blank", "run": [{ "command": "live.blank_to_black" }] }] }
    }"#;

    #[test]
    fn a_good_plugin_is_read_and_unpacked() {
        let dir = folder("good");
        let path = plugin_file(&dir, &[("manifest.json", GOOD), ("plugin.wasm", "\0asm")]);
        let package = read(&path, "0.1.0-alpha.7").unwrap();
        assert!(package.has_code);
        assert_eq!(package.signer, None);
        let plugins = dir.join("plugins");
        let folder = unpack(&path, &plugins, &package.manifest.id).unwrap();
        assert!(folder.join("plugin.wasm").is_file());
        // A second install replaces the first.
        unpack(&path, &plugins, &package.manifest.id).unwrap();
        assert_eq!(std::fs::read_dir(&plugins).unwrap().count(), 1);
    }

    #[test]
    fn a_signed_plugin_is_checked() {
        let dir = folder("signed");
        let mut digest = Digest::default();
        digest.add("manifest.json", GOOD.as_bytes()).unwrap();
        let (key, signature) = crate::signing::tests::sign(&digest);
        let signed = plugin_file(
            &dir,
            &[
                ("manifest.json", GOOD),
                (PUBLIC_KEY_FILE, &key),
                (SIGNATURE_FILE, &signature),
            ],
        );
        let found = read(&signed, "0.1.0").unwrap().signer.unwrap();
        assert_eq!(found.fingerprint.len(), 19);

        // A file added after signing, or half a signature, is refused.
        for files in [
            vec![
                ("manifest.json", GOOD),
                ("extra.txt", "x"),
                (PUBLIC_KEY_FILE, key.as_str()),
                (SIGNATURE_FILE, signature.as_str()),
            ],
            vec![("manifest.json", GOOD), (PUBLIC_KEY_FILE, key.as_str())],
            vec![
                ("manifest.json", GOOD),
                (SIGNATURE_FILE, signature.as_str()),
            ],
        ] {
            let path = plugin_file(&dir, &files);
            assert!(matches!(
                read(&path, "0.1.0"),
                Err(PackageError::Damaged(_))
            ));
        }
    }

    #[test]
    fn a_plugin_for_another_opal_says_so() {
        let dir = folder("other");
        let path = plugin_file(&dir, &[("manifest.json", GOOD)]);
        assert!(matches!(
            read(&path, "2.0.0"),
            Err(PackageError::NeedsOtherOpal { name, .. }) if name == "@name"
        ));
    }

    #[test]
    fn files_that_are_not_plugins_are_damaged() {
        let dir = folder("damaged");
        let not_zip = dir.join("notes.opalplugin");
        std::fs::write(&not_zip, "hello").unwrap();
        let unsafe_name = dir.join("unsafe");
        std::fs::create_dir_all(&unsafe_name).unwrap();
        for path in [
            not_zip,
            dir.join("missing.opalplugin"),
            plugin_file(&dir, &[("readme.txt", "hi")]),
            plugin_file(&unsafe_name, &[("manifest.json", GOOD), ("../evil", "x")]),
        ] {
            assert!(
                matches!(read(&path, "0.1.0"), Err(PackageError::Damaged(_))),
                "{}",
                path.display()
            );
        }
        for text in [
            "not json",
            r#"{"format": "opal.pack", "id": "a.b", "name": "b", "version": "1"}"#,
            r#"{"format": "opal.plugin", "formatVersion": 1, "id": "a", "name": "b", "version": "1"}"#,
        ] {
            let manifest = parse_manifest(text);
            assert!(
                manifest.is_err() || check_manifest(&manifest.unwrap(), "0.1.0").is_err(),
                "{text}"
            );
        }
    }
}
