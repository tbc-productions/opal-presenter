//! `opal-cli import <source> --out <folder>`: imports songs and slides from
//! another program or file format into a plain folder of canonical item
//! files and the files they use, laid out like a library (`songs/`,
//! `slides/`; each file under its own name beside the item it belongs to,
//! in the item's `.files` folder or in `fonts/`). Services that come with
//! them are written as `.opal-service` files, with everything they use,
//! into the folder `--services` names (beside the output folder unless
//! told). Importing straight into a library comes with the library
//! commands.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use opal_i18n::Localiser;
use opal_import::{AssetData, Format, ImportOutput, Importer};
use opal_model::{Kind, slug};

pub const HELP: &str = "\
Import options:
  --out FOLDER       where to write the items (created if needed; required)
  --services FOLDER  where to write imported services, as .opal-service
                     files (default: the folder the output folder is in)
  --format NAME      the source's format, if it is not detected: openlyrics,
                     chordpro, songselect-text, songselect-usr, opensong,
                     plain-text, songshowplus,
                     easyworship-service, openlp or easyworship
";

fn localiser() -> Result<Localiser, String> {
    Localiser::new(
        opal_i18n::DEFAULT_LOCALE,
        &[
            include_str!("../../../i18n/en-AU/import.ftl"),
            include_str!("../../../i18n/en-AU/library.ftl"),
        ],
    )
}

fn text(text: &Localiser, id: &str, args: &[(&'static str, String)]) -> String {
    let args: Vec<(&str, &str)> = args.iter().map(|(k, v)| (*k, v.as_str())).collect();
    text.text_with(id, &args)
}

pub fn run(args: &[String]) -> Result<(), String> {
    let mut source = None;
    let mut out = None;
    let mut format = None;
    let mut services = None;
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let mut value = || {
            it.next()
                .cloned()
                .ok_or_else(|| format!("{arg} needs a value"))
        };
        match arg.as_str() {
            "--out" | "-o" => out = Some(PathBuf::from(value()?)),
            "--services" => services = Some(PathBuf::from(value()?)),
            "--format" => {
                let name = value()?;
                format = Some(
                    Format::from_name(&name).ok_or_else(|| format!("unknown format `{name}`"))?,
                );
            }
            other if other.starts_with('-') => return Err(format!("unknown option `{other}`")),
            path => source = Some(PathBuf::from(path)),
        }
    }
    let source = source.ok_or("import needs a source file or folder")?;
    let out = out.ok_or("import needs --out FOLDER")?;
    if out.join("library.opal-library").exists() {
        return Err(format!(
            "{} is a library; import into a plain folder for now",
            out.display()
        ));
    }
    let l10n = localiser()?;
    let mut importer = Importer::default();
    let result = match format {
        Some(format) => importer.import_as(format, &source),
        None => importer.import_path(&source),
    };
    let output = result.map_err(|error| text(&l10n, error.fluent_id(), &error.fluent_args()))?;
    let services = services.unwrap_or_else(|| {
        out.parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .map_or_else(|| out.clone(), Path::to_owned)
    });
    write(&output, &out)?;
    write_services(&output, &out, &services)?;
    report(&l10n, &output, &out);
    Ok(())
}

fn kind_folder(kind: &Kind) -> &'static str {
    match kind {
        Kind::Song => "songs",
        Kind::Slides => "slides",
        Kind::Theme => "themes",
        Kind::Media => "media",
        Kind::Presentation => "presentations",
        _ => "items",
    }
}

/// Writes items and the files they use, never replacing a file already
/// there. Each file goes where a library would put it for the first item
/// that uses it, under its own name, and every item names it there.
fn write(imported: &ImportOutput, out: &Path) -> Result<(), String> {
    let io = |path: &Path, e: std::io::Error| format!("{}: {e}", path.display());
    let mut taken: BTreeSet<PathBuf> = BTreeSet::new();
    let mut planned: BTreeSet<String> = BTreeSet::new();
    // Where each file went, by hash.
    let mut placed: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new();
    // Services are files of their own (`write_services`).
    for entry in imported
        .items
        .iter()
        .filter(|entry| entry.item.kind() != Kind::Service)
    {
        let kind_dir = kind_folder(&entry.item.kind());
        let folder = out.join(kind_dir);
        std::fs::create_dir_all(&folder).map_err(|e| io(&folder, e))?;
        let name = slug::unique_slug(&entry.item.title, |candidate| {
            let path = folder.join(format!("{candidate}.opal"));
            path.exists() || taken.contains(&path)
        });
        let path = folder.join(format!("{name}.opal"));
        let item_path = format!("{kind_dir}/{name}.opal");
        let mut item = entry.item.clone();
        for at in 0..item.assets.len() {
            let Some(hash) = item.assets[at].hash().map(str::to_owned) else {
                continue;
            };
            if let Some(there) = placed.get(&hash) {
                item.assets[at].path.clone_from(there);
                continue;
            }
            let Some(asset) = imported.assets.iter().find(|a| a.hash == hash) else {
                continue;
            };
            let file_name = opal_library::clean_name(&asset.file_name());
            let dir =
                opal_library::target_dir(&item, &item_path, &item.assets[at].asset(), &file_name);
            let free = opal_library::free_name(out, &dir, &file_name, &planned);
            let rel = format!("{dir}/{free}");
            let target = rel
                .split('/')
                .fold(out.to_owned(), |path, part| path.join(part));
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent).map_err(|e| io(parent, e))?;
            }
            match &asset.data {
                AssetData::Path(source) => std::fs::copy(source, &target).map(|_| ()),
                AssetData::Bytes(bytes) => std::fs::write(&target, bytes),
            }
            .map_err(|e| io(&target, e))?;
            planned.insert(rel.to_lowercase());
            placed.insert(hash, rel.clone());
            item.assets[at].path = rel;
        }
        std::fs::write(&path, item.to_canonical_bytes()).map_err(|e| io(&path, e))?;
        taken.insert(path);
    }
    // Files only services use wait, hidden, for `write_services` to pack.
    for asset in imported
        .assets
        .iter()
        .filter(|a| !placed.contains_key(&a.hash))
    {
        let folder = out.join(opal_library::INCOMING_DIR).join(&asset.hash);
        std::fs::create_dir_all(&folder).map_err(|e| io(&folder, e))?;
        let target = folder.join(opal_library::clean_name(&asset.file_name()));
        match &asset.data {
            AssetData::Path(source) => std::fs::copy(source, &target).map(|_| ()),
            AssetData::Bytes(bytes) => std::fs::write(&target, bytes),
        }
        .map_err(|e| io(&target, e))?;
    }
    for bible in &imported.bibles {
        let folder = out.join("bibles");
        std::fs::create_dir_all(&folder).map_err(|e| io(&folder, e))?;
        let name = slug::unique_slug(&bible.id, |candidate| {
            folder.join(format!("{candidate}.opal-bible")).exists()
        });
        let path = folder.join(format!("{name}.opal-bible"));
        let mut file = std::fs::File::create(&path).map_err(|e| io(&path, e))?;
        bible
            .bible
            .write(&mut file)
            .map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(())
}

/// Writes each imported service as an `.opal-service` file in `folder`,
/// with the items and files it uses from `out` (where `write` put them).
/// For as long as that takes, `out` is opened as a library; nothing of
/// that stays behind.
fn write_services(imported: &ImportOutput, out: &Path, folder: &Path) -> Result<(), String> {
    let services: Vec<&opal_model::Item> = imported
        .items
        .iter()
        .map(|entry| &entry.item)
        .filter(|item| item.kind() == Kind::Service)
        .collect();
    if services.is_empty() {
        return Ok(());
    }
    let io = |path: &Path, e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    std::fs::create_dir_all(folder).map_err(|e| io(folder, &e))?;
    std::fs::create_dir_all(out).map_err(|e| io(out, &e))?;
    let manifest_path = out.join(opal_model::manifest::MANIFEST_FILE_NAME);
    let cache = std::env::temp_dir().join(format!("opal-cli-services-{}", std::process::id()));
    let manifest =
        opal_model::manifest::LibraryManifest::new(opal_model::ItemId::generate(), "Imported");
    std::fs::write(&manifest_path, manifest.to_canonical_bytes())
        .map_err(|e| io(&manifest_path, &e))?;
    let written = (|| {
        let (mut library, _) =
            opal_library::Library::open(out, &opal_library::Options::new(&cache))
                .map_err(|e| io(out, &e))?;
        library.wait_for_files();
        for service in services {
            let name = slug::unique_slug(&service.title, |candidate| {
                folder.join(format!("{candidate}.opal-service")).exists()
            });
            let path = folder.join(format!("{name}.opal-service"));
            library
                .write_service_file(
                    service,
                    &path,
                    false,
                    opal_model::theme::ThemeLevel::default(),
                )
                .map_err(|e| io(&path, &e))?;
        }
        Ok(())
    })();
    let _ = std::fs::remove_file(&manifest_path);
    let _ = std::fs::remove_dir_all(&cache);
    let _ = std::fs::remove_dir_all(out.join(opal_library::INCOMING_DIR));
    written
}

fn report(l10n: &Localiser, imported: &ImportOutput, out: &Path) {
    let warning = l10n.text("import-label-warning");
    for w in &imported.warnings {
        let mut place = w.source.clone();
        if let Some(item) = &w.item {
            place = format!("{place} ({item})");
        }
        if let Some(field) = &w.field {
            place = format!("{place} {field}");
        }
        let message = text(l10n, w.message.fluent_id(), &w.message.fluent_args());
        eprintln!("{warning}: {place}: {message}");
    }
    let skipped = l10n.text("import-label-skipped");
    for s in &imported.skipped {
        let mut place = s.source.clone();
        if let Some(item) = &s.item {
            place = format!("{place} ({item})");
        }
        let message = text(l10n, s.reason.fluent_id(), &s.reason.fluent_args());
        eprintln!("{skipped}: {place}: {message}");
    }
    eprintln!(
        "{}",
        text(
            l10n,
            "import-summary",
            &[
                ("folder", out.display().to_string()),
                ("items", imported.items.len().to_string()),
                ("assets", imported.assets.len().to_string()),
            ],
        )
    );
    if !imported.warnings.is_empty() || !imported.skipped.is_empty() {
        eprintln!(
            "{}",
            text(
                l10n,
                "import-summary-problems",
                &[
                    ("warnings", imported.warnings.len().to_string()),
                    ("skipped", imported.skipped.len().to_string()),
                ],
            )
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_a_file_into_a_folder() {
        let dir = std::env::temp_dir().join(format!("opal-cli-import-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let song = dir.join("song.cho");
        std::fs::write(&song, "{title: Test Song}\n{sov}\n[G]La la\n{eov}\n").unwrap();
        let out = dir.join("out");
        let args = [
            song.display().to_string(),
            "--out".into(),
            out.display().to_string(),
        ];
        run(&args).unwrap();
        // A second run keeps the first file and adds another.
        run(&args).unwrap();
        assert!(out.join("songs/test-song.opal").is_file());
        assert!(out.join("songs/test-song-2.opal").is_file());
        std::fs::write(out.join("library.opal-library"), "{}").unwrap();
        assert!(run(&args).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An imported service becomes a service file, not an item.
    #[test]
    fn services_are_written_as_service_files_beside_the_items() {
        let dir =
            std::env::temp_dir().join(format!("opal-cli-services-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut imported = ImportOutput::default();
        imported.items.push(opal_import::ImportedItem {
            item: opal_model::Item::new(
                opal_model::ItemId::generate(),
                "Sunday",
                opal_model::Body::Service {
                    core: opal_model::service::ServiceCore::default(),
                    content: opal_model::service::ServiceContent::default(),
                },
            ),
            source: "test".into(),
        });
        let out = dir.join("Imported");
        write(&imported, &out).unwrap();
        write_services(&imported, &out, &dir).unwrap();
        assert!(dir.join("sunday.opal-service").is_file());
        assert!(!out.join("services").exists(), "no services folder");
        assert!(
            !out.join("library.opal-library").exists(),
            "nothing left behind"
        );
        assert_eq!(
            std::fs::read_dir(&out).unwrap().count(),
            0,
            "nothing else either"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_messages_load() {
        let l10n = localiser().unwrap();
        assert!(l10n.has("import-summary"));
        assert!(l10n.has("library-problem-unrecognised-chord"));
    }
}
