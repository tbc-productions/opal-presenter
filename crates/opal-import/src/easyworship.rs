//! EasyWorship 6 and 7: the song database folder, and service files
//! (`.ewsx`).
//!
//! EasyWorship publishes no description of these files; this is what
//! sample files show (see `docs/format/importers.md`).
//!
//! - **Song database.** `Songs.db` and `SongWords.db`, SQLite files in
//!   `Databases/Data` under EasyWorship's data folder. `song` has a row per
//!   song (`title`, `author`, `copyright`, `administrator`, `description`,
//!   `tags`, `reference_number`); `word` holds each song's words as RTF
//!   (`song_id`, `words`). Songs that share a CCLI number become one
//!   song, each later copy an arrangement of the first.
//! - **Service file.** A zip holding `main.db`, SQLite again, whose stored
//!   checksum is wrong in every sample, so it is not checked. Songs are
//!   `presentation` rows with `presentation_type` 6; their slides are
//!   `slide` rows in `order_index` order, and each slide's words are the
//!   RTF of its song-text element (`element_type` 6, `element_style_type`
//!   4) in `resource_text`.
//!
//! EasyWorship sometimes stores U+FFFD, the replacement character, where
//! its own typing put a typographic mark it then couldn't keep: `\u-3?`
//! in the RTF and `�` in the song's fields. The mark is gone, so the
//! import puts back the likeliest one from what is either side of it (see
//! [`restore_marks`]).
//!
//! In the words, an empty line starts a new slide. A slide whose first line
//! names a section ("Verse 1", "Chorus", "Pre-Chorus", "Bridge", "Tag",
//! "Intro", "Ending", or "Slide"), perhaps with a note in brackets
//! ("Chorus (soft)"), starts that section; other slides continue the
//! section before them.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use opal_model::{Line, SectionType, Slide};
use rusqlite::{Connection, OpenFlags};

use crate::decode::lines;
use crate::draft::{Draft, DraftKind, DraftSection, section_code, type_letter};
use crate::notice::{ImportError, Notice, SkipReason, Skipped};
use crate::{Format, ImportOutput, Importer, rtf};

/// Whether `dir` holds an EasyWorship 6 or 7 song database: `Songs.db`
/// and `SongWords.db`, both SQLite.
fn holds_songs(dir: &Path) -> bool {
    is_sqlite(&dir.join("Songs.db")) && is_sqlite(&dir.join("SongWords.db"))
}

/// Whether the file at `path` is an SQLite database. (EasyWorship 2009's
/// `Songs.DB` is another kind of database with the same name, and on most
/// computers names are the same whatever their case.)
fn is_sqlite(path: &Path) -> bool {
    let mut head = [0_u8; 16];
    std::fs::File::open(path)
        .and_then(|mut file| std::io::Read::read_exact(&mut file, &mut head))
        .is_ok_and(|()| &head == b"SQLite format 3\0")
}

/// Whether `dir` holds an EasyWorship 2009 song database (`Songs.DB` and
/// `Songs.MB`, which Opal can't read).
fn holds_old_songs(dir: &Path) -> bool {
    let songs = dir.join("Songs.DB");
    songs.is_file() && !is_sqlite(&songs) && dir.join("Songs.MB").is_file()
}

/// The folders under `dir` where a song database may be: the folder
/// itself, `Data`, and `Databases/Data`.
fn places(dir: &Path) -> [PathBuf; 3] {
    [
        dir.to_owned(),
        dir.join("Data"),
        dir.join("Databases").join("Data"),
    ]
}

/// Where the song databases are under a folder the user chose: the folder
/// itself, `Data`, or `Databases/Data`. Choosing `Songs.db` or
/// `SongWords.db` itself means its folder.
fn data_folder(path: &Path) -> Option<PathBuf> {
    let path = if path.is_file() {
        let name = path.file_name()?.to_string_lossy().to_ascii_lowercase();
        if name != "songs.db" && name != "songwords.db" {
            return None;
        }
        path.parent()?
    } else {
        path
    };
    places(path).into_iter().find(|dir| holds_songs(dir))
}

/// What is under a folder chosen as an EasyWorship library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Library {
    /// An EasyWorship 6 or 7 song database, in this folder.
    Songs(PathBuf),
    /// Only an EasyWorship 2009 song database, in this folder.
    Old(PathBuf),
    /// No EasyWorship songs at all.
    Missing,
}

/// How many folders are looked in when searching under the one chosen.
const SEARCH_LIMIT: usize = 400;

/// Finds the song database under what was chosen as an EasyWorship
/// library: the library folder itself (such as `Default`), the folder of
/// a version inside it (`v6.1`, `v7.1`), the folder above, its
/// `Databases` or `Data` folder, or any `.db` file in it. Looks up to two
/// folders down; when there are several databases (a backup beside the
/// library), the one changed last wins.
#[must_use]
pub fn find_library(path: &Path) -> Library {
    let start = if path.is_file() {
        let is_db = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("db"));
        match path.parent() {
            Some(parent) if is_db => parent.to_owned(),
            _ => return Library::Missing,
        }
    } else {
        path.to_owned()
    };
    let mut found: Vec<PathBuf> = Vec::new();
    let mut old = None;
    let mut level = vec![start];
    let mut looked = 0;
    for depth in 0..3 {
        let mut next = Vec::new();
        for dir in level {
            for place in places(&dir) {
                if holds_songs(&place) {
                    found.push(place);
                } else if old.is_none() && holds_old_songs(&place) {
                    old = Some(place);
                }
            }
            if depth == 2 {
                continue;
            }
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            let mut children: Vec<PathBuf> = entries
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .filter(|child| {
                    child.is_dir()
                        && !child
                            .file_name()
                            .is_some_and(|n| n.to_string_lossy().starts_with('.'))
                })
                .collect();
            children.sort();
            for child in children {
                looked += 1;
                if looked > SEARCH_LIMIT {
                    break;
                }
                next.push(child);
            }
        }
        // The nearest database wins over ones further down.
        if !found.is_empty() {
            break;
        }
        level = next;
    }
    found.sort();
    found.dedup();
    let changed = |dir: &PathBuf| {
        std::fs::metadata(dir.join("Songs.db"))
            .and_then(|m| m.modified())
            .ok()
    };
    match found.into_iter().max_by_key(changed) {
        Some(dir) => Library::Songs(dir),
        None => old.map_or(Library::Missing, Library::Old),
    }
}

/// Whether `path` is (or holds) an EasyWorship 6 or 7 song database.
pub(crate) fn detect_folder(path: &Path) -> bool {
    data_folder(path).is_some()
}

/// Whether a file looks like an EasyWorship 6 or 7 service file.
pub(crate) fn detect_service(extension: &str, head: &[u8]) -> bool {
    extension == "ewsx" && head.starts_with(b"PK\x03\x04")
}

fn open(path: &Path) -> Result<Connection, rusqlite::Error> {
    Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
}

/// Imports every song in an EasyWorship 6 or 7 song database.
pub fn import_folder(importer: &mut Importer, path: &Path) -> Result<ImportOutput, ImportError> {
    let problem = |error: &dyn std::fmt::Display| ImportError::Database {
        path: path.display().to_string(),
        problem: error.to_string(),
    };
    let data = match find_library(path) {
        Library::Songs(data) => data,
        Library::Old(_) => {
            return Err(ImportError::WrongFolder {
                path: path.display().to_string(),
                format: "easyworship-2009",
            });
        }
        Library::Missing => {
            return Err(ImportError::WrongFolder {
                path: path.display().to_string(),
                format: Format::EasyWorship.name(),
            });
        }
    };
    let songs = open(&data.join("Songs.db")).map_err(|e| problem(&e))?;
    let words = open(&data.join("SongWords.db")).map_err(|e| problem(&e))?;
    let mut statement = songs
        .prepare(
            "SELECT rowid, title, author, copyright, administrator, description, tags, \
             reference_number FROM song ORDER BY rowid",
        )
        .map_err(|e| problem(&e))?;
    let rows: Vec<SongRow> = statement
        .query_map([], |row| {
            Ok(SongRow {
                id: row.get(0)?,
                title: row.get::<_, Option<String>>(1)?.unwrap_or_default(),
                author: row.get::<_, Option<String>>(2)?.unwrap_or_default(),
                copyright: row.get::<_, Option<String>>(3)?.unwrap_or_default(),
                administrator: row.get::<_, Option<String>>(4)?.unwrap_or_default(),
                description: row.get::<_, Option<String>>(5)?.unwrap_or_default(),
                tags: row.get::<_, Option<String>>(6)?.unwrap_or_default(),
                reference: row.get::<_, Option<String>>(7)?.unwrap_or_default(),
            })
        })
        .and_then(Iterator::collect)
        .map_err(|e| problem(&e))?;
    let total = rows.len();
    // Songs that share a CCLI number are one song: the first, with each
    // other copy as an arrangement of it.
    let mut songs: Vec<(i64, Draft)> = Vec::new();
    let mut by_ccli: HashMap<String, usize> = HashMap::new();
    for (done, song) in rows.into_iter().enumerate() {
        importer.tick(done, total)?;
        let rtf: Option<String> = words
            .query_row(
                "SELECT words FROM word WHERE song_id = ?1",
                [song.id],
                |row| row.get(0),
            )
            .ok();
        let mut draft = song.draft();
        if let Some(rtf) = rtf {
            read_words(&restore_marks(&rtf::plain_text(&rtf)), &mut draft);
        }
        let first = draft
            .ccli
            .clone()
            .filter(|_| !draft.sections.is_empty())
            .and_then(|ccli| match by_ccli.entry(ccli) {
                Entry::Occupied(first) => Some(*first.get()),
                Entry::Vacant(slot) => {
                    slot.insert(songs.len());
                    None
                }
            });
        match first {
            Some(index) => {
                songs[index].1.add_copy(draft);
            }
            None => songs.push((song.id, draft)),
        }
    }
    let mut out = ImportOutput::default();
    for (id, draft) in songs {
        let source = format!("{}#{id}", data.join("Songs.db").display());
        draft.finish(
            importer,
            Format::EasyWorship,
            &source,
            Some(&id.to_string()),
            &mut out,
        );
    }
    Ok(out)
}

/// A row of the `song` (or `presentation`) table.
struct SongRow {
    id: i64,
    title: String,
    author: String,
    copyright: String,
    administrator: String,
    description: String,
    tags: String,
    reference: String,
}

impl SongRow {
    fn draft(&self) -> Draft {
        let mut draft = Draft::new(DraftKind::Song);
        restore_marks(self.title.trim()).clone_into(&mut draft.title);
        let author = restore_credit(&self.author);
        for name in split_authors(&author) {
            draft.add_author(name, None);
        }
        let copyright = restore_credit(&self.copyright);
        if !copyright.trim().is_empty() {
            draft.copyright = Some(copyright.trim().to_owned());
        }
        draft.set_meta(crate::meta::PUBLISHER, &restore_credit(&self.administrator));
        draft.add_comment(restore_marks(&self.description).trim());
        for tag in self.tags.split([';', ',']) {
            draft.add_topic(tag);
        }
        let reference = self.reference.trim();
        if !reference.is_empty() && reference.chars().all(|c| c.is_ascii_digit()) {
            draft.ccli = Some(reference.to_owned());
        } else {
            draft.set_other("reference-number", reference);
        }
        draft
    }
}

/// U+FFFD, the mark EasyWorship lost.
const LOST: char = '\u{FFFD}';

/// Words shortened at the front, whose lost mark is an apostrophe even at
/// the start of a word (“’Tis finished”).
const ELIDED: &[&str] = &["tis", "twas", "neath", "mid", "til", "gainst", "cause"];

/// `words` with each lost mark put back as the likeliest: an apostrophe
/// inside a word (“Father’s”, “o’er”) or shortening one (“’Tis”,
/// “thro’ the night”); an opening quote before a word and a closing one
/// after it or after punctuation; and a dash on its own between spaces.
/// Quotes are paired through the words, so a word ending in a lost mark
/// closes a quote that is open and is shortened otherwise.
fn restore_marks(words: &str) -> String {
    if !words.contains(LOST) {
        return words.to_owned();
    }
    let chars: Vec<char> = words.chars().collect();
    let mut out = String::with_capacity(words.len());
    let mut quoting = false;
    for (i, &c) in chars.iter().enumerate() {
        if c != LOST {
            out.push(c);
            continue;
        }
        let before = out.chars().next_back();
        let after = chars.get(i + 1).copied();
        let word_before = before.is_some_and(char::is_alphanumeric);
        let word_after = after.is_some_and(char::is_alphanumeric);
        let space_before = before.is_none_or(char::is_whitespace);
        let space_after = after.is_none_or(char::is_whitespace);
        let elided = {
            let rest: String = chars[i + 1..]
                .iter()
                .take_while(|c| c.is_alphabetic())
                .collect::<String>()
                .to_lowercase();
            ELIDED.contains(&rest.as_str())
        };
        let mark = if word_before && word_after || elided {
            '\u{2019}'
        } else if space_before && space_after {
            '\u{2013}'
        } else if word_after || after == Some(LOST) || space_before || before == Some('(') {
            quoting = true;
            '\u{201C}'
        } else if word_before && space_after && !quoting {
            '\u{2019}'
        } else {
            quoting = false;
            '\u{201D}'
        };
        out.push(mark);
    }
    out
}

/// A credit (author, copyright or administrator) with its lost marks put
/// back: there the mark is the copyright sign (“� 1982 Mercy Records”).
fn restore_credit(credit: &str) -> String {
    credit.replace(LOST, "\u{A9}")
}

/// Authors written together: `A / B`, `A; B` or `A, B`.
fn split_authors(authors: &str) -> Vec<&str> {
    let separator = ['/', ';', ','].into_iter().find(|s| authors.contains(*s));
    match separator {
        Some(separator) => authors.split(separator).map(str::trim).collect(),
        None => vec![authors.trim()],
    }
    .into_iter()
    .filter(|name| !name.is_empty())
    .collect()
}

/// A slide's first line as a section name, and any note in brackets.
fn section_line(line: &str) -> Option<(SectionType, Option<String>, Option<String>)> {
    let line = line.trim();
    let (name, note) = match line.split_once('(') {
        Some((name, rest)) => (name.trim(), Some(rest.trim_end_matches(')').trim())),
        None => (line, None),
    };
    let note = note.filter(|n| !n.is_empty()).map(str::to_owned);
    // Names are words ("Chorus"), never a lone letter, which may be a
    // line of lyrics.
    let word = name.trim_end_matches(|c: char| c.is_ascii_digit() || c.is_whitespace());
    if word.chars().count() < 2 {
        return None;
    }
    if name.eq_ignore_ascii_case("slide") {
        return Some((SectionType::Other, None, note));
    }
    let (section_type, number) = section_code(name)?;
    Some((section_type, number, note))
}

/// The words of one song (in the song database): slides separated by empty
/// lines, sections started by their names. A section written out again
/// with the same name and words (a chorus after each verse) is shown again
/// rather than added twice, and the order shown becomes the default
/// variation.
fn read_words(words: &str, draft: &mut Draft) {
    let mut current: Option<DraftSection> = None;
    let mut others = 0;
    let mut order = Order::default();
    for block in blocks(words) {
        let (label, rest) = match block.split_first() {
            Some((first, rest)) => match section_line(first) {
                Some(found) => (Some(found), rest),
                None => (None, block.as_slice()),
            },
            None => continue,
        };
        let slide: Slide = rest.iter().map(|l| Line::Text(l.clone())).collect();
        match label {
            Some((section_type, number, note)) => {
                if let Some(done) = current.take() {
                    order.add(done, draft);
                }
                if let Some(note) = note {
                    draft.add_comment(&format!("{}: {note}", block[0].trim()));
                }
                let number = match (&section_type, number) {
                    (SectionType::Other, None) => {
                        others += 1;
                        Some(others.to_string())
                    }
                    (_, number) => number,
                };
                let name = format!(
                    "{}{}",
                    type_letter(&section_type),
                    number.as_deref().unwrap_or("1")
                );
                current = Some(DraftSection {
                    name,
                    section_type,
                    number,
                    label: None,
                    slides: if slide.is_empty() {
                        Vec::new()
                    } else {
                        vec![slide]
                    },
                });
            }
            None => {
                if let Some(section) = &mut current {
                    section.slides.push(slide);
                } else {
                    let number = draft.sections.len() + 1;
                    current = Some(DraftSection {
                        name: format!("v{number}"),
                        section_type: SectionType::Verse,
                        number: Some(number.to_string()),
                        label: None,
                        slides: vec![slide],
                    });
                }
            }
        }
    }
    if let Some(done) = current {
        order.add(done, draft);
    }
    if order.repeated {
        draft.order = Some(order.names);
    }
}

/// The sections in the order the words show them.
#[derive(Default)]
struct Order {
    names: Vec<String>,
    repeated: bool,
}

impl Order {
    /// Adds `section`, or shows the same section again when one with its
    /// name and words is already there.
    fn add(&mut self, section: DraftSection, draft: &mut Draft) {
        let again = draft
            .sections
            .iter()
            .any(|s| s.name == section.name && s.slides == section.slides);
        if again {
            self.repeated = true;
        } else if draft.sections.iter().any(|s| s.name == section.name) {
            // Same name, other words: the draft renames it; follow suit
            // by its position.
            let name = format!("{}-{}", section.name, draft.sections.len() + 1);
            self.names.push(name.clone());
            draft.add_section(DraftSection { name, ..section });
            return;
        } else {
            draft.add_section(section.clone());
        }
        self.names.push(section.name);
    }
}

/// The lines of each slide: runs of non-empty lines.
fn blocks(words: &str) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    let mut block = Vec::new();
    for line in lines(words) {
        let line = line.trim();
        if line.is_empty() {
            if !block.is_empty() {
                out.push(std::mem::take(&mut block));
            }
        } else {
            block.push(line.to_owned());
        }
    }
    if !block.is_empty() {
        out.push(block);
    }
    out
}

/// Imports the songs in an EasyWorship 6 or 7 service file.
pub fn import_service(importer: &mut Importer, bytes: &[u8], source: &str) -> ImportOutput {
    let mut out = ImportOutput::default();
    let skip = |out: &mut ImportOutput, problem: String| {
        out.skipped.push(Skipped {
            source: source.to_owned(),
            item: None,
            reason: SkipReason::Unreadable { problem },
        });
    };
    let database = match main_db(bytes) {
        Ok(database) => database,
        Err(problem) => {
            skip(&mut out, problem);
            return out;
        }
    };
    let file = TempFile::new(&database);
    let read = file
        .as_ref()
        .map_err(ToString::to_string)
        .and_then(|file| service_songs(&file.0).map_err(|e| e.to_string()));
    match read {
        Ok(songs) => {
            for (row, slides) in songs {
                let mut draft = row.draft();
                read_service_slides(&slides, &mut draft);
                let source = format!("{source}#{}", row.id);
                draft.finish(
                    importer,
                    Format::File(crate::TextFormat::EasyWorshipService),
                    &source,
                    Some(&row.id.to_string()),
                    &mut out,
                );
            }
        }
        Err(problem) => skip(&mut out, problem),
    }
    out
}

/// The service file's `main.db`. Its stored checksum is wrong in every
/// sample, so a checksum error after reading all of it is ignored.
fn main_db(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut archive =
        zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let mut entry = archive.by_name("main.db").map_err(|e| e.to_string())?;
    let size = usize::try_from(entry.size()).map_err(|e| e.to_string())?;
    if size > 512 * 1024 * 1024 {
        return Err("main.db is too large".to_owned());
    }
    let mut data = Vec::with_capacity(size);
    match entry.read_to_end(&mut data) {
        Ok(_) => Ok(data),
        Err(_) if data.len() == size => Ok(data),
        Err(error) => Err(error.to_string()),
    }
}

/// Each song in the service with its slides' words, in order.
fn service_songs(path: &Path) -> Result<Vec<(SongRow, Vec<String>)>, rusqlite::Error> {
    let db = open(path)?;
    let mut songs = db.prepare(
        "SELECT rowid, title, author, copyright, administrator, description, tags, \
         reference_number FROM presentation WHERE presentation_type = 6 \
         ORDER BY group_level, order_index, rowid",
    )?;
    let rows: Vec<SongRow> = songs
        .query_map([], |row| {
            Ok(SongRow {
                id: row.get(0)?,
                title: row.get::<_, Option<String>>(1)?.unwrap_or_default(),
                author: row.get::<_, Option<String>>(2)?.unwrap_or_default(),
                copyright: row.get::<_, Option<String>>(3)?.unwrap_or_default(),
                administrator: row.get::<_, Option<String>>(4)?.unwrap_or_default(),
                description: row.get::<_, Option<String>>(5)?.unwrap_or_default(),
                tags: row.get::<_, Option<String>>(6)?.unwrap_or_default(),
                reference: row.get::<_, Option<String>>(7)?.unwrap_or_default(),
            })
        })?
        .collect::<Result<_, _>>()?;
    let mut slides = db.prepare(
        "SELECT rt.rtf FROM element AS e \
         JOIN slide AS s ON e.slide_id = s.rowid \
         JOIN resource_text AS rt ON rt.resource_id = e.foreground_resource_id \
         WHERE e.element_type = 6 AND e.element_style_type = 4 AND s.presentation_id = ?1 \
         ORDER BY s.order_index, s.rowid",
    )?;
    let mut out = Vec::new();
    for row in rows {
        let words: Vec<String> = slides
            .query_map([row.id], |r| r.get::<_, Option<String>>(0))?
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .flatten()
            .map(|rtf_text| restore_marks(&rtf::plain_text(&rtf_text)))
            .collect();
        out.push((row, words));
    }
    Ok(out)
}

/// A service's slides, in the order they show: a slide shown again (a
/// repeated chorus) is one section shown twice, and the order shown
/// becomes the default variation.
fn read_service_slides(slides: &[String], draft: &mut Draft) {
    let mut seen: Vec<(String, String)> = Vec::new();
    let mut order = Vec::new();
    let mut verses = 0;
    for words in slides {
        let lines: Vec<String> = blocks(words).concat();
        if lines.is_empty() {
            continue;
        }
        let key = lines.join("\n");
        if let Some((_, name)) = seen.iter().find(|(k, _)| *k == key) {
            order.push(name.clone());
            continue;
        }
        let (section_type, number, rest) =
            if let Some((section_type, number, _)) = section_line(&lines[0]) {
                (section_type, number, &lines[1..])
            } else {
                verses += 1;
                (SectionType::Verse, Some(verses.to_string()), &lines[..])
            };
        let name = format!(
            "{}{}",
            type_letter(&section_type),
            number.as_deref().unwrap_or("1")
        );
        let name = if draft.sections.iter().any(|s| s.name == name) {
            format!("{name}-{}", draft.sections.len() + 1)
        } else {
            name
        };
        draft.add_section(DraftSection {
            name: name.clone(),
            section_type,
            number,
            label: None,
            slides: vec![rest.iter().map(|l| Line::Text(l.clone())).collect()],
        });
        seen.push((key, name.clone()));
        order.push(name);
    }
    if order.len() > draft.sections.len() {
        draft.order = Some(order);
    }
    if draft.sections.is_empty() {
        draft.warn(None, Notice::PartUnreadable {});
    }
}

/// A database copied out of an archive, removed when dropped.
struct TempFile(PathBuf);

impl TempFile {
    fn new(bytes: &[u8]) -> std::io::Result<Self> {
        static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("opal-import-ewsx-{}-{n}.db", std::process::id()));
        std::fs::write(&path, bytes)?;
        Ok(Self(path))
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lost_marks_are_put_back() {
        let cases = [
            (
                "This is my Father\u{FFFD}s world,",
                "This is my Father’s world,",
            ),
            ("O\u{FFFD}er all the earth", "O’er all the earth"),
            ("\u{FFFD}Tis so sweet", "’Tis so sweet"),
            ("(\u{FFFD}Tis life", "(’Tis life"),
            (
                "\u{FFFD}\u{FFFD}Tis finished.\u{FFFD} Yes",
                "“’Tis finished.” Yes",
            ),
            (
                "\u{FFFD}Great is Thy faithfulness!\u{FFFD}",
                "“Great is Thy faithfulness!”",
            ),
            ("say \u{FFFD}I am saved\u{FFFD}", "say “I am saved”"),
            ("Thro\u{FFFD} eternal ages", "Thro’ eternal ages"),
            (
                "the mighty chorus \u{FFFD}\n\u{FFFD} night to night",
                "the mighty chorus –\n– night to night",
            ),
            ("sing \u{FFFD}Alleluia\u{FFFD}!", "sing “Alleluia”!"),
            ("\u{FFFD}Do this,\u{FFFD} He said", "“Do this,” He said"),
            ("no lost marks", "no lost marks"),
        ];
        for (lost, restored) in cases {
            assert_eq!(restore_marks(lost), restored, "{lost:?}");
        }
        assert_eq!(
            restore_credit("\u{FFFD} 1982 Mercy Records"),
            "© 1982 Mercy Records"
        );
    }

    /// The importer's sample library, copied to a temporary folder laid
    /// out as EasyWorship keeps it: `Easyworship/Default/v6.1/Databases/Data`.
    fn sample_library(name: &str) -> PathBuf {
        let samples = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/easyworship/ew6/Databases/Data");
        let root = std::env::temp_dir().join(format!("opal-ew-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let data = root.join("Easyworship/Default/v6.1/Databases/Data");
        std::fs::create_dir_all(&data).unwrap();
        for file in ["Songs.db", "SongWords.db"] {
            std::fs::copy(samples.join(file), data.join(file)).unwrap();
        }
        root
    }

    #[test]
    fn the_library_is_found_from_folders_near_it() {
        let root = sample_library("near");
        let data = root.join("Easyworship/Default/v6.1/Databases/Data");
        for chosen in [
            root.join("Easyworship"),
            root.join("Easyworship/Default"),
            root.join("Easyworship/Default/v6.1"),
            root.join("Easyworship/Default/v6.1/Databases"),
            data.clone(),
            data.join("SongWords.db"),
        ] {
            assert_eq!(
                find_library(&chosen),
                Library::Songs(data.clone()),
                "{}",
                chosen.display()
            );
        }
        // Too far above, or somewhere else altogether.
        assert_eq!(find_library(&root), Library::Missing);
        std::fs::write(root.join("notes.txt"), "words").unwrap();
        assert_eq!(find_library(&root.join("notes.txt")), Library::Missing);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn easyworship_2009_is_told_apart() {
        let root = std::env::temp_dir().join(format!("opal-ew-2009-{}", std::process::id()));
        let data = root.join("TNChurch/Databases/Data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("Songs.DB"), b"\x00\x08 Paradox").unwrap();
        std::fs::write(data.join("Songs.MB"), b"memo").unwrap();
        assert_eq!(
            find_library(&root.join("TNChurch")),
            Library::Old(data.clone())
        );
        // A newer library beside it wins.
        let new = root.join("TNChurch/v6.1/Databases/Data");
        std::fs::create_dir_all(&new).unwrap();
        let samples = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/easyworship/ew6/Databases/Data");
        for file in ["Songs.db", "SongWords.db"] {
            std::fs::copy(samples.join(file), new.join(file)).unwrap();
        }
        assert_eq!(find_library(&root.join("TNChurch")), Library::Songs(new));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_import_stops_when_asked() {
        let root = sample_library("stop");
        let seen = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counted = std::sync::Arc::clone(&seen);
        let mut importer = Importer::new(crate::Ids::sequential()).with_progress(
            crate::Progress::new(move |done, total| {
                assert!(total > 0);
                counted.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                done < 1
            }),
        );
        let result = importer.import_as(Format::EasyWorship, &root.join("Easyworship"));
        assert!(matches!(result, Err(ImportError::Stopped)), "{result:?}");
        assert_eq!(seen.load(std::sync::atomic::Ordering::Relaxed), 2);
        let _ = std::fs::remove_dir_all(&root);
    }

    fn song(title: &str, ccli: &str, words: &str) -> Draft {
        let mut draft = Draft::new(DraftKind::Song);
        title.clone_into(&mut draft.title);
        draft.ccli = Some(ccli.to_owned());
        read_words(words, &mut draft);
        draft
    }

    fn finished(draft: Draft) -> opal_model::Item {
        let mut importer = Importer::new(crate::Ids::sequential());
        let mut out = ImportOutput::default();
        draft.finish(&mut importer, Format::EasyWorship, "test", None, &mut out);
        assert!(out.skipped.is_empty(), "{:?}", out.skipped);
        out.items.remove(0).item
    }

    #[test]
    fn a_copy_with_the_same_ccli_number_becomes_an_arrangement() {
        let words = "Verse 1\nA\n\nChorus\nB\n\nVerse 2\nC";
        let mut first = song("How great", "4348399", words);
        // The same words in the same order add nothing.
        assert!(!first.add_copy(song("How great", "4348399", words)));
        let copy = song(
            "How great (medley)",
            "4348399",
            "Verse 1\nA\n\nChorus\nB2\n\nBridge\nD\n\nChorus\nB2",
        );
        assert!(first.add_copy(copy));
        let item = finished(first);
        assert_eq!(item.title, "How great");
        let lyrics = item.body.lyrics().unwrap();
        let ids: Vec<&str> = lyrics.sections.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["v1", "c1", "v2", "b1"]);
        let orders: Vec<(&str, Vec<&str>)> = lyrics
            .variations
            .iter()
            .map(|v| {
                let order = v
                    .order
                    .iter()
                    .flatten()
                    .map(opal_model::SectionId::as_str)
                    .collect();
                (v.name.as_str(), order)
            })
            .collect();
        assert_eq!(
            orders,
            [
                ("Default", vec!["v1", "c1", "v2"]),
                ("How great (medley)", vec!["v1", "c1", "b1", "c1"]),
            ]
        );
        let changed = &lyrics.variations[1].overrides;
        assert_eq!(changed.len(), 1);
        assert_eq!(
            changed[&opal_model::SectionId::new("c1".to_owned())].slides,
            [vec![Line::Text("B2".to_owned())]]
        );
        let core = item.body.song_core().unwrap();
        assert_eq!(core.alternate_titles, ["How great (medley)"]);
    }

    #[test]
    fn songs_in_a_library_that_share_a_ccli_number_are_one_song() {
        let root = sample_library("ccli");
        let data = root.join("Easyworship/Default/v6.1/Databases/Data");
        let songs = Connection::open(data.join("Songs.db")).unwrap();
        songs
            .execute(
                "UPDATE song SET reference_number = '22025' WHERE rowid IN (1, 2)",
                [],
            )
            .unwrap();
        drop(songs);
        let mut importer = Importer::new(crate::Ids::sequential());
        let out = importer
            .import_as(Format::EasyWorship, &root.join("Easyworship"))
            .unwrap();
        let titles: Vec<&str> = out.items.iter().map(|i| i.item.title.as_str()).collect();
        assert_eq!(titles, ["Amazing Grace", "Vi pløjed og vi så'de"]);
        let names: Vec<&str> = out.items[0]
            .item
            .body
            .lyrics()
            .unwrap()
            .variations
            .iter()
            .map(|v| v.name.as_str())
            .collect();
        assert_eq!(names, ["Default", "Beautiful Garden Of Prayer"]);
        let _ = std::fs::remove_dir_all(&root);
    }

    fn sections(words: &str) -> Vec<(String, usize)> {
        let mut draft = Draft::new(DraftKind::Song);
        read_words(words, &mut draft);
        draft
            .sections
            .iter()
            .map(|s| (s.name.clone(), s.slides.len()))
            .collect()
    }

    #[test]
    fn section_names_start_sections_and_blank_lines_start_slides() {
        let words = "Verse 1\nA\nB\n\nC\nD\n\nChorus (soft)\nE\n\nSlide\nF\n\nTag\nG";
        assert_eq!(
            sections(words),
            [
                ("v1".to_owned(), 2),
                ("c1".to_owned(), 1),
                ("o1".to_owned(), 1),
                ("t1".to_owned(), 1)
            ]
        );
    }

    #[test]
    fn a_chorus_written_out_again_is_shown_again() {
        let mut draft = Draft::new(DraftKind::Song);
        read_words(
            "Verse 1\nA\n\nChorus\nC\n\nVerse 2\nB\n\nChorus\nC",
            &mut draft,
        );
        let names: Vec<&str> = draft.sections.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["v1", "c1", "v2"]);
        assert_eq!(
            draft.order,
            Some(["v1", "c1", "v2", "c1"].map(str::to_owned).to_vec())
        );
    }

    #[test]
    fn words_without_names_are_verses() {
        assert_eq!(sections("A\nB\n\nC"), [("v1".to_owned(), 2)]);
    }

    #[test]
    fn authors_split_at_one_separator() {
        assert_eq!(split_authors("A / B, Jr"), ["A", "B, Jr"]);
        assert_eq!(split_authors("Newton, John"), ["Newton", "John"]);
        assert_eq!(split_authors("Matthias Claudius"), ["Matthias Claudius"]);
    }

    #[test]
    fn repeated_service_slides_are_one_section_shown_again() {
        let mut draft = Draft::new(DraftKind::Song);
        let slides = ["a\nb", "Sing it again", "c\nd", "Sing it again"].map(str::to_owned);
        read_service_slides(&slides, &mut draft);
        let names: Vec<&str> = draft.sections.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["v1", "v2", "v3"]);
        assert_eq!(
            draft.order,
            Some(["v1", "v2", "v3", "v2"].map(str::to_owned).to_vec())
        );
    }
}
