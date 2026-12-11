//! Bibles in OpenLP's SQLite files, as found in its data folder under
//! `bibles/`.
//!
//! - `metadata` holds `key`/`value` rows: `name`, `copyright`,
//!   `permissions`, and for a Bible downloaded from a website as it was
//!   viewed, `download_source` (such as `BibleGateway`) and
//!   `download_name` (such as `NIV`).
//! - `book` has `id`, `book_reference_id` (1 Genesis to 66 Revelation;
//!   higher numbers for other books) and `name`.
//! - `verse` has `book_id`, `chapter`, `verse` and `text`, as plain text;
//!   a line break between words starts a paragraph.
//!
//! A downloaded Bible holds only the chapters that were viewed, so it is
//! marked as partial.

use std::path::Path;

use rusqlite::{Connection, OpenFlags};

use super::{Builder, ImportError};
use crate::bible::Bible;
use crate::books;

/// Whether `bytes` start like an SQLite database.
pub(crate) fn detect(bytes: &[u8]) -> bool {
    bytes.starts_with(b"SQLite format 3\0")
}

/// A Bible read from an OpenLP file, and where it was downloaded from when
/// it holds only the chapters that were viewed.
pub struct OpenLpBible {
    /// The Bible.
    pub bible: Bible,
    /// The website it was downloaded from as it was read (such as
    /// `BibleGateway`), when it holds only part of the translation.
    pub downloaded_from: Option<String>,
}

/// Reads an OpenLP Bible database.
///
/// # Errors
///
/// When the file is not an OpenLP Bible, or has no verses.
pub fn read(path: &Path) -> Result<OpenLpBible, ImportError> {
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| ImportError::Database(e.to_string()))?;
    let meta = |key: &str| -> Option<String> {
        db.query_row("SELECT value FROM metadata WHERE key = ?1", [key], |row| {
            row.get::<_, Option<String>>(0)
        })
        .ok()
        .flatten()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty() && v != "None")
    };
    let mut builder = Builder::default();
    let name = meta("name").unwrap_or_default();
    // "New International Version (NIV)": the name and its abbreviation.
    match name.rsplit_once('(') {
        Some((full, short)) if short.ends_with(')') && !full.trim().is_empty() => {
            full.trim().clone_into(&mut builder.info.name);
            short
                .trim_end_matches(')')
                .trim()
                .clone_into(&mut builder.info.abbreviation);
        }
        _ => builder.info.name.clone_from(&name),
    }
    if builder.info.abbreviation.is_empty()
        && let Some(short) = meta("download_name")
    {
        builder.info.abbreviation = short;
    }
    builder.info.attribution = meta("copyright");
    builder.info.copyright = meta("permissions").or_else(|| meta("full_license"));
    let downloaded_from = meta("download_source");

    let mut books = db
        .prepare("SELECT id, book_reference_id, name FROM book ORDER BY book_reference_id, id")
        .map_err(|_| ImportError::NotABible)?;
    let found: Vec<(i64, Option<i64>, Option<String>)> = books
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .and_then(Iterator::collect)
        .map_err(|_| ImportError::NotABible)?;
    let mut verses = db
        .prepare(
            "SELECT chapter, verse, text FROM verse WHERE book_id = ?1 ORDER BY chapter, verse",
        )
        .map_err(|_| ImportError::NotABible)?;
    for (id, reference, name) in found {
        let osis = reference
            .and_then(|n| usize::try_from(n).ok())
            .and_then(|n| n.checked_sub(1))
            .and_then(|n| books::BOOKS.get(n))
            .map_or_else(
                || format!("book-{}", reference.unwrap_or(id)),
                |b| b.osis.to_owned(),
            );
        let rows: Vec<(i64, i64, Option<String>)> = verses
            .query_map([id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .and_then(Iterator::collect)
            .map_err(|e| ImportError::Database(e.to_string()))?;
        if rows.is_empty() {
            continue;
        }
        let book = builder.book(&osis, name.as_deref());
        for (chapter, verse, text) in rows {
            let (Ok(chapter), Ok(verse)) = (u16::try_from(chapter), u16::try_from(verse)) else {
                continue;
            };
            if chapter == 0 || verse == 0 {
                continue;
            }
            builder.start_verse(book, chapter, verse);
            builder.lines(text.as_deref().unwrap_or_default());
            builder.end_verse();
        }
    }
    let mut bible = builder.finish()?;
    if downloaded_from.is_some() {
        // Only the chapters someone viewed are in the file.
        bible.info.name = format!("{} (partial download)", bible.info.name);
    }
    Ok(OpenLpBible {
        bible,
        downloaded_from,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn database(name: &str, downloaded: bool) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!(
            "opal-openlp-bible-{}-{name}.sqlite",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let db = Connection::open(&path).unwrap();
        db.execute_batch(
            "CREATE TABLE metadata (key VARCHAR(255) PRIMARY KEY, value VARCHAR(255));
             CREATE TABLE book (id INTEGER PRIMARY KEY, book_reference_id INTEGER,
                 testament_reference_id INTEGER, name VARCHAR(50));
             CREATE TABLE verse (id INTEGER PRIMARY KEY, book_id INTEGER, chapter INTEGER,
                 verse INTEGER, text TEXT);
             INSERT INTO metadata VALUES ('name', 'Sample Bible (SMP)'), ('copyright', 'Public domain');
             INSERT INTO book VALUES (1, 1, 1, 'Genesis'), (2, 43, 2, 'John'), (3, 40, 2, 'Matthew');
             INSERT INTO verse VALUES (1, 1, 1, 1, 'In the beginning.'),
                 (2, 2, 3, 16, 'For God so loved the world.'),
                 (3, 2, 3, 17, 'For God did not send his Son
to judge the world.');",
        )
        .unwrap();
        if downloaded {
            db.execute_batch(
                "INSERT INTO metadata VALUES ('download_source', 'BibleGateway'), ('download_name', 'SMP');",
            )
            .unwrap();
        }
        path
    }

    #[test]
    fn reads_books_verses_and_details() {
        let path = database("whole", false);
        let read = read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(read.downloaded_from, None);
        let bible = read.bible;
        assert_eq!(bible.info.name, "Sample Bible");
        assert_eq!(bible.info.abbreviation, "SMP");
        assert_eq!(bible.info.attribution.as_deref(), Some("Public domain"));
        // A line break in a verse starts a paragraph there.
        let sent = &bible.books[1].chapters[0].verses[1];
        assert_eq!(
            sent.text,
            "For God did not send his Son to judge the world."
        );
        assert_eq!(sent.breaks.len(), 1);
        assert_eq!(&sent.text[sent.breaks[0].at..], "to judge the world.");
        assert!(bible.info.paragraphs);
        let ids: Vec<&str> = bible.books.iter().map(|b| b.id.as_str()).collect();
        assert_eq!(ids, ["Gen", "John"], "books without verses are left out");
        assert_eq!(
            bible.books[1].chapters[0].verses[0].text,
            "For God so loved the world."
        );
    }

    #[test]
    fn a_downloaded_bible_is_marked_partial() {
        let path = database("downloaded", true);
        let read = super::super::import_files(&[path.as_path()]).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(read.downloaded_from.as_deref(), Some("BibleGateway"));
        assert_eq!(read.bible.info.name, "Sample Bible (partial download)");
    }
}
