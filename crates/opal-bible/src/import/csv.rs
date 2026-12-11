//! Comma-separated Bibles: a books file and a verses file.
//!
//! The books file has one row for each book: its number, its testament
//! (1 or 2), its name and its short name (`1,1,Genesis,Gen`). The verses
//! file has one row for each verse: the book (its number from the books
//! file, or its name), the chapter, the verse and the words
//! (`1,1,1,"In the beginning…"`). A first row of headings is skipped.
//! Fields are separated by commas and quoted with double quotes, a quote
//! inside a quoted field being written twice; a quoted field may run over
//! several lines. Book numbers 1 to 66 are the books in their usual order,
//! which names a book Opal cannot tell by its name.

use std::collections::HashMap;

use super::{BookIds, Builder, ImportError, number};

/// Which of the two files a text is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Books,
    Verses,
}

/// Splits `text` into rows of fields.
fn records(text: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.trim_start_matches('\u{feff}').chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                field.push('"');
                chars.next();
            }
            '"' if quoted => quoted = false,
            '"' if field.is_empty() => quoted = true,
            ',' if !quoted => row.push(std::mem::take(&mut field)),
            '\r' if !quoted => {}
            '\n' if !quoted => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
            }
            _ => field.push(c),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows.retain(|row| row.iter().any(|f| !f.trim().is_empty()));
    rows
}

fn is_number(text: &str) -> bool {
    let text = text.trim();
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

fn kind_of(row: &[String]) -> Option<Kind> {
    if row.len() < 4 {
        return None;
    }
    if is_number(&row[1]) && is_number(&row[2]) {
        Some(Kind::Verses)
    } else if is_number(&row[0]) && is_number(&row[1]) && !row[2].trim().is_empty() {
        Some(Kind::Books)
    } else {
        None
    }
}

/// Which file `text` is, when it is a books or verses file: one of its
/// first three rows has the shape of a book or a verse.
pub(crate) fn detect(text: &str) -> Option<Kind> {
    let start = text.trim_start_matches('\u{feff}').trim_start();
    if start.starts_with(['<', '{', '\\']) {
        return None;
    }
    let head: String = text.chars().take(8192).collect();
    records(&head).iter().take(3).find_map(|row| kind_of(row))
}

/// Reads the verses file `verses`, with the books file `books` when there
/// is one.
pub(super) fn read(
    books: Option<&str>,
    verses: &str,
    builder: &mut Builder,
) -> Result<(), ImportError> {
    let mut names: HashMap<u32, String> = HashMap::new();
    for row in books.map(records).iter().flatten() {
        if kind_of(row) == Some(Kind::Books)
            && let Ok(id) = row[0].trim().parse::<u32>()
        {
            names.insert(id, row[2].trim().to_owned());
        }
    }
    let mut ids = BookIds::default();
    let mut resolved: HashMap<String, usize> = HashMap::new();
    for (at, row) in records(verses).iter().enumerate() {
        if kind_of(row) != Some(Kind::Verses) {
            if at == 0 {
                continue;
            }
            return Err(ImportError::Unreadable(format!(
                "row {} of the verses file is not a book, chapter, verse and text: {}",
                at + 1,
                row.join(",").chars().take(60).collect::<String>()
            )));
        }
        let key = row[0].trim();
        let book = if let Some(book) = resolved.get(key) {
            *book
        } else {
            let (name, hint) = match key.parse::<u32>() {
                Ok(id) => (
                    names.get(&id).cloned().unwrap_or_default(),
                    usize::try_from(id).ok(),
                ),
                Err(_) => (key.to_owned(), None),
            };
            let id = ids.resolve(&name, hint, 1000 + resolved.len());
            let book = builder.book(&id, Some(&name));
            resolved.insert(key.to_owned(), book);
            book
        };
        let (Some(chapter), Some(verse)) = (number(&row[1]), number(&row[2])) else {
            continue;
        };
        builder.start_verse(book, chapter, verse);
        builder.text(&row[3..].join(","));
        builder.end_verse();
    }
    Ok(())
}
