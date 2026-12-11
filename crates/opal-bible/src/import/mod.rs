//! Reading Bibles from OSIS, Zefania, USX, USFM, JSON Bible, CSV,
//! OpenSong, SWORD and `WordProject` files.
//!
//! The words of the verses are kept with where paragraphs and lines of
//! poetry start, the words of Jesus, section headings and footnotes; cross
//! references, Strong's numbers and other formatting are left out. Books
//! are named by their OSIS ids; books outside the 66 are kept under the id
//! the file gives them.

mod csv;
mod json;
mod kjv_versification;
mod markup;
pub mod openlp;
mod opensong;
mod osis;
mod sword;
mod usfm;
mod usx;
mod wordproject;
mod zefania;

use crate::bible::{Bible, BibleInfo, Book, BreakKind, Chapter, Heading, Note, Verse, VerseBreak};
use crate::books;
use std::ops::Range;

/// A Bible file format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// OSIS XML (`<osis>`).
    Osis,
    /// Zefania XML (`<XMLBIBLE>`).
    Zefania,
    /// USX (`<usx>`), one book per file.
    Usx,
    /// USFM text (`\id` first), one book per file.
    Usfm,
    /// JSON Bible (an object with `books`), as `FreeShow` uses.
    Json,
    /// A CSV books file, or a CSV verses file.
    Csv,
    /// OpenSong XML (`<bible>`).
    OpenSong,
    /// A SWORD module's `.conf`, or a zip of a module.
    Sword,
    /// A `WordProject` zip of web pages.
    WordProject,
}

/// Why a file could not be imported.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ImportError {
    /// The file is not XML.
    #[error("the file is not readable XML: {0}")]
    Xml(String),
    /// The file is XML, but not a Bible format Opal reads.
    #[error(
        "the file is not an OSIS, Zefania, OpenSong, USX, USFM, JSON, CSV, SWORD or WordProject Bible"
    )]
    NotABible,
    /// The file is a Bible format, but Opal cannot read this one.
    #[error("{0}")]
    Unreadable(String),
    /// The file has no verses.
    #[error("the file has no verses")]
    NoVerses,
    /// An SQLite Bible could not be read.
    #[error("the Bible database could not be read: {0}")]
    Database(String),
}

/// The format `text` is in, from its root element.
#[must_use]
pub fn detect(text: &str) -> Option<Format> {
    if usfm::detect(text) {
        return Some(Format::Usfm);
    }
    if json::detect(text) {
        return Some(Format::Json);
    }
    if sword::is_conf(text) {
        return Some(Format::Sword);
    }
    let Ok(doc) = roxmltree::Document::parse(text) else {
        return csv::detect(text).map(|_| Format::Csv);
    };
    match doc.root_element().tag_name().name() {
        "osis" => Some(Format::Osis),
        "XMLBIBLE" => Some(Format::Zefania),
        "bible" => Some(Format::OpenSong),
        "usx" => Some(Format::Usx),
        _ => None,
    }
}

/// Reads a Bible from OSIS or Zefania `text`, or from USX or USFM files
/// (one book each) in `texts`.
///
/// # Errors
///
/// When a file is not XML or not a Bible, or there are no verses.
pub fn import(texts: &[&str]) -> Result<Bible, ImportError> {
    let mut builder = Builder::default();
    let mut books_csv = None;
    let mut verses_csv = Vec::new();
    for text in texts {
        if usfm::detect(text) {
            usfm::read(text, &mut builder);
            continue;
        }
        if json::detect(text) {
            json::read(text, &mut builder);
            continue;
        }
        if sword::is_conf(text) {
            return Err(ImportError::Unreadable(
                "this is a SWORD module’s .conf file; choose it by itself, from the folder that holds mods.d and modules".into(),
            ));
        }
        let doc = match roxmltree::Document::parse(text) {
            Ok(doc) => doc,
            Err(error) => match csv::detect(text) {
                Some(csv::Kind::Books) => {
                    books_csv = Some(*text);
                    continue;
                }
                Some(csv::Kind::Verses) => {
                    verses_csv.push(*text);
                    continue;
                }
                None => return Err(ImportError::Xml(error.to_string())),
            },
        };
        match doc.root_element().tag_name().name() {
            "osis" => osis::read(&doc, &mut builder),
            "XMLBIBLE" => zefania::read(&doc, &mut builder),
            "bible" => opensong::read(&doc, &mut builder),
            "usx" => usx::read(&doc, &mut builder),
            _ => return Err(ImportError::NotABible),
        }
    }
    if books_csv.is_some() && verses_csv.is_empty() {
        return Err(ImportError::Unreadable(
            "this is a CSV list of books; choose the CSV file of verses with it".into(),
        ));
    }
    for verses in verses_csv {
        csv::read(books_csv, verses, &mut builder)?;
    }
    builder.finish()
}

/// Reads a Bible from chosen files: one OpenLP Bible database, or Bible
/// files and zips of them read together.
///
/// # Errors
///
/// When a file cannot be read or is not a Bible.
pub fn import_files(paths: &[&std::path::Path]) -> Result<openlp::OpenLpBible, ImportError> {
    let mut read = import_chosen(paths)?;
    // Files that give no name are named after the (first) file.
    if read.bible.info.name.trim().is_empty()
        && let Some(stem) = paths
            .first()
            .and_then(|p| p.file_stem())
            .map(|s| s.to_string_lossy().into_owned())
    {
        read.bible.info.name = stem;
    }
    Ok(read)
}

fn import_chosen(paths: &[&std::path::Path]) -> Result<openlp::OpenLpBible, ImportError> {
    let whole = |bible| openlp::OpenLpBible {
        bible,
        downloaded_from: None,
    };
    if let [path] = paths {
        let bytes = std::fs::read(path).map_err(|e| ImportError::Database(e.to_string()))?;
        if openlp::detect(&bytes) {
            return openlp::read(path);
        }
        if bytes.starts_with(b"PK\x03\x04") {
            let mut names: Vec<String> = Vec::new();
            if let Ok(zip) = zip::ZipArchive::new(std::io::Cursor::new(&bytes)) {
                names.extend(
                    zip.file_names()
                        .filter_map(|n| n.ok().map(std::borrow::Cow::into_owned)),
                );
            }
            if sword::is_module_zip(&names) {
                return sword::read_zip(bytes).map(whole);
            }
            if wordproject::is_wordproject(&names) {
                return wordproject::read_zip(bytes).map(whole);
            }
        } else if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("conf"))
            && sword::is_conf(&String::from_utf8_lossy(&bytes))
        {
            return sword::read_installed(path).map(whole);
        }
    }
    let mut texts = Vec::new();
    for path in paths {
        texts.extend(texts_in_file(path).map_err(|e| ImportError::Xml(e.to_string()))?);
    }
    let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
    Ok(whole(import(&refs)?))
}

/// The names of the books of `bible` that are not among the 66 Opal
/// knows by name: they are kept, under the names the files give them.
#[must_use]
pub fn unrecognised_books(bible: &Bible) -> Vec<String> {
    bible
        .books
        .iter()
        .filter(|book| books::by_osis(&book.id).is_none())
        .map(|book| book.name.clone())
        .collect()
}

/// The texts in a chosen file: the file itself, or each Bible file inside
/// it when it is a zip (such as eBible.org's USFM downloads). In a zip,
/// files ending `.usfm`, `.sfm`, `.usx`, `.xml` or `.osis` are read, in
/// name order; anything else (copyright pages, fonts, signatures) is left
/// out.
///
/// # Errors
///
/// When the file cannot be read, or the zip is damaged.
pub fn texts_in_file(path: &std::path::Path) -> std::io::Result<Vec<String>> {
    use std::io::Read as _;
    let bytes = std::fs::read(path)?;
    if !bytes.starts_with(b"PK\x03\x04") {
        return Ok(vec![String::from_utf8_lossy(&bytes).into_owned()]);
    }
    let invalid =
        |e: zip::result::ZipError| std::io::Error::new(std::io::ErrorKind::InvalidData, e);
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(invalid)?;
    let mut names: Vec<String> = archive
        .file_names()
        .filter_map(|name| name.ok().map(std::borrow::Cow::into_owned))
        .filter(|name| {
            let lower = name.to_ascii_lowercase();
            [".usfm", ".sfm", ".usx", ".xml", ".osis", ".json"]
                .iter()
                .any(|ext| lower.ends_with(ext))
        })
        .collect();
    names.sort();
    let mut texts = Vec::with_capacity(names.len());
    for name in names {
        let mut entry = archive.by_name(&name).map_err(invalid)?;
        // A Bible book is at most a few megabytes; refuse anything absurd.
        if entry.size() > 64 * 1024 * 1024 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("{name} is too large to be a Bible book"),
            ));
        }
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes)?;
        texts.push(String::from_utf8_lossy(&bytes).into_owned());
    }
    Ok(texts)
}

/// Gives each book of a file the OSIS id it is known by, never the same
/// one twice.
#[derive(Default)]
pub(crate) struct BookIds {
    used: Vec<String>,
}

impl BookIds {
    /// The id for a book called `name`, which the file places as book
    /// `place` of the 66 when it says. A book Opal cannot place gets the id
    /// `Book<unique>`, and is kept under its own name.
    pub fn resolve(&mut self, name: &str, place: Option<usize>, unique: usize) -> String {
        let by_name = books::find(name).map(|b| b.osis);
        let by_place = place.and_then(books::by_number).map(|b| b.osis);
        let id = [by_name, by_place]
            .into_iter()
            .flatten()
            .find(|id| !self.used.iter().any(|used| used == id))
            .map_or_else(|| format!("Book{unique}"), str::to_owned);
        self.used.push(id.clone());
        id
    }
}

/// Collects books, chapters and verses as a file is walked.
#[derive(Default)]
pub(crate) struct Builder {
    pub info: BibleInfo,
    books: Vec<Book>,
    /// Where text goes: the book index, chapter number and verse number.
    verse: Option<(usize, u16, u16)>,
    /// A paragraph or line of poetry that starts with the next words.
    pending: Option<BreakKind>,
    /// Whether words added now are the words of Jesus.
    wj: bool,
    /// Section headings waiting for the verse they come before.
    headings: Vec<Heading>,
}

impl Builder {
    /// Starts (or returns to) the book `id` (an OSIS id), named `name` when
    /// the file gives one.
    pub fn book(&mut self, id: &str, name: Option<&str>) -> usize {
        if let Some(at) = self.books.iter().position(|b| b.id == id) {
            return at;
        }
        let name = name.map(str::trim).filter(|n| !n.is_empty()).map_or_else(
            || books::by_osis(id).map_or_else(|| id.to_owned(), |b| b.name.to_owned()),
            str::to_owned,
        );
        self.books.push(Book {
            id: id.to_owned(),
            name,
            chapters: Vec::new(),
        });
        self.books.len() - 1
    }

    /// Names book `at` as this translation does, when it says.
    pub fn name_book(&mut self, at: usize, name: &str) {
        if !name.is_empty() {
            name.clone_into(&mut self.books[at].name);
        }
    }

    /// Starts verse `verse` of `chapter` in book `book`; text goes there
    /// until [`Builder::end_verse`].
    pub fn start_verse(&mut self, book: usize, chapter: u16, verse: u16) {
        let chapters = &mut self.books[book].chapters;
        let at = if let Some(at) = chapters.iter().position(|c| c.number == chapter) {
            at
        } else {
            chapters.push(Chapter {
                number: chapter,
                verses: Vec::new(),
            });
            chapters.len() - 1
        };
        let verses = &mut chapters[at].verses;
        let at = if let Some(at) = verses.iter().position(|v| v.number == verse) {
            at
        } else {
            verses.push(Verse::new(verse, String::new()));
            verses.len() - 1
        };
        verses[at].headings.append(&mut self.headings);
        self.verse = Some((book, chapter, verse));
    }

    /// The words added from now until [`Self::end_wj`] are the words of
    /// Jesus.
    pub fn start_wj(&mut self) {
        self.wj = true;
    }

    /// The words of Jesus end.
    pub fn end_wj(&mut self) {
        self.wj = false;
    }

    /// A section heading of `kind` (`s1` …). It goes before the current
    /// verse while that has no words yet, otherwise before the next verse
    /// that starts, even when the file puts it inside a verse.
    pub fn heading(&mut self, kind: &str, text: &str) {
        let text = squeeze(text);
        if text.is_empty() {
            return;
        }
        let heading = Heading::new(kind, text);
        match self.current() {
            Some(verse) if verse.text.trim().is_empty() => verse.headings.push(heading),
            _ => self.headings.push(heading),
        }
    }

    /// A footnote, its caller after the words added so far.
    pub fn note(&mut self, text: &str) {
        let text = squeeze(text);
        if text.is_empty() {
            return;
        }
        if let Some(verse) = self.current() {
            let at = verse.text.trim_end().len();
            verse.notes.push(Note { at, text });
        }
    }

    fn current(&mut self) -> Option<&mut Verse> {
        let (book, chapter, verse) = self.verse?;
        self.books[book]
            .chapters
            .iter_mut()
            .find(|c| c.number == chapter)?
            .verses
            .iter_mut()
            .find(|v| v.number == verse)
    }

    /// Text goes nowhere until the next verse starts.
    pub fn end_verse(&mut self) {
        self.verse = None;
    }

    /// A paragraph or line of poetry starts with the next words of a verse
    /// (in this verse or a later one). A later mark before those words
    /// replaces it: `\b` then `\q1` is a line of poetry.
    pub fn mark(&mut self, kind: BreakKind) {
        self.pending = Some(kind);
        // A break also separates the words either side of it.
        self.text(" ");
    }

    /// Adds pieces of marked-up text to the current verse.
    pub(crate) fn pieces(&mut self, pieces: Vec<markup::Piece>) {
        for piece in pieces {
            match piece {
                markup::Piece::Words(words) => self.text(&words),
                markup::Piece::Mark(kind) => self.mark(kind),
                markup::Piece::Note(text) => self.note(&text),
                markup::Piece::Heading(text) => self.heading("s1", &text),
                markup::Piece::WjStart => self.start_wj(),
                markup::Piece::WjEnd => self.end_wj(),
            }
        }
    }

    /// Adds words in which each line break between words starts a
    /// paragraph, for formats that mark paragraphs no other way.
    pub fn lines(&mut self, text: &str) {
        for (n, line) in text.trim().lines().enumerate() {
            if n > 0 && !line.trim().is_empty() {
                self.mark(BreakKind::Paragraph);
            }
            self.text(line);
            self.text(" ");
        }
    }

    /// The next words carry on the paragraph after all (USFM's `\nb`).
    pub fn unmark(&mut self) {
        self.pending = None;
    }

    /// Adds words to the current verse, if there is one. A paragraph or
    /// line of poetry marked with [`Self::mark`] starts before the first of
    /// them that isn't a space.
    pub fn text(&mut self, text: &str) {
        let pending = if text.trim().is_empty() {
            None
        } else {
            self.pending.take()
        };
        let wj = self.wj;
        let Some(verse) = self.current() else {
            return;
        };
        let start = verse.text.len();
        if let Some(kind) = pending {
            verse.breaks.push(VerseBreak { at: start, kind });
        }
        verse.text.push_str(text);
        if wj && !text.trim().is_empty() {
            let end = verse.text.len();
            match verse.wj.last_mut() {
                Some(last) if last.end == start => last.end = end,
                _ => verse.wj.push(start..end),
            }
        }
    }

    pub(crate) fn finish(mut self) -> Result<Bible, ImportError> {
        for book in &mut self.books {
            book.chapters.sort_by_key(|c| c.number);
            for chapter in &mut book.chapters {
                chapter.verses.sort_by_key(|v| v.number);
                for verse in &mut chapter.verses {
                    tidy(verse);
                }
                chapter.verses.retain(|v| !v.text.is_empty());
            }
            book.chapters.retain(|c| !c.verses.is_empty());
        }
        self.books.retain(|b| !b.chapters.is_empty());
        // Books in canonical order, others after them in the file's order.
        let place = |id: &str| {
            books::BOOKS
                .iter()
                .position(|b| b.osis == id)
                .unwrap_or(books::BOOKS.len())
        };
        self.books.sort_by_key(|b| place(&b.id));
        if self.books.is_empty() {
            return Err(ImportError::NoVerses);
        }
        let mut bible = Bible {
            info: self.info,
            books: self.books,
        };
        bible.note_marks();
        Ok(bible)
    }
}

/// Sets a file's rights statement: it is the Bible's Copyright, and its
/// Attribution too when it is one short line (a credit slides can show).
pub(crate) fn set_rights(info: &mut BibleInfo, rights: Option<String>) {
    let Some(rights) = rights
        .map(|r| r.trim().to_owned())
        .filter(|r| !r.is_empty())
    else {
        return;
    };
    if info.attribution.is_none() && !rights.contains('\n') && rights.chars().count() <= 100 {
        info.attribution = Some(rights.clone());
    }
    info.copyright = Some(rights);
}

/// `text` with single spaces between its words and none around them.
pub(crate) fn squeeze(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A verse's words with single spaces between them and none around them,
/// its marks moved with the words they belong to. A break goes before the
/// word it comes before (one after the last word goes, and of breaks
/// before the same word the last is kept); the words of Jesus shrink to
/// the words they cover, and ones only a space apart join; a footnote's
/// caller goes after the word before it.
fn tidy(verse: &mut Verse) {
    // Each word: where it was, and where it goes.
    let mut words: Vec<(Range<usize>, usize)> = Vec::new();
    let mut text = String::with_capacity(verse.text.len());
    let mut rest = verse.text.as_str();
    let mut offset = 0;
    while let Some(start) = rest.find(|c: char| !c.is_whitespace()) {
        let end = rest[start..]
            .find(char::is_whitespace)
            .map_or(rest.len(), |len| start + len);
        if !text.is_empty() {
            text.push(' ');
        }
        words.push((offset + start..offset + end, text.len()));
        text.push_str(&rest[start..end]);
        offset += end;
        rest = &rest[end..];
    }
    // Where an old offset goes: inside a word, the same place in it;
    // between words, the start of the next (`forward`) or the end of the
    // last before it.
    let place = |at: usize, forward: bool| -> usize {
        if let Some((old, new)) = words.iter().find(|(old, _)| old.start < at && at < old.end) {
            return new + (at - old.start);
        }
        if forward {
            words
                .iter()
                .find(|(old, _)| old.start >= at)
                .map_or(text.len(), |(_, new)| *new)
        } else {
            words
                .iter()
                .rev()
                .find(|(old, _)| old.end <= at)
                .map_or(0, |(old, new)| new + old.len())
        }
    };
    let mut breaks: Vec<VerseBreak> = Vec::new();
    for mark in std::mem::take(&mut verse.breaks) {
        let Some((_, at)) = words.iter().find(|(old, _)| old.start >= mark.at) else {
            continue;
        };
        if breaks.last().is_some_and(|last| last.at == *at) {
            breaks.pop();
        }
        breaks.push(VerseBreak {
            at: *at,
            kind: mark.kind,
        });
    }
    let mut wj: Vec<Range<usize>> = Vec::new();
    for range in std::mem::take(&mut verse.wj) {
        let range = place(range.start, true)..place(range.end, false);
        if range.start >= range.end {
            continue;
        }
        match wj.last_mut() {
            Some(last) if range.start <= last.end + 1 => last.end = last.end.max(range.end),
            _ => wj.push(range),
        }
    }
    for note in &mut verse.notes {
        note.at = place(note.at, false);
    }
    verse.text = text;
    verse.breaks = breaks;
    verse.wj = wj;
}

/// The text of an element and everything in it, leaving out elements
/// `left_out` says to.
pub(crate) fn text_of(
    node: roxmltree::Node<'_, '_>,
    left_out: &dyn Fn(roxmltree::Node<'_, '_>) -> bool,
) -> String {
    let mut out = String::new();
    for child in node.children() {
        if child.is_text() {
            out.push_str(child.text().unwrap_or_default());
        } else if child.is_element() && !left_out(child) {
            out.push_str(&text_of(child, left_out));
        }
    }
    out
}

/// Elements whose text is never verse text, in any format: notes, cross
/// references, headings.
pub(crate) fn skipped(name: &str) -> bool {
    matches!(
        name,
        "note" | "NOTE" | "title" | "reference" | "XREF" | "CAPTION" | "REMARK"
    )
}

/// What a USFM paragraph marker (or a USX `para` style, which uses the
/// same names) does.
pub(crate) enum ParagraphStyle {
    /// Starts a paragraph or a line of poetry.
    Starts(BreakKind),
    /// Carries on the paragraph before it (`\nb`).
    Continues,
}

/// What the USFM paragraph marker `name` does, if it is one: `\q`, `\q1`
/// to `\q4` and `\qm1`… start lines of poetry at their level (the fourth
/// as the third), `\qr` and `\qc` lines at the first; `\p`, `\m`, `\pi`,
/// `\b` and the other paragraph and list markers start paragraphs.
pub(crate) fn paragraph_style(name: &str) -> Option<ParagraphStyle> {
    let base = name.trim_end_matches(|c: char| c.is_ascii_digit());
    let level = name[base.len()..].parse::<u8>().unwrap_or(1).clamp(1, 3);
    let kind = match base {
        "q" | "qm" => BreakKind::poetry(level),
        "qr" | "qc" | "qd" => BreakKind::poetry(1),
        "p" | "m" | "po" | "pr" | "cls" | "pmo" | "pm" | "pmc" | "pmr" | "pi" | "mi" | "pc"
        | "ph" | "li" | "lh" | "lf" | "lim" | "b" => BreakKind::Paragraph,
        "nb" => return Some(ParagraphStyle::Continues),
        _ => return None,
    };
    Some(ParagraphStyle::Starts(kind))
}

/// A number written in an attribute, from 1.
pub(crate) fn number(text: &str) -> Option<u16> {
    text.trim().parse::<u16>().ok().filter(|n| *n > 0)
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod tidy_tests {
    use super::*;

    #[test]
    fn words_of_jesus_and_notes_move_with_their_words() {
        let mut verse = Verse::new(1, "  He said,  “Love   your neighbour.”  Then  ");
        let open = verse.text.find('“').unwrap();
        let close = verse.text.find('”').unwrap() + '”'.len_utf8();
        // The range takes the spaces after it, as files often do.
        verse.wj = vec![open..close + 2];
        verse.notes = vec![Note {
            at: close + 1,
            text: "Lev 19:18".into(),
        }];
        tidy(&mut verse);
        assert_eq!(verse.text, "He said, “Love your neighbour.” Then");
        let open = verse.text.find('“').unwrap();
        let close = verse.text.find('”').unwrap() + '”'.len_utf8();
        assert_eq!(verse.wj, [open..close]);
        assert_eq!(verse.notes[0].at, close);
    }

    #[test]
    fn words_of_jesus_a_space_apart_join() {
        let mut verse = Verse::new(1, "Love  God   love others");
        verse.wj = vec![0..9, 12..23];
        tidy(&mut verse);
        assert_eq!(verse.wj, [0..verse.text.len()]);
    }

    #[test]
    fn breaks_move_with_the_words_they_start() {
        let mut verse = Verse::new(1, "  The Lord  is my\n shepherd; ");
        verse.breaks = vec![
            VerseBreak {
                at: 0,
                kind: BreakKind::Paragraph,
            },
            VerseBreak {
                at: 2,
                kind: BreakKind::poetry(1),
            },
            VerseBreak {
                at: 17,
                kind: BreakKind::poetry(2),
            },
            VerseBreak {
                at: 27,
                kind: BreakKind::Paragraph,
            },
        ];
        tidy(&mut verse);
        assert_eq!(verse.text, "The Lord is my shepherd;");
        assert_eq!(
            verse.breaks,
            [
                VerseBreak {
                    at: 0,
                    kind: BreakKind::Poetry(1),
                },
                VerseBreak {
                    at: 15,
                    kind: BreakKind::Poetry(2),
                },
            ]
        );
    }
}
