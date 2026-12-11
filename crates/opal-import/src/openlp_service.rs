//! OpenLP service files (`.osz`, and `.oszl` "lite" files without the media
//! in them).
//!
//! A service file is a zip holding the service as JSON (`service_data.osj`
//! since OpenLP 3, `<name>.osj` before) and, except in lite files, the
//! pictures, media and presentations it uses. The JSON is a list: first
//! `{"openlp_core": {"service-theme": …}}`, then one
//! `{"serviceitem": {"header": {…}, "data": […]}}` per entry. The header
//! says which plugin made the entry (`songs`, `custom`, `bibles`,
//! `images`, `media`, `presentations`), its title, notes, theme, timing
//! and, for songs, the song itself as OpenLyrics (`xml_version`) and its
//! details (`audit`: title, authors, copyright, CCLI number). `data` holds
//! the slides: text (`raw_slide`, `verseTag`) or files (`title`, `path`,
//! `file_hash`). Files in the zip are named by their SHA-256 hash and
//! extension (OpenLP 3, the header's `stored_filename`), or by their
//! original path (OpenLP 2).
//!
//! Each entry becomes an entry of an Opal service. Songs and custom slides
//! are matched with the ones imported alongside or already in the library,
//! by title and author or CCLI number; one that isn't there is added from
//! the service file's own copy. Pictures, media and presentations become
//! media and presentation items (once each). Bible passages become passage
//! entries when their Bible is in the library or the import, and slides
//! otherwise.

use std::collections::BTreeMap;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

use opal_model::{Item, ItemId, Kind};
use serde_json::{Value, json};

use crate::draft::{Draft, DraftKind, DraftSection, section_code, type_letter};
use crate::notice::{Notice, SkipReason, Skipped};
use crate::openlp_files::{file_name, find_file, media_item, not_a_file, presentation_item};
use crate::openlp_theme::{finish, item_from};
use crate::{
    Format, ImportAsset, ImportOutput, Importer, KnownItem, LibraryContext, TextFormat, meta,
};

/// The most a file inside a service file may hold.
const MAX_FILE: u64 = 2 << 30;

pub(crate) fn detect(extension: &str, head: &[u8]) -> bool {
    if !head.starts_with(b"PK\x03\x04") {
        return false;
    }
    if matches!(extension, "osz" | "oszl") {
        return true;
    }
    // Otherwise only when the zip's first file is the service's JSON.
    let Some(length) = head.get(26..28) else {
        return false;
    };
    let length = usize::from(u16::from_le_bytes([length[0], length[1]]));
    head.get(30..30 + length)
        .is_some_and(|name| name.ends_with(b".osj"))
}

/// The service files in a data folder: in `servicemanager/` and the data
/// folder itself.
pub(crate) fn files_in(data: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for dir in [data.join("servicemanager"), data.to_owned()] {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        files.extend(
            entries
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .filter(|path| {
                    path.is_file()
                        && matches!(crate::extension_of(path).as_str(), "osz" | "oszl")
                        && !path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .is_some_and(|n| n.starts_with('.'))
                }),
        );
    }
    files.sort();
    files
}

/// Imports one service file, on its own: entries use what the library has
/// ([`Importer::with_library`]) or are added from the file. `source` is the
/// file's path.
pub fn import(importer: &mut Importer, bytes: &[u8], source: &str) -> ImportOutput {
    let mut out = ImportOutput::default();
    let mut catalogue = Catalogue::new(importer.library());
    let place = Place {
        source,
        folder: Path::new(source).parent(),
        data: None,
        format: Format::File(TextFormat::OpenLpService),
    };
    import_service(importer, bytes, &place, &mut catalogue, &mut out);
    out
}

/// Imports a data folder's service file, matching its entries with what
/// was imported before it (`catalogue`).
pub(crate) fn import_file(
    importer: &mut Importer,
    path: &Path,
    data: &Path,
    catalogue: &mut Catalogue,
    format: Format,
    out: &mut ImportOutput,
) {
    let source = path.display().to_string();
    match std::fs::read(path) {
        Ok(bytes) => {
            let place = Place {
                source: &source,
                folder: path.parent(),
                data: Some(data),
                format,
            };
            import_service(importer, &bytes, &place, catalogue, out);
        }
        Err(error) => out.skipped.push(Skipped {
            source,
            item: None,
            reason: SkipReason::Unreadable {
                problem: error.to_string(),
            },
        }),
    }
}

/// Where a service file is, for finding the files it names.
struct Place<'a> {
    source: &'a str,
    folder: Option<&'a Path>,
    data: Option<&'a Path>,
    format: Format,
}

/// Songs, slides, themes, files and Bibles that service entries can use:
/// the library's, then this import's (which are preferred).
#[derive(Debug, Default)]
pub(crate) struct Catalogue {
    items: Vec<Known>,
    bibles: Vec<(String, String, String)>,
}

#[derive(Debug)]
struct Known {
    id: ItemId,
    kind: Kind,
    title: String,
    key: String,
    authors: Vec<String>,
    ccli: Option<String>,
    assets: Vec<String>,
}

/// A title or name for comparing: letters and digits only, in lower case.
fn key(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

impl Catalogue {
    pub(crate) fn new(library: &LibraryContext) -> Self {
        let mut catalogue = Self::default();
        for item in &library.items {
            catalogue.add_known(item);
        }
        for bible in &library.bibles {
            catalogue.add_bible(&bible.id, &bible.name, &bible.abbreviation);
        }
        catalogue
    }

    fn add_known(&mut self, item: &KnownItem) {
        self.items.push(Known {
            id: item.id,
            kind: item.kind.clone(),
            title: item.title.clone(),
            key: key(&item.title),
            authors: item.authors.iter().map(|a| key(a)).collect(),
            ccli: item.ccli.clone().filter(|c| !c.is_empty()),
            assets: item.assets.iter().map(|a| a.as_str().to_owned()).collect(),
        });
    }

    /// Adds an imported item.
    pub(crate) fn add(&mut self, item: &Item) {
        self.add_known(&KnownItem::of(item));
    }

    /// Adds a Bible, by its id, name and abbreviation.
    pub(crate) fn add_bible(&mut self, id: &str, name: &str, abbreviation: &str) {
        self.bibles
            .push((id.to_owned(), name.to_owned(), abbreviation.to_owned()));
    }

    /// The newest first, so this import's items win over the library's.
    fn newest(&self, kind: &Kind) -> impl Iterator<Item = &Known> {
        self.items.iter().rev().filter(move |k| &k.kind == kind)
    }

    /// The song with this title and an author in common (or the same CCLI
    /// number), else this CCLI number, else this title.
    fn song(&self, title: &str, authors: &[String], ccli: Option<&str>) -> Option<&Known> {
        let title = key(title);
        let authors: Vec<String> = authors.iter().map(|a| key(a)).collect();
        let ccli = ccli.map(str::trim).filter(|c| !c.is_empty() && *c != "0");
        let same_ccli = |k: &&Known| ccli.is_some() && k.ccli.as_deref() == ccli;
        let shared_author = |k: &&Known| {
            authors.is_empty()
                || k.authors.is_empty()
                || k.authors.iter().any(|a| authors.contains(a))
        };
        self.newest(&Kind::Song)
            .find(|k| k.key == title && (same_ccli(k) || shared_author(k)))
            .or_else(|| self.newest(&Kind::Song).find(same_ccli))
            .or_else(|| self.newest(&Kind::Song).find(|k| k.key == title))
    }

    fn titled(&self, kind: &Kind, title: &str) -> Option<&Known> {
        let title = key(title);
        self.newest(kind).find(|k| k.key == title)
    }

    fn with_asset(&self, kind: &Kind, asset: &str) -> Option<&Known> {
        self.newest(kind)
            .find(|k| k.assets.iter().any(|a| a == asset))
    }

    fn theme(&self, name: &str) -> Option<ItemId> {
        self.titled(&Kind::Theme, name).map(|k| k.id)
    }
}

fn string(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(s)) => s.trim().to_owned(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

/// The service's JSON, and the zip's files by name.
struct Archive {
    zip: zip::ZipArchive<Cursor<Vec<u8>>>,
    /// Entry index by file name (without folders), lower case.
    by_name: BTreeMap<String, usize>,
}

impl Archive {
    fn file(&mut self, names: &[String]) -> Option<(Vec<u8>, String)> {
        for name in names.iter().filter(|n| !n.is_empty()) {
            let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
            let Some(&index) = self.by_name.get(&base.to_lowercase()) else {
                continue;
            };
            let mut file = self.zip.by_index(index).ok()?;
            let mut bytes = Vec::new();
            (&mut file).take(MAX_FILE).read_to_end(&mut bytes).ok()?;
            return Some((bytes, base.to_owned()));
        }
        None
    }
}

fn open(bytes: &[u8]) -> Result<(Vec<Value>, Archive), String> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes.to_vec())).map_err(|e| e.to_string())?;
    let mut by_name = BTreeMap::new();
    let mut json_entry = None;
    for index in 0..zip.len() {
        let Ok(file) = zip.by_index(index) else {
            continue;
        };
        let Ok(name) = file.name() else {
            continue;
        };
        let name = name.replace('\\', "/");
        let base = name.rsplit('/').next().unwrap_or(&name).to_owned();
        if base.to_lowercase().ends_with(".osj")
            && (json_entry.is_none() || base == "service_data.osj")
        {
            json_entry = Some(index);
        }
        by_name.insert(base.to_lowercase(), index);
    }
    let index = json_entry.ok_or_else(|| "there is no service in it".to_owned())?;
    let mut text = String::new();
    zip.by_index(index)
        .map_err(|e| e.to_string())?
        .take(256 << 20)
        .read_to_string(&mut text)
        .map_err(|e| e.to_string())?;
    let value: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let Value::Array(list) = value else {
        return Err("the service is not a list".to_owned());
    };
    Ok((list, Archive { zip, by_name }))
}

/// The date (`YYYY-MM-DD`) and time (`HH:MM`) in a name such as
/// "Service 2026-11-29 09-30".
fn date_and_time(name: &str) -> (Option<String>, Option<String>) {
    let bytes = name.as_bytes();
    let digits = |s: &[u8]| s.iter().all(u8::is_ascii_digit);
    for start in 0..bytes.len() {
        let Some(date) = bytes.get(start..start + 10) else {
            break;
        };
        if digits(&date[0..4])
            && date[4] == b'-'
            && digits(&date[5..7])
            && date[7] == b'-'
            && digits(&date[8..10])
        {
            let month: u8 = name[start + 5..start + 7].parse().unwrap_or(0);
            let day: u8 = name[start + 8..start + 10].parse().unwrap_or(0);
            if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
                continue;
            }
            let date_text = name[start..start + 10].to_owned();
            let rest = &bytes[start + 10..];
            let time = rest
                .get(1..6)
                .filter(|t| {
                    matches!(rest[0], b' ' | b'_' | b'T')
                        && digits(&t[0..2])
                        && matches!(t[2], b'-' | b':' | b'.')
                        && digits(&t[3..5])
                })
                .and_then(|t| {
                    let hours: u8 = std::str::from_utf8(&t[0..2]).ok()?.parse().ok()?;
                    let minutes: u8 = std::str::from_utf8(&t[3..5]).ok()?.parse().ok()?;
                    (hours < 24 && minutes < 60).then(|| format!("{hours:02}:{minutes:02}"))
                });
            return (Some(date_text), time);
        }
    }
    (None, None)
}

/// What one service item became.
struct Made {
    entries: Vec<Value>,
}

fn import_service(
    importer: &mut Importer,
    bytes: &[u8],
    place: &Place<'_>,
    catalogue: &mut Catalogue,
    out: &mut ImportOutput,
) {
    let source = place.source;
    let (list, mut archive) = match open(bytes) {
        Ok(opened) => opened,
        Err(problem) => {
            out.skipped.push(Skipped {
                source: source.to_owned(),
                item: None,
                reason: SkipReason::Unreadable { problem },
            });
            return;
        }
    };
    let stem = Path::new(source)
        .file_stem()
        .map_or_default(|s| s.to_string_lossy().into_owned());
    let mut notices = Vec::new();
    let mut service_theme = None;
    let mut entries: Vec<Value> = Vec::new();
    for element in &list {
        if let Some(core) = element.get("openlp_core") {
            let theme = string(core.get("service-theme"));
            if !theme.is_empty() {
                service_theme = Some(theme);
            }
            continue;
        }
        let Some(item) = element.get("serviceitem") else {
            continue;
        };
        if let Some(made) = read_item(importer, item, place, &mut archive, catalogue, out) {
            entries.extend(made.entries);
        }
    }
    if entries.is_empty() {
        out.skipped.push(Skipped {
            source: source.to_owned(),
            item: Some(stem),
            reason: SkipReason::NoContent {},
        });
        return;
    }
    for (n, entry) in entries.iter_mut().enumerate() {
        entry["id"] = json!(format!("e{}", n + 1));
    }
    let mut content = json!({ "entries": entries });
    if let Some(theme) = service_theme {
        match catalogue.theme(&theme) {
            Some(theme) => content["themes"] = json!({"default": theme.to_string()}),
            None => notices.push(Notice::ServiceThemeMissing { theme }),
        }
    }
    let (date, time) = date_and_time(&stem);
    let mut core = json!({});
    if let Some(date) = date {
        core["date"] = json!(date);
    }
    if let Some(time) = time {
        core["time"] = json!(time);
    }
    let item = json!({
        "format": opal_model::ITEM_FORMAT,
        "version": opal_model::ITEM_VERSION,
        "id": importer.next_id().to_string(),
        "kind": "service",
        "title": stem,
        "metadata": {meta::SOURCE: place.format.name()},
        "core": core,
        "content": content,
    });
    let result = item_from(&item)
        .map_err(|problem| SkipReason::InvalidItem { problem })
        .and_then(|item| finish(item, source, notices, out));
    if let Err(reason) = result {
        out.skipped.push(Skipped {
            source: source.to_owned(),
            item: Some(stem),
            reason,
        });
    }
}

/// The entries one service item becomes, or `None` (and why, in `out`)
/// when it can't be imported.
fn read_item(
    importer: &mut Importer,
    item: &Value,
    place: &Place<'_>,
    archive: &mut Archive,
    catalogue: &mut Catalogue,
    out: &mut ImportOutput,
) -> Option<Made> {
    let header = item.get("header").cloned().unwrap_or(Value::Null);
    let data = match item.get("data") {
        Some(Value::Array(slides)) => slides.clone(),
        _ => Vec::new(),
    };
    let mut plugin = string(header.get("plugin"));
    if plugin.is_empty() {
        plugin = string(header.get("name"));
    }
    let title = string(header.get("title"));
    let shown = if title.is_empty() {
        plugin.clone()
    } else {
        title.clone()
    };
    let entry = Entry {
        header: &header,
        data: &data,
        title: &title,
        place,
    };
    let made = match plugin.as_str() {
        "songs" => entry.song(importer, catalogue, out),
        "custom" => entry.custom(importer, catalogue, out),
        "bibles" => entry.bible(importer, catalogue, out),
        "images" => entry.images(importer, archive, catalogue, out),
        "media" => entry.file(importer, archive, catalogue, &Kind::Media, out),
        "presentations" => entry.file(importer, archive, catalogue, &Kind::Presentation, out),
        other => Err(SkipReason::UnsupportedEntry {
            kind: other.to_owned(),
        }),
    };
    let mut made = match made {
        Ok(made) => made,
        Err(reason) => {
            out.skipped.push(Skipped {
                source: place.source.to_owned(),
                item: Some(shown),
                reason,
            });
            return None;
        }
    };
    // What OpenLP set on the service item, on each entry it became.
    let notes = string(header.get("notes"));
    let interval = header
        .get("timed_slide_interval")
        .and_then(Value::as_f64)
        .filter(|s| *s > 0.0);
    let looped = header
        .get("auto_play_slides_loop")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let theme = match header.get("theme") {
        Some(Value::String(name)) if !name.trim().is_empty() && name != "-1" => {
            Some(name.trim().to_owned())
        }
        _ => None,
    };
    let theme = theme.and_then(|name| {
        let found = catalogue.theme(&name);
        if found.is_none() {
            entry.warn(out, Notice::ServiceThemeMissing { theme: name });
        }
        found
    });
    for (n, entry) in made.entries.iter_mut().enumerate() {
        if n == 0 && !notes.is_empty() {
            entry["notes"] = json!(notes);
        }
        if let Some(seconds) = interval {
            entry["advance"] = if looped {
                json!({"seconds": seconds, "loop": true})
            } else {
                json!({"seconds": seconds})
            };
        }
        if let Some(theme) = theme {
            entry["theme"] = json!({"ref": theme.to_string()});
        }
    }
    Some(made)
}

/// One service item being read.
struct Entry<'a> {
    header: &'a Value,
    data: &'a [Value],
    title: &'a str,
    place: &'a Place<'a>,
}

fn item_entry(id: ItemId, title: &str) -> Value {
    json!({"item": id.to_string(), "title": title})
}

impl Entry<'_> {
    fn warn(&self, out: &mut ImportOutput, notice: Notice) {
        out.warnings.push(crate::ImportWarning {
            source: self.place.source.to_owned(),
            item: Some(self.title.to_owned()),
            field: None,
            message: crate::Message::Import(notice),
        });
    }

    /// Adds the items `made` produced to `out` and the catalogue, and
    /// returns the first one's id and title.
    fn adopt(
        &self,
        made: ImportOutput,
        catalogue: &mut Catalogue,
        out: &mut ImportOutput,
    ) -> Option<(ItemId, String)> {
        let first = made
            .items
            .first()
            .map(|i| (i.item.id, i.item.title.clone()));
        for imported in &made.items {
            catalogue.add(&imported.item);
        }
        out.extend(made);
        if first.is_some() {
            self.warn(
                out,
                Notice::AddedFromService {
                    title: self.title.to_owned(),
                },
            );
        }
        first
    }

    fn song(
        &self,
        importer: &mut Importer,
        catalogue: &mut Catalogue,
        out: &mut ImportOutput,
    ) -> Result<Made, SkipReason> {
        let audit = self.header.get("audit").and_then(Value::as_array);
        let data = self.header.get("data");
        let mut authors: Vec<String> = audit
            .and_then(|a| a.get(1))
            .and_then(Value::as_array)
            .map_or_default(|list| list.iter().map(|a| string(Some(a))).collect());
        if authors.is_empty() {
            authors = string(data.and_then(|d| d.get("authors")))
                .split(',')
                .map(|a| a.trim().to_owned())
                .filter(|a| !a.is_empty())
                .collect();
        }
        let mut ccli = string(audit.and_then(|a| a.get(3)));
        if ccli.is_empty() {
            ccli = string(data.and_then(|d| d.get("ccli_number")));
        }
        if let Some(found) = catalogue.song(self.title, &authors, Some(&ccli)) {
            return Ok(Made {
                entries: vec![item_entry(found.id, &found.title)],
            });
        }
        // The song as it was when the service was saved.
        let xml = string(self.header.get("xml_version"));
        if xml.contains("<song") {
            let mut made = crate::openlyrics::import(importer, xml.as_bytes(), self.place.source);
            for imported in &mut made.items {
                imported.item.metadata.insert(
                    opal_model::ids::MetadataKey::new(meta::SOURCE),
                    json!(self.place.format.name()),
                );
            }
            if let Some((id, title)) = self.adopt(made, catalogue, out) {
                return Ok(Made {
                    entries: vec![item_entry(id, &title)],
                });
            }
        }
        self.slides_item(importer, DraftKind::Song, catalogue, out)
    }

    fn custom(
        &self,
        importer: &mut Importer,
        catalogue: &mut Catalogue,
        out: &mut ImportOutput,
    ) -> Result<Made, SkipReason> {
        if let Some(found) = catalogue.titled(&Kind::Slides, self.title) {
            return Ok(Made {
                entries: vec![item_entry(found.id, &found.title)],
            });
        }
        self.slides_item(importer, DraftKind::Slides, catalogue, out)
    }

    /// A song or slides item made from the entry's slides.
    fn slides_item(
        &self,
        importer: &mut Importer,
        kind: DraftKind,
        catalogue: &mut Catalogue,
        out: &mut ImportOutput,
    ) -> Result<Made, SkipReason> {
        let song = kind == DraftKind::Song;
        let mut draft = Draft::new(kind);
        draft.add_title(self.title);
        let mut unknown = std::collections::BTreeSet::new();
        // Sections by their tag, in order of first use, and the order
        // they were shown in.
        let mut sections: Vec<(String, Vec<opal_model::Slide>)> = Vec::new();
        let mut order = Vec::new();
        for slide in self.data {
            let text = string(slide.get("raw_slide"));
            if text.is_empty() {
                continue;
            }
            let slides = crate::openlp_lyrics::slides(&text, &mut unknown);
            let tag = if song {
                string(slide.get("verseTag")).to_lowercase()
            } else {
                String::new()
            };
            let tag = if tag.is_empty() {
                if song { "v1" } else { "slides" }.to_owned()
            } else {
                tag
            };
            match sections.iter_mut().find(|(name, _)| *name == tag) {
                // Shown again: the same section, unless its words differ
                // (then it is part of it, shown as a further slide).
                Some((_, existing)) if existing.starts_with(&slides) => {}
                Some((_, existing)) if order.last() == Some(&tag) => existing.extend(slides),
                Some(_) => {}
                None => sections.push((tag.clone(), slides)),
            }
            if order.last() != Some(&tag) {
                order.push(tag);
            }
        }
        if sections.is_empty() {
            return Err(SkipReason::NotInLibrary {});
        }
        let repeats = order.len() > sections.len();
        for (tag, slides) in sections {
            let (section_type, number) =
                section_code(&tag).unwrap_or((opal_model::SectionType::Other, None));
            let name = if song {
                format!(
                    "{}{}",
                    type_letter(&section_type),
                    number.clone().unwrap_or_default()
                )
            } else {
                tag
            };
            draft.add_section(DraftSection {
                name,
                section_type,
                number,
                label: (!song).then(String::new),
                slides,
            });
        }
        if song && repeats {
            draft.order = Some(order);
        }
        for tag in unknown {
            draft.warn(None, Notice::UnknownFormattingTag { tag });
        }
        let mut made = ImportOutput::default();
        draft.finish(
            importer,
            self.place.format,
            self.place.source,
            None,
            &mut made,
        );
        let skipped = made.skipped.pop();
        match self.adopt(made, catalogue, out) {
            Some((id, title)) => Ok(Made {
                entries: vec![item_entry(id, &title)],
            }),
            None => Err(skipped.map_or(SkipReason::NotInLibrary {}, |s| s.reason)),
        }
    }

    fn bible(
        &self,
        importer: &mut Importer,
        catalogue: &mut Catalogue,
        out: &mut ImportOutput,
    ) -> Result<Made, SkipReason> {
        let lower = self.title.to_lowercase();
        for (id, name, abbreviation) in catalogue.bibles.iter().rev() {
            for label in [abbreviation, name] {
                let label = label.trim().to_lowercase();
                if label.is_empty() {
                    continue;
                }
                // "John 3:16-18 KJV", "John 3:16-18 (KJV)", "John 3:16-18, KJV".
                let rest = lower
                    .strip_suffix(&label)
                    .or_else(|| lower.strip_suffix(&format!("({label})")));
                let Some(rest) = rest else { continue };
                let reference = self.title[..rest.len()]
                    .trim()
                    .trim_end_matches([',', '(', '-'])
                    .trim();
                if !reference.is_empty() && opal_bible::reference::parse(reference).is_ok() {
                    return Ok(Made {
                        entries: vec![json!({
                            "type": "passage",
                            "passage": {"bible": id, "reference": reference},
                            "title": reference,
                        })],
                    });
                }
            }
        }
        self.warn(
            out,
            Notice::PassageAsSlides {
                title: self.title.to_owned(),
            },
        );
        if let Some(found) = catalogue.titled(&Kind::Slides, self.title) {
            return Ok(Made {
                entries: vec![item_entry(found.id, &found.title)],
            });
        }
        self.slides_item(importer, DraftKind::Slides, catalogue, out)
    }

    /// The file a slide or the header names, from the service file or where
    /// it was on disk.
    fn find(
        &self,
        archive: &mut Archive,
        slide: &Value,
        section: &str,
    ) -> Result<ImportAsset, SkipReason> {
        let (stored_path, title) = match slide {
            Value::String(name) => (String::new(), name.clone()),
            _ => (string(slide.get("path")), string(slide.get("title"))),
        };
        let extension = Path::new(&title)
            .extension()
            .map_or_default(|e| e.to_string_lossy().into_owned());
        let with_extension = |hash: String| {
            if hash.is_empty() {
                String::new()
            } else if extension.is_empty() {
                hash
            } else {
                format!("{hash}.{extension}")
            }
        };
        let names = [
            string(self.header.get("stored_filename")),
            with_extension(string(slide.get("file_hash"))),
            with_extension(string(self.header.get("sha256_file_hash"))),
            title.clone(),
            stored_path.clone(),
        ];
        let shown = if title.is_empty() {
            stored_path.clone()
        } else {
            title.clone()
        };
        if let Some((bytes, _)) = archive.file(&names) {
            let name = if title.is_empty() {
                crate::openlp_files::last_part(&stored_path).to_owned()
            } else {
                title.clone()
            };
            let extension = Path::new(&name)
                .extension()
                .map_or_default(|e| e.to_string_lossy().to_ascii_lowercase());
            return Ok(ImportAsset::from_bytes(bytes, &extension, name));
        }
        if not_a_file(&stored_path) {
            return Err(SkipReason::NotAFile { path: stored_path });
        }
        // Not in the zip (a lite service): where the file was.
        let stored = crate::openlp::stored_path(&stored_path);
        let mut candidates = vec![stored.clone()];
        if !title.is_empty() {
            candidates.push(stored.join(&title));
            if let Some(folder) = self.place.folder {
                candidates.push(folder.join(&title));
            }
        }
        for candidate in &candidates {
            let found = if candidate.is_file() {
                Some(candidate.clone())
            } else {
                self.place
                    .data
                    .and_then(|data| find_file(candidate, data, section))
            };
            if let Some(found) = found {
                return ImportAsset::from_file(&found, file_name(&found)).map_err(|e| {
                    SkipReason::Unreadable {
                        problem: e.to_string(),
                    }
                });
            }
        }
        Err(SkipReason::FileMissing { path: shown })
    }

    /// The media or presentation item for a file: one with the same file
    /// already, or a new one.
    fn file_item(
        &self,
        importer: &mut Importer,
        asset: ImportAsset,
        kind: &Kind,
        catalogue: &mut Catalogue,
        out: &mut ImportOutput,
    ) -> Result<(ItemId, String), SkipReason> {
        if let Some(found) = catalogue.with_asset(kind, asset.asset_ref().as_str()) {
            return Ok((found.id, found.title.clone()));
        }
        let path = PathBuf::from(&asset.name);
        let json = if *kind == Kind::Presentation {
            presentation_item(importer, &asset, &path, self.place.format, None)
        } else {
            media_item(importer, &asset, &path, self.place.format, None)
        }
        .ok_or(SkipReason::UnknownFormat {})?;
        let item = item_from(&json).map_err(|problem| SkipReason::InvalidItem { problem })?;
        let mut made = ImportOutput::default();
        finish(item, self.place.source, Vec::new(), &mut made)?;
        made.add_asset(asset);
        self.adopt(made, catalogue, out)
            .ok_or(SkipReason::UnknownFormat {})
    }

    fn images(
        &self,
        importer: &mut Importer,
        archive: &mut Archive,
        catalogue: &mut Catalogue,
        out: &mut ImportOutput,
    ) -> Result<Made, SkipReason> {
        let mut entries = Vec::new();
        let mut first_problem = None;
        for slide in self.data {
            let made = self
                .find(archive, slide, "images")
                .and_then(|asset| self.file_item(importer, asset, &Kind::Media, catalogue, out));
            match made {
                Ok((id, title)) => entries.push(item_entry(id, &title)),
                Err(reason) => {
                    let name = match slide {
                        Value::String(name) => name.clone(),
                        _ => string(slide.get("title")),
                    };
                    out.skipped.push(Skipped {
                        source: self.place.source.to_owned(),
                        item: Some(if name.is_empty() {
                            self.title.to_owned()
                        } else {
                            name
                        }),
                        reason: reason.clone(),
                    });
                    first_problem.get_or_insert(reason);
                }
            }
        }
        if entries.len() > 1 {
            self.warn(
                out,
                Notice::ServiceItemSplit {
                    title: self.title.to_owned(),
                    count: u64::try_from(entries.len()).unwrap_or(u64::MAX),
                },
            );
        }
        if entries.is_empty() {
            // Each picture is listed already.
            return Err(first_problem.unwrap_or(SkipReason::NoContent {}));
        }
        Ok(Made { entries })
    }

    fn file(
        &self,
        importer: &mut Importer,
        archive: &mut Archive,
        catalogue: &mut Catalogue,
        kind: &Kind,
        out: &mut ImportOutput,
    ) -> Result<Made, SkipReason> {
        let slide = self.data.first().cloned().unwrap_or(Value::Null);
        let section = if *kind == Kind::Presentation {
            "presentations"
        } else {
            "media"
        };
        let asset = self.find(archive, &slide, section)?;
        let (id, title) = self.file_item(importer, asset, kind, catalogue, out)?;
        let mut entry = item_entry(id, &title);
        if *kind == Kind::Media {
            // Seconds, or milliseconds in some versions (then the length
            // is far longer than any service's).
            let seconds = |name: &str| self.header.get(name).and_then(Value::as_f64);
            let scale = if seconds("media_length").is_some_and(|l| l > 36_000.0) {
                1000.0
            } else {
                1.0
            };
            let start = seconds("start_time")
                .map(|s| s / scale)
                .filter(|s| *s > 0.0);
            let end = seconds("end_time").map(|s| s / scale).filter(|s| *s > 0.0);
            if let Some(start) = start {
                entry["start"] = json!(start);
            }
            if let Some(end) = end.filter(|e| start.is_none_or(|s| *e > s)) {
                entry["end"] = json!(end);
            }
        }
        Ok(Made {
            entries: vec![entry],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_in_names() {
        assert_eq!(
            date_and_time("Service 2026-11-29 09-30"),
            (Some("2026-11-29".into()), Some("09:30".into()))
        );
        assert_eq!(
            date_and_time("2026-02-01"),
            (Some("2026-02-01".into()), None)
        );
        assert_eq!(date_and_time("Easter"), (None, None));
        assert_eq!(date_and_time("2026-13-01"), (None, None));
    }

    #[test]
    fn keys_ignore_case_and_punctuation() {
        assert_eq!(key("Holy, Holy, Holy!"), "holyholyholy");
    }
}
