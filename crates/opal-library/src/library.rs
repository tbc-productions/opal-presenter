//! An open library folder: what is in it, and changing it.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::{self, Metadata};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use opal_model::manifest::MANIFEST_FILE_NAME;
use opal_model::style::{MarkSet, StyleDefinition, refresh_style_fallbacks};
use opal_model::theme::{LibraryThemes, ThemeChoice, ThemeRule};
use opal_model::validate::{has_errors, validate_item_in};
use opal_model::{Body, ITEM_VERSION, Issue, Item, ItemId, Kind, LibraryManifest, StyleId, slug};
use serde::{Deserialize, Serialize};

use crate::cache::Cache;
use crate::error::{FileProblem, LibraryError};
use crate::fsio::{self, Stamp, TEMP_SUFFIX, absolute, is_hidden, relative, rfc3339_utc};
use crate::index::HashIndex;
use crate::trash;

/// Where the time comes from. Tests replace it to check the trash.
pub type Clock = Arc<dyn Fn() -> SystemTime + Send + Sync>;

/// How to open libraries.
#[derive(Clone)]
pub struct Options {
    /// The app's library cache folder (`opal_dirs::library_cache_dir`).
    /// Each library's cache goes in a folder named after its id.
    pub cache_root: PathBuf,
    /// The time, for `modified` and the trash.
    pub clock: Clock,
}

impl Options {
    /// Options with this cache folder and the system clock.
    pub fn new(cache_root: impl Into<PathBuf>) -> Self {
        Self {
            cache_root: cache_root.into(),
            clock: Arc::new(SystemTime::now),
        }
    }

    /// Uses another clock.
    #[must_use]
    pub fn with_clock(mut self, clock: Clock) -> Self {
        self.clock = clock;
        self
    }
}

impl std::fmt::Debug for Options {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Options")
            .field("cache_root", &self.cache_root)
            .finish_non_exhaustive()
    }
}

/// What Opal remembers about an item without keeping the whole item: enough
/// to list it and to decide whether its file has to be read again.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ItemSummary {
    /// The item's id.
    pub id: ItemId,
    /// Its kind.
    pub kind: Kind,
    /// Its title.
    pub title: String,
    /// The file's format version.
    pub version: u32,
    /// Whether it was made by a newer version of Opal.
    pub read_only: bool,
    /// How many errors validation found.
    pub errors: u32,
    /// How many warnings validation found.
    pub warnings: u32,
    /// When it was created, as written.
    #[serde(default)]
    pub created: Option<String>,
    /// When it was last changed, as written.
    #[serde(default)]
    pub modified: Option<String>,
    /// Marked as a favourite.
    #[serde(default)]
    pub favourite: bool,
    /// The hashes of the files it uses.
    #[serde(default)]
    pub assets: Vec<String>,
    /// Where it last saw each of `assets`, in the same order (empty where
    /// it has no path).
    #[serde(default)]
    pub asset_paths: Vec<String>,
    /// A style item's marks.
    #[serde(default)]
    pub style: Option<serde_json::Value>,
    /// The themes it chooses, each once: its own theme, and a service's
    /// themes and its entries' themes.
    #[serde(default)]
    pub themes: Vec<ItemId>,
    /// A theme's use (what may choose it), by name; `None` for other
    /// items.
    #[serde(default)]
    pub theme_for: Option<String>,
}

/// What the library knows about one `.opal` file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct FileRecord {
    pub stamp: Stamp,
    /// BLAKE3 of the file's bytes.
    pub hash: String,
    /// The item, as last read successfully.
    pub summary: Option<ItemSummary>,
    /// Why the file could not be read the last time, if it could not.
    pub problem: Option<FileProblem>,
}

/// An item in the library: its summary and where its file is.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemEntry {
    /// The file, relative to the library folder, with `/` between parts.
    pub path: String,
    /// The item.
    pub summary: ItemSummary,
    /// Why the file cannot be read now, if it cannot. The summary is from
    /// the last time it could be.
    pub problem: Option<FileProblem>,
    /// How many files have this item's id. More than one is a conflict.
    pub files: usize,
}

/// An item read from its file.
#[derive(Debug, Clone, PartialEq)]
pub struct ReadItem {
    /// The item.
    pub item: Item,
    /// Whether it was made by a newer version of Opal and cannot be saved.
    pub read_only: bool,
    /// The file, relative to the library folder.
    pub path: String,
    /// What validation found.
    pub issues: Vec<Issue>,
}

/// Something that changed in the library.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// An item appeared.
    Added {
        /// The item.
        entry: ItemEntry,
        /// Whether it came from outside Opal (a sync client, another app).
        external: bool,
    },
    /// An item's content, title or file changed.
    Changed {
        /// The item as it is now.
        entry: ItemEntry,
        /// Whether the change came from outside Opal.
        external: bool,
    },
    /// An item went away.
    Removed {
        /// The item's id.
        id: ItemId,
        /// Whether it was removed outside Opal.
        external: bool,
    },
    /// More than one file now has this id.
    ConflictFound {
        /// The item's id.
        id: ItemId,
        /// The files, relative to the library folder.
        files: Vec<String>,
    },
    /// Only one file has this id again.
    ConflictResolved {
        /// The item's id.
        id: ItemId,
    },
    /// A file could not be read.
    Unreadable {
        /// The file, relative to the library folder.
        path: String,
        /// Why.
        problem: FileProblem,
    },
}

/// A change to one file, kept so it can be undone and redone exactly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEdit {
    /// The file, relative to the library folder.
    pub path: String,
    /// Its bytes before (`None`: it did not exist).
    pub before: Option<Arc<[u8]>>,
    /// Its bytes after (`None`: it was moved to the trash).
    pub after: Option<Arc<[u8]>>,
}

/// The file changes one operation made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edits {
    /// The library they were made in.
    pub library: ItemId,
    /// The files, in the order they were changed.
    pub files: Vec<FileEdit>,
    /// Other files and folders (pictures, videos, an item's `.files`
    /// folder) moved from one library-relative path to another, in order.
    pub renames: Vec<(String, String)>,
}

impl Edits {
    /// Whether nothing was changed.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.files.is_empty() && self.renames.is_empty()
    }
}

/// What an operation did.
#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    /// What changed, for events.
    pub changes: Vec<Change>,
    /// How to undo it.
    pub edits: Edits,
}

/// What opening or rescanning found.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ScanReport {
    /// How many `.opal` files there are.
    pub files: usize,
    /// How many were read.
    pub read: usize,
    /// How many were unchanged since the last time and not read.
    pub unchanged: usize,
    /// Files that cannot be read, and why.
    pub unreadable: Vec<(String, FileProblem)>,
    /// iCloud files not downloaded to this computer yet.
    pub placeholders: usize,
    /// Files deleted from the trash because they were old.
    pub trash_purged: usize,
    /// Unused files moved to the trash.
    pub assets_collected: usize,
}

/// An open library folder.
///
/// All IO is synchronous. In the app, one thread in `opal-core` owns the
/// library, so changes never race.
pub struct Library {
    pub(crate) root: PathBuf,
    manifest: LibraryManifest,
    pub(crate) cache: Cache,
    pub(crate) files: BTreeMap<String, FileRecord>,
    pub(crate) ids: HashMap<ItemId, BTreeSet<String>>,
    /// The library's files by hash.
    pub(crate) index: HashIndex,
    /// Whether unused files have been looked for since the library opened.
    pub(crate) collected: bool,
    clock: Clock,
    /// The name recorded with each version saved here (Your name).
    contributor: Option<String>,
}

impl std::fmt::Debug for Library {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Library")
            .field("root", &self.root)
            .field("id", &self.manifest.id)
            .field("files", &self.files.len())
            .finish_non_exhaustive()
    }
}

/// The conventional folder for items of a kind.
#[must_use]
pub fn folder_for(kind: &Kind) -> &'static str {
    match kind {
        Kind::Song => "songs",
        Kind::Slides => "slides",
        Kind::Media => "media",
        Kind::Presentation => "presentations",
        Kind::Theme => "themes",
        Kind::Style => "styles",
        Kind::Countdown => "countdowns",
        Kind::Web => "web",
        Kind::Camera => "cameras",
        Kind::Loop => "loops",
        // Services are files of their own, never kept in a library.
        Kind::Service | Kind::Unknown(_) => "items",
    }
}

/// The name of the library in the folder `root`, without opening it, or
/// `None` when it can't be read.
#[must_use]
pub fn library_name(root: &Path) -> Option<String> {
    let bytes = fs::read(root.join(MANIFEST_FILE_NAME)).ok()?;
    LibraryManifest::from_slice(&bytes)
        .ok()
        .map(|loaded| loaded.manifest.name)
}

/// Renames the library in the folder `root` (not open), keeping everything
/// else its manifest holds.
pub fn rename_library_at(root: &Path, name: &str) -> Result<(), LibraryError> {
    let path = root.join(MANIFEST_FILE_NAME);
    let bytes = fs::read(&path).map_err(|error| LibraryError::io(&path, error))?;
    let mut manifest = LibraryManifest::from_slice(&bytes)
        .map_err(|error| LibraryError::Unreadable {
            path: MANIFEST_FILE_NAME.to_owned(),
            problem: FileProblem::load(&error),
        })?
        .manifest;
    name.clone_into(&mut manifest.name);
    fsio::write_atomic(&path, &manifest.to_canonical_bytes())
        .map_err(|error| LibraryError::io(&path, error))
}

/// The manifest of the library in the folder `root`, without opening it,
/// or `None` when it can't be read.
#[must_use]
pub fn read_manifest(root: &Path) -> Option<LibraryManifest> {
    let bytes = fs::read(root.join(MANIFEST_FILE_NAME)).ok()?;
    LibraryManifest::from_slice(&bytes)
        .ok()
        .map(|loaded| loaded.manifest)
}

/// Sets the history settings of the library in the folder `root` (not
/// open), keeping everything else its manifest holds.
pub fn set_history_settings_at(
    root: &Path,
    shared: bool,
    versions_to_keep: u32,
    require_contributor_name: bool,
) -> Result<(), LibraryError> {
    let path = root.join(MANIFEST_FILE_NAME);
    let bytes = fs::read(&path).map_err(|error| LibraryError::io(&path, error))?;
    let mut manifest = LibraryManifest::from_slice(&bytes)
        .map_err(|error| LibraryError::Unreadable {
            path: MANIFEST_FILE_NAME.to_owned(),
            problem: FileProblem::load(&error),
        })?
        .manifest;
    manifest.shared = shared;
    manifest.versions_to_keep = versions_to_keep.min(opal_model::manifest::MAX_VERSIONS_TO_KEEP);
    manifest.require_contributor_name = require_contributor_name;
    fsio::write_atomic(&path, &manifest.to_canonical_bytes())
        .map_err(|error| LibraryError::io(&path, error))
}

/// Moves the folder `from` to `to` (which must not exist yet). On one disk
/// it is renamed; otherwise it is copied beside `to` under a hidden name,
/// renamed into place once whole, and only then is `from` removed, so it is
/// never left half moved. `progress` hears bytes copied, of how many.
pub fn move_folder(
    from: &Path,
    to: &Path,
    progress: &dyn Fn(u64, u64),
) -> Result<(), LibraryError> {
    if to.exists() {
        return Err(LibraryError::io(
            to,
            std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                "a folder is there already",
            ),
        ));
    }
    if fs::rename(from, to).is_ok() {
        return Ok(());
    }
    let name = to
        .file_name()
        .map_or_default(|name| name.to_string_lossy().into_owned());
    let partial = to.with_file_name(format!(".{name}.opal-moving"));
    let _ = fs::remove_dir_all(&partial);
    let total = folder_size(from);
    let mut done = 0;
    let copied = copy_folder(from, &partial, &mut |bytes| {
        done += bytes;
        progress(done, total);
    })
    .and_then(|()| fs::rename(&partial, to));
    if let Err(error) = copied {
        let _ = fs::remove_dir_all(&partial);
        return Err(LibraryError::io(to, error));
    }
    fs::remove_dir_all(from).map_err(|error| LibraryError::io(from, error))
}

/// The bytes in every file under `folder`.
fn folder_size(folder: &Path) -> u64 {
    fs::read_dir(folder).map_or(0, |entries| {
        entries
            .filter_map(Result::ok)
            .map(|entry| match entry.file_type() {
                Ok(kind) if kind.is_dir() => folder_size(&entry.path()),
                Ok(_) => entry.metadata().map_or(0, |m| m.len()),
                Err(_) => 0,
            })
            .sum()
    })
}

/// Copies `from` into a new folder `to`, telling `copied` each file's size.
fn copy_folder(from: &Path, to: &Path, copied: &mut dyn FnMut(u64)) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_folder(&entry.path(), &target, copied)?;
        } else {
            copied(fs::copy(entry.path(), &target)?);
        }
    }
    Ok(())
}

impl Library {
    /// Makes a new library in `root` (creating the folder if needed) and
    /// opens it.
    pub fn create(
        root: &Path,
        name: &str,
        options: &Options,
    ) -> Result<(Self, ScanReport), LibraryError> {
        let manifest_path = root.join(MANIFEST_FILE_NAME);
        if manifest_path.exists() {
            return Err(LibraryError::AlreadyALibrary {
                path: root.to_owned(),
            });
        }
        let manifest = LibraryManifest::new(ItemId::generate(), name);
        fsio::write_atomic(&manifest_path, &manifest.to_canonical_bytes())
            .map_err(|error| LibraryError::io(&manifest_path, error))?;
        Self::open(root, options)
    }

    /// Opens the library in `root`, reading only the files that changed
    /// since it was last opened on this computer. Files that cannot be read
    /// are reported, not fatal. Empties old trash and moves unused assets
    /// to the trash.
    pub fn open(root: &Path, options: &Options) -> Result<(Self, ScanReport), LibraryError> {
        let manifest_path = root.join(MANIFEST_FILE_NAME);
        let bytes = match fs::read(&manifest_path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Err(LibraryError::NotALibrary {
                    path: root.to_owned(),
                });
            }
            Err(error) => return Err(LibraryError::io(&manifest_path, error)),
        };
        let manifest = LibraryManifest::from_slice(&bytes)
            .map_err(|error| LibraryError::Manifest { error })?
            .manifest;
        // Watchers report real paths (on macOS, /private/var for /var).
        let root = opal_model::real_path::real_path(root)
            .map_err(|error| LibraryError::io(root, error))?;
        let cache_dir = options.cache_root.join(manifest.id.to_string());
        let cache = Cache::open(&cache_dir, &root);
        let index = HashIndex::open(
            &root,
            cache.is_on_disk().then_some(cache_dir.as_path()),
            Box::new(crate::files::correct_locations),
        );
        let mut library = Self {
            root,
            manifest,
            cache,
            files: BTreeMap::new(),
            ids: HashMap::new(),
            index,
            collected: false,
            clock: Arc::clone(&options.clock),
            contributor: None,
        };
        opal_model::asset::locations::clear(&library.root);
        let remembered = library.cache.files();
        let (mut report, _) = library.scan(&remembered, false);
        library.sync_index();
        library.publish_locations(None);
        let now = library.now();
        report.trash_purged = trash::purge(&library.root, now);
        report.assets_collected = library.collect_unused_assets();
        library.remove_orphan_versions();
        Ok((library, report))
    }

    /// The library folder (with symbolic links resolved).
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The manifest.
    #[must_use]
    pub fn manifest(&self) -> &LibraryManifest {
        &self.manifest
    }

    /// The library's id.
    #[must_use]
    pub fn id(&self) -> ItemId {
        self.manifest.id
    }

    pub(crate) fn now(&self) -> SystemTime {
        (self.clock)()
    }

    /// Every item, once each (for an item in conflict, its main file).
    #[must_use]
    pub fn entries(&self) -> Vec<ItemEntry> {
        let mut entries: Vec<ItemEntry> = self.ids.keys().filter_map(|id| self.entry(id)).collect();
        entries.sort_by(|a, b| a.path.cmp(&b.path));
        entries
    }

    /// How many items there are.
    #[must_use]
    pub fn len(&self) -> usize {
        self.ids.len()
    }

    /// Whether there are no items.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    /// The item with this id.
    #[must_use]
    pub fn entry(&self, id: &ItemId) -> Option<ItemEntry> {
        let paths = self.ids.get(id)?;
        let path = self.primary(id)?;
        let record = self.files.get(path)?;
        Some(ItemEntry {
            path: path.to_owned(),
            summary: record.summary.clone()?,
            problem: record.problem.clone(),
            files: paths.len(),
        })
    }

    /// Files that cannot be read and have never been read, so their item is
    /// unknown.
    #[must_use]
    pub fn unreadable(&self) -> Vec<(String, FileProblem)> {
        self.files
            .iter()
            .filter(|(_, record)| record.summary.is_none())
            .filter_map(|(path, record)| Some((path.clone(), record.problem.clone()?)))
            .collect()
    }

    /// The files that have this id, and what is known of each.
    pub(crate) fn files_of(&self, id: &ItemId) -> Vec<(&str, &FileRecord)> {
        self.ids.get(id).map_or_else(Vec::new, |paths| {
            paths
                .iter()
                .filter_map(|path| Some((path.as_str(), self.files.get(path)?)))
                .collect()
        })
    }

    /// Writes some files and moves others to the trash, as one operation
    /// that can be undone. Paths are library-relative.
    pub(crate) fn write_and_trash(
        &mut self,
        writes: Vec<(String, Vec<u8>)>,
        trash: &[String],
    ) -> Result<Outcome, LibraryError> {
        let now = self.now();
        let mut edits = Vec::new();
        let mut updates = Vec::new();
        for (path, bytes) in writes {
            let full = absolute(&self.root, &path);
            let before = read_optional(&full)?;
            if before.as_deref() == Some(bytes.as_slice()) {
                continue;
            }
            fsio::write_atomic(&full, &bytes).map_err(|error| LibraryError::io(&full, error))?;
            let record = self.record_from_bytes(&full, &bytes, None);
            updates.push((path.clone(), Some(record)));
            edits.push(FileEdit {
                path,
                before: before.map(Into::into),
                after: Some(bytes.into()),
            });
        }
        for path in trash {
            let full = absolute(&self.root, path);
            let Some(before) = read_optional(&full)? else {
                continue;
            };
            trash::move_to_trash(&self.root, path, now)
                .map_err(|error| LibraryError::io(&full, error))?;
            edits.push(FileEdit {
                path: path.clone(),
                before: Some(before.into()),
                after: None,
            });
            updates.push((path.clone(), None));
        }
        let changes = self.update(updates, false);
        Ok(Outcome {
            changes,
            edits: Edits {
                library: self.id(),
                files: edits,
                renames: Vec::new(),
            },
        })
    }

    /// Ids that more than one file has.
    #[must_use]
    pub fn conflicted_ids(&self) -> Vec<ItemId> {
        let mut ids: Vec<ItemId> = self
            .ids
            .iter()
            .filter(|(_, paths)| paths.len() > 1)
            .map(|(id, _)| *id)
            .collect();
        ids.sort_unstable();
        ids
    }

    /// The file that stands for an item: of several files with one id, the
    /// one that is not a sync client's or file manager's copy, then one
    /// that can be read, then the shortest name.
    pub(crate) fn primary(&self, id: &ItemId) -> Option<&str> {
        let paths = self.ids.get(id)?;
        paths
            .iter()
            .min_by_key(|path| {
                let record = self.files.get(path.as_str());
                (
                    crate::naming::classify(path).is_some(),
                    record.is_none_or(|r| r.problem.is_some()),
                    path.rsplit('/').next().map_or(0, str::len),
                    (*path).clone(),
                )
            })
            .map(String::as_str)
    }

    /// The library's styles, for refreshing items' style snapshots.
    #[must_use]
    pub fn styles(&self) -> BTreeMap<StyleId, StyleDefinition> {
        self.ids
            .keys()
            .filter_map(|id| {
                let record = self.files.get(self.primary(id)?)?;
                let summary = record.summary.as_ref()?;
                let marks: MarkSet = serde_json::from_value(summary.style.clone()?).ok()?;
                Some((
                    *id,
                    StyleDefinition {
                        id: *id,
                        name: summary.title.clone(),
                        marks,
                    },
                ))
            })
            .collect()
    }

    /// The theme `item` is shown with, by the theme rule: the item's own
    /// theme, then the service's (its Bible theme for scripture), then the
    /// library's Bible theme for scripture, then the library's default.
    /// Themes the library does not have, or that are not themes, are
    /// skipped. `None` means Opal's built-in theme.
    #[must_use]
    pub fn theme_for(
        &self,
        item: &Item,
        scripture: bool,
        service: Option<&LibraryThemes>,
    ) -> (Option<Item>, ThemeChoice) {
        let mut rule = ThemeRule::default();
        if let Some(service) = service {
            rule.service = service.default;
            rule.service_bible = service.bible;
        }
        self.theme_in(item, scripture, rule)
    }

    /// The theme `item` is shown with by `rule`: the service's themes,
    /// the service entry's own theme and the theme level come from
    /// `rule`; the library's default and Bible themes are filled in.
    #[must_use]
    pub fn theme_in(
        &self,
        item: &Item,
        scripture: bool,
        rule: ThemeRule,
    ) -> (Option<Item>, ThemeChoice) {
        let own = item.theme.as_ref().and_then(|theme| theme.theme);
        let choice = self.choose_theme(own, scripture, rule);
        let theme = choice
            .theme
            .and_then(|id| self.read_item(&id).ok())
            .map(|read| read.item);
        (theme, choice)
    }

    /// The theme `rule` picks for something whose own theme is `own`, with
    /// the library's default and Bible themes filled in.
    pub(crate) fn choose_theme(
        &self,
        own: Option<ItemId>,
        scripture: bool,
        mut rule: ThemeRule,
    ) -> ThemeChoice {
        rule.default = self.manifest.themes.default;
        rule.default_bible = self.manifest.themes.bible;
        rule.choose(own, scripture, |id| {
            self.entry(id)
                .is_some_and(|entry| entry.summary.kind == Kind::Theme && entry.problem.is_none())
        })
    }

    /// Where theme `id` is used: the items and services that choose it,
    /// by title (from what start-up and later changes read, so no file is
    /// read again).
    #[must_use]
    pub fn theme_users(&self, id: &ItemId) -> Vec<ItemEntry> {
        let mut users: Vec<ItemEntry> = self
            .entries()
            .into_iter()
            .filter(|entry| entry.summary.id != *id && entry.summary.themes.contains(id))
            .collect();
        users.sort_by(|a, b| {
            a.summary
                .title
                .to_lowercase()
                .cmp(&b.summary.title.to_lowercase())
        });
        users
    }

    /// Sets the library's default and Bible themes, saving the manifest.
    /// `None` clears one. Themes are named by id; any id is kept, even one
    /// the library does not have yet (it is skipped until it appears).
    pub fn set_themes(&mut self, themes: LibraryThemes) -> Result<(), LibraryError> {
        let mut manifest = self.manifest.clone();
        manifest.themes = themes;
        let path = self.root.join(MANIFEST_FILE_NAME);
        fsio::write_atomic(&path, &manifest.to_canonical_bytes())
            .map_err(|error| LibraryError::io(&path, error))?;
        self.manifest = manifest;
        Ok(())
    }

    /// Renames the library, saving the manifest.
    pub fn rename(&mut self, name: &str) -> Result<(), LibraryError> {
        let mut manifest = self.manifest.clone();
        name.clone_into(&mut manifest.name);
        let path = self.root.join(MANIFEST_FILE_NAME);
        fsio::write_atomic(&path, &manifest.to_canonical_bytes())
            .map_err(|error| LibraryError::io(&path, error))?;
        self.manifest = manifest;
        Ok(())
    }

    /// Sets the library's saved filters, saving the manifest.
    pub fn set_saved_filters(
        &mut self,
        filters: Vec<opal_model::SavedFilter>,
    ) -> Result<(), LibraryError> {
        let mut manifest = self.manifest.clone();
        manifest.saved_filters = filters;
        let path = self.root.join(MANIFEST_FILE_NAME);
        fsio::write_atomic(&path, &manifest.to_canonical_bytes())
            .map_err(|error| LibraryError::io(&path, error))?;
        self.manifest = manifest;
        Ok(())
    }

    /// Replaces the library's own languages, writing the manifest.
    pub fn set_languages(
        &mut self,
        languages: Vec<opal_model::CustomLanguage>,
    ) -> Result<(), LibraryError> {
        let mut manifest = self.manifest.clone();
        manifest.languages = languages;
        let path = self.root.join(MANIFEST_FILE_NAME);
        fsio::write_atomic(&path, &manifest.to_canonical_bytes())
            .map_err(|error| LibraryError::io(&path, error))?;
        self.manifest = manifest;
        Ok(())
    }

    /// Sets whether the library is shared, how many versions of each item
    /// it keeps (0 to 50) and whether changes need a name. Keeping fewer
    /// versions removes the oldest at each item's next save.
    pub fn set_history_settings(
        &mut self,
        shared: bool,
        versions_to_keep: u32,
        require_contributor_name: bool,
    ) -> Result<(), LibraryError> {
        let mut manifest = self.manifest.clone();
        manifest.shared = shared;
        manifest.versions_to_keep =
            versions_to_keep.min(opal_model::manifest::MAX_VERSIONS_TO_KEEP);
        manifest.require_contributor_name = require_contributor_name;
        let path = self.root.join(MANIFEST_FILE_NAME);
        fsio::write_atomic(&path, &manifest.to_canonical_bytes())
            .map_err(|error| LibraryError::io(&path, error))?;
        self.manifest = manifest;
        Ok(())
    }

    /// Reads an item from its file.
    pub fn read_item(&self, id: &ItemId) -> Result<ReadItem, LibraryError> {
        let path = self.primary(id).ok_or(LibraryError::ItemNotFound(*id))?;
        self.read_file(path)
    }

    /// Reads the item in a file.
    pub fn read_file(&self, path: &str) -> Result<ReadItem, LibraryError> {
        let full = absolute(&self.root, path);
        let bytes = fs::read(&full).map_err(|error| LibraryError::io(&full, error))?;
        let loaded = Item::from_slice(&bytes).map_err(|error| LibraryError::Unreadable {
            path: path.to_owned(),
            problem: FileProblem::load(&error),
        })?;
        let issues = validate_item_in(&loaded.item, &self.manifest);
        Ok(ReadItem {
            read_only: loaded.is_read_only(),
            item: loaded.item,
            path: path.to_owned(),
            issues,
        })
    }

    /// Saves a whole item: a new one gets a file named after its title in
    /// the folder for its kind; an existing one is written over its file
    /// (which keeps its name, even if the title changed). Style snapshots
    /// and `modified` are brought up to date first. Saving an unchanged item
    /// changes nothing.
    pub fn save_item(&mut self, item: Item) -> Result<Outcome, LibraryError> {
        self.save_as(item, None)
    }

    /// Saves `item` as a version that came from another library: it keeps
    /// its author and time, and records where it came from and who copied
    /// it. The version is kept even when the same person saved last.
    pub fn save_copied_item(
        &mut self,
        mut item: Item,
        from: &str,
    ) -> Result<Outcome, LibraryError> {
        let copied = opal_model::Copied {
            from: from.to_owned(),
            by: self.contributor.clone(),
            at: Some(rfc3339_utc(self.now()).into()),
            ..opal_model::Copied::default()
        };
        let mut history = item.history.take().unwrap_or_default();
        history.copied = Some(copied);
        self.save_as(item, Some(history))
    }

    /// The name recorded with each version saved here.
    #[must_use]
    pub fn contributor(&self) -> Option<&str> {
        self.contributor.as_deref()
    }

    /// Sets the name recorded with each version saved here (Your name).
    pub fn set_contributor(&mut self, name: Option<String>) {
        self.contributor = name.map(|n| n.trim().to_owned()).filter(|n| !n.is_empty());
    }

    /// Saves `item`, stamped with this computer's name and the time, or
    /// with `history` as given (a copy).
    fn save_as(
        &mut self,
        mut item: Item,
        history: Option<opal_model::ItemHistory>,
    ) -> Result<Outcome, LibraryError> {
        if item.kind() == Kind::Service {
            return Err(LibraryError::BadRequest(
                "a service is saved as a file of its own, not in the library".into(),
            ));
        }
        if item.version > ITEM_VERSION {
            return Err(LibraryError::ReadOnly(item.id));
        }
        let existing = self.primary(&item.id).map(str::to_owned);
        if let Some(path) = &existing
            && self
                .files
                .get(path)
                .and_then(|r| r.summary.as_ref())
                .is_some_and(|s| s.read_only)
        {
            return Err(LibraryError::ReadOnly(item.id));
        }
        let errors: Vec<Issue> = validate_item_in(&item, &self.manifest)
            .into_iter()
            .filter(Issue::is_error)
            .collect();
        if has_errors(&errors) {
            return Err(LibraryError::Invalid { issues: errors });
        }
        refresh_style_fallbacks(&mut item, &self.styles());
        let path = existing.unwrap_or_else(|| self.new_path(&item));
        self.place_assets(&mut item, &path, &mut BTreeSet::new())?;
        let full = absolute(&self.root, &path);
        let before = read_optional(&full)?;
        if let Some(before) = &before
            && let Ok(current) = Item::from_slice(before)
        {
            // An item saved without `created` keeps the file's.
            if item.created.is_none() {
                item.created.clone_from(&current.item.created);
            }
            let mut unchanged = item.clone();
            unchanged.modified.clone_from(&current.item.modified);
            unchanged.history.clone_from(&current.item.history);
            if history.is_none() && unchanged.to_canonical_bytes() == **before {
                return Ok(self.nothing());
            }
        }
        let now = rfc3339_utc(self.now());
        if before.is_none() && item.created.is_none() {
            item.created = Some(now.clone().into());
        }
        item.modified = Some(now.clone().into());
        let how = if history.is_some() {
            crate::versions::Record::Keep
        } else {
            crate::versions::Record::Save
        };
        item.history = Some(history.unwrap_or_else(|| opal_model::ItemHistory {
            by: self.contributor.clone(),
            at: Some(now.into()),
            ..opal_model::ItemHistory::default()
        }));
        let bytes: Arc<[u8]> = item.to_canonical_bytes().into();
        fsio::write_atomic(&full, &bytes).map_err(|error| LibraryError::io(&full, error))?;
        // Versions are a record, not the item: a version that can't be
        // written (a full disk, a read-only history folder) never stops
        // the save.
        let _ = crate::versions::record(
            &self.root,
            &item,
            &bytes,
            self.manifest.versions_to_keep(),
            how,
            self.now(),
        );
        let record = self.record_from_bytes(&full, &bytes, None);
        let changes = self.update(vec![(path.clone(), Some(record))], false);
        Ok(Outcome {
            changes,
            edits: Edits {
                library: self.id(),
                files: vec![FileEdit {
                    path,
                    before: before.map(Into::into),
                    after: Some(bytes),
                }],
                renames: Vec::new(),
            },
        })
    }

    /// Moves every file of an item to the trash.
    pub fn delete_item(&mut self, id: &ItemId) -> Result<Outcome, LibraryError> {
        let paths: Vec<String> = self
            .ids
            .get(id)
            .ok_or(LibraryError::ItemNotFound(*id))?
            .iter()
            .cloned()
            .collect();
        let item = self.read_item(id).ok().map(|read| read.item);
        let outcome = self.trash_files(&paths)?;
        // The removal log never stops a delete.
        if let Some(item) = item {
            let at = rfc3339_utc(self.now());
            let id = id.to_string();
            let _ = crate::removals::record(
                &self.root,
                &crate::removals::Removal {
                    at: &at,
                    by: self.contributor.as_deref(),
                    title: &item.title,
                    kind: item.kind().as_str(),
                    id: &id,
                },
            );
        }
        Ok(outcome)
    }

    /// Moves files that can't be read ([`Library::unreadable`]) to the
    /// trash, so the library stops listing them. Any other file is
    /// refused, and nothing moves.
    pub fn trash_unreadable(&mut self, paths: &[String]) -> Result<Outcome, LibraryError> {
        let unreadable: Vec<String> = self
            .unreadable()
            .into_iter()
            .map(|(path, _)| path)
            .collect();
        if paths.is_empty() {
            return Err(LibraryError::BadRequest("no files were given".into()));
        }
        if let Some(other) = paths.iter().find(|path| !unreadable.contains(path)) {
            return Err(LibraryError::BadRequest(format!(
                "{other} is not a file the library can't read"
            )));
        }
        self.trash_files(paths)
    }

    /// Moves files to the trash.
    pub(crate) fn trash_files(&mut self, paths: &[String]) -> Result<Outcome, LibraryError> {
        self.write_and_trash(Vec::new(), paths)
    }

    /// Copies an item as a new item with a new id, optionally with another
    /// title. Returns the new id.
    pub fn duplicate_item(
        &mut self,
        id: &ItemId,
        title: Option<String>,
    ) -> Result<(ItemId, Outcome), LibraryError> {
        let mut item = self.read_item(id)?.item;
        item.id = ItemId::generate();
        item.created = None;
        item.modified = None;
        // A copy of a starter theme is the library's own theme.
        item.metadata
            .retain(|key, _| key.as_str() != opal_model::theme::starters::STARTER_KEY);
        if let Some(title) = title {
            item.title = title;
        }
        let new = item.id;
        self.save_item(item).map(|outcome| (new, outcome))
    }

    /// Undoes an operation's edits, if no file has changed outside Opal
    /// since.
    pub fn undo(&mut self, edits: &Edits) -> Result<Vec<Change>, LibraryError> {
        let steps: Vec<_> = edits
            .files
            .iter()
            .rev()
            .map(|edit| (&edit.path, &edit.after, &edit.before))
            .collect();
        let renames: Vec<(&str, &str)> = edits
            .renames
            .iter()
            .rev()
            .map(|(from, to)| (to.as_str(), from.as_str()))
            .collect();
        self.apply(edits.library, &steps, &renames)
    }

    /// Makes an undone operation's edits again.
    pub fn redo(&mut self, edits: &Edits) -> Result<Vec<Change>, LibraryError> {
        let steps: Vec<_> = edits
            .files
            .iter()
            .map(|edit| (&edit.path, &edit.before, &edit.after))
            .collect();
        let renames: Vec<(&str, &str)> = edits
            .renames
            .iter()
            .map(|(from, to)| (from.as_str(), to.as_str()))
            .collect();
        self.apply(edits.library, &steps, &renames)
    }

    #[allow(clippy::type_complexity, reason = "path, expected and wanted bytes")]
    fn apply(
        &mut self,
        library: ItemId,
        steps: &[(&String, &Option<Arc<[u8]>>, &Option<Arc<[u8]>>)],
        renames: &[(&str, &str)],
    ) -> Result<Vec<Change>, LibraryError> {
        if library != self.id() {
            return Err(LibraryError::OtherLibrary);
        }
        for (from, to) in renames {
            if !absolute(&self.root, from).exists() || absolute(&self.root, to).exists() {
                return Err(LibraryError::ChangedOutside {
                    path: (*from).to_owned(),
                });
            }
        }
        // Check every file first, so a refusal changes nothing.
        let mut seen = BTreeSet::new();
        for (path, expected, _) in steps {
            // A path changed twice is checked against its first state.
            if seen.contains(path.as_str()) {
                continue;
            }
            let full = absolute(&self.root, path);
            let current = read_optional(&full)?;
            if current.as_deref() != expected.as_deref() {
                return Err(LibraryError::ChangedOutside {
                    path: (*path).clone(),
                });
            }
            seen.insert(path.as_str());
        }
        let now = self.now();
        let mut updates = Vec::new();
        for (path, expected, wanted) in steps {
            let full = absolute(&self.root, path);
            if let Some(bytes) = wanted {
                fsio::write_atomic(&full, bytes).map_err(|error| LibraryError::io(&full, error))?;
                // Undo and redo put back a version that is usually kept
                // already; one that isn't is added.
                if Path::new(path)
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("opal"))
                    && let Ok(loaded) = Item::from_slice(bytes)
                {
                    let _ = crate::versions::record(
                        &self.root,
                        &loaded.item,
                        bytes,
                        self.manifest.versions_to_keep(),
                        crate::versions::Record::Keep,
                        now,
                    );
                }
                let record = self.record_from_bytes(&full, bytes, None);
                updates.push(((*path).clone(), Some(record)));
            } else {
                // A file moved back (undoing a move to a folder) is written
                // at its old place by another step, so it needs no copy in
                // the trash.
                let moved = expected.as_ref().is_some_and(|bytes| {
                    steps.iter().any(|(other, _, written)| {
                        other != path && written.as_deref() == Some(&**bytes)
                    })
                });
                if moved {
                    if full.exists() {
                        fs::remove_file(&full).map_err(|error| LibraryError::io(&full, error))?;
                    }
                } else if full.exists() {
                    trash::move_to_trash(&self.root, path, now)
                        .map_err(|error| LibraryError::io(&full, error))?;
                }
                updates.push(((*path).clone(), None));
            }
        }
        for (from, to) in renames {
            crate::assets::move_file(&self.root, from, to)
                .map_err(|error| LibraryError::io(absolute(&self.root, from), error))?;
            self.index.renamed(from, to);
        }
        Ok(self.update(updates, false))
    }

    /// Removes the versions of items that are neither in the library nor
    /// in the trash, once every file could be read (so an unreadable item
    /// never loses its versions).
    fn remove_orphan_versions(&mut self) {
        if self
            .files
            .values()
            .any(|record| record.summary.is_none() || record.problem.is_some())
        {
            return;
        }
        let mut keep: BTreeSet<ItemId> = self.ids.keys().copied().collect();
        keep.extend(trash::item_ids(&self.root));
        crate::versions::remove_orphans(&self.root, &keep);
    }

    /// The kept versions of item `id`, newest first.
    #[must_use]
    pub fn versions(&self, id: &ItemId) -> Vec<crate::versions::Version> {
        crate::versions::list(&self.root, id)
    }

    /// One kept version of item `id`, by its file name.
    pub fn read_version(&self, id: &ItemId, file: &str) -> Result<Item, LibraryError> {
        crate::versions::read(&self.root, id, file).map_err(|error| {
            LibraryError::io(crate::versions::folder(&self.root, id).join(file), error)
        })
    }

    /// Looks at every file again, reading the ones that changed. For
    /// changes from outside Opal, when a watcher was not running or missed
    /// something.
    pub fn rescan(&mut self) -> (ScanReport, Vec<Change>) {
        let remembered = self.files.clone().into_iter().collect();
        self.scan(&remembered, true)
    }

    /// Looks again at files and folders a watcher reported (absolute
    /// paths). Paths outside the library or hidden are ignored.
    pub fn refresh(&mut self, paths: &[PathBuf]) -> Vec<Change> {
        let mut candidates = BTreeSet::new();
        for path in paths {
            let Some(rel) = relative(&self.root, path) else {
                continue;
            };
            if is_hidden(&rel) || rel == MANIFEST_FILE_NAME {
                continue;
            }
            // Files Opal knew under a folder that went away or was renamed.
            let prefix = format!("{rel}/");
            candidates.extend(
                self.files
                    .range(prefix.clone()..)
                    .take_while(|(known, _)| known.starts_with(&prefix))
                    .map(|(known, _)| known.clone()),
            );
            if path.is_dir() {
                let mut found = Vec::new();
                walk(&self.root, path, &mut found, &mut 0, true);
                candidates.extend(found.into_iter().map(|(rel, _)| rel));
            } else if is_item_file(&rel) {
                candidates.insert(rel);
            }
        }
        let mut updates = Vec::new();
        for rel in candidates {
            let full = absolute(&self.root, &rel);
            let previous = self.files.get(&rel);
            match fs::metadata(&full) {
                Ok(metadata) if metadata.is_file() => {
                    let stamp = Stamp::of(&metadata);
                    if previous.is_some_and(|record| record.stamp == stamp && stamp.settled()) {
                        continue;
                    }
                    let record = self.read_record(&full, &metadata, previous);
                    if previous != Some(&record) {
                        updates.push((rel, Some(record)));
                    }
                }
                _ => {
                    if previous.is_some() {
                        updates.push((rel, None));
                    }
                }
            }
        }
        self.update(updates, true)
    }

    pub(crate) fn nothing(&self) -> Outcome {
        Outcome {
            changes: Vec::new(),
            edits: Edits {
                library: self.id(),
                files: Vec::new(),
                renames: Vec::new(),
            },
        }
    }

    /// A free file name for a new item: a slug of its title in the folder
    /// for its kind.
    fn new_path(&self, item: &Item) -> String {
        self.new_path_avoiding(item, &BTreeSet::new())
    }

    /// [`Library::new_path`], also avoiding `planned` (lowercase paths about
    /// to be written in the same operation).
    pub(crate) fn new_path_avoiding(&self, item: &Item, planned: &BTreeSet<String>) -> String {
        let folder = if item.kind() == Kind::Media {
            // New media go in a folder for the month they were added.
            let (year, month, _) =
                fsio::civil_from_days(fsio::unix_seconds(self.now()).div_euclid(86_400));
            format!("{}/{year:04}/{month:02}", folder_for(&Kind::Media))
        } else {
            folder_for(&item.kind()).to_owned()
        };
        let taken: BTreeSet<String> = self.files.keys().map(|path| path.to_lowercase()).collect();
        let name = slug::unique_slug(&item.title, |candidate| {
            let path = format!("{folder}/{candidate}.opal").to_lowercase();
            taken.contains(&path) || planned.contains(&path) || absolute(&self.root, &path).exists()
        });
        format!("{folder}/{name}.opal")
    }

    /// Walks the folder, reusing what `remembered` says about files whose
    /// size and modification time have not changed.
    fn scan(
        &mut self,
        remembered: &HashMap<String, FileRecord>,
        external: bool,
    ) -> (ScanReport, Vec<Change>) {
        let mut found = Vec::new();
        let mut placeholders = 0;
        walk(
            &self.root.clone(),
            &self.root.clone(),
            &mut found,
            &mut placeholders,
            true,
        );
        let mut report = ScanReport {
            files: found.len(),
            placeholders,
            ..ScanReport::default()
        };
        let mut seen = BTreeSet::new();
        let mut updates = Vec::new();
        for (rel, metadata) in found {
            let full = absolute(&self.root, &rel);
            let previous = remembered.get(&rel);
            let record = match previous {
                Some(record) if record.stamp == Stamp::of(&metadata) && record.stamp.settled() => {
                    report.unchanged += 1;
                    // At open, an unchanged file's cache entry and search
                    // rows are already right: it only needs remembering.
                    // (`sync_index` indexes anything the index lacks.)
                    // Going through `update` would index it all again.
                    if !external {
                        if let Some(problem) = &record.problem {
                            report.unreadable.push((rel.clone(), problem.clone()));
                        }
                        if let Some(summary) = &record.summary {
                            self.ids.entry(summary.id).or_default().insert(rel.clone());
                        }
                        seen.insert(rel.clone());
                        self.files.insert(rel, record.clone());
                        continue;
                    }
                    record.clone()
                }
                _ => {
                    report.read += 1;
                    self.read_record(&full, &metadata, previous)
                }
            };
            if let Some(problem) = &record.problem {
                report.unreadable.push((rel.clone(), problem.clone()));
            }
            seen.insert(rel.clone());
            if self.files.get(&rel) != Some(&record) {
                updates.push((rel, Some(record)));
            }
        }
        let gone: Vec<String> = self
            .files
            .keys()
            .filter(|path| !seen.contains(*path))
            .cloned()
            .collect();
        updates.extend(gone.into_iter().map(|path| (path, None)));
        // At open, forget cached files that are gone without announcing it.
        if !external {
            let cached_gone: Vec<&String> =
                remembered.keys().filter(|p| !seen.contains(*p)).collect();
            self.cache.batch(|| {
                for path in cached_gone {
                    self.cache.remove(path);
                }
            });
        }
        let changes = self.update(updates, external);
        (report, changes)
    }

    /// Reads a file into a record. A file that cannot be read keeps the
    /// last good summary in `previous`, so a half-written file from a sync
    /// client does not make its item disappear.
    pub(crate) fn read_record(
        &self,
        full: &Path,
        metadata: &Metadata,
        previous: Option<&FileRecord>,
    ) -> FileRecord {
        let stamp = Stamp::of(metadata);
        match read_settling(full) {
            Ok(bytes) => {
                let hash = fsio::hash(&bytes);
                if let Some(previous) = previous
                    && previous.hash == hash
                {
                    return FileRecord {
                        stamp,
                        ..previous.clone()
                    };
                }
                self.record_from_bytes_with(stamp, hash, &bytes, previous)
            }
            Err(error) => FileRecord {
                stamp,
                hash: previous.map_or_else(String::new, |p| p.hash.clone()),
                summary: previous.and_then(|p| p.summary.clone()),
                problem: Some(FileProblem::io(&error)),
            },
        }
    }

    /// A record for bytes just written to `full`.
    fn record_from_bytes(
        &self,
        full: &Path,
        bytes: &[u8],
        previous: Option<&FileRecord>,
    ) -> FileRecord {
        let stamp = fs::metadata(full).map_or(
            Stamp {
                size: bytes.len() as u64,
                mtime_ns: 0,
            },
            |metadata| Stamp::of(&metadata),
        );
        self.record_from_bytes_with(stamp, fsio::hash(bytes), bytes, previous)
    }

    fn record_from_bytes_with(
        &self,
        stamp: Stamp,
        hash: String,
        bytes: &[u8],
        previous: Option<&FileRecord>,
    ) -> FileRecord {
        match Item::from_slice(bytes) {
            Ok(loaded) => FileRecord {
                stamp,
                hash,
                summary: Some(summarise(
                    &loaded.item,
                    loaded.is_read_only(),
                    &self.manifest,
                )),
                problem: None,
            },
            Err(error) => FileRecord {
                stamp,
                hash,
                summary: previous.and_then(|p| p.summary.clone()),
                problem: Some(FileProblem::load(&error)),
            },
        }
    }

    /// Applies new records (or removals) and works out what changed, item
    /// by item.
    pub(crate) fn update(
        &mut self,
        updates: Vec<(String, Option<FileRecord>)>,
        external: bool,
    ) -> Vec<Change> {
        if updates.is_empty() {
            return Vec::new();
        }
        let mut touched = BTreeSet::new();
        for (path, record) in &updates {
            if let Some(id) = self
                .files
                .get(path)
                .and_then(|r| r.summary.as_ref())
                .map(|s| s.id)
            {
                touched.insert(id);
            }
            if let Some(id) = record
                .as_ref()
                .and_then(|r| r.summary.as_ref())
                .map(|s| s.id)
            {
                touched.insert(id);
            }
        }
        let before: Vec<(ItemId, Option<View>)> =
            touched.iter().map(|id| (*id, self.view(id))).collect();
        let mut problems = Vec::new();
        self.cache.batch(|| {
            for (path, record) in updates {
                if let Some(id) = self
                    .files
                    .get(&path)
                    .and_then(|r| r.summary.as_ref())
                    .map(|s| s.id)
                    && let Some(paths) = self.ids.get_mut(&id)
                {
                    paths.remove(&path);
                    if paths.is_empty() {
                        self.ids.remove(&id);
                    }
                }
                if let Some(record) = record {
                    if let Some(summary) = &record.summary {
                        self.ids.entry(summary.id).or_default().insert(path.clone());
                    }
                    if let Some(problem) = &record.problem
                        && self.files.get(&path).and_then(|r| r.problem.as_ref()) != Some(problem)
                    {
                        problems.push(Change::Unreadable {
                            path: path.clone(),
                            problem: problem.clone(),
                        });
                    }
                    self.cache.put(&path, &record);
                    self.files.insert(path, record);
                } else {
                    self.cache.remove(&path);
                    self.files.remove(&path);
                }
            }
        });
        let mut changes = Vec::new();
        for (id, before) in before {
            let after = self.view(&id);
            diff(
                id,
                before.as_ref(),
                after.as_ref(),
                external,
                self.entry(&id).as_ref(),
                &mut changes,
            );
        }
        changes.extend(problems);
        self.cache.batch(|| {
            for id in &touched {
                self.index_item(id);
            }
        });
        self.publish_locations(Some(&touched));
        if !self.collected && self.index.is_ready() {
            // Hashing finished since the library opened: sweep unused
            // files now.
            self.collect_unused_assets();
        }
        changes
    }

    /// Makes the search index hold exactly the library's items: after a
    /// crash, or with a cache from before the index existed.
    fn sync_index(&self) {
        let Ok(indexed) = crate::search::indexed(&self.cache.conn) else {
            return;
        };
        let indexed: BTreeSet<String> = indexed.into_iter().collect();
        self.cache.batch(|| {
            for id in &indexed {
                if ItemId::parse(id).map_or(true, |id| !self.ids.contains_key(&id)) {
                    let _ = crate::search::remove(&self.cache.conn, id);
                }
            }
            for id in self.ids.keys() {
                if !indexed.contains(&id.to_string()) {
                    self.index_item(id);
                }
            }
        });
    }

    fn view(&self, id: &ItemId) -> Option<View> {
        let paths = self.ids.get(id)?;
        let path = self.primary(id)?.to_owned();
        let record = self.files.get(&path)?;
        Some(View {
            hash: record.hash.clone(),
            readable: record.problem.is_none(),
            summary: record.summary.clone(),
            files: paths.iter().cloned().collect(),
            path,
        })
    }
}

/// How an item looked before and after a change, to work out events.
#[derive(Debug, PartialEq)]
struct View {
    path: String,
    hash: String,
    readable: bool,
    summary: Option<ItemSummary>,
    files: Vec<String>,
}

fn diff(
    id: ItemId,
    before: Option<&View>,
    after: Option<&View>,
    external: bool,
    entry: Option<&ItemEntry>,
    changes: &mut Vec<Change>,
) {
    let files_before = before.map_or(0, |v| v.files.len());
    let files_after = after.map_or(0, |v| v.files.len());
    match (before, after, entry) {
        (None, Some(_), Some(entry)) => changes.push(Change::Added {
            entry: entry.clone(),
            external,
        }),
        (Some(_), None, _) => changes.push(Change::Removed { id, external }),
        (Some(old), Some(new), Some(entry))
            if old.path != new.path
                || old.summary != new.summary
                // A file being written (unreadable for now) is not a change
                // to the item until it can be read.
                || (old.hash != new.hash && new.readable) =>
        {
            changes.push(Change::Changed {
                entry: entry.clone(),
                external,
            });
        }
        _ => {}
    }
    let files_changed = before.map(|v| &v.files) != after.map(|v| &v.files);
    if files_after > 1 && files_changed {
        changes.push(Change::ConflictFound {
            id,
            files: after.map_or_else(Vec::new, |v| v.files.clone()),
        });
    } else if files_before > 1 && files_after <= 1 {
        changes.push(Change::ConflictResolved { id });
    }
}

/// What the library keeps about an item.
fn summarise(item: &Item, read_only: bool, manifest: &LibraryManifest) -> ItemSummary {
    let issues = validate_item_in(item, manifest);
    let errors = issues.iter().filter(|issue| issue.is_error()).count();
    ItemSummary {
        id: item.id,
        kind: item.kind(),
        title: item.title.clone(),
        version: item.version,
        read_only,
        errors: u32::try_from(errors).unwrap_or(u32::MAX),
        warnings: u32::try_from(issues.len() - errors).unwrap_or(u32::MAX),
        created: item.created.as_ref().map(|t| t.as_str().to_owned()),
        modified: item.modified.as_ref().map(|t| t.as_str().to_owned()),
        favourite: item.favourite,
        assets: item
            .assets
            .iter()
            .filter_map(|entry| entry.hash().map(str::to_owned))
            .collect(),
        asset_paths: item
            .assets
            .iter()
            .filter(|entry| entry.hash().is_some())
            .map(|entry| entry.path.clone())
            .collect(),
        style: match &item.body {
            Body::Style { content, .. } => serde_json::to_value(&content.marks).ok(),
            _ => None,
        },
        themes: themes_chosen(item),
        theme_for: match &item.body {
            Body::Theme { content, .. } => Some(content.use_for.name().to_owned()),
            _ => None,
        },
    }
}

/// The themes `item` chooses, each once, in the order it names them.
fn themes_chosen(item: &Item) -> Vec<ItemId> {
    let mut themes = Vec::new();
    let mut add = |id: Option<ItemId>| {
        if let Some(id) = id
            && !themes.contains(&id)
        {
            themes.push(id);
        }
    };
    add(item.theme.as_ref().and_then(|d| d.theme));
    if let Body::Service { content, .. } = &item.body {
        add(content.themes.default);
        add(content.themes.bible);
        for entry in &content.entries {
            add(entry.theme.as_ref().and_then(|d| d.theme));
        }
    }
    themes
}

/// Reads a file, or `None` if there is none.
pub(crate) fn read_optional(path: &Path) -> Result<Option<Vec<u8>>, LibraryError> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(LibraryError::io(path, error)),
    }
}

/// Whether a library-relative path names an item file.
pub(crate) fn is_item_file(relative: &str) -> bool {
    !is_hidden(relative)
        && relative
            .rsplit_once('.')
            .is_some_and(|(_, extension)| extension.eq_ignore_ascii_case("opal"))
}

/// Finds item files under `dir`, skipping hidden folders and files, an
/// old `services` folder and symbolic links to folders. Counts iCloud
/// placeholders and, when `tidy`, removes Opal's own temporary files left
/// by a crash.
pub(crate) fn walk(
    root: &Path,
    dir: &Path,
    found: &mut Vec<(String, Metadata)>,
    placeholders: &mut usize,
    tidy: bool,
) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if name.starts_with('.') {
            if name.ends_with(".opal.icloud") {
                *placeholders += 1;
            } else if tidy && name.ends_with(TEMP_SUFFIX) {
                remove_if_stale(&path);
            }
            continue;
        }
        if file_type.is_dir() {
            // Services are files of their own now: an old `services`
            // folder is not read.
            if dir == root && name == "services" {
                continue;
            }
            walk(root, &path, found, placeholders, tidy);
        } else if let Some(rel) = relative(root, &path)
            && is_item_file(&rel)
            && let Ok(metadata) = fs::metadata(&path)
            && metadata.is_file()
        {
            found.push((rel, metadata));
        }
    }
}

/// Reads a file, trying again a few times if something else (a virus
/// scanner, a sync client, the indexer on Windows) has it open for a moment.
/// A file that is not there fails at once.
fn read_settling(path: &Path) -> std::io::Result<Vec<u8>> {
    let mut delay = Duration::from_millis(20);
    for _ in 0..4 {
        match fs::read(path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                std::thread::sleep(delay);
                delay *= 2;
            }
            done => return done,
        }
    }
    fs::read(path)
}

/// Removes a temporary file more than a day old: one left by a crash, not
/// one another copy of Opal is writing now.
fn remove_if_stale(path: &Path) {
    let old = fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|time| time.elapsed().ok())
        .is_some_and(|age| age > Duration::from_hours(24));
    if old {
        let _ = fs::remove_file(path);
    }
}
