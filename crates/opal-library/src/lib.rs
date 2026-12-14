//! Library folders: item files, migrations, assets, search index,
//! sync-conflict handling and packaged exports.
//!
//! A library is a folder of `.opal` files with a manifest
//! (`library.opal-library`); the format is in
//! `docs/format/library-item.md`. [`Library`] opens one and keeps track of
//! what is in it:
//!
//! - **Finding items.** Every `*.opal` file anywhere in the folder is an item,
//!   whatever its name; identity is the `id` inside. Hidden files and
//!   folders (the trash, temporary files, sync clients' own folders) are
//!   skipped.
//! - **Start-up.** What was found in each file is cached in the app's cache
//!   folder ([`Options::cache_root`], keyed by library id), and files whose
//!   size and modification time are unchanged are not read again, so
//!   cloud-only files are not downloaded needlessly.
//! - **Lenient reading.** A file that cannot be read is reported, not
//!   fatal, and keeps its last good summary. Files from newer versions of
//!   Opal open read-only.
//! - **Writing.** Every write goes to a temporary file in the same folder,
//!   is flushed to disk and renamed over the original
//!   ([`fsio::write_atomic`]). Saving refreshes style snapshots and
//!   `modified` first, then writes canonical bytes.
//! - **Undo.** Every change returns its [`Edits`] (each file's bytes before
//!   and after), which [`Library::undo`] and [`Library::redo`] apply only if
//!   nobody else has changed those files since.
//! - **Conflicts.** Several files with one id (a sync client's conflicted
//!   copy, or a copied file) are listed as [`Conflict`]s and resolved with
//!   [`Library::resolve_conflict`].
//! - **Watching.** [`Watcher`] reports changed paths in debounced batches,
//!   which [`Library::refresh`] looks at; Opal's own writes do not come back
//!   as changes.
//! - **Search.** An FTS5 index in the same cache, kept up to date with every
//!   change and rebuildable from the files ([`Library::search`],
//!   [`Library::reindex`]).
//! - **Packs.** [`Library::export_pack`] writes `.opal-pack` files with
//!   everything the items use; [`Library::inspect_pack`] and
//!   [`Library::import_pack`] bring them in, safely.
//! - **Folders.** Items of the Media and Presentations tabs can be put in
//!   folders inside `media/` and `presentations/` ([`Library::folders`],
//!   [`Library::move_to_folder`]); moving renames the file and keeps the
//!   id.
//! - **Files.** Pictures, video, sound, presentations and fonts keep the
//!   names they came with, beside the items they belong to, in an item's
//!   `.files` folder, or in `fonts/`. Items name them by BLAKE3 hash, and
//!   an index of the library's files by hash, in the cache, finds them
//!   wherever they are; each is stored once.
//! - **Trash.** Deleting moves files to `.trash/<date>/`, purged after 30
//!   days; files no item uses go there too.
//!
//! The library does IO and nothing else: `opal-core` owns one on its own
//! thread and turns its [`Change`]s into events.

mod assets;
mod bibles;
mod cache;
pub mod changes;
pub mod compare;
mod conflict;
mod error;
mod files;
mod folders;
pub mod fsio;
mod index;
mod library;
mod matching;
pub mod media;
mod merge;
pub mod naming;
pub mod pack;
pub mod removals;
mod search;
pub mod settings_log;
mod stats;
mod tidy;
pub mod transfer;
mod trash;
pub mod versions;
pub mod watch;

pub use assets::{
    FILES_SUFFIX, FONTS_DIR, INCOMING_DIR, StoredAsset, clean_name, files_dir, free_name,
    target_dir,
};
pub use bibles::{BIBLE_EXTENSION, BIBLES_DIR, BibleEntry};
pub use cache::CACHE_FILE;
pub use conflict::{Conflict, ConflictFile, ConflictKind, Resolution};
pub use error::{FileProblem, LibraryError};
pub use files::{asset_path, file_hash};
pub use folders::{FolderInfo, FolderRoot, folder_name, folder_of, folder_path, natural_key};
pub use index::INDEX_FILE;
pub use library::{
    Change, Clock, Edits, FileEdit, ItemEntry, ItemSummary, Library, Options, Outcome, ReadItem,
    ScanReport, folder_for, library_name, move_folder, read_manifest, rename_library_at,
    set_history_settings_at,
};
pub use matching::{MatchedOn, SongMatch, SongQuery};
pub use naming::{CopyName, SyncClient};
pub use pack::{
    Clash, ExportReport, ImportChoices, ImportReport, ItemChoice, OpenedService, PackError,
    PackItem, PackLimits, PackPreview, PackReader, SERVICE_FORMAT, StyleChoice,
};
pub use search::{COLUMNS, SearchHit, SearchQuery, SearchResults, Sort, item_type};
pub use stats::{FolderStats, folder_stats};
pub use tidy::{DuplicateGroup, SharedField, SharedValue, song_fingerprint};
pub use trash::{KEEP_DAYS, TRASH_DIR};
pub use watch::{Batch, Watcher};
