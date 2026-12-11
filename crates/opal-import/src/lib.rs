//! Importers for other presentation programs and song formats.
//!
//! Each format is a module that turns source files into `opal-model` items
//! plus a report of what it changed or left out:
//!
//! - [`openlyrics`]: OpenLyrics XML (0.8, 0.9 and later; both chord styles).
//! - [`chordpro`]: ChordPro and the common dialects around it.
//! - [`songselect`]: CCLI SongSelect's plain-text export and `.usr` files.
//! - [`opensong`]: OpenSong song files.
//! - [`songshowplus`]: SongShow Plus song files.
//! - [`easyworship`]: EasyWorship 6 and 7 song databases and service files.
//! - [`openlp`]: an OpenLP data folder: songs, custom slides, themes (as
//!   themes), Bibles, images, media, presentations and service files.
//! - [`openlp_service`]: an OpenLP service file (`.osz`), on its own.
//!
//! [`openlyrics_export`] writes songs back out as OpenLyrics 0.9.
//!
//! [`Importer::import_path`] detects the format of a file or folder and
//! imports it. Nothing here panics on bad input, and one bad song never stops
//! the rest: it is listed in [`ImportOutput::skipped`] instead. Warnings carry
//! Fluent messages (`i18n/en-AU/import.ftl`). Output is the same for the same
//! input except item ids, which come from an [`Ids`] source that tests can
//! make deterministic.
//!
//! Where a source field has no place in the item format it is kept as
//! metadata under the `opal.import` namespace (see
//! `docs/format/importers.md` and [`meta`]).
//!
//! ```
//! use opal_import::{Ids, Importer, TextFormat};
//!
//! let mut importer = Importer::new(Ids::sequential());
//! let out = importer.import_bytes(
//!     TextFormat::ChordPro,
//!     b"{title: Holy, Holy, Holy}\n{start_of_verse}\n[D]Holy, holy, [Bm]holy\n{end_of_verse}\n",
//!     "holy.cho",
//! );
//! assert_eq!(out.items[0].item.title, "Holy, Holy, Holy");
//! ```

pub mod chordpro;
pub mod copied;
mod decode;
pub mod document;
mod draft;
pub mod easyworship;
mod inline;
pub mod meta;
mod notice;
pub mod openlp;
mod openlp_files;
mod openlp_lyrics;
pub mod openlp_service;
mod openlp_theme;
pub mod openlyrics;
pub mod openlyrics_export;
pub mod opensong;
pub mod plain;
mod rtf;
pub mod songselect;
pub mod songshowplus;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use opal_model::{AssetRef, Item, ItemId, Kind};

pub use notice::{ImportError, ImportWarning, Message, Notice, SkipReason, Skipped};

/// What an import produced.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct ImportOutput {
    /// The items, in source order.
    pub items: Vec<ImportedItem>,
    /// Files the items use (and other files worth keeping), each once.
    pub assets: Vec<ImportAsset>,
    /// What was changed, guessed or left out.
    pub warnings: Vec<ImportWarning>,
    /// What could not be imported at all.
    pub skipped: Vec<Skipped>,
    /// Bibles, to add to the library's Bibles.
    pub bibles: Vec<ImportedBible>,
}

impl ImportOutput {
    /// Adds another import's results after these.
    pub fn extend(&mut self, other: Self) {
        self.items.extend(other.items);
        for asset in other.assets {
            self.add_asset(asset);
        }
        self.warnings.extend(other.warnings);
        self.skipped.extend(other.skipped);
        self.bibles.extend(other.bibles);
    }

    /// How many items of each kind there are, by kind name (`song`,
    /// `theme`…), with `bible` for the Bibles.
    #[must_use]
    pub fn counts(&self) -> BTreeMap<String, usize> {
        let mut counts = BTreeMap::new();
        for imported in &self.items {
            *counts
                .entry(imported.item.kind().as_str().to_owned())
                .or_default() += 1;
        }
        if !self.bibles.is_empty() {
            counts.insert("bible".to_owned(), self.bibles.len());
        }
        counts
    }

    /// What a data folder held that was not imported at all, by what
    /// it is (`alerts`, `song-usage`…), from the
    /// [`Notice::NotImported`] warnings.
    #[must_use]
    pub fn not_imported(&self) -> BTreeMap<String, u64> {
        let mut left = BTreeMap::new();
        for warning in &self.warnings {
            if let Message::Import(Notice::NotImported { what, count }) = &warning.message {
                *left.entry(what.clone()).or_default() += count;
            }
        }
        left
    }

    /// Adds an asset unless one with the same hash is already there.
    pub fn add_asset(&mut self, asset: ImportAsset) {
        if !self.assets.iter().any(|a| a.hash == asset.hash) {
            self.assets.push(asset);
        }
    }
}

/// An imported item and where it came from.
#[derive(Debug, Clone, PartialEq)]
pub struct ImportedItem {
    /// The item, valid by `opal_model::validate::validate_item` (warnings
    /// aside).
    pub item: Item,
    /// The file, or the record in a database (`songs.sqlite#12`).
    pub source: String,
}

/// A file to keep in the library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportAsset {
    /// The BLAKE3 hash of the bytes, as 64 lowercase hex digits.
    pub hash: String,
    /// The extension to store it with, lowercase without the dot, such as
    /// `mp3`. Empty when the source had none.
    pub extension: String,
    /// The original file name or label, for people.
    pub name: String,
    /// Where the bytes are.
    pub data: AssetData,
}

impl ImportAsset {
    /// The name to keep it under in a library: its original name, with
    /// its extension added if the name lacks it.
    #[must_use]
    pub fn file_name(&self) -> String {
        let name = self
            .name
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or_default()
            .trim();
        let name = if name.is_empty() { "file" } else { name };
        let has_extension = name
            .rsplit_once('.')
            .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case(&self.extension));
        if self.extension.is_empty() || has_extension {
            name.to_owned()
        } else {
            format!("{name}.{}", self.extension)
        }
    }

    /// The reference items use for it.
    #[must_use]
    pub fn asset_ref(&self) -> AssetRef {
        AssetRef::blake3(&self.hash)
    }

    /// Reads and hashes a file.
    pub fn from_file(path: &Path, name: impl Into<String>) -> std::io::Result<Self> {
        let mut hasher = blake3::Hasher::new();
        hasher.update_reader(std::fs::File::open(path)?)?;
        Ok(Self {
            hash: hasher.finalize().to_hex().to_string(),
            extension: extension_of(path),
            name: name.into(),
            data: AssetData::Path(path.to_owned()),
        })
    }

    /// Hashes bytes held in memory.
    #[must_use]
    pub fn from_bytes(bytes: Vec<u8>, extension: &str, name: impl Into<String>) -> Self {
        Self {
            hash: blake3::hash(&bytes).to_hex().to_string(),
            extension: extension.to_ascii_lowercase(),
            name: name.into(),
            data: AssetData::Bytes(bytes),
        }
    }
}

/// A Bible read from a data folder.
#[derive(Debug, Clone, PartialEq)]
pub struct ImportedBible {
    /// The Bible, named as its source names it.
    pub bible: opal_bible::Bible,
    /// The file it came from.
    pub source: String,
    /// The id service entries in this import use for it (in
    /// `passage.bible`): the id the library would give it, which the
    /// caller changes in those entries if the library gives it another.
    pub id: String,
}

impl ImportedBible {
    /// The id a library names a Bible by: its abbreviation (or else its
    /// name) as a slug, as `opal-library` does.
    #[must_use]
    pub fn id_for(bible: &opal_bible::Bible) -> String {
        let base = opal_model::slug::slug(if bible.info.abbreviation.is_empty() {
            &bible.info.name
        } else {
            &bible.info.abbreviation
        });
        if base.is_empty() {
            "bible".to_owned()
        } else {
            base
        }
    }
}

/// Items and Bibles the library already has, so that imported services can
/// use them rather than bringing in copies. Given with
/// [`Importer::with_library`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LibraryContext {
    /// The library's items (songs, slides, themes, media and
    /// presentations are used).
    pub items: Vec<KnownItem>,
    /// The library's Bibles.
    pub bibles: Vec<KnownBible>,
}

/// An item the library has.
#[derive(Debug, Clone, PartialEq)]
pub struct KnownItem {
    /// Its id.
    pub id: ItemId,
    /// Its kind.
    pub kind: Kind,
    /// Its title.
    pub title: String,
    /// A song's authors' names.
    pub authors: Vec<String>,
    /// A song's CCLI number.
    pub ccli: Option<String>,
    /// The assets it uses (`blake3:…`), to find a picture or file again.
    pub assets: Vec<AssetRef>,
}

impl KnownItem {
    /// What the library knows about `item`.
    #[must_use]
    pub fn of(item: &Item) -> Self {
        let (authors, ccli) = match &item.body {
            opal_model::Body::Song { core, .. } => (
                core.authors.iter().map(|a| a.name.clone()).collect(),
                core.ccli.clone(),
            ),
            _ => (Vec::new(), None),
        };
        Self {
            id: item.id,
            kind: item.kind(),
            title: item.title.clone(),
            authors,
            ccli,
            assets: item.asset_refs(),
        }
    }
}

/// A Bible the library has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownBible {
    /// Its id (its file's name in `bibles/`).
    pub id: String,
    /// Its name, such as "World English Bible".
    pub name: String,
    /// Its abbreviation, such as "WEB".
    pub abbreviation: String,
}

/// Where an asset's bytes are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AssetData {
    /// In a file, to be copied.
    Path(PathBuf),
    /// In memory.
    Bytes(Vec<u8>),
}

fn extension_of(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .map_or_default(str::to_ascii_lowercase)
}

/// Where new item ids come from.
#[derive(Debug, Clone)]
pub struct Ids(IdSource);

#[derive(Debug, Clone)]
enum IdSource {
    Random,
    Sequential(u64),
}

impl Ids {
    /// New `UUIDv7` ids ([`ItemId::generate`]).
    #[must_use]
    pub const fn random() -> Self {
        Self(IdSource::Random)
    }

    /// Ids counting up from `00000000-0000-7000-8000-000000000001`, for
    /// tests and reproducible output.
    #[must_use]
    pub const fn sequential() -> Self {
        Self(IdSource::Sequential(0))
    }

    /// The next id.
    pub fn next_id(&mut self) -> ItemId {
        match &mut self.0 {
            IdSource::Random => ItemId::generate(),
            IdSource::Sequential(n) => {
                *n += 1;
                // Version 7 and the RFC 4122 variant, with the counter in
                // the low 48 bits.
                let text = format!("00000000-0000-7000-8000-{:012x}", *n & 0xffff_ffff_ffff);
                ItemId::parse(&text).unwrap_or_else(|_| ItemId::generate())
            }
        }
    }
}

/// A format that comes as a single file (or bytes).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextFormat {
    /// OpenLyrics XML.
    OpenLyrics,
    /// ChordPro.
    ChordPro,
    /// SongSelect's plain-text export.
    SongSelectText,
    /// SongSelect's older `.usr` file.
    SongSelectUsr,
    /// An OpenSong song file.
    OpenSong,
    /// Plain lyrics: empty lines between slides, headings for sections.
    Plain,
    /// A SongShow Plus song file (`.sbsong`).
    SongShowPlus,
    /// An EasyWorship 6 or 7 service file (`.ewsx`).
    EasyWorshipService,
    /// An OpenLP service file (`.osz`, `.oszl`).
    OpenLpService,
    /// An OpenLP theme file (`.otz`): one theme, which becomes an Opal theme.
    OpenLpTheme,
}

/// A format Opal can import.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Format {
    /// A single file.
    File(TextFormat),
    /// An OpenLP data folder.
    OpenLp,
    /// An EasyWorship 6 or 7 song database folder.
    EasyWorship,
}

impl Format {
    /// Every format, for help text and `--format`.
    pub const ALL: [Self; 12] = [
        Self::File(TextFormat::OpenLyrics),
        Self::File(TextFormat::ChordPro),
        Self::File(TextFormat::SongSelectText),
        Self::File(TextFormat::SongSelectUsr),
        Self::File(TextFormat::OpenSong),
        Self::File(TextFormat::Plain),
        Self::File(TextFormat::SongShowPlus),
        Self::File(TextFormat::EasyWorshipService),
        Self::File(TextFormat::OpenLpService),
        Self::File(TextFormat::OpenLpTheme),
        Self::OpenLp,
        Self::EasyWorship,
    ];

    /// The format's short name: `openlyrics`, `chordpro`, `songselect-text`,
    /// `songselect-usr`, `opensong`, `plain-text`, `songshowplus`,
    /// `easyworship-service`, `openlp-service`,
    /// `openlp-theme`, `openlp` or
    /// `easyworship`. Also the value of the `opal.import:source` metadata.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::File(TextFormat::OpenLyrics) => "openlyrics",
            Self::File(TextFormat::ChordPro) => "chordpro",
            Self::File(TextFormat::SongSelectText) => "songselect-text",
            Self::File(TextFormat::SongSelectUsr) => "songselect-usr",
            Self::File(TextFormat::OpenSong) => "opensong",
            Self::File(TextFormat::Plain) => "plain-text",
            Self::File(TextFormat::SongShowPlus) => "songshowplus",
            Self::File(TextFormat::EasyWorshipService) => "easyworship-service",
            Self::File(TextFormat::OpenLpService) => "openlp-service",
            Self::File(TextFormat::OpenLpTheme) => "openlp-theme",
            Self::OpenLp => "openlp",
            Self::EasyWorship => "easyworship",
        }
    }

    /// The format with this [`name`](Self::name).
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.name() == name)
    }

    /// The format of a file or data folder, if Opal can import it.
    #[must_use]
    pub fn detect(path: &Path) -> Option<Self> {
        if path.is_dir() {
            if openlp::detect(path) {
                return Some(Self::OpenLp);
            }
            if easyworship::detect_folder(path) {
                return Some(Self::EasyWorship);
            }
            return None;
        }
        if easyworship::detect_folder(path) {
            return Some(Self::EasyWorship);
        }
        let head = read_head(path)?;
        detect_text(&extension_of(path), &head).map(Self::File)
    }
}

/// The format of a file from its extension and first bytes.
#[must_use]
pub fn detect_text(extension: &str, head: &[u8]) -> Option<TextFormat> {
    if songshowplus::detect(extension, head) {
        return Some(TextFormat::SongShowPlus);
    }
    if easyworship::detect_service(extension, head) {
        return Some(TextFormat::EasyWorshipService);
    }
    if openlp_theme::detect(extension, head) {
        return Some(TextFormat::OpenLpTheme);
    }
    if openlp_service::detect(extension, head) {
        return Some(TextFormat::OpenLpService);
    }
    let text = decode::decode(head).text;
    let lower = text.to_ascii_lowercase();
    if openlyrics::detect(&lower) {
        return Some(TextFormat::OpenLyrics);
    }
    if opensong::detect(&lower) {
        return Some(TextFormat::OpenSong);
    }
    if songselect::detect_usr(extension, &lower) {
        return Some(TextFormat::SongSelectUsr);
    }
    if songselect::detect_text(extension, &lower) {
        return Some(TextFormat::SongSelectText);
    }
    if chordpro::detect(extension, &lower) {
        return Some(TextFormat::ChordPro);
    }
    // Plain lyrics are only read from pasted text (`detect_pasted`): any
    // other text file in a folder is not taken for a song.
    None
}

/// The format of pasted text: OpenLyrics, a SongSelect export, ChordPro
/// with directives, or else plain lyrics.
#[must_use]
pub fn detect_pasted(text: &str) -> TextFormat {
    let lower = text.to_ascii_lowercase();
    if openlyrics::detect(&lower) {
        TextFormat::OpenLyrics
    } else if songselect::detect_text("txt", &lower) {
        TextFormat::SongSelectText
    } else if text.lines().any(|line| {
        let line = line.trim();
        line.starts_with('{') && line.ends_with('}')
    }) {
        TextFormat::ChordPro
    } else {
        TextFormat::Plain
    }
}

fn read_head(path: &Path) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut head = Vec::with_capacity(8192);
    std::fs::File::open(path)
        .ok()?
        .take(8192)
        .read_to_end(&mut head)
        .ok()?;
    Some(head)
}

/// Told how far an import has got (`done` of `total` things read), and
/// answers whether to go on.
#[derive(Clone)]
pub struct Progress(std::sync::Arc<dyn Fn(usize, usize) -> bool + Send + Sync>);

impl Progress {
    /// Progress that calls `report(done, total)`, stopping the import when
    /// it returns false.
    pub fn new(report: impl Fn(usize, usize) -> bool + Send + Sync + 'static) -> Self {
        Self(std::sync::Arc::new(report))
    }
}

impl std::fmt::Debug for Progress {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Progress")
    }
}

/// Runs imports, handing out item ids.
#[derive(Debug, Clone)]
pub struct Importer {
    ids: Ids,
    library: LibraryContext,
    progress: Option<Progress>,
}

impl Importer {
    /// An importer that takes ids from `ids`.
    #[must_use]
    pub fn new(ids: Ids) -> Self {
        Self {
            ids,
            library: LibraryContext::default(),
            progress: None,
        }
    }

    /// The same importer, saying how far it has got as it reads, and
    /// stopping when `progress` says to.
    #[must_use]
    pub fn with_progress(mut self, progress: Progress) -> Self {
        self.progress = Some(progress);
        self
    }

    /// Says `done` of `total` things have been read; an error when the
    /// import is to stop.
    pub(crate) fn tick(&self, done: usize, total: usize) -> Result<(), ImportError> {
        match &self.progress {
            Some(progress) if !(progress.0)(done, total) => Err(ImportError::Stopped),
            _ => Ok(()),
        }
    }

    /// The same importer, matching services' songs and files with what
    /// `library` already has.
    #[must_use]
    pub fn with_library(mut self, library: LibraryContext) -> Self {
        self.library = library;
        self
    }

    /// What the library already has.
    pub(crate) const fn library(&self) -> &LibraryContext {
        &self.library
    }

    /// The next item id.
    pub(crate) fn next_id(&mut self) -> ItemId {
        self.ids.next_id()
    }

    /// Imports a file, a data folder, or every file Opal recognises in a
    /// folder (recursively, in name order).
    pub fn import_path(&mut self, path: &Path) -> Result<ImportOutput, ImportError> {
        if let Some(format) = Format::detect(path) {
            return self.import_as(format, path);
        }
        if path.is_dir() {
            return self.import_folder(path);
        }
        if !path.exists() {
            return Err(ImportError::Unreadable {
                path: path.display().to_string(),
                problem: std::io::Error::from(std::io::ErrorKind::NotFound).to_string(),
            });
        }
        Err(ImportError::UnknownFormat {
            path: path.display().to_string(),
        })
    }

    /// Imports a file or data folder as `format`. A folder chosen as
    /// another app's data folder that isn't one is a
    /// [`ImportError::WrongFolder`].
    pub fn import_as(&mut self, format: Format, path: &Path) -> Result<ImportOutput, ImportError> {
        match format {
            Format::OpenLp if !openlp::detect(path) => Err(ImportError::WrongFolder {
                path: path.display().to_string(),
                format: Format::OpenLp.name(),
            }),
            Format::OpenLp => openlp::import_folder(self, path),
            Format::EasyWorship => easyworship::import_folder(self, path),
            Format::File(text) => {
                let bytes = std::fs::read(path).map_err(|e| ImportError::Unreadable {
                    path: path.display().to_string(),
                    problem: e.to_string(),
                })?;
                Ok(self.import_bytes(text, &bytes, &path.display().to_string()))
            }
        }
    }

    /// Imports a file's contents. `source` names it in the report (and,
    /// for a service file, where its files were if they are not in it).
    pub fn import_bytes(&mut self, format: TextFormat, bytes: &[u8], source: &str) -> ImportOutput {
        match format {
            TextFormat::OpenLyrics => openlyrics::import(self, bytes, source),
            TextFormat::ChordPro => chordpro::import(self, bytes, source),
            TextFormat::SongSelectText => songselect::import_text(self, bytes, source),
            TextFormat::SongSelectUsr => songselect::import_usr(self, bytes, source),
            TextFormat::OpenSong => opensong::import(self, bytes, source),
            TextFormat::Plain => plain::import(self, bytes, source),
            TextFormat::SongShowPlus => songshowplus::import(self, bytes, source),
            TextFormat::EasyWorshipService => easyworship::import_service(self, bytes, source),
            TextFormat::OpenLpService => openlp_service::import(self, bytes, source),
            TextFormat::OpenLpTheme => openlp_theme::import_file(self, bytes, source),
        }
    }

    fn import_folder(&mut self, folder: &Path) -> Result<ImportOutput, ImportError> {
        let mut files = Vec::new();
        collect_files(folder, &mut files).map_err(|e| ImportError::Unreadable {
            path: folder.display().to_string(),
            problem: e.to_string(),
        })?;
        files.sort();
        let mut out = ImportOutput::default();
        let total = files.len();
        for (done, file) in files.into_iter().enumerate() {
            self.tick(done, total)?;
            match Format::detect(&file) {
                Some(format) => match self.import_as(format, &file) {
                    Ok(one) => out.extend(one),
                    Err(ImportError::Stopped) => return Err(ImportError::Stopped),
                    Err(error) => out.skipped.push(Skipped {
                        source: file.display().to_string(),
                        item: None,
                        reason: SkipReason::Unreadable {
                            problem: error.to_string(),
                        },
                    }),
                },
                None => out.skipped.push(Skipped {
                    source: file.display().to_string(),
                    item: None,
                    reason: SkipReason::UnknownFormat {},
                }),
            }
        }
        Ok(out)
    }
}

/// Whether importing `path` uses what the library has
/// ([`Importer::with_library`]): it is a service file, or a data folder
/// holding service files.
#[must_use]
pub fn uses_library(path: &Path) -> bool {
    match Format::detect(path) {
        Some(Format::File(TextFormat::OpenLpService)) => true,
        Some(Format::OpenLp) => openlp::data_folder(path)
            .is_some_and(|data| !openlp_service::files_in(&data).is_empty()),
        _ => false,
    }
}

impl Default for Importer {
    fn default() -> Self {
        Self::new(Ids::random())
    }
}

/// Files under `folder`, skipping hidden ones. A data folder inside is
/// imported as a whole, not file by file.
fn collect_files(folder: &Path, files: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(folder)? {
        let path = entry?.path();
        let hidden = path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with('.'));
        if hidden {
            continue;
        }
        if path.is_dir() {
            if Format::detect(&path).is_some() {
                files.push(path);
            } else {
                collect_files(&path, files)?;
            }
        } else {
            files.push(path);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sequential_ids_are_valid_v7() {
        let mut ids = Ids::sequential();
        let first = ids.next_id();
        assert_eq!(first.to_string(), "00000000-0000-7000-8000-000000000001");
        assert_eq!(first.as_uuid().get_version_num(), 7);
        assert_eq!(
            ids.next_id().to_string(),
            "00000000-0000-7000-8000-000000000002"
        );
    }

    #[test]
    fn format_names_round_trip() {
        for format in Format::ALL {
            assert_eq!(Format::from_name(format.name()), Some(format));
        }
    }

    #[test]
    fn detects_text_formats() {
        let cases: [(&str, &[u8], Option<TextFormat>); 6] = [
            (
                "xml",
                b"<?xml version='1.0'?><song xmlns=\"http://openlyrics.info/namespace/2009/song\">",
                Some(TextFormat::OpenLyrics),
            ),
            ("cho", b"{title: x}", Some(TextFormat::ChordPro)),
            ("txt", b"{t: x}\n[G]la", Some(TextFormat::ChordPro)),
            (
                "txt",
                b"Song\n\nVerse 1\nla\n\nCCLI Song # 123\n",
                Some(TextFormat::SongSelectText),
            ),
            (
                "usr",
                b"[File]\nType=SongSelect Import File\n",
                Some(TextFormat::SongSelectUsr),
            ),
            ("txt", b"just some words", None),
        ];
        for (ext, head, expected) in cases {
            assert_eq!(
                detect_text(ext, head),
                expected,
                "{}",
                String::from_utf8_lossy(head)
            );
        }
    }
}
