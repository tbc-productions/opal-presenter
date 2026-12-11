//! An OpenLP data folder: songs from `songs/songs.sqlite`, custom slides
//! from `custom/custom.sqlite`, and through the modules beside this one,
//! themes, Bibles, images, media, presentations and service files. The
//! schema was read from sample databases (`docs/format/importers.md`
//! records it).
//!
//! - Songs: title and alternate title, lyrics ([`crate::openlp_lyrics`]),
//!   verse order (the default variation), copyright, comments, CCLI number,
//!   authors with their roles, songbooks and entries, topics, and the media
//!   files a song plays (as assets). The theme name, favourite flag and
//!   dates are kept as `opal.import` metadata; other columns go to
//!   `opal.import:other`. Temporary songs (kept only for a service) are
//!   left out.
//! - Custom slides become `slides` items with one section.
//! - Themes become Opal themes ([`crate::openlp_theme`]); Bibles are read with
//!   `opal-bible`; listed images, media and presentations become media and
//!   presentation items ([`crate::openlp_files`]); service files become
//!   services ([`crate::openlp_service`]).
//! - Alerts and song usage are not imported; the report counts them.
//!
//! Databases are opened read-only, so OpenLP may be running.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use opal_model::{AuthorRole, SectionType};
use rusqlite::types::Value as Sql;
use rusqlite::{Connection, OpenFlags};
use serde_json::{Value, json};

use crate::draft::{Draft, DraftKind, DraftSection, section_word, split_order, type_letter};
use crate::notice::{ImportError, ImportWarning, Message, Notice, SkipReason, Skipped};
use crate::openlp_lyrics::{self, RawVerse};
use crate::{Format, ImportAsset, ImportOutput, Importer, meta};

/// The data folder at `path`: the folder itself, or its `Data` folder.
pub(crate) fn data_folder(path: &Path) -> Option<PathBuf> {
    [path.to_owned(), path.join("Data")]
        .into_iter()
        .find(|dir| {
            [
                "songs/songs.sqlite",
                "custom/custom.sqlite",
                "images/images.sqlite",
                "media/media.sqlite",
                "presentations/presentations.sqlite",
            ]
            .iter()
            .any(|db| dir.join(db).is_file())
        })
}

pub(crate) fn detect(path: &Path) -> bool {
    data_folder(path).is_some()
}

/// Imports an OpenLP data folder.
pub fn import_folder(importer: &mut Importer, path: &Path) -> Result<ImportOutput, ImportError> {
    import_data(importer, path, Format::OpenLp)
}

/// Imports the songs and custom slides of an OpenLP-style data folder,
/// labelling items with `format`.
pub(crate) fn import_data(
    importer: &mut Importer,
    path: &Path,
    format: Format,
) -> Result<ImportOutput, ImportError> {
    let data = data_folder(path).ok_or_else(|| ImportError::UnknownFormat {
        path: path.display().to_string(),
    })?;
    let mut out = ImportOutput::default();
    crate::openlp_theme::import_themes(importer, &data, format, &mut out);
    let songs = data.join("songs/songs.sqlite");
    if songs.is_file() {
        import_songs(importer, &data, &songs, format, &mut out)?;
    }
    let custom = data.join("custom/custom.sqlite");
    if custom.is_file() {
        import_custom(importer, &custom, format, &mut out)?;
    }
    crate::openlp_files::import_bibles(&data, &mut out);
    crate::openlp_files::import_files(importer, &data, format, &mut out);
    let services = crate::openlp_service::files_in(&data);
    if !services.is_empty() {
        // Services use what was imported before them, then the library.
        let mut catalogue = crate::openlp_service::Catalogue::new(importer.library());
        for bible in &out.bibles {
            catalogue.add_bible(
                &bible.id,
                &bible.bible.info.name,
                &bible.bible.info.abbreviation,
            );
        }
        for imported in &out.items {
            catalogue.add(&imported.item);
        }
        for file in services {
            crate::openlp_service::import_file(
                importer,
                &file,
                &data,
                &mut catalogue,
                format,
                &mut out,
            );
        }
    }
    report_not_imported(&data, &mut out);
    Ok(out)
}

fn open(path: &Path) -> Result<Connection, ImportError> {
    Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| database_error(path, &e))
}

fn database_error(path: &Path, error: &rusqlite::Error) -> ImportError {
    ImportError::Database {
        path: path.display().to_string(),
        problem: error.to_string(),
    }
}

/// A value as text: numbers in decimal, blobs as UTF-8. `None` for null.
fn text(value: &Sql) -> Option<String> {
    match value {
        Sql::Null => None,
        Sql::Integer(n) => Some(n.to_string()),
        Sql::Real(n) => Some(n.to_string()),
        Sql::Text(text) => Some(text.clone()),
        Sql::Blob(bytes) => Some(String::from_utf8_lossy(bytes).into_owned()),
    }
}

type Row = BTreeMap<String, Sql>;

/// Every row of a query, by column name.
fn select(conn: &Connection, sql: &str) -> rusqlite::Result<Vec<Row>> {
    let mut statement = conn.prepare(sql)?;
    let names: Vec<String> = statement.column_names().map(str::to_owned).collect();
    let rows = statement.query_map([], |row| {
        let mut map = Row::new();
        for (i, name) in names.iter().enumerate() {
            map.insert(name.clone(), row.get::<_, Sql>(i)?);
        }
        Ok(map)
    })?;
    rows.collect()
}

/// Rows of a query about one song, as text. Empty if the tables are not
/// there (older databases).
fn related(conn: &Connection, sql: &str, id: i64) -> Vec<Vec<Option<String>>> {
    let Ok(mut statement) = conn.prepare(sql) else {
        return Vec::new();
    };
    let count = statement.column_count();
    statement
        .query_map([id], |row| {
            (0..count)
                .map(|i| row.get::<_, Sql>(i).map(|v| text(&v)))
                .collect::<rusqlite::Result<Vec<_>>>()
        })
        .and_then(Iterator::collect)
        .unwrap_or_default()
}

fn field(row: &Row, name: &str) -> String {
    row.get(name)
        .and_then(text)
        .unwrap_or_default()
        .trim()
        .to_owned()
}

fn is_true(row: &Row, name: &str) -> bool {
    matches!(row.get(name), Some(Sql::Integer(n)) if *n != 0)
        || matches!(row.get(name), Some(Sql::Text(t)) if t == "1" || t.eq_ignore_ascii_case("true"))
}

/// Columns read into fields, so not kept in `opal.import:other`.
const SONG_COLUMNS: [&str; 18] = [
    "id",
    "title",
    "alternate_title",
    "lyrics",
    "verse_order",
    "copyright",
    "comments",
    "ccli_number",
    "theme_name",
    "search_title",
    "search_lyrics",
    "create_date",
    "last_modified",
    "temporary",
    "is_favourite",
    "slide_design",
    "song_book_id",
    "song_number",
];

fn import_songs(
    importer: &mut Importer,
    data: &Path,
    db: &Path,
    format: Format,
    out: &mut ImportOutput,
) -> Result<(), ImportError> {
    let conn = open(db)?;
    let rows =
        select(&conn, "SELECT * FROM songs ORDER BY id").map_err(|e| database_error(db, &e))?;
    let mut temporary = 0;
    for row in rows {
        let id = match row.get("id") {
            Some(Sql::Integer(id)) => *id,
            _ => continue,
        };
        if is_true(&row, "temporary") {
            temporary += 1;
            continue;
        }
        let source = format!("{}#{id}", db.display());
        let mut draft = Draft::new(DraftKind::Song);
        draft.add_title(&field(&row, "title"));
        draft.add_title(&field(&row, "alternate_title"));
        if let Err(problem) = read_lyrics(&mut draft, &field(&row, "lyrics")) {
            out.skipped.push(Skipped {
                source,
                item: Some(field(&row, "title")),
                reason: SkipReason::InvalidXml { problem },
            });
            continue;
        }
        let order = split_order(&field(&row, "verse_order"));
        if !order.is_empty() {
            draft.order = Some(order);
        }
        draft.copyright = Some(field(&row, "copyright"));
        draft.add_comment(&field(&row, "comments"));
        draft.ccli = Some(field(&row, "ccli_number"));
        draft.set_meta(meta::THEME, &field(&row, "theme_name"));
        draft.set_meta(meta::CREATED, &field(&row, "create_date"));
        draft.set_meta(meta::MODIFIED, &field(&row, "last_modified"));
        if is_true(&row, "is_favourite") {
            draft.favourite = true;
        }
        if !field(&row, "slide_design").is_empty() {
            draft.warn(None, Notice::SlideThemeNotImported {});
        }
        for (name, value) in &row {
            if !SONG_COLUMNS.contains(&name.as_str())
                && let Some(value) = text(value)
            {
                draft.set_other(name, &value);
            }
        }
        read_authors(&conn, id, &mut draft);
        read_songbooks(&conn, id, &row, &mut draft);
        for topic in related(
            &conn,
            "SELECT t.name FROM songs_topics s JOIN topics t ON t.id = s.topic_id \
             WHERE s.song_id = ?1 ORDER BY t.name",
            id,
        ) {
            draft.add_topic(topic[0].as_deref().unwrap_or(""));
        }
        read_media(&conn, data, id, &mut draft, out);
        draft.finish(importer, format, &source, Some(&id.to_string()), out);
    }
    if temporary > 0 {
        not_imported(out, data, "temporary-songs", temporary);
    }
    Ok(())
}

/// Reads stored lyrics into sections and translations.
fn read_lyrics(draft: &mut Draft, stored: &str) -> Result<(), String> {
    let (language, verses) = openlp_lyrics::parse(stored)?;
    let original = language
        .clone()
        .or_else(|| verses.iter().find_map(|v| v.lang.clone()));
    draft.language.clone_from(&original);
    let mut unknown = BTreeSet::new();
    for RawVerse {
        verse_type,
        label,
        lang,
        text,
    } in verses
    {
        let section_type = section_word(&verse_type).unwrap_or_else(|| {
            draft.warn(
                Some("/content/sections"),
                Notice::UnknownSectionType {
                    value: verse_type.clone(),
                },
            );
            SectionType::Other
        });
        let name = format!("{}{}", type_letter(&section_type), label.trim());
        let slides = openlp_lyrics::slides(&text, &mut unknown);
        match lang {
            Some(lang) if original.as_ref().is_some_and(|o| *o != lang) => {
                draft.translations.push(crate::draft::DraftTranslation {
                    language: lang,
                    section: name,
                    slides,
                });
            }
            _ => draft.add_section(DraftSection {
                name,
                section_type,
                number: Some(label.trim().to_owned()).filter(|l| !l.is_empty()),
                label: None,
                slides,
            }),
        }
    }
    for tag in unknown {
        draft.warn(None, Notice::UnknownFormattingTag { tag });
    }
    Ok(())
}

fn author_role(author_type: &str) -> Option<AuthorRole> {
    let lower = author_type.to_lowercase();
    match (lower.contains("words"), lower.contains("music")) {
        (true, true) => Some(AuthorRole::WordsAndMusic),
        (true, false) => Some(AuthorRole::Words),
        (false, true) => Some(AuthorRole::Music),
        _ if lower.contains("translat") => Some(AuthorRole::Translation),
        _ => None,
    }
}

fn read_authors(conn: &Connection, id: i64, draft: &mut Draft) {
    let mut rows = related(
        conn,
        "SELECT a.display_name, a.first_name, a.last_name, s.author_type \
         FROM authors_songs s JOIN authors a ON a.id = s.author_id \
         WHERE s.song_id = ?1 ORDER BY s.rowid",
        id,
    );
    if rows.is_empty() {
        // Databases before author roles.
        rows = related(
            conn,
            "SELECT a.display_name, a.first_name, a.last_name, '' \
             FROM authors_songs s JOIN authors a ON a.id = s.author_id \
             WHERE s.song_id = ?1 ORDER BY s.rowid",
            id,
        );
    }
    for row in rows {
        let get = |i: usize| row.get(i).cloned().flatten().unwrap_or_default();
        let mut name = get(0).trim().to_owned();
        if name.is_empty() {
            format!("{} {}", get(1).trim(), get(2).trim())
                .trim()
                .clone_into(&mut name);
        }
        draft.add_author(&name, author_role(&get(3)));
    }
}

fn read_songbooks(conn: &Connection, id: i64, row: &Row, draft: &mut Draft) {
    for book in related(
        conn,
        "SELECT b.name, s.entry FROM songs_songbooks s JOIN song_books b ON b.id = s.songbook_id \
         WHERE s.song_id = ?1 ORDER BY s.rowid",
        id,
    ) {
        draft.add_songbook(
            book[0].as_deref().unwrap_or(""),
            book.get(1).cloned().flatten().as_deref(),
        );
    }
    // Older databases keep one book on the song itself.
    if let Some(Sql::Integer(book_id)) = row.get("song_book_id") {
        for book in related(conn, "SELECT name FROM song_books WHERE id = ?1", *book_id) {
            let entry = field(row, "song_number");
            draft.add_songbook(
                book[0].as_deref().unwrap_or(""),
                (!entry.is_empty()).then_some(entry.as_str()),
            );
        }
    }
}

/// A stored media path: plain, or OpenLP's JSON form
/// `{"__Path__": ["/", "Users", …]}`.
pub(crate) fn stored_path(stored: &str) -> PathBuf {
    // OpenLP 2.4 to 3 write `{"__Path__": [...]}`; later 3.x writes
    // `{"parts": [...], "json_meta": {...}}`.
    if let Ok(Value::Object(object)) = serde_json::from_str::<Value>(stored)
        && let Some(Value::Array(parts)) = object.get("__Path__").or_else(|| object.get("parts"))
    {
        return parts.iter().filter_map(Value::as_str).collect();
    }
    PathBuf::from(stored)
}

fn read_media(conn: &Connection, data: &Path, id: i64, draft: &mut Draft, out: &mut ImportOutput) {
    let mut media = Vec::new();
    for row in related(
        conn,
        "SELECT file_path, type FROM media_files WHERE song_id = ?1 ORDER BY weight, id",
        id,
    ) {
        let stored = row[0].clone().unwrap_or_default();
        let path = stored_path(&stored);
        let name = path
            .file_name()
            .map_or_default(|n| n.to_string_lossy().into_owned());
        let candidates = [
            path.clone(),
            data.join(&path),
            data.join("songs/audio").join(id.to_string()).join(&name),
        ];
        let found = candidates.iter().find(|p| p.is_file());
        match found.map(|p| ImportAsset::from_file(p, name.clone())) {
            Some(Ok(asset)) => {
                draft.assets.push(asset.asset_ref());
                media.push(json!({
                    "asset": asset.asset_ref().as_str(),
                    "name": name,
                    "type": row.get(1).cloned().flatten().unwrap_or_default(),
                }));
                out.add_asset(asset);
            }
            _ => draft.warn(
                Some("/assets"),
                Notice::MediaMissing {
                    path: path.display().to_string(),
                },
            ),
        }
    }
    if !media.is_empty() {
        draft.metadata.insert(meta::MEDIA, Value::Array(media));
    }
}

fn import_custom(
    importer: &mut Importer,
    db: &Path,
    format: Format,
    out: &mut ImportOutput,
) -> Result<(), ImportError> {
    let conn = open(db)?;
    let rows = select(&conn, "SELECT * FROM custom_slide ORDER BY id")
        .map_err(|e| database_error(db, &e))?;
    for row in rows {
        let id = field(&row, "id");
        let source = format!("{}#{id}", db.display());
        let mut draft = Draft::new(DraftKind::Slides);
        draft.add_title(&field(&row, "title"));
        draft.set_meta(meta::CREDITS, &field(&row, "credits"));
        draft.set_meta(meta::THEME, &field(&row, "theme_name"));
        for (name, value) in &row {
            if !matches!(
                name.as_str(),
                "id" | "title" | "text" | "credits" | "theme_name"
            ) && let Some(value) = text(value)
            {
                draft.set_other(name, &value);
            }
        }
        let (language, verses) = match openlp_lyrics::parse(&field(&row, "text")) {
            Ok(parsed) => parsed,
            Err(problem) => {
                out.skipped.push(Skipped {
                    source,
                    item: Some(field(&row, "title")),
                    reason: SkipReason::InvalidXml { problem },
                });
                continue;
            }
        };
        draft.language = language;
        let mut unknown = BTreeSet::new();
        let slides = verses
            .iter()
            .flat_map(|verse| openlp_lyrics::slides(&verse.text, &mut unknown))
            .collect();
        for tag in unknown {
            draft.warn(None, Notice::UnknownFormattingTag { tag });
        }
        draft.add_section(DraftSection {
            name: "slides".to_owned(),
            section_type: SectionType::Other,
            number: None,
            label: Some(String::new()),
            slides,
        });
        draft.finish(importer, format, &source, Some(&id), out);
    }
    Ok(())
}

pub(crate) fn not_imported(out: &mut ImportOutput, data: &Path, what: &str, count: u64) {
    out.warnings.push(ImportWarning {
        source: data.display().to_string(),
        item: None,
        field: None,
        message: Message::Import(Notice::NotImported {
            what: what.to_owned(),
            count,
        }),
    });
}

fn count_rows(db: &Path, table: &str) -> u64 {
    let Ok(conn) = Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY) else {
        return 0;
    };
    conn.query_row(&format!("SELECT count(*) FROM \"{table}\""), [], |row| {
        row.get::<_, i64>(0)
    })
    .map_or(0, |n| u64::try_from(n).unwrap_or(0))
}

/// Warns about what is in the data folder but not imported.
fn report_not_imported(data: &Path, out: &mut ImportOutput) {
    let counts = [
        (
            "alerts",
            count_rows(&data.join("alerts/alerts.sqlite"), "alerts"),
        ),
        (
            "song-usage",
            count_rows(&data.join("songusage/songusage.sqlite"), "songusage_data"),
        ),
    ];
    for (what, count) in counts {
        if count > 0 {
            not_imported(out, data, what, count);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roles() {
        assert_eq!(author_role("words+music"), Some(AuthorRole::WordsAndMusic));
        assert_eq!(author_role("music"), Some(AuthorRole::Music));
        assert_eq!(author_role("translation"), Some(AuthorRole::Translation));
        assert_eq!(author_role(""), None);
    }

    #[test]
    fn stored_paths() {
        assert_eq!(
            stored_path("{\"__Path__\": [\"/\", \"a\", \"b.mp3\"]}"),
            PathBuf::from("/a/b.mp3")
        );
        assert_eq!(stored_path("audio/b.mp3"), PathBuf::from("audio/b.mp3"));
    }
}
