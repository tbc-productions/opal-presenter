//! SWORD Bible modules (`CrossWire`'s format), from a module's `.conf` file
//! in an installed SWORD folder, or from a module's zip.
//!
//! A module is a `mods.d/<name>.conf` file (`Key=Value` lines under a
//! `[Name]` heading) and a folder of data named by its `DataPath`. For
//! each testament (`ot` and `nt`) the folder holds:
//!
//! - **Uncompressed** (`ModDrv=RawText`, `RawText4`): `<t>.vss`, an index of
//!   6-byte entries (a 4-byte start and a 2-byte length; 8 bytes for
//!   `RawText4`, with a 4-byte length), and `<t>`, the text.
//! - **Compressed** (`ModDrv=zText`, `zText4`): `<t>.?zv`, an index of 10-byte
//!   entries (block number, start in the block, length: 4, 4 and 2 bytes;
//!   12 bytes for `zText4`), `<t>.?zs`, 12-byte entries for each block (its
//!   start in the data, its compressed size and its size), and `<t>.?zz`,
//!   the blocks. `?` is `b`, `c` or `v` for `BlockType` BOOK (the default),
//!   CHAPTER or VERSE.
//!
//! All numbers are little-endian. Each index has an entry for every verse
//! in the module's versification, and also one for each chapter's heading,
//! each book's heading and two at the start: a book's entries begin after
//! the ones before it, with its heading, then for each chapter its heading
//! and its verses.
//!
//! Opal reads modules in the KJV versification (the default, used by most
//! English Bibles), compressed with zlib (`CompressType=ZIP`) or not
//! compressed. Others (LZSS, which is the default when `CompressType` is
//! absent, bzip2 and xz compression; other versifications; locked modules)
//! are refused with a message saying why. Words are taken from the markup
//! the module uses (OSIS, GBF, `ThML` or plain): notes and headings are left
//! out.

#![allow(clippy::case_sensitive_file_extension_comparisons)] // names are lower-cased first

use std::collections::HashMap;
use std::io::Read as _;
use std::path::Path;

use super::kjv_versification::KJV;
use super::markup::{self, Piece, Tag};
use super::{Builder, ImportError};
use crate::bible::Bible;
use crate::bible::BreakKind;

/// The largest block or data file read.
const MAX_BYTES: u64 = 256 * 1024 * 1024;

fn refuse<T>(problem: impl Into<String>) -> Result<T, ImportError> {
    Err(ImportError::Unreadable(problem.into()))
}

/// A module's `.conf`.
struct Conf {
    section: String,
    fields: HashMap<String, String>,
}

impl Conf {
    fn parse(text: &str) -> Self {
        let mut section = String::new();
        let mut fields: HashMap<String, String> = HashMap::new();
        let mut lines = text.trim_start_matches('\u{feff}').lines();
        while let Some(line) = lines.next() {
            let line = line.trim();
            if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                if section.is_empty() {
                    name.trim().clone_into(&mut section);
                }
            } else if let Some((key, value)) = line.split_once('=') {
                let mut value = value.trim().to_owned();
                // A value goes on to the next line after a backslash.
                while value.ends_with('\\') {
                    value.pop();
                    match lines.next() {
                        Some(next) => {
                            value.push('\n');
                            value.push_str(next.trim());
                        }
                        None => break,
                    }
                }
                fields
                    .entry(key.trim().to_ascii_lowercase())
                    .or_insert(value);
            }
        }
        Self { section, fields }
    }

    fn get(&self, key: &str) -> Option<&str> {
        self.fields
            .get(&key.to_ascii_lowercase())
            .map(String::as_str)
            .map(str::trim)
            .filter(|v| !v.is_empty())
    }
}

/// Whether `text` is a SWORD module's `.conf`.
pub(super) fn is_conf(text: &str) -> bool {
    Conf::parse(text).get("ModDrv").is_some()
}

/// Whether a zip with these entry names holds a module.
pub(super) fn is_module_zip(names: &[String]) -> bool {
    names.iter().any(|name| {
        let lower = name.to_ascii_lowercase();
        lower.ends_with(".conf") && lower.contains("mods.d/")
    })
}

/// Reads the module whose `.conf` is at `path`, in an installed SWORD
/// folder (the data is found from the folder holding `mods.d`).
pub(super) fn read_installed(path: &Path) -> Result<Bible, ImportError> {
    let text = std::fs::read(path).map_err(|e| ImportError::Unreadable(e.to_string()))?;
    let text = String::from_utf8_lossy(&text);
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let root = if parent
        .file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case("mods.d"))
    {
        parent.parent().unwrap_or(parent)
    } else {
        parent
    };
    read_module(&text, &mut |relative| {
        std::fs::read(root.join(relative)).ok()
    })
}

/// Reads the module in a zip.
pub(super) fn read_zip(bytes: Vec<u8>) -> Result<Bible, ImportError> {
    let unreadable = |e: &dyn std::fmt::Display| ImportError::Unreadable(e.to_string());
    let mut archive =
        zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| unreadable(&e))?;
    let mut files: HashMap<String, Vec<u8>> = HashMap::new();
    for at in 0..archive.len() {
        let entry = archive.by_index(at).map_err(|e| unreadable(&e))?;
        if entry.is_dir() {
            continue;
        }
        let name = entry
            .name()
            .unwrap_or_default()
            .replace('\\', "/")
            .to_ascii_lowercase();
        let mut data = Vec::new();
        entry
            .take(MAX_BYTES)
            .read_to_end(&mut data)
            .map_err(|e| unreadable(&e))?;
        files.insert(name, data);
    }
    let mut confs: Vec<&String> = files
        .keys()
        .filter(|name| name.ends_with(".conf") && name.contains("mods.d/"))
        .collect();
    confs.sort();
    let Some(conf) = confs.first() else {
        return refuse("the zip has no module (no mods.d folder with a .conf file)");
    };
    let prefix = conf[..conf.find("mods.d/").unwrap_or(0)].to_owned();
    let text = String::from_utf8_lossy(&files[*conf]).into_owned();
    read_module(&text, &mut |relative| {
        files
            .get(&format!("{prefix}{}", relative.to_ascii_lowercase()))
            .cloned()
    })
}

/// How a module's text is stored.
enum Storage {
    Raw { wide: bool },
    Compressed { wide: bool, block: char },
}

#[allow(clippy::too_many_lines)]
/// Reads a module from its `conf` text and the files it names, found by
/// their path from the SWORD folder.
fn read_module(
    conf: &str,
    fetch: &mut dyn FnMut(&str) -> Option<Vec<u8>>,
) -> Result<Bible, ImportError> {
    let conf = Conf::parse(conf);
    let driver = conf.get("ModDrv").unwrap_or_default().to_ascii_lowercase();
    let block = match conf
        .get("BlockType")
        .map(str::to_ascii_uppercase)
        .as_deref()
    {
        None | Some("BOOK") => 'b',
        Some("CHAPTER") => 'c',
        Some("VERSE") => 'v',
        Some(other) => {
            return refuse(format!(
                "the module’s block type ({other}) is not one Opal reads"
            ));
        }
    };
    let storage = match driver.as_str() {
        "rawtext" => Storage::Raw { wide: false },
        "rawtext4" => Storage::Raw { wide: true },
        "ztext" => Storage::Compressed { wide: false, block },
        "ztext4" => Storage::Compressed { wide: true, block },
        "" => return refuse("the .conf file does not say what kind of module it is (ModDrv)"),
        other => {
            return refuse(format!(
                "the module holds {other}, not a Bible text; Opal reads Bible modules (RawText and zText)"
            ));
        }
    };
    if conf.fields.contains_key("cipherkey") {
        return refuse(
            "the module is locked; Opal can’t read it without a Bible you are licensed to use in an unlocked form",
        );
    }
    if let Some(versification) = conf.get("Versification")
        && !versification.eq_ignore_ascii_case("KJV")
    {
        return refuse(format!(
            "the module uses the {versification} versification; Opal reads modules that use the KJV versification"
        ));
    }
    if matches!(storage, Storage::Compressed { .. }) {
        match conf
            .get("CompressType")
            .map(str::to_ascii_uppercase)
            .as_deref()
        {
            Some("ZIP") => {}
            None | Some("LZSS") => {
                return refuse(
                    "the module is compressed with LZSS, which Opal can’t read yet; use a copy compressed with ZIP, or an uncompressed one",
                );
            }
            Some(other) => {
                return refuse(format!(
                    "the module is compressed with {other}, which Opal can’t read yet; use a copy compressed with ZIP, or an uncompressed one"
                ));
            }
        }
    }
    let data_path = conf
        .get("DataPath")
        .ok_or_else(|| ImportError::Unreadable("the .conf file has no DataPath".into()))?
        .trim_start_matches("./")
        .trim_end_matches('/')
        .to_owned();
    let latin1 = conf.get("Encoding").is_some_and(|e| {
        matches!(
            e.to_ascii_lowercase().as_str(),
            "latin-1" | "latin1" | "iso-8859-1" | "cp1252"
        )
    });

    let mut builder = Builder::default();
    builder.info.name = conf.get("Description").map_or_else(
        || conf.section.clone(),
        |d| d.lines().next().unwrap_or_default().trim().to_owned(),
    );
    builder.info.abbreviation.clone_from(&conf.section);
    builder.info.language = conf.get("Lang").map(str::to_owned);
    builder.info.attribution = conf
        .get("Copyright")
        .or_else(|| conf.get("ShortCopyright"))
        .map(|c| c.replace('\n', " "));
    builder.info.copyright = conf.get("DistributionLicense").map(str::to_owned);

    let mut found_any = false;
    for (testament, range) in [("ot", 0..39), ("nt", 39..66)] {
        let mut file = |extension: &str| fetch(&format!("{data_path}/{testament}{extension}"));
        let (index, text) = match &storage {
            Storage::Raw { .. } => (file(".vss"), file("")),
            Storage::Compressed { block, .. } => {
                (file(&format!(".{block}zv")), file(&format!(".{block}zz")))
            }
        };
        let (Some(index), Some(text)) = (index, text) else {
            continue;
        };
        let blocks = match &storage {
            Storage::Compressed { block, .. } => {
                let Some(blocks) = file(&format!(".{block}zs")) else {
                    return refuse(format!(
                        "the module has no block index for its {testament} text"
                    ));
                };
                blocks
            }
            Storage::Raw { .. } => Vec::new(),
        };
        let entry = match &storage {
            Storage::Raw { wide: false } => 6,
            Storage::Raw { wide: true } => 8,
            Storage::Compressed { wide: false, .. } => 10,
            Storage::Compressed { wide: true, .. } => 12,
        };
        let layout = &KJV[range];
        let expected = 2 + layout
            .iter()
            .map(|(_, chapters)| {
                1 + chapters.len() + chapters.iter().map(|v| usize::from(*v)).sum::<usize>()
            })
            .sum::<usize>();
        if index.len() != expected * entry {
            return refuse(format!(
                "the module’s {testament} index has {} entries, not the {expected} the KJV versification has; Opal reads modules that use the KJV versification",
                index.len() / entry
            ));
        }
        let mut cache: Option<(u32, Vec<u8>)> = None;
        let mut position = 2;
        for (osis, chapters) in layout {
            position += 1;
            let at = builder.book(osis, None);
            for (chapter, verses) in (1_u16..).zip(chapters.iter()) {
                position += 1;
                for verse in 1..=u16::from(*verses) {
                    let record = &index[position * entry..(position + 1) * entry];
                    position += 1;
                    let words = match &storage {
                        Storage::Raw { wide } => {
                            let start = u32_at(record, 0) as usize;
                            let length = if *wide {
                                u32_at(record, 4) as usize
                            } else {
                                usize::from(u16_at(record, 4))
                            };
                            slice(&text, start, length)
                        }
                        Storage::Compressed { wide, .. } => {
                            let block = u32_at(record, 0);
                            let start = u32_at(record, 4) as usize;
                            let length = if *wide {
                                u32_at(record, 8) as usize
                            } else {
                                usize::from(u16_at(record, 8))
                            };
                            if length == 0 {
                                continue;
                            }
                            if cache.as_ref().is_none_or(|(have, _)| *have != block) {
                                cache = Some((block, inflate(&blocks, &text, block)?));
                            }
                            cache
                                .as_ref()
                                .and_then(|(_, data)| slice(data, start, length))
                        }
                    };
                    let Some(words) = words else { continue };
                    builder.start_verse(at, chapter, verse);
                    builder.pieces(words_of(words, latin1));
                    builder.end_wj();
                    builder.end_verse();
                }
            }
        }
        found_any = true;
    }
    if !found_any {
        return refuse(format!(
            "the module’s text files were not found under {data_path} (for a zip, it must hold the whole module)"
        ));
    }
    builder.finish()
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn slice(data: &[u8], start: usize, length: usize) -> Option<&[u8]> {
    if length == 0 {
        return None;
    }
    data.get(start..start.checked_add(length)?)
}

/// Block `block` of a zText module, decompressed.
fn inflate(blocks: &[u8], data: &[u8], block: u32) -> Result<Vec<u8>, ImportError> {
    let at = block as usize * 12;
    let Some(entry) = blocks.get(at..at + 12) else {
        return refuse(format!(
            "the module’s text refers to a block ({block}) it does not have"
        ));
    };
    let (start, size) = (u32_at(entry, 0) as usize, u32_at(entry, 4) as usize);
    let Some(packed) = data.get(start..start.saturating_add(size)) else {
        return refuse(format!("block {block} of the module is cut short"));
    };
    let mut out = Vec::new();
    flate2::read::ZlibDecoder::new(packed)
        .take(MAX_BYTES)
        .read_to_end(&mut out)
        .map_err(|e| {
            ImportError::Unreadable(format!("block {block} of the module is damaged: {e}"))
        })?;
    Ok(out)
}

/// A verse's words: its bytes as text, without its markup, with where
/// paragraphs and lines of poetry start. OSIS paragraphs (`<p>`, `<p sID>`,
/// the KJV's `<milestone type="x-p">`), lines (`<l>`, with their `level`)
/// and line breaks (`<lb>`); GBF's paragraph ends (`<CM>`: the next words
/// start one), line breaks (`<CL>`), poetry (`<PP>`) and indented lines
/// (`<PI>`); and `ThML`'s `<p>` and `<br>`.
fn words_of(bytes: &[u8], latin1: bool) -> Vec<Piece> {
    let text = if latin1 {
        bytes.iter().map(|b| char::from(*b)).collect()
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    };
    let text = text.trim_end_matches('\0');
    markup::pieces(text, &|name, tag| {
        let ends = tag.starts_with("</") || tag.contains("eID=");
        let jesus = tag.contains("who=\"Jesus\"");
        match name {
            "note" if tag.contains("crossReference") => Tag::Drop,
            // GBF: `<RF>` notes, `<TS>` headings, `<FR>` red words.
            "note" | "rf" => Tag::Note,
            "ts" => Tag::Heading,
            "fr" if tag.starts_with("<FR") => Tag::WjStart,
            "fr" => Tag::WjEnd,
            "title" if tag.contains("type=\"section\"") => Tag::Heading,
            "title" if !tag.contains("canonical=\"true\"") => Tag::Drop,
            "q" if jesus && tag.contains("sID=") => Tag::WjStart,
            "q" if jesus && tag.contains("eID=") => Tag::WjEnd,
            "q" if jesus => Tag::Wj,
            "p" | "l" | "lg" | "div" if ends => Tag::Break,
            "lb" if tag.contains("x-end-paragraph") => Tag::Break,
            "p" | "cm" | "lb" | "br" | "cl" => Tag::Mark(BreakKind::Paragraph),
            "milestone" if tag.contains("\"x-p\"") => Tag::Mark(BreakKind::Paragraph),
            "l" => Tag::Mark(BreakKind::poetry(level(tag))),
            // GBF: `<PP>` starts poetry and `<Pp>` ends it; `<PI>` indents.
            "pp" if tag.starts_with("<PP") => Tag::Mark(BreakKind::poetry(1)),
            "pi" => Tag::Mark(BreakKind::poetry(2)),
            "pp" | "lg" | "div" => Tag::Break,
            _ => Tag::Keep,
        }
    })
}

/// The `level` attribute of an OSIS `<l>` tag, or 1.
fn level(tag: &str) -> u8 {
    tag.split("level=")
        .nth(1)
        .and_then(|rest| {
            rest.trim_start_matches(['"', '\''])
                .chars()
                .next()?
                .to_digit(10)
        })
        .and_then(|digit| u8::try_from(digit).ok())
        .unwrap_or(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::books;

    #[test]
    fn reads_conf_lines() {
        let conf = Conf::parse(
            "\u{feff}[SMP]\nDescription=A sample\\\n second line\nModDrv=zText\nCipherKey=\nLang = en\n",
        );
        assert_eq!(conf.section, "SMP");
        assert_eq!(conf.get("moddrv"), Some("zText"));
        assert_eq!(conf.get("Description"), Some("A sample\nsecond line"));
        assert!(conf.fields.contains_key("cipherkey"));
        assert!(is_conf("[X]\nModDrv=RawText\n"));
        assert!(!is_conf("[X]\nname=1\n"));
    }

    #[test]
    fn names_the_books_it_has() {
        assert_eq!(books::by_osis(KJV[0].0).map(|b| b.name), Some("Genesis"));
        assert_eq!(KJV.len(), 66);
    }
}

#[cfg(test)]
mod paragraph_tests {
    use super::*;
    use crate::bible::pieces;

    /// A verse's markup read as a module's verse is, cut into its lines.
    fn lines(markup: &str) -> Vec<(String, String)> {
        let mut builder = Builder::default();
        let at = builder.book("Ps", None);
        builder.start_verse(at, 23, 1);
        builder.pieces(words_of(markup.as_bytes(), false));
        builder.end_verse();
        let bible = builder.finish().unwrap();
        let verse = &bible.books[0].chapters[0].verses[0];
        pieces(&verse.text, &verse.breaks)
            .into_iter()
            .map(|(kind, text)| {
                (
                    kind.map_or_else(|| "-".to_owned(), BreakKind::code),
                    text.to_owned(),
                )
            })
            .collect()
    }

    fn owned(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
            .collect()
    }

    #[test]
    fn module_markup_keeps_paragraphs_and_poetry() {
        // OSIS
        assert_eq!(
            lines(
                r#"<milestone type="x-p" marker="¶"/>In the <w lemma="x">beginning</w>.<lb type="x-end-paragraph"/>"#
            ),
            owned(&[("p", "In the beginning.")])
        );
        assert_eq!(
            lines(
                r#"<l level="1" sID="a"/>The Lord<l eID="a"/><l level="2" sID="b"/>is mine.<l eID="b"/>"#
            ),
            owned(&[("q1", "The Lord"), ("q2", "is mine.")])
        );
        // GBF: `<CM>` ends a paragraph, so what follows starts one.
        assert_eq!(
            lines("<PP>The Lord<CL>is mine.<Pp> Prose<CM>Next"),
            owned(&[("q1", "The Lord"), ("p", "is mine. Prose"), ("p", "Next")])
        );
        assert_eq!(
            lines("Words<PI>indented"),
            owned(&[("-", "Words"), ("q2", "indented")])
        );
        // ThML
        assert_eq!(
            lines("<p>The Lord<br/>is mine.</p>"),
            owned(&[("p", "The Lord"), ("p", "is mine.")])
        );
        assert_eq!(lines("Plain words."), owned(&[("-", "Plain words.")]));
    }

    #[test]
    fn module_markup_keeps_words_of_jesus_headings_and_notes() {
        let read = |markup: &str| {
            let mut builder = Builder::default();
            let at = builder.book("Mark", None);
            builder.start_verse(at, 12, 30);
            builder.pieces(words_of(markup.as_bytes(), false));
            builder.end_verse();
            builder.finish().unwrap().books[0].chapters[0].verses[0].clone()
        };
        // OSIS
        let verse = read(
            r#"<title type="section" subType="x-preverse">The Greatest Commandment</title>He said, <q marker="" who="Jesus">Love <w>God</w>.</q><note type="crossReference">Deut 6</note><note>Deuteronomy 6:4–5</note>"#,
        );
        assert_eq!(verse.text, "He said, Love God.");
        assert_eq!(verse.headings[0].text, "The Greatest Commandment");
        assert_eq!(verse.wj, [9..verse.text.len()]);
        assert_eq!(verse.notes.len(), 1);
        assert_eq!(verse.notes[0].text, "Deuteronomy 6:4–5");
        // GBF
        let verse = read("<TS>Heading<Ts>He said, <FR>Love God.<Fr><RF>Deut 6<Rf>");
        assert_eq!(verse.headings[0].text, "Heading");
        assert_eq!(verse.wj, [9..verse.text.len()]);
        assert_eq!(verse.notes[0].text, "Deut 6");
    }
}
