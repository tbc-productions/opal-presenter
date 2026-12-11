//! SongShow Plus song files (`.sbsong`).
//!
//! SongShow Plus has no published format description; this is what its song
//! files hold, as seen in sample files (see `docs/format/importers.md`).
//!
//! A file is a run of blocks, ended by four zero bytes. Each block is a
//! little-endian `u32` saying what it holds, a `u32` length, then that many
//! bytes: a list of values, each starting with a marker byte.
//!
//! | Marker | Value |
//! | --- | --- |
//! | `0x02` to `0x05` | an integer of 1 to 4 bytes (the marker less one) |
//! | `0x06` | text, after a one-byte length |
//! | `0x0C`, `0x12`, `0x14` | text, after a four-byte length |
//! | `0x09` | nothing |
//!
//! Blocks read: 1 title, 2 authors (`Surname, Given / …`), 3 copyright,
//! 5 CCLI number, 12 verse, 20 chorus and 24 bridge (each a number and its
//! words), 29 a topic, 30 comments, 31 one entry of the verse order,
//! 35 songbook, 36 the number in it, and 37 a section with its own name
//! (a name and its words). Other blocks with a value are kept as
//! `opal.import` metadata named `block-<n>`.

use opal_model::{Line, SectionType, Slide};

use crate::decode::{decode, lines};
use crate::draft::{Draft, DraftKind, DraftSection, section_code, type_letter};
use crate::notice::{Notice, SkipReason, Skipped};
use crate::{Format, ImportOutput, Importer, TextFormat};

const FORMAT: Format = Format::File(TextFormat::SongShowPlus);

const TITLE: u32 = 1;
const AUTHORS: u32 = 2;
const COPYRIGHT: u32 = 3;
const CCLI: u32 = 5;
const VERSE: u32 = 12;
const CHORUS: u32 = 20;
const BRIDGE: u32 = 24;
const TOPIC: u32 = 29;
const COMMENTS: u32 = 30;
const ORDER: u32 = 31;
const SONGBOOK: u32 = 35;
const SONG_NUMBER: u32 = 36;
const NAMED_SECTION: u32 = 37;

/// The highest block number seen in sample files is 40; a little room is
/// left for blocks newer versions may add.
const HIGHEST_BLOCK: u32 = 255;

/// One value in a block.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Value {
    Number(u32),
    Text(Vec<u8>),
    Nothing,
}

/// A block: what it holds and its values. `complete` is false when a
/// marker was not one Opal knows, so values after it are missing.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Block {
    kind: u32,
    values: Vec<Value>,
    complete: bool,
}

/// Whether a file looks like a SongShow Plus song: the right extension, or
/// a first block that reads as one.
pub(crate) fn detect(extension: &str, head: &[u8]) -> bool {
    if extension == "sbsong" {
        return true;
    }
    let Some((kind, length)) = block_header(head, 0) else {
        return false;
    };
    // The first block in every sample is the title (1) or block 38; a text
    // value must follow, within the block.
    (kind == TITLE || kind == 38)
        && length >= 2
        && head.get(8) == Some(&0x06)
        && head.get(9).is_some_and(|&n| usize::from(n) + 2 <= length)
}

fn word(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

fn block_header(bytes: &[u8], at: usize) -> Option<(u32, usize)> {
    let kind = word(bytes, at)?;
    let length = usize::try_from(word(bytes, at + 4)?).ok()?;
    Some((kind, length))
}

/// Reads the blocks. The second value is true when the file ended early or
/// a block was not where the file said.
fn blocks(bytes: &[u8]) -> (Vec<Block>, bool) {
    let mut out = Vec::new();
    let mut at = 0;
    loop {
        // Four zero bytes end the file; anything else short of a block
        // header means it was cut short.
        match word(bytes, at) {
            Some(0) => return (out, false),
            None => return (out, true),
            Some(_) => {}
        }
        let Some((kind, length)) = block_header(bytes, at) else {
            return (out, true);
        };
        let start = at + 8;
        let Some(payload) = bytes.get(start..start.saturating_add(length)) else {
            return (out, true);
        };
        if kind > HIGHEST_BLOCK {
            return (out, true);
        }
        let (values, complete) = values(payload);
        out.push(Block {
            kind,
            values,
            complete,
        });
        at = start + length;
    }
}

/// Reads a block's values, stopping at a marker Opal doesn't know.
fn values(mut payload: &[u8]) -> (Vec<Value>, bool) {
    let mut out = Vec::new();
    while let Some((&marker, rest)) = payload.split_first() {
        let text = |size: usize, rest: &[u8]| -> Option<(Value, usize)> {
            let length = match size {
                1 => usize::from(*rest.first()?),
                _ => usize::try_from(u32::from_le_bytes(rest.get(..4)?.try_into().ok()?)).ok()?,
            };
            let bytes = rest.get(size..size + length)?;
            Some((Value::Text(bytes.to_vec()), size + length))
        };
        let read = match marker {
            0x02..=0x05 => {
                let size = usize::from(marker - 1);
                rest.get(..size).map(|bytes| {
                    let mut word = [0; 4];
                    word[..size].copy_from_slice(bytes);
                    (Value::Number(u32::from_le_bytes(word)), size)
                })
            }
            0x06 => text(1, rest),
            0x0C | 0x12 | 0x14 => text(4, rest),
            0x09 => Some((Value::Nothing, 0)),
            _ => None,
        };
        let Some((value, used)) = read else {
            return (out, false);
        };
        out.push(value);
        payload = &rest[used..];
    }
    (out, true)
}

/// Imports one SongShow Plus song file.
pub fn import(importer: &mut Importer, bytes: &[u8], source: &str) -> ImportOutput {
    let mut out = ImportOutput::default();
    let (blocks, cut_short) = blocks(bytes);
    if blocks.is_empty() {
        out.skipped.push(Skipped {
            source: source.to_owned(),
            item: None,
            reason: SkipReason::WrongFormat {
                expected: "SongShow Plus".to_owned(),
            },
        });
        return out;
    }
    let mut song = Song::new();
    for block in &blocks {
        song.read(block);
    }
    let mut draft = song.draft;
    if let Some(encoding) = song.guessed {
        draft.warn(
            None,
            Notice::EncodingGuessed {
                encoding: encoding.to_owned(),
            },
        );
    }
    if cut_short || song.unread > 0 {
        draft.warn(None, Notice::PartUnreadable {});
    }
    if !song.order.is_empty() {
        draft.order = Some(song.order);
    }
    if let Some(number) = song.number {
        match draft.songbooks.first_mut() {
            Some(book) => book.entry = Some(number.to_string()),
            None => draft.set_other("song-number", &number.to_string()),
        }
    }
    draft.finish(importer, FORMAT, source, None, &mut out);
    out
}

/// What has been read so far.
struct Song {
    draft: Draft,
    order: Vec<String>,
    number: Option<u32>,
    /// The encoding guessed for text that was not UTF-8.
    guessed: Option<&'static str>,
    /// Blocks whose values could not all be read.
    unread: usize,
}

impl Song {
    fn new() -> Self {
        Self {
            draft: Draft::new(DraftKind::Song),
            order: Vec::new(),
            number: None,
            guessed: None,
            unread: 0,
        }
    }

    fn text(&mut self, value: Option<&Value>) -> Option<String> {
        let Some(Value::Text(bytes)) = value else {
            return None;
        };
        let decoded = decode(bytes);
        if decoded.guessed.is_some() {
            self.guessed = decoded.guessed;
        }
        Some(decoded.text)
    }

    fn read(&mut self, block: &Block) {
        if !block.complete {
            self.unread += 1;
        }
        let first = block.values.first();
        match block.kind {
            TITLE => {
                if let Some(title) = self.text(first) {
                    title.trim().clone_into(&mut self.draft.title);
                }
            }
            AUTHORS => {
                for name in self.text(first).unwrap_or_default().split('/') {
                    self.draft.add_author(&given_name_first(name), None);
                }
            }
            COPYRIGHT => {
                if let Some(text) = self.text(first).filter(|t| !t.trim().is_empty()) {
                    self.draft.copyright = Some(text.trim().to_owned());
                }
            }
            CCLI => {
                let text = self.text(first).unwrap_or_default();
                self.read_ccli(text.trim());
            }
            VERSE | CHORUS | BRIDGE => {
                let section_type = match block.kind {
                    VERSE => SectionType::Verse,
                    CHORUS => SectionType::Chorus,
                    _ => SectionType::Bridge,
                };
                let number = match first {
                    Some(Value::Number(n)) => Some(n.to_string()),
                    _ => None,
                };
                let words = self.text(block.values.get(1)).unwrap_or_default();
                self.add_section(section_type, number, None, &words);
            }
            NAMED_SECTION => {
                let name = self.text(first).unwrap_or_default();
                let words = self.text(block.values.get(1)).unwrap_or_default();
                match section_code(&name) {
                    Some((section_type, number)) => {
                        self.add_section(section_type, number, None, &words);
                    }
                    None => {
                        self.add_section(SectionType::Other, None, Some(name.trim()), &words);
                    }
                }
            }
            TOPIC => {
                let topic = self.text(first).unwrap_or_default();
                self.draft.add_topic(&topic);
            }
            COMMENTS => {
                let comment = self.text(first).unwrap_or_default();
                self.draft.add_comment(comment.trim());
            }
            ORDER => {
                let entry = self.text(first).unwrap_or_default();
                self.add_to_order(entry.trim());
            }
            SONGBOOK => {
                let book = self.text(first).unwrap_or_default();
                self.draft.add_songbook(&book, None);
            }
            SONG_NUMBER => {
                if let Some(Value::Number(n)) = first
                    && *n > 0
                {
                    self.number = Some(*n);
                }
            }
            other => self.keep(other, &block.values),
        }
    }

    /// A CCLI number, written alone or after words such as "CCLI No:".
    fn read_ccli(&mut self, text: &str) {
        let digits: Vec<&str> = text
            .split(|c: char| !c.is_ascii_digit())
            .filter(|run| !run.is_empty())
            .collect();
        let words = text
            .trim_start_matches(|c: char| !c.is_ascii_digit())
            .trim_end_matches(|c: char| c.is_ascii_digit())
            .is_empty();
        let prefix = text
            .split(|c: char| c.is_ascii_digit())
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        let known_prefix = prefix
            .split(|c: char| !c.is_ascii_alphabetic())
            .all(|word| matches!(word, "" | "ccli" | "no" | "song" | "number"));
        match digits.as_slice() {
            [] if text.is_empty() => {}
            [number] if words && known_prefix => self.draft.ccli = Some((*number).to_owned()),
            _ => {
                self.draft.warn(
                    Some("/core/ccli"),
                    Notice::InvalidCcli {
                        value: text.to_owned(),
                    },
                );
                self.draft.set_other("ccli", text);
            }
        }
    }

    fn add_section(
        &mut self,
        section_type: SectionType,
        number: Option<String>,
        label: Option<&str>,
        words: &str,
    ) {
        let name = match (label, &number) {
            (Some(label), _) => label.to_owned(),
            (None, Some(n)) => format!("{}{n}", type_letter(&section_type)),
            (None, None) => type_letter(&section_type).to_owned(),
        };
        self.draft.add_section(DraftSection {
            name,
            section_type,
            number,
            label: label.map(str::to_owned),
            slides: slides(words),
        });
    }

    /// An entry of the verse order, written as the section's name
    /// ("Verse 1", "Chorus") or a name of its own.
    fn add_to_order(&mut self, entry: &str) {
        if entry.is_empty() {
            return;
        }
        let name = match section_code(entry) {
            Some((section_type, number)) => format!(
                "{}{}",
                type_letter(&section_type),
                number.as_deref().unwrap_or("1")
            ),
            None => entry.to_owned(),
        };
        self.order.push(name);
    }

    /// Keeps a block Opal does not use, if it holds anything.
    fn keep(&mut self, kind: u32, values: &[Value]) {
        let mut parts = Vec::new();
        for value in values {
            match value {
                Value::Number(0) | Value::Nothing => {}
                Value::Number(n) => parts.push(n.to_string()),
                Value::Text(_) => {
                    let text = self.text(Some(value)).unwrap_or_default();
                    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
                    if !text.is_empty() {
                        parts.push(text);
                    }
                }
            }
        }
        if !parts.is_empty() {
            self.draft
                .set_other(&format!("block-{kind}"), &parts.join(" | "));
        }
    }
}

/// "Newton, John" as "John Newton"; other names as they are.
fn given_name_first(name: &str) -> String {
    let name = name.trim();
    match name.split_once(',') {
        Some((surname, given)) if !given.trim().is_empty() && !given.contains(',') => {
            format!("{} {}", given.trim(), surname.trim())
        }
        _ => name.to_owned(),
    }
}

/// A section's words as slides: an empty line starts a new slide.
fn slides(words: &str) -> Vec<Slide> {
    let mut out = Vec::new();
    let mut slide: Slide = Vec::new();
    for line in lines(words) {
        let line = line.trim_end();
        if line.trim().is_empty() {
            if !slide.is_empty() {
                out.push(std::mem::take(&mut slide));
            }
        } else {
            slide.push(Line::Text(line.trim_start().to_owned()));
        }
    }
    if !slide.is_empty() {
        out.push(slide);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Ids;
    use opal_model::Body;

    /// Builds a file from blocks of (kind, values).
    fn file(blocks: &[(u32, Vec<Vec<u8>>)]) -> Vec<u8> {
        let mut out = Vec::new();
        for (kind, values) in blocks {
            let payload: Vec<u8> = values.concat();
            out.extend(kind.to_le_bytes());
            out.extend(u32::try_from(payload.len()).unwrap().to_le_bytes());
            out.extend(payload);
        }
        out.extend([0; 4]);
        out
    }

    fn short(text: &str) -> Vec<u8> {
        let mut out = vec![0x06, u8::try_from(text.len()).unwrap()];
        out.extend(text.as_bytes());
        out
    }

    fn long(text: &str) -> Vec<u8> {
        let mut out = vec![0x0C];
        out.extend(u32::try_from(text.len()).unwrap().to_le_bytes());
        out.extend(text.as_bytes());
        out
    }

    fn import_one(bytes: &[u8]) -> ImportOutput {
        import(&mut Importer::new(Ids::sequential()), bytes, "test.sbsong")
    }

    #[test]
    fn reads_values_of_every_kind() {
        let payload = [vec![0x03, 0xB6, 0x01], vec![0x09], short("ab"), long("cd")].concat();
        let (read, complete) = values(&payload);
        assert!(complete);
        assert_eq!(
            read,
            [
                Value::Number(438),
                Value::Nothing,
                Value::Text(b"ab".to_vec()),
                Value::Text(b"cd".to_vec()),
            ]
        );
        let (read, complete) = values(&[0x06, 0x01, b'x', 0x7F, 0x00]);
        assert!(!complete);
        assert_eq!(read, [Value::Text(b"x".to_vec())]);
    }

    #[test]
    fn a_song_with_sections_order_and_songbook() {
        let bytes = file(&[
            (TITLE, vec![short("Morning Has Broken")]),
            (AUTHORS, vec![short("Farjeon, Eleanor / Anon")]),
            (CCLI, vec![short("CCLI No: 12345")]),
            (SONGBOOK, vec![short("Hymns")]),
            (SONG_NUMBER, vec![vec![0x02, 42]]),
            (
                VERSE,
                vec![
                    vec![0x02, 1],
                    long(
                        "Morning has broken\r\nLike the first morning\r\n\r\nBlackbird has spoken",
                    ),
                ],
            ),
            (CHORUS, vec![vec![0x02, 1], short("Praise for the singing")]),
            (NAMED_SECTION, vec![short("Ending"), short("Amen")]),
            (
                NAMED_SECTION,
                vec![short("Spoken words"), short("Let us pray")],
            ),
            (ORDER, vec![short("Verse 1")]),
            (ORDER, vec![short("Chorus")]),
            (ORDER, vec![short("Spoken words")]),
            (38, vec![short("0718")]),
            (39, vec![vec![0x12, 0, 0, 0, 0]]),
        ]);
        let out = import_one(&bytes);
        assert!(out.skipped.is_empty(), "{:?}", out.skipped);
        assert!(out.warnings.is_empty(), "{:?}", out.warnings);
        let item = &out.items[0].item;
        assert_eq!(item.title, "Morning Has Broken");
        let Body::Song { core, content } = &item.body else {
            panic!("not a song")
        };
        let names: Vec<_> = core.authors.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["Eleanor Farjeon", "Anon"]);
        assert_eq!(core.ccli.as_deref(), Some("12345"));
        assert_eq!(core.songbooks[0].entry.as_deref(), Some("42"));
        let sections = &content.sections;
        assert_eq!(sections.len(), 4);
        assert_eq!(sections[0].slides.len(), 2);
        assert_eq!(sections[2].section_type, SectionType::Ending);
        assert_eq!(sections[3].section_type, SectionType::Other);
        assert_eq!(sections[3].label.as_deref(), Some("Spoken words"));
        let order = content.variations[0].order.as_ref().expect("an order");
        assert_eq!(order.len(), 3);
        assert_eq!(order[0], sections[0].id);
        assert_eq!(order[2], sections[3].id);
        let other = &item.metadata[&opal_model::MetadataKey::from(crate::meta::OTHER)];
        assert_eq!(other["block-38"], "0718");
        assert!(other.get("block-39").is_none());
    }

    #[test]
    fn odd_ccli_numbers_are_kept_as_metadata() {
        let bytes = file(&[
            (TITLE, vec![short("Song")]),
            (CCLI, vec![short("12 and 34")]),
            (VERSE, vec![vec![0x02, 1], short("La")]),
        ]);
        let out = import_one(&bytes);
        assert!(
            out.warnings
                .iter()
                .any(|w| w.message.fluent_id() == "import-warning-invalid-ccli")
        );
    }

    #[test]
    fn a_file_cut_short_keeps_what_came_before() {
        let mut bytes = file(&[
            (TITLE, vec![short("Song")]),
            (VERSE, vec![vec![0x02, 1], short("La la")]),
            (CHORUS, vec![vec![0x02, 1], short("Lo lo lo")]),
        ]);
        bytes.truncate(bytes.len() - 8);
        let out = import_one(&bytes);
        assert_eq!(out.items.len(), 1);
        assert!(
            out.warnings
                .iter()
                .any(|w| w.message.fluent_id() == "import-warning-part-unreadable")
        );
    }

    #[test]
    fn other_files_are_not_songs() {
        let out = import_one(b"<?xml version=\"1.0\"?><song/>");
        assert_eq!(out.items, []);
        assert_eq!(out.skipped.len(), 1);
        assert!(!detect("xml", b"<?xml version=\"1.0\"?>"));
        assert!(detect("sbsong", b""));
        assert!(detect("", &file(&[(TITLE, vec![short("Song")])])));
    }
}
