//! A Bible translation in memory, and the `.opal-bible` file that holds it.
//!
//! The file is a zip: `bible.json` (the translation's details and its list
//! of books) and `books/<OSIS id>.json` for each book's chapters and verses.
//! The format is specified in `docs/format/bible.md`.

use std::io::{Read, Seek, Write};
use std::ops::Range;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::books;
use crate::reference::{Passage, Point};

/// The `format` written in `bible.json`.
pub const FORMAT: &str = "opal-bible";
/// The version written. Newer files are refused.
pub const VERSION: u32 = 1;
/// Larger books are refused when reading: no book of the Bible comes close.
const MAX_BOOK_BYTES: u64 = 32 * 1024 * 1024;

/// A translation's details.
#[allow(
    clippy::struct_excessive_bools,
    reason = "each says whether the books have one kind of mark"
)]
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct BibleInfo {
    /// Its name, such as "World English Bible".
    pub name: String,
    /// Its short name, such as "WEB", shown in references.
    pub abbreviation: String,
    /// Its language, as a BCP 47 tag such as `en`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    /// The words slides show with its passages, as some translations
    /// require (the footer's `{attribution}`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attribution: Option<String>,
    /// Its copyright and the terms it may be used under, for the church's
    /// records. Never shown on slides.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copyright: Option<String>,
    /// Whether its verses mark where paragraphs and lines of poetry start.
    /// Opal works it out when it writes the file, so the list of Bibles
    /// can say without reading the books.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub paragraphs: bool,
    /// Whether its verses mark the words of Jesus. Worked out like
    /// `paragraphs`.
    #[serde(
        default,
        rename = "wordsOfJesus",
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub words_of_jesus: bool,
    /// Whether it has section headings. Worked out like `paragraphs`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub headings: bool,
    /// Whether it has footnotes. Worked out like `paragraphs`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub notes: bool,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What starts where a verse's text breaks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BreakKind {
    /// A paragraph (`p`).
    Paragraph,
    /// A line of poetry, indented 1 to 3 levels (`q1`, `q2`, `q3`).
    Poetry(u8),
    /// A kind a later version of Opal wrote, kept as written and shown as
    /// a paragraph.
    Other(String),
}

impl BreakKind {
    /// A line of poetry at `level`, kept between 1 and 3.
    #[must_use]
    pub fn poetry(level: u8) -> Self {
        Self::Poetry(level.clamp(1, 3))
    }

    /// The kind written as `code` in a file.
    #[must_use]
    pub fn from_code(code: &str) -> Self {
        match code {
            "p" => Self::Paragraph,
            "q1" => Self::Poetry(1),
            "q2" => Self::Poetry(2),
            "q3" => Self::Poetry(3),
            other => Self::Other(other.to_owned()),
        }
    }

    /// How a file writes it.
    #[must_use]
    pub fn code(&self) -> String {
        match self {
            Self::Paragraph => "p".to_owned(),
            Self::Poetry(level) => format!("q{}", (*level).clamp(1, 3)),
            Self::Other(code) => code.clone(),
        }
    }

    /// How far a line of this kind is indented: a line of poetry's level
    /// past the first, otherwise none.
    #[must_use]
    pub fn indent(&self) -> u8 {
        match self {
            Self::Poetry(level) => level.saturating_sub(1),
            _ => 0,
        }
    }
}

/// A place in a verse's text where a paragraph or a line of poetry starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerseBreak {
    /// Where, as a byte offset into the verse's text at the start of a
    /// word: 0 when the verse itself starts it.
    pub at: usize,
    /// What starts there.
    pub kind: BreakKind,
}

/// A section heading, shown at the start of the verse it comes before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heading {
    /// Its kind, as files write it: `s1` to `s3` (others are kept, and
    /// shown as `s1`).
    pub kind: String,
    /// Its words.
    pub text: String,
}

impl Heading {
    /// A heading of `kind` (`s1` …) with `text`.
    #[must_use]
    pub fn new(kind: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            kind: kind.into(),
            text: text.into(),
        }
    }

    /// Its level, 1 to 3: `s2` is 2; a kind Opal doesn't know is 1.
    #[must_use]
    pub fn level(&self) -> u8 {
        match self.kind.as_str() {
            "s2" => 2,
            "s3" => 3,
            _ => 1,
        }
    }
}

/// A footnote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    /// Where its caller goes: a byte offset into the verse's text, at the
    /// end of the word it follows.
    pub at: usize,
    /// Its words, as plain text.
    pub text: String,
}

/// One verse.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Verse {
    /// Its number, from 1.
    pub number: u16,
    /// Its words, as plain text.
    pub text: String,
    /// Where paragraphs and lines of poetry start in it, in order; empty
    /// for Bibles that don't mark them.
    pub breaks: Vec<VerseBreak>,
    /// The words of Jesus in it: byte ranges of `text`, in order, not
    /// overlapping.
    pub wj: Vec<Range<usize>>,
    /// Section headings before its words, in order.
    pub headings: Vec<Heading>,
    /// Its footnotes, in order.
    pub notes: Vec<Note>,
    /// Fields of its marks this version of Opal does not know, kept as
    /// they are.
    pub extra: Map<String, Value>,
}

impl Verse {
    /// A verse of plain words.
    #[must_use]
    pub fn new(number: u16, text: impl Into<String>) -> Self {
        Self {
            number,
            text: text.into(),
            ..Self::default()
        }
    }
}

/// `breaks` as files write them: `[at, kind]`, `at` counted in characters
/// (Unicode code points) from the start of `text`.
#[must_use]
pub fn breaks_to_file(text: &str, breaks: &[VerseBreak]) -> Vec<(usize, String)> {
    breaks
        .iter()
        .map(|b| {
            let chars = text
                .get(..b.at.min(text.len()))
                .map_or(0, |before| before.chars().count());
            (chars, b.kind.code())
        })
        .collect()
}

/// Breaks as files write them (see [`breaks_to_file`]), read back for
/// `text`, in order. Ones past its end are left out.
#[must_use]
pub fn breaks_from_file(text: &str, written: &[(usize, String)]) -> Vec<VerseBreak> {
    let mut breaks: Vec<VerseBreak> = written
        .iter()
        .filter_map(|(chars, code)| {
            let at = if *chars == 0 {
                0
            } else {
                text.char_indices().nth(*chars).map(|(at, _)| at)?
            };
            Some(VerseBreak {
                at,
                kind: BreakKind::from_code(code),
            })
        })
        .collect();
    breaks.sort_by_key(|b| b.at);
    breaks
}

/// The words of Jesus as files write them: `[start, end]` in characters.
#[must_use]
pub fn wj_to_file(text: &str, wj: &[Range<usize>]) -> Vec<(usize, usize)> {
    wj.iter()
        .map(|r| (chars_before(text, r.start), chars_before(text, r.end)))
        .collect()
}

/// The words of Jesus as files write them (see [`wj_to_file`]), read back
/// for `text`, in order; empty ranges left out.
#[must_use]
pub fn wj_from_file(text: &str, written: &[(usize, usize)]) -> Vec<Range<usize>> {
    let mut wj: Vec<Range<usize>> = written
        .iter()
        .map(|(start, end)| byte_at(text, *start)..byte_at(text, *end))
        .filter(|r| r.start < r.end)
        .collect();
    wj.sort_by_key(|r| r.start);
    wj
}

/// Footnotes as files write them: `[at, text]`, `at` in characters.
#[must_use]
pub fn notes_to_file(text: &str, notes: &[Note]) -> Vec<(usize, String)> {
    notes
        .iter()
        .map(|n| (chars_before(text, n.at), n.text.clone()))
        .collect()
}

/// Footnotes as files write them (see [`notes_to_file`]), read back for
/// `text`, in order.
#[must_use]
pub fn notes_from_file(text: &str, written: &[(usize, String)]) -> Vec<Note> {
    let mut notes: Vec<Note> = written
        .iter()
        .map(|(at, words)| Note {
            at: byte_at(text, *at),
            text: words.clone(),
        })
        .collect();
    notes.sort_by_key(|n| n.at);
    notes
}

/// The byte offset of character `chars` of `text` (its end when past it).
fn byte_at(text: &str, chars: usize) -> usize {
    text.char_indices()
        .nth(chars)
        .map_or(text.len(), |(at, _)| at)
}

/// How many characters of `text` come before byte `at`.
fn chars_before(text: &str, at: usize) -> usize {
    text.get(..at.min(text.len()))
        .map_or(0, |before| before.chars().count())
}

/// A verse's text cut where its paragraphs and lines of poetry start: each
/// piece with what starts it (`None` for words that carry on from the
/// verse before), trimmed, empty pieces left out.
#[must_use]
pub fn pieces<'a>(
    text: &'a str,
    breaks: &'a [VerseBreak],
) -> Vec<(Option<&'a BreakKind>, &'a str)> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut kind = None;
    for mark in breaks {
        let at = mark.at.min(text.len());
        if at < start || !text.is_char_boundary(at) {
            continue;
        }
        let piece = text[start..at].trim();
        if !piece.is_empty() {
            out.push((kind, piece));
        }
        start = at;
        kind = Some(&mark.kind);
    }
    let piece = text[start..].trim();
    if !piece.is_empty() {
        out.push((kind, piece));
    }
    out
}

/// One chapter.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Chapter {
    /// Its number, from 1.
    pub number: u16,
    /// Its verses, in order. Numbers may skip where a translation leaves a
    /// verse out.
    pub verses: Vec<Verse>,
}

/// One book.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Book {
    /// Its OSIS id, such as `Gen`.
    pub id: String,
    /// Its name in this translation.
    pub name: String,
    /// Its chapters, in order.
    pub chapters: Vec<Chapter>,
}

/// A whole translation.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Bible {
    /// Its details.
    pub info: BibleInfo,
    /// Its books, in order.
    pub books: Vec<Book>,
}

/// A verse of a passage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PassageVerse<'a> {
    /// The chapter.
    pub chapter: u16,
    /// The verse number.
    pub verse: u16,
    /// The words.
    pub text: &'a str,
    /// Where paragraphs and lines of poetry start in them.
    pub breaks: &'a [VerseBreak],
    /// The words of Jesus in them (byte ranges of `text`).
    pub wj: &'a [Range<usize>],
    /// Section headings before them.
    pub headings: &'a [Heading],
    /// Their footnotes.
    pub notes: &'a [Note],
}

impl<'a> PassageVerse<'a> {
    /// The verse as a passage verse of `chapter`.
    #[must_use]
    pub fn of(chapter: u16, verse: &'a Verse) -> Self {
        Self {
            chapter,
            verse: verse.number,
            text: &verse.text,
            breaks: &verse.breaks,
            wj: &verse.wj,
            headings: &verse.headings,
            notes: &verse.notes,
        }
    }
}

impl<'a> PassageVerse<'a> {
    /// The verse's words cut where paragraphs and lines of poetry start
    /// (see [`pieces`]).
    #[must_use]
    pub fn pieces(&self) -> Vec<(Option<&'a BreakKind>, &'a str)> {
        pieces(self.text, self.breaks)
    }
}

/// Why a file could not be read or written.
#[derive(Debug, thiserror::Error)]
pub enum BibleError {
    /// Reading or writing failed.
    #[error("{0}")]
    Io(#[from] std::io::Error),
    /// The zip archive is damaged.
    #[error("the file is not a readable .opal-bible: {0}")]
    Zip(#[from] zip::result::ZipError),
    /// A part of it is not what the format says.
    #[error("{path}: {problem}")]
    Invalid {
        /// The part.
        path: String,
        /// What is wrong.
        problem: String,
    },
    /// A newer version of Opal made it.
    #[error("this Bible was made by a newer version of Opal (format version {0})")]
    TooNew(u32),
}

#[derive(Serialize, Deserialize)]
struct Manifest {
    format: String,
    version: u32,
    #[serde(flatten)]
    info: BibleInfo,
    books: Vec<BookEntry>,
}

#[derive(Serialize, Deserialize)]
struct BookEntry {
    id: String,
    name: String,
}

#[derive(Serialize, Deserialize)]
struct BookFile {
    chapters: Vec<ChapterFile>,
}

#[derive(Serialize, Deserialize)]
struct ChapterFile {
    number: u16,
    verses: Vec<VerseFile>,
}

/// A verse as written: `[number, text]`, or `[number, text, marks]` when it
/// has paragraph or poetry marks (or fields Opal does not know).
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum VerseFile {
    Marked(u16, String, VerseMarks),
    Plain(u16, String),
}

#[derive(Default, Serialize, Deserialize)]
struct VerseMarks {
    /// `[at, kind]`: where each break is, counted in characters (Unicode
    /// code points) from the start of the text, and what starts there.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    breaks: Vec<(usize, String)>,
    /// `[start, end]`: the words of Jesus, in characters, end exclusive.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    wj: Vec<(usize, usize)>,
    /// `[kind, text]`: section headings before the verse's words.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    headings: Vec<(String, String)>,
    /// `[at, text]`: footnotes, their callers after character `at`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    notes: Vec<(usize, String)>,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

impl VerseFile {
    fn from_verse(verse: &Verse) -> Self {
        if verse.breaks.is_empty()
            && verse.wj.is_empty()
            && verse.headings.is_empty()
            && verse.notes.is_empty()
            && verse.extra.is_empty()
        {
            return Self::Plain(verse.number, verse.text.clone());
        }
        let text = &verse.text;
        Self::Marked(
            verse.number,
            text.clone(),
            VerseMarks {
                breaks: breaks_to_file(text, &verse.breaks),
                wj: wj_to_file(text, &verse.wj),
                headings: verse
                    .headings
                    .iter()
                    .map(|h| (h.kind.clone(), h.text.clone()))
                    .collect(),
                notes: notes_to_file(text, &verse.notes),
                extra: verse.extra.clone(),
            },
        )
    }

    fn into_verse(self) -> Verse {
        match self {
            Self::Plain(number, text) => Verse::new(number, text),
            Self::Marked(number, text, marks) => {
                let breaks = breaks_from_file(&text, &marks.breaks);
                let wj = wj_from_file(&text, &marks.wj);
                let notes = notes_from_file(&text, &marks.notes);
                Verse {
                    number,
                    breaks,
                    wj,
                    headings: marks
                        .headings
                        .into_iter()
                        .map(|(kind, words)| Heading::new(kind, words))
                        .collect(),
                    notes,
                    text,
                    extra: marks.extra,
                }
            }
        }
    }
}

/// A verse found by [`Bible::search`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FoundVerse<'a> {
    /// Its book.
    pub book: &'a Book,
    /// Its chapter number.
    pub chapter: u16,
    /// Its verse number.
    pub verse: u16,
    /// Its text.
    pub text: &'a str,
}

/// Every verse of a [`Bible`] as its lower-case words, for
/// [`Bible::search_in`]: made once, so a search only has to look.
#[derive(Debug, Clone, Default)]
pub struct SearchIndex {
    /// Each verse's words, each after a space (" in the beginning"), so a
    /// word is found at the start of a verse's word by looking for it
    /// after a space.
    words: Vec<String>,
    /// Where each verse is: its book, chapter and verse, by position.
    places: Vec<(usize, usize, usize)>,
}

impl SearchIndex {
    /// The index of `bible`'s verses.
    #[must_use]
    pub fn new(bible: &Bible) -> Self {
        let mut index = Self::default();
        for (b, book) in bible.books.iter().enumerate() {
            for (c, chapter) in book.chapters.iter().enumerate() {
                for (v, verse) in chapter.verses.iter().enumerate() {
                    let mut line = String::with_capacity(verse.text.len() + 1);
                    for word in words(&verse.text) {
                        line.push(' ');
                        line.push_str(&word);
                    }
                    index.words.push(line);
                    index.places.push((b, c, v));
                }
            }
        }
        index
    }
}

/// The lower-case words of `text`, without punctuation.
fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric() && c != '\'' && c != '’')
        .map(|word| word.trim_matches(|c| c == '\'' || c == '’').to_lowercase())
        .filter(|word| !word.is_empty())
        .collect()
}

impl Bible {
    /// The book with OSIS id `id`.
    #[must_use]
    pub fn book(&self, id: &str) -> Option<&Book> {
        self.books
            .iter()
            .find(|book| book.id.eq_ignore_ascii_case(id))
    }

    /// The verses of `passage`, in order. A whole chapter at the start or end
    /// takes all its verses. Verses this translation does not have are left
    /// out; an empty list means none of the passage is in it.
    #[must_use]
    pub fn verses(&self, passage: &Passage) -> Vec<PassageVerse<'_>> {
        let Some(book) = self.book(passage.book.osis) else {
            return Vec::new();
        };
        let after_start = |chapter: u16, verse: u16| match passage.start.verse {
            Some(start) => (chapter, verse) >= (passage.start.chapter, start),
            None => chapter >= passage.start.chapter,
        };
        let before_end = |chapter: u16, verse: u16| match passage.end.verse {
            Some(end) => (chapter, verse) <= (passage.end.chapter, end),
            None => chapter <= passage.end.chapter,
        };
        book.chapters
            .iter()
            .flat_map(|chapter| {
                chapter
                    .verses
                    .iter()
                    .map(move |verse| PassageVerse::of(chapter.number, verse))
            })
            .filter(|v| after_start(v.chapter, v.verse) && before_end(v.chapter, v.verse))
            .collect()
    }

    /// Verses whose text has every word of `query` (ignoring case and
    /// punctuation; a word matches at the start of a verse's word, so
    /// "forgiv" finds "forgive" and "forgiveness"), in the Bible's order,
    /// at most `limit` of them, with how many there are in all.
    #[must_use]
    pub fn search(&self, query: &str, limit: usize) -> (Vec<FoundVerse<'_>>, usize) {
        self.search_in(&SearchIndex::new(self), query, limit)
    }

    /// [`Bible::search`] with `index`, made once from this Bible by
    /// [`SearchIndex::new`] and kept: much faster for a search each time a
    /// letter is typed.
    #[must_use]
    pub fn search_in(
        &self,
        index: &SearchIndex,
        query: &str,
        limit: usize,
    ) -> (Vec<FoundVerse<'_>>, usize) {
        let wanted: Vec<String> = words(query).into_iter().map(|w| format!(" {w}")).collect();
        if wanted.is_empty() {
            return (Vec::new(), 0);
        }
        let mut found = Vec::new();
        let mut total = 0;
        for (words, &(b, c, v)) in index.words.iter().zip(&index.places) {
            if !wanted.iter().all(|want| words.contains(want.as_str())) {
                continue;
            }
            total += 1;
            if found.len() < limit {
                let place = self.books.get(b).and_then(|book| {
                    let chapter = book.chapters.get(c)?;
                    Some((book, chapter, chapter.verses.get(v)?))
                });
                if let Some((book, chapter, verse)) = place {
                    found.push(FoundVerse {
                        book,
                        chapter: chapter.number,
                        verse: verse.number,
                        text: &verse.text,
                    });
                }
            }
        }
        (found, total)
    }

    /// Whether any verse marks where a paragraph or a line of poetry
    /// starts.
    #[must_use]
    pub fn has_paragraphs(&self) -> bool {
        self.books
            .iter()
            .flat_map(|book| &book.chapters)
            .flat_map(|chapter| &chapter.verses)
            .any(|verse| !verse.breaks.is_empty())
    }

    fn all_verses(&self) -> impl Iterator<Item = &Verse> {
        self.books
            .iter()
            .flat_map(|book| &book.chapters)
            .flat_map(|chapter| &chapter.verses)
    }

    /// Whether any verse marks the words of Jesus.
    #[must_use]
    pub fn has_words_of_jesus(&self) -> bool {
        self.all_verses().any(|verse| !verse.wj.is_empty())
    }

    /// Whether any verse has a section heading.
    #[must_use]
    pub fn has_headings(&self) -> bool {
        self.all_verses().any(|verse| !verse.headings.is_empty())
    }

    /// Whether any verse has a footnote.
    #[must_use]
    pub fn has_notes(&self) -> bool {
        self.all_verses().any(|verse| !verse.notes.is_empty())
    }

    /// Works out the `paragraphs`, `wordsOfJesus`, `headings` and `notes`
    /// details from the verses.
    pub fn note_marks(&mut self) {
        self.info.paragraphs = self.has_paragraphs();
        self.info.words_of_jesus = self.has_words_of_jesus();
        self.info.headings = self.has_headings();
        self.info.notes = self.has_notes();
    }

    /// The name this translation gives the book `osis`, or Opal's English
    /// name.
    #[must_use]
    pub fn book_name(&self, osis: &str) -> String {
        self.book(osis).map_or_else(
            || books::by_osis(osis).map_or_else(|| osis.to_owned(), |b| b.name.to_owned()),
            |book| book.name.clone(),
        )
    }

    /// The book this translation calls `name` (ignoring case and full
    /// stops), or else the only one of its books whose name starts with
    /// it, as one of the books Opal knows.
    #[must_use]
    pub fn find_book(&self, name: &str) -> Option<&'static books::BookInfo> {
        let folded = books::fold(name);
        if folded.is_empty() {
            return None;
        }
        let known = |book: &Book| books::by_osis(&book.id);
        if let Some(found) = self
            .books
            .iter()
            .find(|book| books::fold(&book.name) == folded)
        {
            return known(found);
        }
        let mut starting = self
            .books
            .iter()
            .filter(|book| books::fold(&book.name).starts_with(&folded));
        match (starting.next(), starting.next()) {
            (Some(only), None) => known(only),
            _ => None,
        }
    }

    /// The last verse of `chapter` in `book`, for whole-chapter passages.
    #[must_use]
    pub fn last_verse(&self, book: &str, chapter: u16) -> Option<Point> {
        let verse = self
            .book(book)?
            .chapters
            .iter()
            .find(|c| c.number == chapter)?
            .verses
            .last()?
            .number;
        Some(Point {
            chapter,
            verse: Some(verse),
        })
    }

    /// Writes the Bible as an `.opal-bible` file.
    ///
    /// # Errors
    ///
    /// When writing fails.
    pub fn write<W: Write + Seek>(&self, out: W) -> Result<(), BibleError> {
        let mut zip = zip::ZipWriter::new(out);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        let manifest = Manifest {
            format: FORMAT.to_owned(),
            version: VERSION,
            info: BibleInfo {
                paragraphs: self.has_paragraphs(),
                words_of_jesus: self.has_words_of_jesus(),
                headings: self.has_headings(),
                notes: self.has_notes(),
                ..self.info.clone()
            },
            books: self
                .books
                .iter()
                .map(|book| BookEntry {
                    id: book.id.clone(),
                    name: book.name.clone(),
                })
                .collect(),
        };
        zip.start_file("bible.json", options)?;
        zip.write_all(&to_json(&manifest)?)?;
        for book in &self.books {
            let file = BookFile {
                chapters: book
                    .chapters
                    .iter()
                    .map(|chapter| ChapterFile {
                        number: chapter.number,
                        verses: chapter.verses.iter().map(VerseFile::from_verse).collect(),
                    })
                    .collect(),
            };
            zip.start_file(format!("books/{}.json", book.id), options)?;
            zip.write_all(&to_json(&file)?)?;
        }
        zip.finish()?;
        Ok(())
    }

    /// Reads only a file's details, without its books.
    ///
    /// # Errors
    ///
    /// As [`Bible::read`].
    pub fn read_info<R: Read + Seek>(input: R) -> Result<BibleInfo, BibleError> {
        Self::read_summary(input).map(|(info, _)| info)
    }

    /// Reads a file's details and how many books it has, without reading
    /// the books.
    ///
    /// # Errors
    ///
    /// As [`Bible::read`].
    pub fn read_summary<R: Read + Seek>(input: R) -> Result<(BibleInfo, usize), BibleError> {
        let mut zip = zip::ZipArchive::new(input)?;
        let manifest: Manifest = read_json(&mut zip, "bible.json")?;
        if manifest.format != FORMAT {
            return Err(BibleError::Invalid {
                path: "bible.json".into(),
                problem: format!("`format` is `{}`, not `{FORMAT}`", manifest.format),
            });
        }
        if manifest.version > VERSION {
            return Err(BibleError::TooNew(manifest.version));
        }
        Ok((manifest.info, manifest.books.len()))
    }

    /// Reads an `.opal-bible` file.
    ///
    /// # Errors
    ///
    /// When the file is damaged, is not an Opal Bible, or a newer version
    /// of Opal made it.
    pub fn read<R: Read + Seek>(input: R) -> Result<Self, BibleError> {
        let mut zip = zip::ZipArchive::new(input)?;
        let manifest: Manifest = read_json(&mut zip, "bible.json")?;
        if manifest.format != FORMAT {
            return Err(BibleError::Invalid {
                path: "bible.json".into(),
                problem: format!("`format` is `{}`, not `{FORMAT}`", manifest.format),
            });
        }
        if manifest.version > VERSION {
            return Err(BibleError::TooNew(manifest.version));
        }
        let mut books = Vec::with_capacity(manifest.books.len());
        for entry in manifest.books {
            if !entry.id.chars().all(|c| c.is_ascii_alphanumeric()) || entry.id.is_empty() {
                return Err(BibleError::Invalid {
                    path: "bible.json".into(),
                    problem: format!("`{}` is not a book id", entry.id),
                });
            }
            let file: BookFile = read_json(&mut zip, &format!("books/{}.json", entry.id))?;
            books.push(Book {
                id: entry.id,
                name: entry.name,
                chapters: file
                    .chapters
                    .into_iter()
                    .map(|chapter| Chapter {
                        number: chapter.number,
                        verses: chapter
                            .verses
                            .into_iter()
                            .map(VerseFile::into_verse)
                            .collect(),
                    })
                    .collect(),
            });
        }
        Ok(Self {
            info: manifest.info,
            books,
        })
    }
}

fn to_json<T: Serialize>(value: &T) -> Result<Vec<u8>, BibleError> {
    serde_json::to_vec(value).map_err(|error| BibleError::Invalid {
        path: String::new(),
        problem: error.to_string(),
    })
}

fn read_json<R: Read + Seek, T: for<'de> Deserialize<'de>>(
    zip: &mut zip::ZipArchive<R>,
    path: &str,
) -> Result<T, BibleError> {
    let file = zip.by_name(path)?;
    if file.size() > MAX_BOOK_BYTES {
        return Err(BibleError::Invalid {
            path: path.into(),
            problem: "too large".into(),
        });
    }
    let mut bytes = Vec::new();
    file.take(MAX_BOOK_BYTES).read_to_end(&mut bytes)?;
    serde_json::from_slice(&bytes).map_err(|error| BibleError::Invalid {
        path: path.into(),
        problem: error.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reference::parse;

    fn sample() -> Bible {
        let chapter = |number: u16, count: u16| Chapter {
            number,
            verses: (1..=count)
                .map(|v| Verse::new(v, format!("Verse {number}:{v}.")))
                .collect(),
        };
        Bible {
            info: BibleInfo {
                name: "Sample".into(),
                abbreviation: "SMP".into(),
                language: Some("en".into()),
                ..BibleInfo::default()
            },
            books: vec![Book {
                id: "John".into(),
                name: "John".into(),
                chapters: vec![chapter(1, 3), chapter(2, 4), chapter(3, 5)],
            }],
        }
    }

    #[test]
    fn finds_the_verses_of_a_passage() {
        let bible = sample();
        let numbers = |text: &str| -> Vec<(u16, u16)> {
            parse(text)
                .unwrap()
                .iter()
                .flat_map(|p| bible.verses(p))
                .map(|v| (v.chapter, v.verse))
                .collect()
        };
        assert_eq!(numbers("John 3:2-4"), [(3, 2), (3, 3), (3, 4)]);
        assert_eq!(numbers("John 1:3-2:1"), [(1, 3), (2, 1)]);
        assert_eq!(numbers("John 2").len(), 4);
        assert_eq!(numbers("John 1-2").len(), 7);
        assert_eq!(numbers("John 4:1"), []);
        assert_eq!(numbers("Rom 1:1"), []);
    }

    #[test]
    fn searches_the_words_of_verses() {
        let mut bible = sample();
        bible.books[0].chapters[2].verses[1].text =
            "For God so loved the world, that He gave His only Son.".into();
        bible.books[0].chapters[0].verses[0].text = "The Word was with God.".into();
        let (found, total) = bible.search("god loved", 10);
        assert_eq!(total, 1);
        assert_eq!((found[0].chapter, found[0].verse), (3, 2));
        // Words match at their start, ignoring case and punctuation.
        let (found, total) = bible.search("GOD.", 10);
        assert_eq!(total, 2);
        assert_eq!((found[0].chapter, found[0].verse), (1, 1));
        assert_eq!(bible.search("wor", 1).0.len(), 1);
        assert_eq!(bible.search("wor", 1).1, 2);
        assert_eq!(bible.search("  ", 10).1, 0);
    }

    #[test]
    fn paragraph_marks_are_written_and_read_back() {
        let mut bible = sample();
        let verse = &mut bible.books[0].chapters[0].verses[1];
        // “Où” has a two-byte letter, so characters and bytes differ.
        verse.text = "Où est-il? The Lord is my shepherd; I shall not want.".into();
        verse.breaks = vec![
            VerseBreak {
                at: 0,
                kind: BreakKind::Paragraph,
            },
            VerseBreak {
                at: verse.text.find("The").unwrap(),
                kind: BreakKind::Poetry(1),
            },
            VerseBreak {
                at: verse.text.find("I shall").unwrap(),
                kind: BreakKind::Poetry(2),
            },
        ];
        verse.extra.insert("red".into(), Value::Bool(true));
        assert!(bible.has_paragraphs());
        let mut bytes = std::io::Cursor::new(Vec::new());
        bible.write(&mut bytes).unwrap();
        bytes.set_position(0);
        assert!(Bible::read_info(&mut bytes).unwrap().paragraphs);
        bytes.set_position(0);
        let read = Bible::read(&mut bytes).unwrap();
        assert_eq!(read.books, bible.books);
        // On disk, offsets count characters; unknown fields are kept.
        bytes.set_position(0);
        let mut zip = zip::ZipArchive::new(bytes).unwrap();
        let mut json = String::new();
        zip.by_name("books/John.json")
            .unwrap()
            .read_to_string(&mut json)
            .unwrap();
        assert!(
            json.contains(
                r#"[2,"Où est-il? The Lord is my shepherd; I shall not want.",{"breaks":[[0,"p"],[11,"q1"],[36,"q2"]],"red":true}]"#
            ),
            "{json}"
        );
        assert!(json.contains(r#"[1,"Verse 1:1."]"#), "{json}");
        let pieces: Vec<_> = read.verses(&parse("John 1:2").unwrap()[0])[0]
            .pieces()
            .into_iter()
            .map(|(kind, text)| (kind.map(BreakKind::code), text))
            .collect();
        assert_eq!(
            pieces,
            [
                (Some("p".to_owned()), "Où est-il?"),
                (Some("q1".to_owned()), "The Lord is my shepherd;"),
                (Some("q2".to_owned()), "I shall not want."),
            ]
        );
        // A Bible without marks says so.
        let plain = sample();
        let mut bytes = std::io::Cursor::new(Vec::new());
        plain.write(&mut bytes).unwrap();
        bytes.set_position(0);
        assert!(!Bible::read_info(bytes).unwrap().paragraphs);
    }

    #[test]
    fn words_of_jesus_headings_and_notes_are_written_and_read_back() {
        let mut bible = sample();
        let verse = &mut bible.books[0].chapters[0].verses[0];
        verse.text = "Jesus said, “Où is the second? Love your neighbour.”".into();
        let start = verse.text.find('“').unwrap();
        verse.wj = vec![start..verse.text.len()];
        verse.headings = vec![Heading::new("s1", "The Greatest Commandment")];
        let at = verse.text.find(" Love").unwrap();
        verse.notes = vec![Note {
            at,
            text: "Leviticus 19:18".into(),
        }];
        let mut bytes = std::io::Cursor::new(Vec::new());
        bible.write(&mut bytes).unwrap();
        bytes.set_position(0);
        let info = Bible::read_info(&mut bytes).unwrap();
        assert!(info.words_of_jesus && info.headings && info.notes);
        assert!(!info.paragraphs);
        bytes.set_position(0);
        assert_eq!(Bible::read(&mut bytes).unwrap().books, bible.books);
        bytes.set_position(0);
        let mut zip = zip::ZipArchive::new(bytes).unwrap();
        let mut json = String::new();
        zip.by_name("books/John.json")
            .unwrap()
            .read_to_string(&mut json)
            .unwrap();
        assert!(
            json.contains(
                r#"{"wj":[[12,52]],"headings":[["s1","The Greatest Commandment"]],"notes":[[30,"Leviticus 19:18"]]}"#
            ),
            "{json}"
        );
        let mut zip_info = String::new();
        zip.by_name("bible.json")
            .unwrap()
            .read_to_string(&mut zip_info)
            .unwrap();
        assert!(zip_info.contains(r#""wordsOfJesus":true"#), "{zip_info}");
    }

    #[test]
    fn writes_and_reads_back() {
        let bible = sample();
        let mut bytes = std::io::Cursor::new(Vec::new());
        bible.write(&mut bytes).unwrap();
        bytes.set_position(0);
        assert_eq!(Bible::read_info(&mut bytes).unwrap(), bible.info);
        bytes.set_position(0);
        assert_eq!(Bible::read(bytes).unwrap(), bible);
    }
}
