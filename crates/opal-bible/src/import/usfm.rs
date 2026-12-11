//! USFM (Unified Standard Format Markers), one book per file, from the
//! USFM 3 specification (<https://ubsicap.github.io/usfm/>).
//!
//! A file is text with backslash markers. Read here:
//!
//! - `\id CODE` names the book (its USFM code, such as `JHN`); `\h` gives
//!   its name in this translation.
//! - `\c N` starts a chapter and `\v N` a verse (`\v 3-4` and `\v 3a` start
//!   verse 3). The verse's words run to the next verse or chapter.
//! - Paragraph and poetry markers (`\p`, `\q1`, `\m`, `\b` …) mark where
//!   paragraphs and lines of poetry start (see [`paragraph_style`]), as do
//!   printed paragraph signs (the KJV's ¶), which are not kept as words.
//!   Character markers (`\add`, `\nd`, `\wj`, `\w` …) keep
//!   their words; anything after `|` inside them (word attributes such as
//!   Strong's numbers) is left out. `\wj … \wj*` (and `\+wj` inside
//!   another marker) marks the words of Jesus.
//! - `\s`, `\s1` to `\s3` (to the end of their line) are section headings,
//!   kept for the verse after them.
//! - `\f … \f*` is a footnote: the words of its `\ft`, `\fq`, `\fqa`,
//!   `\xt` (and the like) are kept, its caller and `\fr` (the verse it is
//!   on) are not.
//! - Endnotes and cross references (`\fe … \fe*`, `\x … \x*`), alternate
//!   and published numbers (`\va`, `\vp`, `\ca`, `\cp`), and other
//!   headings, titles and introductions (`\ms`, `\mt`, `\r`, `\d`, `\sp`,
//!   `\ip` …, which run to the end of their line) are left out.

use super::{Builder, ParagraphStyle, number, paragraph_style};
use crate::bible::BreakKind;
use crate::books;

/// The section heading marker `name` (`s`, `s1` to `s4`), as the kind
/// files write: `s1` to `s3`.
fn heading_kind(name: &str) -> Option<&'static str> {
    match name {
        "s" | "s1" => Some("s1"),
        "s2" => Some("s2"),
        "s3" | "s4" => Some("s3"),
        _ => None,
    }
}

/// Markers whose whole line is not verse text: identification, titles,
/// headings and introductions.
fn line_skipped(name: &str) -> bool {
    let base = name.trim_end_matches(|c: char| c.is_ascii_digit());
    matches!(
        base,
        "id" | "ide"
            | "h"
            | "toc"
            | "toca"
            | "rem"
            | "usfm"
            | "sts"
            | "mt"
            | "mte"
            | "ms"
            | "mr"
            | "sr"
            | "r"
            | "d"
            | "sp"
            | "sd"
            | "cl"
            | "cd"
            | "qa"
            | "imt"
            | "imte"
            | "is"
            | "ip"
            | "ipi"
            | "im"
            | "imi"
            | "ipq"
            | "imq"
            | "ipr"
            | "iq"
            | "ib"
            | "ili"
            | "iot"
            | "io"
            | "iex"
            | "ie"
            | "lit"
    )
}

/// Character markers: they wrap words without separating them, so an opening
/// quote or bracket stays attached to the word it precedes.
fn character_marker(name: &str) -> bool {
    matches!(
        name,
        "w" | "wj"
            | "wg"
            | "wh"
            | "wa"
            | "nd"
            | "qt"
            | "add"
            | "bd"
            | "it"
            | "bdit"
            | "em"
            | "no"
            | "sc"
            | "sup"
            | "tl"
            | "k"
            | "pn"
            | "png"
            | "addpn"
            | "ord"
            | "sig"
            | "bk"
            | "dc"
            | "ndx"
            | "rb"
            | "qs"
            | "qac"
            | "ior"
            | "ref"
            | "fig"
    )
}

/// Markers that open a span whose contents are not verse text, closed by
/// the same marker with `*`.
fn span_skipped(name: &str) -> bool {
    matches!(
        name,
        "fe" | "ef" | "x" | "ex" | "va" | "vp" | "ca" | "cp" | "fig" | "rq"
    )
}

/// A footnote's words, from what is between `\f` and `\f*`: its caller
/// and `\fr` (the verse it is on) go, as do word attributes.
fn note_text(raw: &str) -> String {
    let mut reader = Reader {
        chars: raw.chars().collect(),
        at: 0,
    };
    let mut out = String::new();
    // The caller (`+`, `-` or a letter) comes first, before any marker.
    let mut keep = false;
    let mut attributes = false;
    while let Some(token) = reader.next() {
        match token {
            Token::Text(text) => {
                if keep && !attributes {
                    out.push_str(&text);
                }
            }
            Token::Bar => attributes = true,
            Token::Marker { name, closing } => {
                attributes = false;
                if closing {
                    continue;
                }
                keep = name.trim_start_matches('+') != "fr";
                if keep && !out.ends_with(' ') && is_paragraph_like(&name) {
                    out.push(' ');
                }
            }
        }
    }
    super::squeeze(&out)
}

/// Note markers that start a new stretch of words rather than wrapping a
/// word: `\ft`, `\fp`.
fn is_paragraph_like(name: &str) -> bool {
    matches!(name, "fp")
}

/// A heading line's words, without markers or word attributes.
fn line_text(raw: &str) -> String {
    let mut reader = Reader {
        chars: raw.chars().collect(),
        at: 0,
    };
    let mut out = String::new();
    let mut attributes = false;
    while let Some(token) = reader.next() {
        match token {
            Token::Text(text) if !attributes => out.push_str(&text),
            Token::Text(_) => {}
            Token::Bar => attributes = true,
            Token::Marker { .. } => attributes = false,
        }
    }
    super::squeeze(&out)
}

/// Whether `text` looks like a USFM book: an `\id` marker first.
pub(crate) fn detect(text: &str) -> bool {
    text.trim_start_matches('\u{feff}')
        .trim_start()
        .starts_with("\\id ")
}

#[allow(clippy::too_many_lines, reason = "one arm for each kind of marker")]
pub(super) fn read(text: &str, builder: &mut Builder) {
    let mut reader = Reader {
        chars: text.trim_start_matches('\u{feff}').chars().collect(),
        at: 0,
    };
    let mut book = None;
    let mut chapter: u16 = 0;
    // Inside a character marker's attributes (after `|`): not verse text.
    let mut attributes = false;
    while let Some(token) = reader.next() {
        match token {
            Token::Text(text) => {
                if !attributes && book.is_some() {
                    // A printed paragraph sign (the KJV's ¶) starts a
                    // paragraph; it is not a word.
                    for (n, part) in text.split('¶').enumerate() {
                        if n > 0 {
                            builder.mark(BreakKind::Paragraph);
                        }
                        builder.text(part);
                    }
                }
            }
            Token::Marker { name, closing } => {
                let plain = name.trim_start_matches('+');
                if closing {
                    attributes = false;
                    if plain == "wj" {
                        builder.end_wj();
                    }
                    continue;
                }
                match plain {
                    "id" => {
                        let line = reader.rest_of_line();
                        let code = line.split_whitespace().next().unwrap_or_default();
                        name_translation(&line, builder);
                        let id = books::by_usfm(code)
                            .map_or_else(|| code.to_owned(), |b| b.osis.to_owned());
                        builder.end_verse();
                        book = Some(builder.book(&id, None));
                        chapter = 0;
                    }
                    "h" => {
                        let name = reader.rest_of_line();
                        if let Some(at) = book {
                            builder.name_book(at, name.trim());
                        }
                    }
                    "c" => {
                        builder.end_verse();
                        builder.end_wj();
                        let n = reader.word();
                        if let Some(n) = number(&n) {
                            chapter = n;
                        }
                    }
                    "v" => {
                        builder.end_verse();
                        let n = reader.word();
                        let first: String = n.chars().take_while(char::is_ascii_digit).collect();
                        if let (Some(book), Some(verse)) = (book, number(&first))
                            && chapter > 0
                        {
                            builder.start_verse(book, chapter, verse);
                        }
                    }
                    "f" => {
                        let raw = reader.take_to_close("f");
                        builder.note(&note_text(&raw));
                    }
                    name if span_skipped(name) => {
                        reader.take_to_close(name);
                    }
                    name if heading_kind(name).is_some() => {
                        let line = reader.rest_of_line();
                        if book.is_some() {
                            builder.heading(heading_kind(name).unwrap_or("s1"), &line_text(&line));
                        }
                    }
                    // A heading inside a verse is left out; the verse
                    // carries on after it.
                    name if line_skipped(name) => {
                        reader.rest_of_line();
                    }
                    name if character_marker(name) => {
                        // A character marker sits inside a word or against
                        // punctuation (`“\w Let|…\w*`): no space of its own.
                        attributes = false;
                        if name == "wj" {
                            builder.start_wj();
                        }
                    }
                    name => {
                        // A paragraph or poetry marker: a break between words.
                        attributes = false;
                        match paragraph_style(name) {
                            Some(ParagraphStyle::Starts(kind)) => builder.mark(kind),
                            Some(ParagraphStyle::Continues) => {
                                builder.unmark();
                                builder.text(" ");
                            }
                            None => builder.text(" "),
                        }
                    }
                }
            }
            Token::Bar => attributes = true,
        }
    }
    builder.end_verse();
}

/// The translation's name from an `\id` line's description, when nothing
/// has named it yet: `JHN 43-JHN-web.sfm World English Bible (WEB)` names
/// it "World English Bible", abbreviated "WEB".
fn name_translation(line: &str, builder: &mut Builder) {
    if !builder.info.name.is_empty() {
        return;
    }
    let mut words = line.split_whitespace().skip(1).peekable();
    // A file name first, as eBible.org writes them.
    if words.peek().is_some_and(|w| {
        std::path::Path::new(w)
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("sfm") || e.eq_ignore_ascii_case("usfm"))
    }) {
        words.next();
    }
    let description = words.collect::<Vec<_>>().join(" ");
    let description = description.trim();
    if description.is_empty() {
        return;
    }
    match description.rsplit_once('(') {
        Some((name, abbreviation)) if abbreviation.ends_with(')') && !name.trim().is_empty() => {
            name.trim().clone_into(&mut builder.info.name);
            abbreviation
                .trim_end_matches(')')
                .trim()
                .clone_into(&mut builder.info.abbreviation);
        }
        _ => description.clone_into(&mut builder.info.name),
    }
}

enum Token {
    Text(String),
    Marker {
        name: String,
        closing: bool,
    },
    /// `|` inside a character marker: attributes follow.
    Bar,
}

struct Reader {
    chars: Vec<char>,
    at: usize,
}

impl Reader {
    fn next(&mut self) -> Option<Token> {
        let c = *self.chars.get(self.at)?;
        if c == '\\' {
            self.at += 1;
            let mut name = String::new();
            while let Some(&c) = self.chars.get(self.at)
                && (c.is_alphanumeric() || c == '+' || c == '-')
            {
                name.push(c);
                self.at += 1;
            }
            let closing = self.chars.get(self.at) == Some(&'*');
            if closing {
                self.at += 1;
            } else if self.chars.get(self.at).is_some_and(|c| *c == ' ') {
                // One space ends a marker.
                self.at += 1;
            }
            if name.is_empty() {
                // A lone backslash: keep it as text.
                return Some(Token::Text("\\".to_owned()));
            }
            return Some(Token::Marker { name, closing });
        }
        if c == '|' {
            self.at += 1;
            return Some(Token::Bar);
        }
        let mut text = String::new();
        while let Some(&c) = self.chars.get(self.at) {
            if c == '\\' || c == '|' {
                break;
            }
            text.push(if c == '\n' || c == '\r' { ' ' } else { c });
            self.at += 1;
        }
        Some(Token::Text(text))
    }

    /// The text up to the end of the line (or the next marker that starts
    /// a line's worth of text).
    fn rest_of_line(&mut self) -> String {
        let mut line = String::new();
        while let Some(&c) = self.chars.get(self.at) {
            if c == '\n' {
                break;
            }
            // A new paragraph or verse marker on the same line ends it.
            if c == '\\' && self.starts_line_marker() {
                break;
            }
            line.push(c);
            self.at += 1;
        }
        line
    }

    /// Whether the marker at the cursor is one that starts new content
    /// (a verse, chapter or paragraph), so a heading line stops before it.
    fn starts_line_marker(&self) -> bool {
        let name: String = self
            .chars
            .iter()
            .skip(self.at + 1)
            .take_while(|c| c.is_alphanumeric())
            .collect();
        matches!(
            name.as_str(),
            "v" | "c" | "p" | "m" | "q" | "q1" | "q2" | "b"
        )
    }

    /// The next word (a chapter or verse number).
    fn word(&mut self) -> String {
        while self.chars.get(self.at).is_some_and(|c| c.is_whitespace()) {
            self.at += 1;
        }
        let mut word = String::new();
        while let Some(&c) = self.chars.get(self.at)
            && !c.is_whitespace()
            && c != '\\'
        {
            word.push(c);
            self.at += 1;
        }
        word
    }

    /// Moves past the end of span `name` (`\name*`), or the end of the
    /// text, giving what was inside it.
    fn take_to_close(&mut self, name: &str) -> String {
        let close: Vec<char> = format!("\\{name}*").chars().collect();
        let start = self.at;
        while self.at < self.chars.len() {
            if self.chars[self.at..].starts_with(&close) {
                let inside: String = self.chars[start..self.at].iter().collect();
                self.at += close.len();
                return inside;
            }
            self.at += 1;
        }
        self.chars[start..].iter().collect()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use crate::bible::{Heading, Note};
    use crate::import::import;

    const JOHN: &str = "\\id JHN 43-JHN-web.sfm World English Bible (WEB)\n\\ide UTF-8\n\\h John\n\\toc1 The Good News According to John\n\\mt1 John\n\\c 1\n\\s1 The Word\n\\p\n\\v 1 \\w In|strong=\"G1722\"\\w* the beginning was the \\w Word|strong=\"G3056\"\\w*,\\f + \\fr 1:1 \\ft A note.\\f* and the Word was with God.\n\\v 2 The same was in the beginning\n\\q1 with \\nd God\\nd*.\n\\v 3-4 All things\\x - \\xo 1:3 \\xt Col 1:16\\x* were made.\n\\c 2\n\\v 1 On the third day\n";

    #[test]
    fn character_markers_keep_quotes_attached_to_their_words() {
        let text = "\\id GEN\n\\c 1\n\\p\n\\v 3 God said, “\\w Let|strong=\"H1\"\\w* \\w there|strong=\"H2\"\\w* be light,” and it was.\n\\v 4 He called “\\+w day|strong=\"H3\"\\+w*,” and (\\wj Come\\wj*) \\qt “\\nd Lord\\nd*”\\qt*\\f + \\fr 1:4 \\ft Note.\\f* ok.\n\\v 5 One\n\\q1 two\n";
        let bible = import(&[text]).unwrap();
        let verses = &bible.books[0].chapters[0].verses;
        assert_eq!(
            verses[0].text,
            "God said, “Let there be light,” and it was."
        );
        assert_eq!(verses[1].text, "He called “day,” and (Come) “Lord” ok.");
        assert_eq!(verses[2].text, "One two");
    }

    /// Mark 12:28–31 as fetch.bible's BSB writes it (Strong's numbers cut
    /// down to a few words).
    pub(crate) const MARK_12: &str = "\\id MRK Berean Standard Bible (BSB)\n\\c 12\n\\s1 The Greatest Commandment\n\\r (Deuteronomy 6:1–19)\n\\p \\v 28 \\w Now|strong=\"G02532\"\\w* one of the scribes asked Him, “Which commandment is the most important of all?”\n\\p \\v 29 Jesus replied, \\wj “\\w This is|strong=\"G01510\"\\w* the most important: ‘Hear, O Israel, the Lord our God, the Lord is One.\\wj* \\v 30 \\wj Love the Lord your God with all your heart and with all your soul and with all your mind and with all your strength.’\\wj*\\f + \\fr 12:30 \\xt \\ref Deuteronomy 6:4–5|DEU 6:4-5\\ref*\\xt*\\f* \\v 31 \\wj The second is this: ‘Love your neighbor as yourself.’\\wj*\\f + \\fr 12:31 \\xt \\ref Leviticus 19:18|LEV 19:18\\ref*\\xt*\\f* \\wj No other commandment is greater than these.”\\wj*\n";

    #[test]
    fn keeps_headings_words_of_jesus_and_footnotes() {
        let bible = import(&[MARK_12]).unwrap();
        assert!(bible.info.words_of_jesus && bible.info.headings && bible.info.notes);
        let verses = &bible.books[0].chapters[0].verses;
        let [v28, v29, v30, v31] = &verses[..] else {
            panic!("{verses:?}");
        };
        assert_eq!(
            v28.headings,
            [Heading::new("s1", "The Greatest Commandment")]
        );
        assert!(v28.wj.is_empty() && v28.notes.is_empty());
        let open = v29.text.find('“').unwrap();
        assert_eq!(v29.wj, [open..v29.text.len()]);
        assert_eq!(&v29.text[..open], "Jesus replied, ");
        assert_eq!(v30.wj, [0..v30.text.len()]);
        assert_eq!(
            v30.notes,
            [Note {
                at: v30.text.len(),
                text: "Deuteronomy 6:4–5".into()
            }]
        );
        assert_eq!(
            v31.text,
            "The second is this: ‘Love your neighbor as yourself.’ No other commandment is greater than these.”"
        );
        assert_eq!(v31.wj, [0..v31.text.len()]);
        let after = v31.text.find("’ No").unwrap() + '’'.len_utf8();
        assert_eq!(v31.notes[0].at, after);
        assert_eq!(v31.notes[0].text, "Leviticus 19:18");
    }

    #[test]
    fn a_note_keeps_its_words_and_drops_its_caller_and_verse() {
        assert_eq!(
            super::note_text(
                "+ \\fr 1:10 \\ft Or \\fqa he saw\\fqa*\\ft ; see \\xt \\ref John 1:32–33|JHN 1:32-33\\ref*\\xt*"
            ),
            "Or he saw; see John 1:32–33"
        );
    }

    #[test]
    fn a_heading_inside_a_verse_goes_to_the_next() {
        let text =
            "\\id GEN\n\\c 1\n\\p \\v 1 One.\n\\s1 A \\w heading|x\\w*\n\\p two.\n\\v 2 Three.\n";
        let bible = import(&[text]).unwrap();
        let verses = &bible.books[0].chapters[0].verses;
        assert_eq!(verses[0].text, "One. two.");
        assert_eq!(verses[0].headings, []);
        assert_eq!(verses[1].headings, [Heading::new("s1", "A heading")]);
    }

    #[test]
    fn reads_verses_without_notes_headings_or_attributes() {
        let bible = import(&[JOHN]).unwrap();
        assert_eq!(bible.info.name, "World English Bible");
        assert_eq!(bible.info.abbreviation, "WEB");
        let john = &bible.books[0];
        assert_eq!(john.id, "John");
        assert_eq!(john.name, "John");
        let one = &john.chapters[0];
        assert_eq!(
            one.verses[0].text,
            "In the beginning was the Word, and the Word was with God."
        );
        assert_eq!(
            one.verses[1].text,
            "The same was in the beginning with God."
        );
        assert_eq!(one.verses[2].number, 3);
        assert_eq!(one.verses[2].text, "All things were made.");
        assert_eq!(john.chapters[1].verses[0].text, "On the third day");
    }
}

#[cfg(test)]
mod zip_tests {
    use std::io::Write as _;

    use crate::import::{import, texts_in_file};

    #[test]
    fn a_zip_of_usfm_books_is_read_without_its_other_files() {
        let path = std::env::temp_dir().join(format!("opal-bible-usfm-{}.zip", std::process::id()));
        {
            let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
            let options = zip::write::SimpleFileOptions::default();
            for (name, text) in [
                ("copr.htm", "<html>Copyright page</html>"),
                (
                    "44-JHNsmp.usfm",
                    "\\id JHN Sample Bible (SMP)\n\\c 3\n\\v 16 For God so loved.\n",
                ),
                (
                    "02-GENsmp.usfm",
                    "\\id GEN\n\\c 1\n\\v 1 In the beginning.\n",
                ),
            ] {
                zip.start_file(name, options).unwrap();
                zip.write_all(text.as_bytes()).unwrap();
            }
            zip.finish().unwrap();
        }
        let texts = texts_in_file(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(texts.len(), 2, "the copyright page is left out");
        let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
        let bible = import(&refs).unwrap();
        assert_eq!(bible.info.abbreviation, "SMP");
        let ids: Vec<&str> = bible.books.iter().map(|b| b.id.as_str()).collect();
        assert_eq!(ids, ["Gen", "John"]);
    }
}
