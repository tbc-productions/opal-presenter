//! `.opal-pack` files: items with everything they use, in one zip file to
//! send to someone else; and `.opal-service` files, a service the same way.
//!
//! ```text
//! manifest.json         {"format": "opal-pack", "version": 1, "items": [...]}
//! items/<id>.opal       each item, in canonical form
//! assets/<hash>.<ext>   only the assets the items use
//! ```
//!
//! A service file is the same, with `"format": "opal-service"`, the
//! service first among its items, and `"media": false` when it was saved
//! without its pictures, videos (a theme's or an item's background too)
//! and presentation files. `"library"` is the library it was saved from,
//! and `"defaultThemes"` that library's themes that show in it because
//! nothing nearer chooses one; another library uses them in place of its
//! own.
//!
//! Exporting follows references: the styles an item's runs use (and those
//! it keeps snapshots of), its theme, a service's items and themes, and
//! every asset, so the pack looks the same in another library. A service's
//! Bible passages carry the words they show in the service itself
//! (`carried`), never whole Bibles. Importing de-duplicates
//! assets by hash and
//! asks what to do about items whose id the library already has and styles
//! whose name it already uses. Packs come from other people, so the reader
//! refuses absolute and parent-relative paths, duplicate entries, too many
//! entries and archives that expand past a size limit, and checks every
//! asset against the hash in its name.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::File;
use std::io::{self, Read, Seek, Write};
use std::path::Path;

use opal_model::media::MediaType;
use opal_model::style::{MarkSet, StyleDefinition, refresh_style_fallbacks};
use opal_model::theme::{LibraryThemes, ThemeLevel, ThemeRule, ThemeSource};
use opal_model::validate::validate_item_in;
use opal_model::{AssetRef, Body, Issue, Item, ItemId, Kind, Line, LyricContent};
use serde::{Deserialize, Serialize};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::assets::clean_extension;
use crate::error::LibraryError;
use crate::fsio::{self, rfc3339_utc};
use crate::library::{Library, Outcome};

/// The `format` of a pack's manifest.
pub const PACK_FORMAT: &str = "opal-pack";
/// The `format` of a service file's manifest.
pub const SERVICE_FORMAT: &str = "opal-service";
/// The manifest field saying whether a service file holds its media.
const MEDIA_KEY: &str = "media";
/// The manifest field with the id of the library a service was saved from.
const LIBRARY_KEY: &str = "library";
/// The manifest field with that library's themes the service relies on.
const DEFAULT_THEMES_KEY: &str = "defaultThemes";
/// The pack format version this version of Opal writes.
pub const PACK_VERSION: u32 = 1;
const MANIFEST: &str = "manifest.json";

/// How big a pack may be, to refuse archives built to fill the memory or
/// the disk. Its files (pictures, videos and so on) may be any size that
/// the library's disk has room for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PackLimits {
    /// The most the manifest and items, which are read into memory, may
    /// expand to together, in bytes.
    pub total: u64,
    /// The most one item file may be, in bytes.
    pub item: u64,
    /// The most entries the archive may have.
    pub entries: usize,
    /// The room for what is imported, in bytes; what the library's disk
    /// has free when `None`.
    pub space: Option<u64>,
}

impl Default for PackLimits {
    fn default() -> Self {
        Self {
            total: 4 * 1024 * 1024 * 1024,
            item: 16 * 1024 * 1024,
            entries: 20_000,
            space: None,
        }
    }
}

/// Why a pack could not be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PackError {
    /// It is not a zip file, or is damaged.
    #[error("the file is not an Opal pack (or it is damaged): {0}")]
    NotAPack(String),
    /// The manifest is missing or not an Opal pack's.
    #[error("the pack's manifest is missing or not readable: {0}")]
    Manifest(String),
    /// The pack is from a newer version of Opal.
    #[error(
        "the pack uses format version {0}, which is newer than this version of Opal understands"
    )]
    TooNew(u32),
    /// An entry's name is absolute, leaves the pack, or is otherwise unsafe.
    #[error("the pack has an entry with an unsafe name: {0}")]
    UnsafeName(String),
    /// Two entries have the same name (ignoring case).
    #[error("the pack has more than one entry called {0}")]
    Duplicate(String),
    /// The pack has more entries, or expands to more bytes, than allowed.
    #[error("the pack is too big: {0}")]
    TooBig(String),
    /// An item in the pack cannot be read.
    #[error("{name} in the pack cannot be read: {problem}")]
    Item {
        /// The entry.
        name: String,
        /// Why.
        problem: String,
    },
    /// An asset's contents do not match the hash in its name.
    #[error("{0} in the pack does not match its hash")]
    Asset(String),
}

impl From<PackError> for LibraryError {
    fn from(error: PackError) -> Self {
        Self::Pack(error)
    }
}

/// The pack's `manifest.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PackManifest {
    /// Always `opal-pack`.
    pub format: String,
    /// The format version.
    pub version: u32,
    /// What the pack holds, in order: the items asked for first, then what
    /// they use.
    pub items: Vec<PackEntry>,
    /// Fields from newer versions, kept as they are.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

/// One item listed in a pack's manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackEntry {
    /// The item's id.
    pub id: ItemId,
    /// Its kind.
    pub kind: Kind,
    /// Its title.
    pub title: String,
}

/// What exporting wrote.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExportReport {
    /// How many items (asked for, and used by them).
    pub items: usize,
    /// How many assets.
    pub assets: usize,
    /// Assets an item lists that the library does not have (hashes).
    pub missing_assets: Vec<String>,
}

/// A pack opened for importing.
pub struct PackReader<R = File> {
    archive: ZipArchive<R>,
    /// The manifest.
    pub manifest: PackManifest,
    /// The items, in the manifest's order (then any it does not list).
    pub items: Vec<Item>,
    /// The archive entry of each asset, by hash.
    assets: BTreeMap<String, PackedAsset>,
    limits: PackLimits,
    /// Bytes of the manifest and items read so far, against `limits.total`.
    read: u64,
}

/// An asset in a pack.
#[derive(Debug, Clone)]
struct PackedAsset {
    /// Its entry in the archive.
    index: usize,
    extension: String,
    /// How big the archive says it is, in bytes. No more than this is read.
    size: u64,
}

impl<R> std::fmt::Debug for PackReader<R> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PackReader")
            .field("items", &self.items.len())
            .field("assets", &self.assets.len())
            .finish_non_exhaustive()
    }
}

/// Whether a name in a pack is safe: relative, `/`-separated, with no empty,
/// `.` or `..` parts, no drive letters, backslashes or control characters.
fn safe_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('/')
        && !name.contains('\\')
        && !name.chars().any(char::is_control)
        && !name
            .split('/')
            .next()
            .is_some_and(|first| first.contains(':'))
        && name
            .trim_end_matches('/')
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

/// An asset entry's hash and extension, from `assets/<hash>.<ext>`.
fn asset_name(name: &str) -> Option<(String, String)> {
    let file = name.strip_prefix("assets/")?;
    let (hash, extension) = file.split_once('.').unwrap_or((file, "bin"));
    AssetRef::blake3(hash)
        .hash()
        .filter(|valid| *valid == hash)
        .map(|_| (hash.to_owned(), clean_extension(Some(extension))))
}

impl PackReader<File> {
    /// Opens a pack and reads its manifest and items. Assets are read only
    /// when imported.
    pub fn open(path: &Path, limits: PackLimits) -> Result<Self, PackError> {
        let file = File::open(path).map_err(|error| PackError::NotAPack(error.to_string()))?;
        Self::read_from(file, limits)
    }
}

impl PackReader<io::Cursor<Vec<u8>>> {
    /// Reads a pack held in memory.
    pub fn from_bytes(bytes: Vec<u8>, limits: PackLimits) -> Result<Self, PackError> {
        Self::read_from(io::Cursor::new(bytes), limits)
    }
}

impl<R: Read + Seek> PackReader<R> {
    /// Reads a pack's manifest and items from anything seekable.
    #[allow(clippy::too_many_lines, reason = "one check after another, in order")]
    pub fn read_from(file: R, limits: PackLimits) -> Result<Self, PackError> {
        let mut archive =
            ZipArchive::new(file).map_err(|error| PackError::NotAPack(error.to_string()))?;
        if archive.len() > limits.entries {
            return Err(PackError::TooBig(format!(
                "{} entries (at most {})",
                archive.len(),
                limits.entries
            )));
        }
        let mut names = BTreeSet::new();
        let mut manifest_index = None;
        let mut item_indexes = Vec::new();
        let mut assets = BTreeMap::new();
        let mut declared = 0_u64;
        for index in 0..archive.len() {
            let entry = archive
                .by_index_raw(index)
                .map_err(|error| PackError::NotAPack(error.to_string()))?;
            let name = entry
                .name()
                .map_err(|error| PackError::NotAPack(error.to_string()))?
                .into_owned();
            if !safe_name(&name) {
                return Err(PackError::UnsafeName(name));
            }
            if !names.insert(name.to_lowercase()) {
                return Err(PackError::Duplicate(name));
            }
            let size = entry.size();
            if entry.is_dir() {
                continue;
            }
            if name == MANIFEST {
                manifest_index = Some(index);
                declared = declared.saturating_add(size);
            } else if name.starts_with("items/")
                && name
                    .rsplit_once('.')
                    .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("opal"))
            {
                item_indexes.push((index, name));
                declared = declared.saturating_add(size);
            } else if let Some((hash, extension)) = asset_name(&name) {
                assets.insert(
                    hash,
                    PackedAsset {
                        index,
                        extension,
                        size,
                    },
                );
            }
            // Anything else is from a newer version and is ignored.
        }
        if declared > limits.total {
            return Err(PackError::TooBig(format!(
                "its items expand to {declared} bytes (at most {})",
                limits.total
            )));
        }
        let mut reader = Self {
            archive,
            manifest: PackManifest {
                format: String::new(),
                version: 0,
                items: Vec::new(),
                extra: serde_json::Map::new(),
            },
            items: Vec::new(),
            assets,
            limits,
            read: 0,
        };
        let manifest_index = manifest_index
            .ok_or_else(|| PackError::Manifest("there is no manifest.json".into()))?;
        let bytes = reader.read_entry(manifest_index, 1024 * 1024)?;
        let manifest: PackManifest = serde_json::from_slice(&bytes)
            .map_err(|error| PackError::Manifest(error.to_string()))?;
        if manifest.format != PACK_FORMAT && manifest.format != SERVICE_FORMAT {
            return Err(PackError::Manifest(format!(
                "its format is {:?}, not {PACK_FORMAT} or {SERVICE_FORMAT}",
                manifest.format
            )));
        }
        if manifest.version > PACK_VERSION {
            return Err(PackError::TooNew(manifest.version));
        }
        let mut items = Vec::new();
        let mut seen = BTreeSet::new();
        for (index, name) in item_indexes {
            let bytes = reader.read_entry(index, reader.limits.item)?;
            let loaded = Item::from_slice(&bytes).map_err(|error| PackError::Item {
                name: name.clone(),
                problem: error.to_string(),
            })?;
            if loaded.is_read_only() {
                return Err(PackError::Item {
                    name,
                    problem: "it was made by a newer version of Opal".into(),
                });
            }
            if !seen.insert(loaded.item.id) {
                return Err(PackError::Duplicate(format!("item {}", loaded.item.id)));
            }
            items.push(loaded.item);
        }
        // The manifest's order: what was asked for first.
        let order: HashMap<ItemId, usize> = manifest
            .items
            .iter()
            .enumerate()
            .map(|(n, entry)| (entry.id, n))
            .collect();
        items.sort_by_key(|item| order.get(&item.id).copied().unwrap_or(usize::MAX));
        reader.manifest = manifest;
        reader.items = items;
        Ok(reader)
    }

    /// Reads a whole entry, at most `limit` bytes, counting against the
    /// pack's total.
    fn read_entry(&mut self, index: usize, limit: u64) -> Result<Vec<u8>, PackError> {
        let left = self.limits.total.saturating_sub(self.read);
        let entry = self
            .archive
            .by_index(index)
            .map_err(|error| PackError::NotAPack(error.to_string()))?;
        let name = entry
            .name()
            .map_or_else(|_| String::new(), std::borrow::Cow::into_owned);
        let cap = limit.min(left);
        let mut bytes = Vec::new();
        entry
            .take(cap.saturating_add(1))
            .read_to_end(&mut bytes)
            .map_err(|error| PackError::NotAPack(error.to_string()))?;
        if bytes.len() as u64 > cap {
            return Err(PackError::TooBig(format!("{name} is bigger than allowed")));
        }
        self.read += bytes.len() as u64;
        Ok(bytes)
    }

    /// The hashes of the assets in the pack.
    #[must_use]
    pub fn asset_hashes(&self) -> Vec<String> {
        self.assets.keys().cloned().collect()
    }

    /// The most room importing the files `hashes` into `library` takes, in
    /// bytes: the ones it lacks, and one at a time of those it has (each
    /// is copied before it is found to be there).
    fn room_for<'a>(&self, library: &Library, hashes: impl Iterator<Item = &'a String>) -> u64 {
        let (mut new, mut copy) = (0_u64, 0_u64);
        for hash in hashes {
            let Some(asset) = self.assets.get(hash) else {
                continue;
            };
            if library.has_asset(hash) {
                copy = copy.max(asset.size);
            } else {
                new = new.saturating_add(asset.size);
            }
        }
        new.saturating_add(copy)
    }

    /// Copies a file into a library, checking its hash, to be placed when
    /// the item that uses it is written. `name` is the name it had (its
    /// extension is the pack's). Returns whether it was new.
    fn import_asset(
        &mut self,
        library: &mut Library,
        hash: &str,
        name: Option<&str>,
    ) -> Result<bool, LibraryError> {
        let Some(PackedAsset {
            index,
            extension,
            size,
        }) = self.assets.get(hash).cloned()
        else {
            return Ok(false);
        };
        let entry = self
            .archive
            .by_index(index)
            .map_err(|error| PackError::NotAPack(error.to_string()))?;
        let mut limited = CountingReader {
            inner: entry.take(size.saturating_add(1)),
            count: 0,
        };
        let name = name.map_or_else(
            || format!("{}.{extension}", &hash[..hash.len().min(12)]),
            str::to_owned,
        );
        let stored = library.take_in(&mut limited, &name, Some(hash));
        if limited.count > size {
            return Err(PackError::TooBig(format!(
                "assets/{hash}.{extension} is bigger than it says"
            ))
            .into());
        }
        match stored {
            Ok(stored) => Ok(!stored.existing),
            Err(error) if error.kind() == io::ErrorKind::InvalidData => {
                Err(PackError::Asset(format!("assets/{hash}.{extension}")).into())
            }
            Err(error) => Err(LibraryError::io(library.root(), error)),
        }
    }
}

struct CountingReader<R> {
    inner: R,
    count: u64,
}

impl<R: Read> Read for CountingReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let read = self.inner.read(buf)?;
        self.count += read as u64;
        Ok(read)
    }
}

/// What to do with an item whose id the library already has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ItemChoice {
    /// Replace the library's item with the pack's.
    Update,
    /// Import it as a separate item with a new id.
    Copy,
    /// Leave the library's item as it is and do not import this one.
    Skip,
}

/// What to do with a style whose name the library already uses for a
/// different style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StyleChoice {
    /// Change the library's style to look like theirs; imported items use
    /// the library's style.
    UseTheirs,
    /// Import theirs as a separate style with the same name; imported items
    /// keep their own look.
    KeepBoth,
    /// Imported items use the library's style; theirs is not imported.
    MapToMine,
}

/// Choices for importing a pack. Items and styles not listed get the
/// default suggested by [`Library::inspect_pack`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportChoices {
    /// For items whose id the library already has.
    pub items: BTreeMap<ItemId, ItemChoice>,
    /// For styles whose name the library already uses.
    pub styles: BTreeMap<ItemId, StyleChoice>,
}

/// How an item in a pack meets the library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Clash {
    /// The library has nothing like it.
    None,
    /// The library has an item with this id.
    SameId {
        /// The library's title for it.
        title: String,
        /// Whether the two are the same apart from `modified`.
        identical: bool,
        /// What importing does unless told otherwise.
        default: ItemChoice,
    },
    /// The library has another style with this name.
    StyleName {
        /// The library's style.
        style: ItemId,
        /// Whether the two styles' marks are the same.
        identical: bool,
        /// What importing does unless told otherwise.
        default: StyleChoice,
    },
}

/// One item in a pack, as importing would see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackItem {
    /// The item's id in the pack.
    pub id: ItemId,
    /// Its kind.
    pub kind: Kind,
    /// Its title.
    pub title: String,
    /// How it meets the library.
    pub clash: Clash,
}

/// What a pack holds, and how it meets the library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackPreview {
    /// Every item.
    pub items: Vec<PackItem>,
    /// How many assets the pack has.
    pub assets: usize,
    /// How many of them the library does not have yet.
    pub new_assets: usize,
}

/// What importing did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportReport {
    /// Items added (including copies with new ids).
    pub added: usize,
    /// Library items replaced by the pack's.
    pub updated: usize,
    /// Items left out (skipped, unchanged, or styles mapped to the
    /// library's).
    pub skipped: usize,
    /// Assets the library did not have before.
    pub new_assets: usize,
}

/// What opening a service file did.
#[derive(Debug, Clone, PartialEq)]
pub struct OpenedService {
    /// The service, with its references changed to the library's items.
    pub service: Item,
    /// What the library gained: the items it didn't have.
    pub outcome: Outcome,
    /// The counts.
    pub report: ImportReport,
    /// The file was saved without its media.
    pub without_media: bool,
}

/// Changes item references (styles in runs and snapshots, the theme) by
/// `map`.
fn remap(item: &mut Item, map: &HashMap<ItemId, ItemId>) {
    if map.is_empty() {
        return;
    }
    if let Some(content) = item.body.lyrics_mut() {
        for_each_line(content, |line| {
            if let Line::Runs(runs) = line {
                for run in runs {
                    if let Some(style) = run.style
                        && let Some(new) = map.get(&style)
                    {
                        run.style = Some(*new);
                    }
                }
            }
        });
    }
    let fallbacks = std::mem::take(&mut item.style_fallbacks);
    item.style_fallbacks = fallbacks
        .into_iter()
        .map(|(id, fallback)| (map.get(&id).copied().unwrap_or(id), fallback))
        .collect();
    if let Some(theme) = &mut item.theme
        && let Some(id) = theme.theme
        && let Some(new) = map.get(&id)
    {
        theme.theme = Some(*new);
    }
    if let Body::Service { content, .. } = &mut item.body {
        let follow = |id: &mut ItemId| {
            if let Some(new) = map.get(id) {
                *id = *new;
            }
        };
        for theme in [&mut content.themes.default, &mut content.themes.bible]
            .into_iter()
            .flatten()
        {
            follow(theme);
        }
        for entry in &mut content.entries {
            if let Some(item) = &mut entry.item {
                follow(item);
            }
            if let Some(theme) = entry.theme.as_mut().and_then(|d| d.theme.as_mut()) {
                follow(theme);
            }
            if let Some(looped) = entry.loop_content_mut() {
                looped
                    .items
                    .iter_mut()
                    .for_each(|shown| follow(&mut shown.item));
            }
        }
    }
    if let Body::Loop { content, .. } = &mut item.body {
        for shown in &mut content.items {
            if let Some(new) = map.get(&shown.item) {
                shown.item = *new;
            }
        }
    }
}

/// Changes the Bibles a service's passages come from by `map`.
fn remap_bibles(item: &mut Item, map: &HashMap<String, String>) {
    if map.is_empty() {
        return;
    }
    if let Body::Service { content, .. } = &mut item.body {
        for passage in content
            .entries
            .iter_mut()
            .filter_map(|e| e.passage.as_mut())
        {
            if let Some(new) = map.get(&passage.bible) {
                passage.bible.clone_from(new);
            }
            if let Some(second) = &mut passage.second_bible
                && let Some(new) = map.get(second.as_str())
            {
                second.clone_from(new);
            }
            for carried in &mut passage.carried {
                if let Some(new) = map.get(&carried.bible) {
                    carried.bible.clone_from(new);
                }
            }
        }
    }
}

fn for_each_line(content: &mut LyricContent, mut f: impl FnMut(&mut Line)) {
    for section in &mut content.sections {
        section.slides.iter_mut().flatten().for_each(&mut f);
    }
    for variation in &mut content.variations {
        for text in variation.overrides.values_mut() {
            text.slides.iter_mut().flatten().for_each(&mut f);
        }
    }
    for sections in content.translations.values_mut() {
        for text in sections.values_mut() {
            text.slides.iter_mut().flatten().for_each(&mut f);
        }
    }
}

/// The items an item refers to: styles (used and snapshotted) and its
/// theme; for a service, its items (and those in its loops, its own copies
/// of loops included) and themes; for a loop, its items.
fn references(item: &Item) -> Vec<ItemId> {
    let mut found: Vec<ItemId> = item.styles_used().unwrap_or_default().into_iter().collect();
    found.extend(item.style_fallbacks.keys().copied());
    if let Some(theme) = item.theme.as_ref().and_then(|d| d.theme) {
        found.push(theme);
    }
    if let Some(content) = item.body.service() {
        found.extend(content.themes.default);
        found.extend(content.themes.bible);
        for entry in &content.entries {
            // A passage's `item` is never a library item.
            if entry.passage.is_none() {
                found.extend(entry.item);
            }
            found.extend(entry.theme.as_ref().and_then(|d| d.theme));
            if let Some(looped) = entry.loop_content() {
                found.extend(looped.items.iter().map(|shown| shown.item));
            }
            if let Some(own) = entry.snapshot_item().filter(|own| own.kind() == Kind::Loop) {
                found.extend(references(&own));
            }
        }
    }
    if let Body::Loop { content, .. } = &item.body {
        found.extend(content.items.iter().map(|shown| shown.item));
    }
    found
}

/// Whether two items are the same apart from when they were changed.
fn same_content(a: &Item, b: &Item) -> bool {
    let mut b = b.clone();
    b.modified.clone_from(&a.modified);
    // Importing dates an item that has no `created` (a service sent
    // before it was saved).
    if b.created.is_none() {
        b.created.clone_from(&a.created);
    }
    a.to_canonical_bytes() == b.to_canonical_bytes()
}

fn marks_of(item: &Item) -> Option<&MarkSet> {
    match &item.body {
        Body::Style { content, .. } => Some(&content.marks),
        _ => None,
    }
}

impl Library {
    /// Writes a pack of these items and everything they use to `path`
    /// (atomically). The items asked for come first in the manifest.
    pub fn export_pack(&self, ids: &[ItemId], path: &Path) -> Result<ExportReport, LibraryError> {
        self.write_pack(
            Vec::new(),
            ids,
            path,
            PACK_FORMAT,
            serde_json::Map::new(),
            false,
        )
    }

    /// Writes `service`, as it is now, as a service file at `path`
    /// (atomically), with everything it uses: its items, their styles and
    /// themes (the library's default and Bible themes too, where they show
    /// at this computer's theme `level`), and their assets, except (when
    /// `without_media`) the files of its pictures, videos and
    /// presentations, and video backgrounds. Its passages carry their
    /// own words (`carried`, filled in by the caller), so no Bible is
    /// written. Items the library no longer has are left out; an entry's
    /// snapshot of its item still travels in the service.
    pub fn write_service_file(
        &self,
        service: &Item,
        path: &Path,
        without_media: bool,
        level: ThemeLevel,
    ) -> Result<ExportReport, LibraryError> {
        if service.kind() != Kind::Service {
            return Err(LibraryError::BadRequest(format!(
                "{} is not a service",
                service.id
            )));
        }
        let themes = self.defaults_shown(service, level);
        let ids: Vec<ItemId> = themes.default.into_iter().chain(themes.bible).collect();
        let mut extra = serde_json::Map::new();
        extra.insert(MEDIA_KEY.into(), (!without_media).into());
        extra.insert(LIBRARY_KEY.into(), self.id().to_string().into());
        if !themes.is_empty()
            && let Ok(themes) = serde_json::to_value(&themes)
        {
            extra.insert(DEFAULT_THEMES_KEY.into(), themes);
        }
        self.write_pack(
            vec![service.clone()],
            &ids,
            path,
            SERVICE_FORMAT,
            extra,
            without_media,
        )
    }

    /// The themes `service` shows with that it doesn't choose itself: the
    /// library's default theme, if something falls back to it, and the
    /// theme its Bible passages fall back to. (That one is given even when
    /// it is the service's own, as another library's Bible theme would win
    /// over it.)
    fn defaults_shown(&self, service: &Item, level: ThemeLevel) -> LibraryThemes {
        let mut found = LibraryThemes::default();
        let Some(content) = service.body.service() else {
            return found;
        };
        let choose = |own: Option<ItemId>, scripture: bool, entry: Option<ItemId>| {
            let rule = ThemeRule {
                service: content.themes.default,
                service_bible: content.themes.bible,
                entry,
                // A global level is this computer's choice over every
                // service, not something the service shows with.
                level: match level {
                    ThemeLevel::Global => ThemeLevel::Service,
                    other => other,
                },
                ..ThemeRule::default()
            };
            self.choose_theme(own, scripture, rule)
        };
        let from_library = |id: Option<ItemId>| Some(self.read_item(&id?).ok()?.item);
        for entry in content.entries.iter().filter(|entry| !entry.is_heading()) {
            let chosen = entry.theme.as_ref().and_then(|theme| theme.theme);
            if entry.is_passage() {
                let choice = choose(None, true, chosen);
                if matches!(
                    choice.source,
                    ThemeSource::DefaultBible | ThemeSource::Service | ThemeSource::Default
                ) {
                    found.bible = choice.theme;
                }
                continue;
            }
            let item = if entry.use_snapshot {
                entry.snapshot_item().or_else(|| from_library(entry.item))
            } else {
                from_library(entry.item).or_else(|| entry.snapshot_item())
            };
            let looped =
                entry
                    .loop_content()
                    .or_else(|| match item.as_ref().map(|item| &item.body) {
                        Some(Body::Loop { content, .. }) => Some(content),
                        _ => None,
                    });
            let shown: Vec<Item> = match looped {
                Some(looped) => looped
                    .items
                    .iter()
                    .filter_map(|shown| shown.own_item().or_else(|| from_library(Some(shown.item))))
                    .collect(),
                None => item.into_iter().collect(),
            };
            for item in shown {
                // Nothing else shows with a theme.
                if !matches!(item.kind(), Kind::Song | Kind::Slides | Kind::Countdown) {
                    continue;
                }
                let own = item.theme.as_ref().and_then(|theme| theme.theme);
                let choice = choose(own, false, chosen);
                if choice.source == ThemeSource::Default {
                    found.default = choice.theme;
                }
            }
        }
        found
    }

    /// Writes `given` (items held in memory) and the library's items
    /// `ids`, then everything they use, to a file at `path` whose manifest
    /// says `format` and holds `extra`. Without media, the assets of
    /// pictures, videos and presentations, and video backgrounds, stay out.
    #[allow(clippy::too_many_lines, reason = "the parts of a pack, in order")]
    fn write_pack(
        &self,
        given: Vec<Item>,
        ids: &[ItemId],
        path: &Path,
        format: &str,
        extra: serde_json::Map<String, serde_json::Value>,
        without_media: bool,
    ) -> Result<ExportReport, LibraryError> {
        let mut seen: BTreeSet<ItemId> = given.iter().map(|item| item.id).collect();
        let mut queue: Vec<ItemId> = given.iter().flat_map(references).collect();
        queue.extend(ids.iter().copied());
        let mut items = given;
        while let Some(id) = (!queue.is_empty()).then(|| queue.remove(0)) {
            if !seen.insert(id) {
                continue;
            }
            let item = match self.read_item(&id) {
                Ok(read) => read.item,
                // Something an item refers to that the library lacks is
                // left out; the item's snapshots still carry its styles.
                Err(LibraryError::ItemNotFound(_)) if !ids.contains(&id) => continue,
                Err(error) => return Err(error),
            };
            queue.extend(references(&item));
            items.push(item);
        }
        let mut report = ExportReport {
            items: items.len(),
            ..ExportReport::default()
        };
        // Each file once, with where an item last saw it.
        let mut hashes: BTreeMap<String, String> = BTreeMap::new();
        for item in items.iter().filter(|item| {
            !(without_media && matches!(item.kind(), Kind::Media | Kind::Presentation))
        }) {
            for entry in &item.assets {
                if let Some(hash) = entry.hash() {
                    hashes
                        .entry(hash.to_owned())
                        .or_insert_with(|| entry.path.clone());
                }
            }
        }

        let manifest = PackManifest {
            format: format.into(),
            version: PACK_VERSION,
            items: items
                .iter()
                .map(|item| PackEntry {
                    id: item.id,
                    kind: item.kind(),
                    title: item.title.clone(),
                })
                .collect(),
            extra,
        };
        let temp = fsio::temp_path(path);
        let written = (|| -> Result<(), LibraryError> {
            let file = File::create(&temp).map_err(|error| LibraryError::io(&temp, error))?;
            let mut zip = ZipWriter::new(file);
            let deflated = SimpleFileOptions::default()
                .compression_method(CompressionMethod::Deflated)
                .large_file(false);
            let stored = SimpleFileOptions::default()
                .compression_method(CompressionMethod::Stored)
                .large_file(true);
            let zip_error = |error: zip::result::ZipError| {
                LibraryError::io(&temp, io::Error::other(error.to_string()))
            };
            zip.start_file(MANIFEST, deflated).map_err(zip_error)?;
            let json = serde_json::to_vec_pretty(&manifest)
                .map_err(|e| LibraryError::io(&temp, io::Error::other(e.to_string())))?;
            zip.write_all(&json)
                .map_err(|error| LibraryError::io(&temp, error))?;
            for item in &items {
                zip.start_file(format!("items/{}.opal", item.id), deflated)
                    .map_err(zip_error)?;
                zip.write_all(&item.to_canonical_bytes())
                    .map_err(|error| LibraryError::io(&temp, error))?;
            }
            for (hash, hint) in &hashes {
                let Some(found) = self.find_asset(&AssetRef::blake3(hash), Some(hint)) else {
                    report.missing_assets.push(hash.clone());
                    continue;
                };
                let name = found.rsplit('/').next().unwrap_or(&found);
                let extension = clean_extension(name.rsplit_once('.').map(|(_, e)| e));
                if without_media && MediaType::from_extension(&extension) == Some(MediaType::Video)
                {
                    continue;
                }
                zip.start_file(format!("assets/{hash}.{extension}"), stored)
                    .map_err(zip_error)?;
                let full = fsio::absolute(self.root(), &found);
                let mut source =
                    File::open(&full).map_err(|error| LibraryError::io(&full, error))?;
                io::copy(&mut source, &mut zip).map_err(|error| LibraryError::io(&full, error))?;
                report.assets += 1;
            }
            let mut file = zip.finish().map_err(zip_error)?;
            file.flush()
                .map_err(|error| LibraryError::io(&temp, error))?;
            file.sync_all()
                .map_err(|error| LibraryError::io(&temp, error))?;
            drop(file);
            fsio::rename_replacing(&temp, path).map_err(|error| LibraryError::io(path, error))
        })();
        if written.is_err() {
            let _ = std::fs::remove_file(&temp);
        }
        written.map(|()| report)
    }

    /// What importing a pack would do: every item in it, and where it
    /// clashes with the library.
    pub fn inspect_pack(
        &self,
        path: &Path,
        limits: PackLimits,
    ) -> Result<PackPreview, LibraryError> {
        let reader = PackReader::open(path, limits)?;
        let items = reader
            .items
            .iter()
            .map(|item| PackItem {
                id: item.id,
                kind: item.kind(),
                title: item.title.clone(),
                clash: self.clash(item),
            })
            .collect();
        let hashes = reader.asset_hashes();
        let new_assets = hashes.iter().filter(|hash| !self.has_asset(hash)).count();
        Ok(PackPreview {
            items,
            assets: hashes.len(),
            new_assets,
        })
    }

    fn clash(&self, item: &Item) -> Clash {
        if let Some(entry) = self.entry(&item.id) {
            let identical = self
                .read_item(&item.id)
                .is_ok_and(|ours| same_content(&ours.item, item));
            return Clash::SameId {
                title: entry.summary.title,
                identical,
                default: if identical {
                    ItemChoice::Skip
                } else {
                    ItemChoice::Copy
                },
            };
        }
        if let Some(theirs) = marks_of(item) {
            let wanted = item.title.to_lowercase();
            let mine = self
                .styles()
                .into_values()
                .find(|style| style.name.to_lowercase() == wanted);
            if let Some(mine) = mine {
                let identical = mine.marks == *theirs;
                return Clash::StyleName {
                    style: mine.id,
                    identical,
                    default: if identical {
                        StyleChoice::MapToMine
                    } else {
                        StyleChoice::KeepBoth
                    },
                };
            }
        }
        Clash::None
    }

    /// Imports a pack, as one change that can be undone. Assets are copied
    /// into the store first (they are content-addressed, so undo leaves
    /// them; unused ones go to the trash later).
    pub fn import_pack(
        &mut self,
        path: &Path,
        choices: &ImportChoices,
        limits: PackLimits,
    ) -> Result<(Outcome, ImportReport), LibraryError> {
        let mut reader = PackReader::open(path, limits)?;
        // Services are files of their own, never library items.
        reader.items.retain(|item| item.kind() != Kind::Service);
        let (outcome, report, _, _) = self.import_reader(&mut reader, choices, None)?;
        Ok((outcome, report))
    }

    /// Opens the service file at `path`: the items in it that the library
    /// doesn't have are added (those it has stay as they are; styles by
    /// another name are matched as importing a pack does), and the service
    /// comes back pointing at the library's items.
    pub fn open_service_file(
        &mut self,
        path: &Path,
        limits: PackLimits,
    ) -> Result<OpenedService, LibraryError> {
        let mut reader = PackReader::open(path, limits)?;
        if reader.manifest.format != SERVICE_FORMAT {
            return Err(PackError::Manifest(format!(
                "its format is {:?}, not {SERVICE_FORMAT}",
                reader.manifest.format
            ))
            .into());
        }
        let without_media = reader
            .manifest
            .extra
            .get(MEDIA_KEY)
            .and_then(serde_json::Value::as_bool)
            == Some(false);
        let at = reader
            .items
            .iter()
            .position(|item| item.kind() == Kind::Service)
            .ok_or_else(|| PackError::Manifest("it holds no service".into()))?;
        let mut service = reader.items.remove(at);
        reader.items.retain(|item| item.kind() != Kind::Service);
        // What the library has already, it keeps.
        let choices = ImportChoices {
            items: reader
                .items
                .iter()
                .filter(|item| self.entry(&item.id).is_some())
                .map(|item| (item.id, ItemChoice::Skip))
                .collect(),
            styles: BTreeMap::new(),
        };
        let (outcome, report, remaps, bibles) =
            self.import_reader(&mut reader, &choices, Some(&service))?;
        remap(&mut service, &remaps);
        remap_bibles(&mut service, &bibles);
        self.keep_looks(&mut service, &reader.manifest);
        Ok(OpenedService {
            service,
            outcome,
            report,
            without_media,
        })
    }

    /// Refuses to add `needed` bytes to the library when its disk hasn't
    /// that much free (`space`, or what the system says).
    fn check_space(&self, needed: u64, space: Option<u64>) -> Result<(), LibraryError> {
        // A disk that doesn't say is taken to have room: writing to it
        // fails if it hasn't.
        let Some(free) = space.or_else(|| fs4::available_space(self.root()).ok()) else {
            return Ok(());
        };
        if needed <= free {
            return Ok(());
        }
        Err(LibraryError::io(
            self.root(),
            io::Error::new(
                io::ErrorKind::StorageFull,
                format!("this needs {needed} bytes and the disk has {free} free"),
            ),
        ))
    }

    /// Keeps a service from another library looking as it did there: where
    /// that library's default themes showed and this library would use
    /// another, they become the service's own.
    fn keep_looks(&self, service: &mut Item, manifest: &PackManifest) {
        let from = manifest.extra.get(LIBRARY_KEY).and_then(|id| id.as_str());
        if from == Some(self.id().to_string().as_str()) {
            return;
        }
        let Some(themes) = manifest
            .extra
            .get(DEFAULT_THEMES_KEY)
            .and_then(|themes| serde_json::from_value::<LibraryThemes>(themes.clone()).ok())
        else {
            return;
        };
        let Body::Service { content, .. } = &mut service.body else {
            return;
        };
        for (theirs, scripture) in [(themes.default, false), (themes.bible, true)] {
            let rule = ThemeRule {
                service: content.themes.default,
                service_bible: content.themes.bible,
                ..ThemeRule::default()
            };
            if theirs.is_none() || self.choose_theme(None, scripture, rule).theme == theirs {
                continue;
            }
            if scripture {
                content.themes.bible = theirs;
            } else {
                content.themes.default = theirs;
            }
        }
    }

    /// Imports the items `reader` holds, as `choices` say, as one change
    /// that can be undone. Returns it, the counts, and how item ids and
    /// Bibles were changed on the way (for the passages of what is
    /// imported, and of `service`, which is not).
    #[allow(clippy::too_many_lines, reason = "the steps of an import, in order")]
    #[allow(clippy::type_complexity, reason = "the four parts of an import")]
    pub(crate) fn import_reader<R: Read + Seek>(
        &mut self,
        reader: &mut PackReader<R>,
        choices: &ImportChoices,
        service: Option<&Item>,
    ) -> Result<
        (
            Outcome,
            ImportReport,
            HashMap<ItemId, ItemId>,
            HashMap<String, String>,
        ),
        LibraryError,
    > {
        let mut report = ImportReport::default();
        let mut remaps: HashMap<ItemId, ItemId> = HashMap::new();
        // (item, existing path to write over)
        let mut writing: Vec<(Item, Option<String>)> = Vec::new();
        let mut style_updates: Vec<(ItemId, MarkSet)> = Vec::new();

        for item in &reader.items {
            match self.clash(item) {
                Clash::None => writing.push((item.clone(), None)),
                Clash::SameId { default, .. } => {
                    match choices.items.get(&item.id).copied().unwrap_or(default) {
                        ItemChoice::Update => {
                            let existing = self.entry(&item.id).map(|entry| entry.path);
                            writing.push((item.clone(), existing));
                        }
                        ItemChoice::Copy => {
                            let new = ItemId::generate();
                            remaps.insert(item.id, new);
                            let mut copy = item.clone();
                            copy.id = new;
                            writing.push((copy, None));
                        }
                        ItemChoice::Skip => report.skipped += 1,
                    }
                }
                Clash::StyleName { style, default, .. } => {
                    match choices.styles.get(&item.id).copied().unwrap_or(default) {
                        StyleChoice::KeepBoth => writing.push((item.clone(), None)),
                        StyleChoice::MapToMine => {
                            remaps.insert(item.id, style);
                            report.skipped += 1;
                        }
                        StyleChoice::UseTheirs => {
                            remaps.insert(item.id, style);
                            if let Some(marks) = marks_of(item) {
                                style_updates.push((style, marks.clone()));
                            }
                        }
                    }
                }
            }
        }

        // Library styles with their new looks, then the pack's own styles,
        // for refreshing snapshots.
        let mut styles = self.styles();
        for (id, marks) in &style_updates {
            if let Some(style) = styles.get_mut(id) {
                style.marks = marks.clone();
            }
            let mut ours = self.read_item(id)?.item;
            if let Body::Style { content, .. } = &mut ours.body {
                content.marks = marks.clone();
            }
            let path = self.entry(id).map(|entry| entry.path);
            writing.push((ours, path));
            report.updated += 1;
        }
        for (item, _) in &writing {
            if let Some(style) = StyleDefinition::from_item(item) {
                styles.insert(style.id, style);
            }
        }

        // Each file once, with the name an item knew it by.
        let mut used: BTreeMap<String, Option<String>> = BTreeMap::new();
        for (item, _) in &writing {
            for entry in &item.assets {
                if let Some(hash) = entry.hash() {
                    let name = entry.file_name().map(crate::assets::clean_name);
                    let known = used.entry(hash.to_owned()).or_default();
                    if known.is_none() {
                        *known = name;
                    }
                }
            }
        }
        let items: u64 = writing
            .iter()
            .map(|(item, _)| item.to_canonical_bytes().len() as u64)
            .sum();
        let needed = reader.room_for(self, used.keys()).saturating_add(items);
        self.check_space(needed, reader.limits.space)?;
        for (hash, name) in &used {
            if reader.import_asset(self, hash, name.as_deref())? {
                report.new_assets += 1;
            }
        }

        // A passage's Bible: the library's own when it has one by the same
        // name as the words it carries; otherwise the passage shows from
        // those words. Nothing is added to the library's Bibles.
        let mut bible_map: HashMap<String, String> = HashMap::new();
        let carried: Vec<(String, String)> = writing
            .iter()
            .map(|(item, _)| item)
            .chain(service)
            .filter_map(|item| item.body.service())
            .flat_map(|content| content.entries.iter())
            .filter_map(|entry| entry.passage.as_ref())
            .flat_map(|passage| passage.carried.iter())
            .filter_map(|c| {
                let name = c.info.get("name")?.as_str()?.to_lowercase();
                Some((c.bible.clone(), name))
            })
            .collect();
        if !carried.is_empty() {
            let have = self.bibles();
            for (id, name) in carried {
                if let Some(mine) = have.iter().find(|b| b.info.name.to_lowercase() == name)
                    && mine.id != id
                {
                    bible_map.insert(id, mine.id.clone());
                }
            }
        }

        let now = rfc3339_utc(self.now());
        let mut planned = BTreeSet::new();
        let mut writes = Vec::new();
        for (mut item, existing) in writing {
            remap(&mut item, &remaps);
            remap_bibles(&mut item, &bible_map);
            refresh_style_fallbacks(&mut item, &styles);
            if item.created.is_none() {
                item.created = Some(now.clone().into());
            }
            let errors: Vec<Issue> = validate_item_in(&item, self.manifest())
                .into_iter()
                .filter(Issue::is_error)
                .collect();
            if !errors.is_empty() {
                return Err(LibraryError::Invalid { issues: errors });
            }
            let path = if let Some(path) = existing {
                if !style_updates.iter().any(|(id, _)| *id == item.id) {
                    report.updated += 1;
                }
                path
            } else {
                report.added += 1;
                let path = self.new_path_avoiding(&item, &planned);
                planned.insert(path.to_lowercase());
                path
            };
            // Files go where the format says for the item's new place (the
            // paths the pack's items had were another library's).
            self.place_assets(&mut item, &path, &mut planned)?;
            writes.push((path, item.to_canonical_bytes()));
        }
        let outcome = self.write_and_trash(writes, &[])?;
        Ok((outcome, report, remaps, bible_map))
    }
}
