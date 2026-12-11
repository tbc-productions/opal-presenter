//! Reading references people type: `John 3:16`, `Jn 3:16-18, 20`,
//! `1 Cor 13`, `Ps 23:1–3; Rom 8:28`, `Gen 1:1-2:3`.
//!
//! A reference is one or more passages. Parts separated by `;` may name
//! their own book; without one they continue the book before. Within a
//! part, `,` separates more verses of the same chapter (after a verse) or
//! more chapters (after a whole chapter). `.` may stand for `:` and `–` or
//! `—` for `-`. A book alone means its first chapter.
//!
//! The marks between the numbers can be changed ([`Separators`]): each of
//! the verse, range and list separators and the end mark (`John 3:16-end`)
//! is a list of alternatives, the first of which is written in references
//! Opal shows. The defaults also read `v`, `verse`, `to` and `and`.

use std::fmt::{self, Write as _};

use crate::books::{self, BookInfo};

/// A chapter, and a verse in it (`None` for the whole chapter).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Point {
    /// The chapter, from 1.
    pub chapter: u16,
    /// The verse, from 1, or `None` for the chapter's start (or, at the end
    /// of a passage, its end).
    pub verse: Option<u16>,
}

/// A run of verses in one book, from `start` to `end` inclusive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Passage {
    /// The book.
    pub book: &'static BookInfo,
    /// The first verse (or the start of a chapter).
    pub start: Point,
    /// The last verse (or the end of a chapter).
    pub end: Point,
}

/// Why a reference could not be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ReferenceError {
    /// Nothing was typed.
    #[error("no reference was given")]
    Empty,
    /// The book is not one Opal knows, or could be several.
    #[error("`{0}` is not a book of the Bible Opal can tell")]
    UnknownBook(String),
    /// The chapters and verses don't read.
    #[error("`{0}` is not a chapter and verse")]
    BadNumbers(String),
}

/// The dashes read as a range when a range separator is a dash.
const DASHES: [char; 8] = ['-', '–', '—', '‑', '‐', '‒', '−', '\u{fe63}'];

/// The marks between a reference's numbers. Each is a list of
/// alternatives; the first is the one written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Separators {
    /// Between a chapter and a verse: `:` in `3:16`.
    pub verse: Vec<String>,
    /// Between the ends of a range: `–` in `16–18`.
    pub range: Vec<String>,
    /// Between the parts of a list: `,` in `16, 18`.
    pub list: Vec<String>,
    /// For a chapter's last verse: `end` in `16-end`.
    pub end: Vec<String>,
}

/// The verse separators read when none are chosen, as they would be typed.
pub const DEFAULT_VERSE: &str = ":|.|v|verse|verses";
/// The range separators read when none are chosen.
pub const DEFAULT_RANGE: &str = "–|-|to";
/// The list separators read when none are chosen.
pub const DEFAULT_LIST: &str = ",|and";
/// The end marks read when none are chosen.
pub const DEFAULT_END: &str = "end";

impl Default for Separators {
    fn default() -> Self {
        Self::from_text("", "", "", "")
    }
}

/// `text`'s alternatives, split at `|` and trimmed, leaving out empty ones
/// and any with digits; or `default`'s when none are left.
fn alternatives(text: &str, default: &str) -> Vec<String> {
    let split = |text: &str| -> Vec<String> {
        text.split('|')
            .map(str::trim)
            .filter(|alt| !alt.is_empty() && !alt.chars().any(|c| c.is_ascii_digit()))
            .map(str::to_owned)
            .collect()
    };
    let given = split(text);
    if given.is_empty() {
        split(default)
    } else {
        given
    }
}

/// `mark` as written between numbers: a word gets a space each side.
fn spaced(mark: &str) -> String {
    if mark.chars().any(char::is_alphabetic) {
        format!(" {mark} ")
    } else {
        mark.to_owned()
    }
}

impl Separators {
    /// Separators from text such as `:|v|verse`, each empty one taking its
    /// default.
    #[must_use]
    pub fn from_text(verse: &str, range: &str, list: &str, end: &str) -> Self {
        Self {
            verse: alternatives(verse, DEFAULT_VERSE),
            range: alternatives(range, DEFAULT_RANGE),
            list: alternatives(list, DEFAULT_LIST),
            end: alternatives(end, DEFAULT_END),
        }
    }

    /// The verse separator as written: `:` in `3:16`.
    #[must_use]
    pub fn verse_mark(&self) -> String {
        spaced(self.verse.first().map_or(":", String::as_str))
    }

    /// The range separator as written: `–` in `16–18`.
    #[must_use]
    pub fn range_mark(&self) -> String {
        spaced(self.range.first().map_or("–", String::as_str))
    }

    /// The list separator as written: `, ` in `16, 18` (a comma or
    /// semicolon is followed by a space).
    #[must_use]
    pub fn list_mark(&self) -> String {
        let mark = self.list.first().map_or(",", String::as_str);
        if mark == "," || mark == ";" {
            format!("{mark} ")
        } else {
            spaced(mark)
        }
    }

    /// The end mark as written: `end`.
    #[must_use]
    pub fn end_mark(&self) -> String {
        self.end
            .first()
            .cloned()
            .unwrap_or_else(|| "end".to_owned())
    }

    /// `numbers` with each separator found turned into Opal's own mark
    /// (`:`, `-`, `,`, and `$` for the end), and spaces dropped. Longer
    /// alternatives are tried first, and letters match in any case.
    fn normalise(&self, numbers: &str) -> String {
        let mut table: Vec<(Vec<char>, char)> = Vec::new();
        for (alts, mark) in [
            (&self.verse, ':'),
            (&self.range, '-'),
            (&self.list, ','),
            (&self.end, '$'),
        ] {
            for alt in alts {
                table.push((alt.chars().flat_map(char::to_lowercase).collect(), mark));
            }
        }
        table.sort_by_key(|(alt, _)| std::cmp::Reverse(alt.len()));
        let dashes = self
            .range
            .iter()
            .any(|alt| alt.chars().count() == 1 && alt.chars().all(|c| DASHES.contains(&c)));
        let chars: Vec<char> = numbers.chars().flat_map(char::to_lowercase).collect();
        let mut out = String::new();
        let mut at = 0;
        while at < chars.len() {
            let c = chars[at];
            if c.is_ascii_digit() {
                out.push(c);
                at += 1;
            } else if c.is_whitespace() {
                at += 1;
            } else if let Some((alt, mark)) =
                table.iter().find(|(alt, _)| chars[at..].starts_with(alt))
            {
                out.push(*mark);
                at += alt.len();
            } else if dashes && DASHES.contains(&c) {
                out.push('-');
                at += 1;
            } else {
                // Not a separator: left for the numbers to refuse.
                out.push(c);
                at += 1;
            }
        }
        out
    }
}

/// Reads `text` as one or more passages, with the usual separators.
///
/// # Errors
///
/// When there is no reference, the book is unknown or ambiguous, or the
/// numbers don't read.
pub fn parse(text: &str) -> Result<Vec<Passage>, ReferenceError> {
    parse_with(text, &Separators::default(), |_| None)
}

/// Reads `text` as one or more passages, with `separators` between the
/// numbers. A book name Opal doesn't know is looked up with `book` (a
/// Bible's own names, say).
///
/// # Errors
///
/// When there is no reference, the book is unknown or ambiguous, or the
/// numbers don't read.
pub fn parse_with(
    text: &str,
    separators: &Separators,
    book: impl Fn(&str) -> Option<&'static BookInfo>,
) -> Result<Vec<Passage>, ReferenceError> {
    let mut passages = Vec::new();
    let mut current: Option<&'static BookInfo> = None;
    for part in text.split(';').map(str::trim).filter(|p| !p.is_empty()) {
        let (name, mut numbers) = split_book(part);
        if !name.is_empty() {
            match books::find(name).or_else(|| book(name)) {
                Some(found) => current = Some(found),
                // Numbers with words between them (`4 v 2`), going on in
                // the book before.
                None if current.is_some()
                    && separators
                        .normalise(part)
                        .chars()
                        .all(|c| c.is_ascii_digit() || ":-,$".contains(c)) =>
                {
                    numbers = part;
                }
                None => return Err(ReferenceError::UnknownBook(name.to_owned())),
            }
        }
        let Some(found) = current else {
            return Err(ReferenceError::UnknownBook(part.to_owned()));
        };
        passages.extend(numbers_to_passages(
            found,
            numbers,
            &separators.normalise(numbers),
        )?);
    }
    if passages.is_empty() {
        return Err(ReferenceError::Empty);
    }
    Ok(passages)
}

/// Splits `1 John 3:16` into the book (`1 John`) and the numbers (`3:16`).
/// A part with no letters is all numbers.
fn split_book(part: &str) -> (&str, &str) {
    if !part.chars().any(char::is_alphabetic) {
        return ("", part);
    }
    // A leading number belongs to the book (1 John), then everything up to
    // the next digit is its name.
    let after_number = part
        .char_indices()
        .find(|(_, c)| !c.is_ascii_digit() && !c.is_whitespace())
        .map_or(part.len(), |(i, _)| i);
    let numbers_at = part[after_number..]
        .char_indices()
        .find(|(_, c)| c.is_ascii_digit())
        .map_or(part.len(), |(i, _)| after_number + i);
    (part[..numbers_at].trim(), part[numbers_at..].trim())
}

/// The passages `numbers` (as typed) names in `book`, read from
/// `normalised`: the numbers with Opal's own separators.
fn numbers_to_passages(
    book: &'static BookInfo,
    numbers: &str,
    normalised: &str,
) -> Result<Vec<Passage>, ReferenceError> {
    let bad = || ReferenceError::BadNumbers(numbers.trim().to_owned());
    if normalised.is_empty() {
        let first = Point {
            chapter: 1,
            verse: None,
        };
        return Ok(vec![Passage {
            book,
            start: first,
            end: first,
        }]);
    }
    let number = |text: &str| text.parse::<u16>().ok().filter(|n| *n > 0);
    // What a bare number after a comma means: a verse of this chapter, or
    // a chapter.
    let mut chapter: Option<u16> = None;
    let mut passages = Vec::new();
    for piece in normalised.split(',') {
        if piece.is_empty() {
            return Err(bad());
        }
        let (from, to) = match piece.split_once('-') {
            Some((from, to)) => (from, Some(to)),
            None => (piece, None),
        };
        let start = match from.split_once(':') {
            Some((c, v)) => {
                let c = number(c).ok_or_else(bad)?;
                chapter = Some(c);
                Point {
                    chapter: c,
                    verse: Some(number(v).ok_or_else(bad)?),
                }
            }
            None => match chapter {
                // A verse in the chapter named before.
                Some(c) => Point {
                    chapter: c,
                    verse: Some(number(from).ok_or_else(bad)?),
                },
                None => Point {
                    chapter: number(from).ok_or_else(bad)?,
                    verse: None,
                },
            },
        };
        let end = match to {
            None => start,
            // To the end of the chapter.
            Some("$") if start.verse.is_some() => Point {
                chapter: start.chapter,
                verse: None,
            },
            Some(to) => match to.split_once(':') {
                Some((c, v)) => {
                    let c = number(c).ok_or_else(bad)?;
                    chapter = Some(c);
                    Point {
                        chapter: c,
                        verse: Some(number(v).ok_or_else(bad)?),
                    }
                }
                None if start.verse.is_some() => Point {
                    chapter: start.chapter,
                    verse: Some(number(to).ok_or_else(bad)?),
                },
                None => Point {
                    chapter: number(to).ok_or_else(bad)?,
                    verse: None,
                },
            },
        };
        if end.chapter < start.chapter
            || (end.chapter == start.chapter
                && matches!((start.verse, end.verse), (Some(a), Some(b)) if b < a))
        {
            return Err(bad());
        }
        passages.push(Passage { book, start, end });
    }
    Ok(passages)
}

impl fmt::Display for Point {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.verse {
            Some(verse) => write!(f, "{}:{verse}", self.chapter),
            None => write!(f, "{}", self.chapter),
        }
    }
}

impl Point {
    /// The point as written with `separators`: `3:16`, or `3` for a whole
    /// chapter.
    #[must_use]
    pub fn written(&self, separators: &Separators) -> String {
        match self.verse {
            Some(verse) => format!("{}{}{verse}", self.chapter, separators.verse_mark()),
            None => self.chapter.to_string(),
        }
    }
}

impl Passage {
    /// The passage as people write it, with `name` for the book: `John
    /// 3:16–18`, `Psalms 23`, `Genesis 1:1–2:3`.
    #[must_use]
    pub fn with_name(&self, name: &str) -> String {
        self.written(name, &Separators::default())
    }

    /// The passage as written with `separators`, `name` for the book.
    #[must_use]
    pub fn written(&self, name: &str, separators: &Separators) -> String {
        format!("{name} {}", self.numbers_with(separators))
    }

    /// The chapters and verses alone: `3:16–18`.
    #[must_use]
    pub fn numbers(&self) -> String {
        self.numbers_with(&Separators::default())
    }

    /// The chapters and verses alone, written with `separators`.
    #[must_use]
    pub fn numbers_with(&self, separators: &Separators) -> String {
        let range = separators.range_mark();
        let start = self.start.written(separators);
        if self.start == self.end {
            return start;
        }
        match (self.start.verse, self.end.verse) {
            (Some(_), Some(end)) if self.start.chapter == self.end.chapter => {
                format!("{start}{range}{end}")
            }
            // To the end of its chapter.
            (Some(_), None) if self.start.chapter == self.end.chapter => {
                format!("{start}{range}{}", separators.end_mark())
            }
            _ => format!("{start}{range}{}", self.end.written(separators)),
        }
    }
}

impl fmt::Display for Passage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.with_name(self.book.name))
    }
}

/// Writes several passages as one reference, naming each book once:
/// `John 3:16–18, 20; Romans 8:28`. `name` gives each book's name.
#[must_use]
pub fn display(passages: &[Passage], name: impl Fn(&BookInfo) -> String) -> String {
    display_with(passages, &Separators::default(), name)
}

/// Writes several passages as one reference with `separators`, naming
/// each book once. `name` gives each book's name.
#[must_use]
pub fn display_with(
    passages: &[Passage],
    separators: &Separators,
    name: impl Fn(&BookInfo) -> String,
) -> String {
    let between = separators.list_mark();
    let range = separators.range_mark();
    let mut out = String::new();
    let mut last: Option<(&str, u16, bool)> = None;
    for passage in passages {
        let same_book = last.is_some_and(|(book, ..)| book == passage.book.osis);
        if same_book {
            // Another verse of the same chapter needs only its number.
            let same_chapter = last.is_some_and(|(_, chapter, verses)| {
                verses && chapter == passage.start.chapter && passage.start.verse.is_some()
            });
            out.push_str(&between);
            if same_chapter
                && passage.start.chapter == passage.end.chapter
                && passage.end.verse.is_some()
            {
                let verse = |p: Point| p.verse.map_or_else(String::new, |v| v.to_string());
                if passage.start == passage.end {
                    out.push_str(&verse(passage.start));
                } else {
                    let _ = write!(out, "{}{range}{}", verse(passage.start), verse(passage.end));
                }
            } else {
                out.push_str(&passage.numbers_with(separators));
            }
        } else {
            if !out.is_empty() {
                out.push_str("; ");
            }
            out.push_str(&passage.written(&name(passage.book), separators));
        }
        last = Some((
            passage.book.osis,
            passage.end.chapter,
            passage.end.verse.is_some(),
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Vec<String> {
        parse(text)
            .unwrap()
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    #[test]
    fn reads_verses_ranges_and_chapters() {
        assert_eq!(read("John 3:16"), ["John 3:16"]);
        assert_eq!(read("jn 3.16-18"), ["John 3:16–18"]);
        assert_eq!(read("1 Cor 13"), ["1 Corinthians 13"]);
        assert_eq!(read("1Cor13:4–7"), ["1 Corinthians 13:4–7"]);
        assert_eq!(read("Gen 1:1-2:3"), ["Genesis 1:1–2:3"]);
        assert_eq!(read("Ps 23-24"), ["Psalms 23–24"]);
        assert_eq!(read("Romans"), ["Romans 1"]);
    }

    #[test]
    fn reads_lists_and_several_books() {
        assert_eq!(read("Ps 23:1-3, 5"), ["Psalms 23:1–3", "Psalms 23:5"]);
        assert_eq!(read("Ps 23, 24"), ["Psalms 23", "Psalms 24"]);
        assert_eq!(
            read("John 3:16; Rom 8:28; 5:8"),
            ["John 3:16", "Romans 8:28", "Romans 5:8"]
        );
    }

    #[test]
    fn refuses_what_does_not_read() {
        assert_eq!(parse(""), Err(ReferenceError::Empty));
        assert!(matches!(
            parse("Hezekiah 3:1"),
            Err(ReferenceError::UnknownBook(_))
        ));
        assert!(matches!(
            parse("John 3:x"),
            Err(ReferenceError::BadNumbers(_))
        ));
        assert!(matches!(
            parse("John 3:18-16"),
            Err(ReferenceError::BadNumbers(_))
        ));
        assert!(matches!(
            parse("John 0:1"),
            Err(ReferenceError::BadNumbers(_))
        ));
        assert!(matches!(parse("3:16"), Err(ReferenceError::UnknownBook(_))));
    }

    #[test]
    fn reads_words_and_the_end_of_a_chapter() {
        assert_eq!(read("John 3 v 16 to 18"), ["John 3:16–18"]);
        assert_eq!(read("Ps 23 verses 1 and 3"), ["Psalms 23:1", "Psalms 23:3"]);
        let open = parse("John 3:16-end").unwrap();
        assert_eq!(
            open[0].end,
            Point {
                chapter: 3,
                verse: None
            }
        );
        assert_eq!(open[0].to_string(), "John 3:16–end");
        // A part after `;` may use words without naming a book.
        assert_eq!(read("John 3:16; 4 v 2"), ["John 3:16", "John 4:2"]);
    }

    #[test]
    fn reads_and_writes_with_other_separators() {
        // As written in much of Europe: a comma between chapter and verse,
        // a full stop between verses.
        let european = Separators::from_text(",", "-", ".", "");
        let passages = parse_with("Joh 3,16-18.20", &european, |_| None).unwrap();
        assert_eq!(passages.len(), 2);
        assert_eq!(
            display_with(&passages, &european, |book| book.name.to_owned()),
            "John 3,16-18.20"
        );
        // Each empty separator takes its default.
        assert_eq!(
            Separators::from_text(" ", "|", "", ""),
            Separators::default()
        );
        // A word is written with a space each side.
        let words = Separators::from_text("v", "to", "and", "");
        assert_eq!(
            display_with(&parse("Ps 23:1-3, 5").unwrap(), &words, |book| book
                .name
                .to_owned()),
            "Psalms 23 v 1 to 3 and 5"
        );
    }

    #[test]
    fn looks_up_other_book_names() {
        let jean = |name: &str| {
            if name == "Jean" {
                books::by_osis("John")
            } else {
                None
            }
        };
        let passages = parse_with("Jean 3:16", &Separators::default(), jean).unwrap();
        assert_eq!(passages[0].book.osis, "John");
    }

    #[test]
    fn writes_a_reference_naming_each_book_once() {
        let passages = parse("John 3:16-18, 20; Rom 8:28").unwrap();
        assert_eq!(
            display(&passages, |book| book.name.to_owned()),
            "John 3:16–18, 20; Romans 8:28"
        );
        let chapters = parse("Ps 23, 24").unwrap();
        assert_eq!(
            display(&chapters, |book| book.name.to_owned()),
            "Psalms 23, 24"
        );
    }
}
