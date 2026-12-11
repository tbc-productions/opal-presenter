//! The files an OpenLP data folder lists: Bibles (`bibles/*.sqlite`), and
//! the images, media and presentations its plugins keep in their `item`
//! tables (`images/images.sqlite`, `media/media.sqlite`,
//! `presentations/presentations.sqlite`).
//!
//! Each listed file that is still there becomes a media or presentation
//! item with the file as an asset. A file that has gone, a disc or stream
//! (`optical:…`, `devicestream:…`), or a type Opal does not know is listed
//! as skipped.

use std::path::{Path, PathBuf};

use opal_model::media::MediaType;
use opal_model::presentation::PresentationType;
use rusqlite::{Connection, OpenFlags};
use serde_json::json;

use crate::notice::{SkipReason, Skipped};
use crate::openlp_theme::{finish, item_from};
use crate::{Format, ImportAsset, ImportOutput, ImportedBible, Importer, meta};

/// Reads every Bible in `data/bibles`.
pub(crate) fn import_bibles(data: &Path, out: &mut ImportOutput) {
    let Ok(entries) = std::fs::read_dir(data.join("bibles")) else {
        return;
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file()
                && crate::extension_of(path) == "sqlite"
                // OpenLP's other names for books, not a Bible.
                && path.file_name().and_then(|n| n.to_str()) != Some("alternative_book_names.sqlite")
        })
        .collect();
    files.sort();
    for file in files {
        let source = file.display().to_string();
        match opal_bible::import::openlp::read(&file) {
            Ok(read) => {
                let mut bible = read.bible;
                if bible.info.name.trim().is_empty() {
                    // Named after its file, "King James Version (KJV).sqlite".
                    let stem = file
                        .file_stem()
                        .map_or_default(|s| s.to_string_lossy().into_owned());
                    match stem.rsplit_once('(') {
                        Some((name, short)) if short.ends_with(')') && !name.trim().is_empty() => {
                            name.trim().clone_into(&mut bible.info.name);
                            if bible.info.abbreviation.is_empty() {
                                short
                                    .trim_end_matches(')')
                                    .trim()
                                    .clone_into(&mut bible.info.abbreviation);
                            }
                        }
                        _ => bible.info.name = stem,
                    }
                }
                let id = ImportedBible::id_for(&bible);
                out.bibles.push(ImportedBible { bible, source, id });
            }
            Err(error) => out.skipped.push(Skipped {
                source,
                item: None,
                reason: SkipReason::Unreadable {
                    problem: error.to_string(),
                },
            }),
        }
    }
}

/// What a plugin's files become.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Plugin {
    Images,
    Media,
    Presentations,
}

impl Plugin {
    const fn folder(self) -> &'static str {
        match self {
            Self::Images => "images",
            Self::Media => "media",
            Self::Presentations => "presentations",
        }
    }
}

/// Imports the images, media and presentations the data folder lists.
pub(crate) fn import_files(
    importer: &mut Importer,
    data: &Path,
    format: Format,
    out: &mut ImportOutput,
) {
    for plugin in [Plugin::Images, Plugin::Media, Plugin::Presentations] {
        let db = data
            .join(plugin.folder())
            .join(format!("{}.sqlite", plugin.folder()));
        if db.is_file() {
            import_plugin(importer, data, &db, plugin, format, out);
        }
    }
}

/// A plugin's row as stored: id, name, path and folder.
type StoredRow = (i64, Option<String>, Option<String>, Option<i64>);

/// The rows of a plugin's database: id, name, stored path and folder path.
fn rows(db: &Path) -> Result<Vec<(i64, String, String, String)>, String> {
    let conn = Connection::open_with_flags(
        db,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| e.to_string())?;
    // OpenLP 3: `item`, with folders. OpenLP 2's images: `image_filenames`.
    let query = if conn
        .prepare("SELECT id, name, file_path, folder_id FROM item")
        .is_ok()
    {
        "SELECT id, name, file_path, folder_id FROM item ORDER BY id"
    } else {
        "SELECT id, filename, filename, group_id FROM image_filenames ORDER BY id"
    };
    let mut statement = conn.prepare(query).map_err(|e| e.to_string())?;
    let found: Vec<StoredRow> = statement
        .query_map([], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3).ok().flatten(),
            ))
        })
        .and_then(Iterator::collect)
        .map_err(|e| e.to_string())?;
    let folder_name = |id: i64| -> Option<(String, Option<i64>)> {
        conn.query_row(
            "SELECT name, parent_id FROM folder WHERE id = ?1",
            [id],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<i64>>(1)?)),
        )
        .ok()
    };
    Ok(found
        .into_iter()
        .map(|(id, name, path, folder)| {
            // The folder's path, outermost first ("Easter/Banners").
            let mut parts = Vec::new();
            let mut next = folder;
            while let Some(current) = next {
                if parts.len() > 32 {
                    break;
                }
                let Some((name, parent)) = folder_name(current) else {
                    break;
                };
                parts.push(name);
                next = parent;
            }
            parts.reverse();
            (
                id,
                name.unwrap_or_default(),
                path.unwrap_or_default(),
                parts.join("/"),
            )
        })
        .collect())
}

/// Where a stored file is now: as stored; inside the data folder; or, when
/// the data folder was moved, the same place under this one.
pub(crate) fn find_file(stored: &Path, data: &Path, section: &str) -> Option<PathBuf> {
    if stored.is_file() {
        return Some(stored.to_owned());
    }
    if stored.is_relative() && data.join(stored).is_file() {
        return Some(data.join(stored));
    }
    // A path from another computer may use either separator.
    let text = stored.to_string_lossy();
    let parts: Vec<&str> = text.split(['/', '\\']).filter(|p| !p.is_empty()).collect();
    if let Some(at) = parts.iter().rposition(|part| *part == section) {
        let moved = parts[at + 1..]
            .iter()
            .fold(data.join(section), |path, part| path.join(part));
        if moved.is_file() {
            return Some(moved);
        }
    }
    let name = parts.last()?;
    [data.join(section).join(name)]
        .into_iter()
        .find(|p| p.is_file())
}

/// The last part of a stored path, with either separator.
pub(crate) fn last_part(stored: &str) -> &str {
    stored.rsplit(['/', '\\']).next().unwrap_or(stored)
}

/// Whether a stored path is a disc, device or stream rather than a file.
pub(crate) fn not_a_file(stored: &str) -> bool {
    [
        "optical:",
        "devicestream:",
        "networkstream:",
        "http://",
        "https://",
    ]
    .iter()
    .any(|prefix| stored.starts_with(prefix))
}

fn import_plugin(
    importer: &mut Importer,
    data: &Path,
    db: &Path,
    plugin: Plugin,
    format: Format,
    out: &mut ImportOutput,
) {
    let rows = match rows(db) {
        Ok(rows) => rows,
        Err(problem) => {
            out.skipped.push(Skipped {
                source: db.display().to_string(),
                item: None,
                reason: SkipReason::Unreadable { problem },
            });
            return;
        }
    };
    for (id, name, stored, folder) in rows {
        let source = format!("{}#{id}", db.display());
        let shown = if name.is_empty() {
            stored.clone()
        } else {
            name.clone()
        };
        let skip = |out: &mut ImportOutput, reason| {
            out.skipped.push(Skipped {
                source: source.clone(),
                item: Some(shown.clone()),
                reason,
            });
        };
        if not_a_file(&stored) {
            skip(out, SkipReason::NotAFile { path: stored });
            continue;
        }
        let path = crate::openlp::stored_path(&stored);
        let Some(found) = find_file(&path, data, plugin.folder()) else {
            skip(
                out,
                SkipReason::FileMissing {
                    path: path.display().to_string(),
                },
            );
            continue;
        };
        // OpenLP 3 keeps its copy under a hash; the name is what people
        // know the file by.
        let named = real_name(&name, &found);
        let asset_name = named.map_or_else(|| file_name(&found), |(file, _)| file.to_owned());
        let asset = match ImportAsset::from_file(&found, asset_name) {
            Ok(asset) => asset,
            Err(error) => {
                skip(
                    out,
                    SkipReason::Unreadable {
                        problem: error.to_string(),
                    },
                );
                continue;
            }
        };
        let made = match plugin {
            Plugin::Presentations => {
                presentation_item(importer, &asset, &found, format, Some(&id.to_string()))
            }
            Plugin::Images | Plugin::Media => {
                media_item(importer, &asset, &found, format, Some(&id.to_string()))
            }
        };
        let Some(mut item) = made else {
            skip(out, SkipReason::UnknownFormat {});
            continue;
        };
        if let Some((_, title)) = named {
            item["title"] = json!(title);
        }
        if !folder.is_empty() {
            item["metadata"][meta::FOLDER] = json!(folder);
        }
        match item_from(&item) {
            Ok(item) => {
                if let Err(reason) = finish(item, &source, Vec::new(), out) {
                    skip(out, reason);
                } else {
                    out.add_asset(asset);
                }
            }
            Err(problem) => skip(out, SkipReason::InvalidItem { problem }),
        }
    }
}

pub(crate) fn file_name(path: &Path) -> String {
    path.file_name()
        .map_or_default(|n| n.to_string_lossy().into_owned())
}

/// The file name and title from the name OpenLP lists a file under
/// (`Alpha Stories.mp4`, or a whole path for files added from elsewhere),
/// when it names a file of the same type as `found`: the title is the name
/// without its extension.
fn real_name<'a>(name: &'a str, found: &Path) -> Option<(&'a str, &'a str)> {
    let file = last_part(name).trim();
    let extension = found.extension()?.to_str()?;
    let (stem, own) = file.rsplit_once('.')?;
    let stem = stem.trim();
    (own.eq_ignore_ascii_case(extension) && !stem.is_empty()).then_some((file, stem))
}

/// A title from a file's name: `sunrise_loop.mp4` is "sunrise loop".
fn title_of(path: &Path) -> String {
    path.file_stem()
        .map_or_default(|s| s.to_string_lossy().into_owned())
        .replace(['_', '-'], " ")
        .trim()
        .to_owned()
}

/// A media item's JSON for a picture, video or sound file, or `None` when
/// the file is none of those.
pub(crate) fn media_item(
    importer: &mut Importer,
    asset: &ImportAsset,
    path: &Path,
    format: Format,
    source_id: Option<&str>,
) -> Option<serde_json::Value> {
    let media_type = MediaType::from_extension(&asset.extension)?;
    Some(json!({
        "format": opal_model::ITEM_FORMAT,
        "version": opal_model::ITEM_VERSION,
        "id": importer.next_id().to_string(),
        "kind": "media",
        "title": title_of(path),
        "metadata": source_metadata(format, source_id),
        "content": {
            "type": media_type.as_str(),
            "asset": asset.asset_ref().as_str(),
            "fileName": asset.name,
        },
        "assets": [{"blake3": asset.hash}],
    }))
}

/// A presentation item's JSON, or `None` when the file is not a
/// presentation Opal knows.
pub(crate) fn presentation_item(
    importer: &mut Importer,
    asset: &ImportAsset,
    path: &Path,
    format: Format,
    source_id: Option<&str>,
) -> Option<serde_json::Value> {
    let presentation_type = PresentationType::from_extension(&asset.extension)?;
    Some(json!({
        "format": opal_model::ITEM_FORMAT,
        "version": opal_model::ITEM_VERSION,
        "id": importer.next_id().to_string(),
        "kind": "presentation",
        "title": title_of(path),
        "metadata": source_metadata(format, source_id),
        "content": {
            "type": presentation_type.as_str(),
            "asset": asset.asset_ref().as_str(),
            "fileName": asset.name,
        },
        "assets": [{"blake3": asset.hash}],
    }))
}

fn source_metadata(format: Format, source_id: Option<&str>) -> serde_json::Value {
    let mut metadata = json!({ meta::SOURCE: format.name() });
    if let Some(id) = source_id {
        metadata[meta::SOURCE_ID] = json!(id);
    }
    metadata
}
