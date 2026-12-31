//! Adding, finding and placing the library's files (pictures, video,
//! sound, presentations and fonts), and sweeping unused ones into the
//! trash. See [`crate::assets`] for where files go and how they are named.

use std::collections::BTreeSet;
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use opal_model::asset::locations;
use opal_model::{AssetRef, Item, ItemId};

use crate::assets::{
    self, GRACE, INCOMING_DIR, StoredAsset, free_name, hold, is_collectable, join, move_file,
    parent, receive, target_dir, touch, waiting,
};
use crate::error::LibraryError;
use crate::fsio::absolute;
use crate::index::hash_file;
use crate::library::Library;
use crate::trash;

/// Where the file `asset` of the library at `root` is now, if the open
/// library knows it and it is there.
#[must_use]
pub fn asset_path(root: &Path, asset: &AssetRef) -> Option<PathBuf> {
    let found = locations::lookup(root, asset.hash()?)?;
    let path = absolute(root, &found);
    path.is_file().then_some(path)
}

/// The reference a file's contents would have (`blake3:<hash>`), read in
/// pieces so large files are not held in memory.
///
/// # Errors
///
/// When the file cannot be read.
pub fn file_hash(path: &Path) -> io::Result<AssetRef> {
    Ok(AssetRef::blake3(&hash_file(path)?))
}

/// Once every file is hashed: puts right the files the table of
/// locations has at a path that is gone or holds something else.
pub(crate) fn correct_locations(root: &Path, files: &[(String, String)]) {
    for (hash, path) in locations::all(root) {
        let there = files.iter().any(|(p, h)| *p == path && *h == hash);
        if there || path.starts_with(INCOMING_DIR) {
            continue;
        }
        if let Some((found, _)) = files.iter().find(|(_, h)| *h == hash) {
            locations::record(root, &hash, found);
        }
    }
}

impl Library {
    /// Copies a file into the library and returns its reference. A file
    /// the library already has (by its contents) is not copied again but
    /// used where it is. A new one waits, hidden, until an item that uses
    /// it is saved, which puts it in its place.
    pub fn add_asset(&mut self, source: &Path) -> Result<StoredAsset, LibraryError> {
        let name = source
            .file_name()
            .map_or_else(|| "file".to_owned(), |n| n.to_string_lossy().into_owned());
        self.add_asset_named(source, &name)
    }

    /// [`Library::add_asset`], keeping the file under `name` (with its
    /// extension) rather than its own name.
    pub fn add_asset_named(
        &mut self,
        source: &Path,
        name: &str,
    ) -> Result<StoredAsset, LibraryError> {
        let mut input = File::open(source).map_err(|error| LibraryError::io(source, error))?;
        self.take_in(&mut input, name, None)
            .map_err(|error| LibraryError::io(source, error))
    }

    /// Adds `bytes`, a file called `name` (with its extension), as
    /// [`Library::add_asset`] does.
    pub fn add_asset_bytes(
        &mut self,
        bytes: &[u8],
        name: &str,
    ) -> Result<StoredAsset, LibraryError> {
        let mut input = bytes;
        let root = self.root.clone();
        self.take_in(&mut input, name, None)
            .map_err(|error| LibraryError::io(&root, error))
    }

    /// Takes in a file from `input`, as [`Library::add_asset`] does. With
    /// `expected`, a file with another hash is refused.
    pub(crate) fn take_in(
        &mut self,
        input: &mut dyn Read,
        name: &str,
        expected: Option<&str>,
    ) -> io::Result<StoredAsset> {
        let (hash, size, temp) = receive(&self.root, input, expected)?;
        if let Some(found) = self.index.find(&hash, Some(size)) {
            let _ = std::fs::remove_file(&temp);
            touch(&self.root, &found);
            locations::record(&self.root, &hash, &found);
            return Ok(StoredAsset {
                asset: AssetRef::blake3(&hash),
                path: found,
                size,
                existing: true,
            });
        }
        let existing = waiting(&self.root, &hash).is_some();
        let path = hold(&self.root, &temp, &hash, name)?;
        touch(&self.root, &path);
        locations::record(&self.root, &hash, &path);
        Ok(StoredAsset {
            asset: AssetRef::blake3(&hash),
            path,
            size,
            existing,
        })
    }

    /// Where the file `asset` is, relative to the library folder: at
    /// `hint` if the file there has that hash, otherwise wherever the
    /// library's index of files finds it, or where it waits to be placed.
    #[must_use]
    pub fn find_asset(&self, asset: &AssetRef, hint: Option<&str>) -> Option<String> {
        let hash = asset.hash()?;
        if let Some(hint) = hint.filter(|h| opal_model::asset::is_library_path(h))
            && self.index.hash_at(hint).as_deref() == Some(hash)
        {
            return Some(hint.to_owned());
        }
        self.index
            .find(hash, None)
            .or_else(|| waiting(&self.root, hash))
    }

    /// Whether the library has a file with this hash.
    #[must_use]
    pub fn has_asset(&self, hash: &str) -> bool {
        self.find_asset(
            &AssetRef::blake3(hash),
            locations::lookup(&self.root, hash).as_deref(),
        )
        .is_some()
    }

    /// Whether every file in the library has been hashed since it opened.
    /// Until then, finding moved files and noticing duplicates compare only
    /// files of the same size.
    #[must_use]
    pub fn files_indexed(&self) -> bool {
        self.index.is_ready()
    }

    /// Waits until every file in the library has been hashed.
    pub fn wait_for_files(&mut self) {
        self.index.wait();
        if !self.collected {
            self.collect_unused_assets();
        }
    }

    /// Puts each file `item` uses in its place for the item saved at
    /// `item_path`, and corrects the paths in its `assets`: a file waiting
    /// to be placed goes where [`assets::target_dir`] says (its name made
    /// free there, also avoiding `planned`, which it is added to); a file
    /// that moved is found by its hash; a file in the trash comes back.
    pub(crate) fn place_assets(
        &mut self,
        item: &mut Item,
        item_path: &str,
        planned: &mut BTreeSet<String>,
    ) -> Result<(), LibraryError> {
        for at in 0..item.assets.len() {
            let entry = &item.assets[at];
            let Some(hash) = entry.hash().map(str::to_owned) else {
                continue;
            };
            let asset = entry.asset();
            let hint = (!entry.path.is_empty() && !entry.path.starts_with(INCOMING_DIR))
                .then(|| entry.path.clone());
            if let Some(hint) = &hint
                && opal_model::asset::is_library_path(hint)
                && self.index.hash_at(hint).as_deref() == Some(hash.as_str())
            {
                locations::record(&self.root, &hash, hint);
                continue;
            }
            let placed = if let Some(from) = waiting(&self.root, &hash) {
                let name = from.rsplit('/').next().unwrap_or(&from).to_owned();
                let dir = target_dir(item, item_path, &asset, &name);
                let to = join(&dir, &free_name(&self.root, &dir, &name, planned));
                move_file(&self.root, &from, &to)
                    .map_err(|error| LibraryError::io(absolute(&self.root, &from), error))?;
                self.index.record(&to, &hash);
                Some(to)
            } else if let Some(found) = self.index.find(&hash, None) {
                Some(found)
            } else {
                hint.as_deref()
                    .and_then(|hint| self.restore_from_trash(hint, &hash))
            };
            if let Some(path) = placed {
                planned.insert(path.to_lowercase());
                locations::record(&self.root, &hash, &path);
                item.assets[at].path = path;
            }
        }
        Ok(())
    }

    /// Brings the file that was at `rel` back from the trash, if the trash
    /// has it with `hash`. Returns where it went (`rel`, or a free name
    /// beside it).
    fn restore_from_trash(&self, rel: &str, hash: &str) -> Option<String> {
        let trashed = trash::find_file(&self.root, rel)?;
        if hash_file(&absolute(&self.root, &trashed)).ok()? != hash {
            return None;
        }
        let dir = parent(rel);
        let name = rel.rsplit('/').next().unwrap_or(rel);
        let to = join(dir, &free_name(&self.root, dir, name, &BTreeSet::new()));
        move_file(&self.root, &trashed, &to).ok()?;
        self.index.record(&to, hash);
        Some(to)
    }

    /// Follows presentation files that were saved again where they are
    /// (opened from the library and edited in their app): each
    /// presentation whose file no longer holds what the item says is
    /// pointed at what the file holds now, so it is still the item's file
    /// and is never taken for one nothing uses. With `paths`, only the
    /// files among them are looked at; without, every presentation's.
    /// Returns what changed, for events; the changes can't be undone, as
    /// the file's earlier contents are gone.
    pub fn follow_saved_files(&mut self, paths: Option<&[PathBuf]>) -> Vec<crate::Change> {
        let only: Option<BTreeSet<String>> = paths.map(|paths| {
            paths
                .iter()
                .filter_map(|path| crate::fsio::relative(&self.root, path))
                .collect()
        });
        // The items to look at, with the file each names and its hash.
        let mut stale = Vec::new();
        for entry in self.entries() {
            let summary = &entry.summary;
            if summary.read_only
                || entry.problem.is_some()
                || summary.kind != opal_model::Kind::Presentation
            {
                continue;
            }
            for (hash, path) in summary.assets.iter().zip(&summary.asset_paths) {
                if path.is_empty() || only.as_ref().is_some_and(|only| !only.contains(path)) {
                    continue;
                }
                if let Some(now) = self.index.hash_at(path)
                    && now != *hash
                {
                    stale.push((summary.id, hash.clone(), now));
                }
            }
        }
        let mut changes = Vec::new();
        for (id, was, now) in stale {
            let Ok(read) = self.read_item(&id) else {
                continue;
            };
            let mut item = read.item;
            let (old, new) = (AssetRef::blake3(&was), AssetRef::blake3(&now));
            let opal_model::Body::Presentation { content, .. } = &mut item.body else {
                continue;
            };
            // Only the file it shows: its pictures and fonts are Opal's.
            if content.asset != old {
                continue;
            }
            content.asset = new;
            for entry in &mut item.assets {
                if entry.blake3 == was {
                    entry.blake3.clone_from(&now);
                }
            }
            if let Ok(outcome) = self.save_item(item) {
                changes.extend(outcome.changes);
            }
        }
        changes
    }

    /// Moves files no item uses (and not used for a day) to the trash:
    /// only once every file has been hashed and every item file could be
    /// read, so nothing in use is mistaken for unused. Only files Opal
    /// keeps for items are swept ([`assets::is_collectable`]). Files that
    /// waited to be placed for a day are removed. Returns how many files
    /// went.
    pub fn collect_unused_assets(&mut self) -> usize {
        if !self.index.is_ready()
            || self
                .files
                .values()
                .any(|record| record.summary.is_none() || record.problem.is_some())
        {
            return 0;
        }
        self.collected = true;
        // A presentation's file saved again while the library was closed
        // is still its file.
        let _ = self.follow_saved_files(None);
        let used: BTreeSet<&str> = self
            .files
            .values()
            .filter_map(|record| record.summary.as_ref())
            .flat_map(|summary| summary.assets.iter().map(String::as_str))
            .collect();
        // Files only kept versions use stay, so a version can be made
        // current again with everything it needs.
        let in_versions = crate::versions::assets_in_use(&self.root);
        let now = self.now();
        let now_ns = crate::fsio::unix_seconds(now).saturating_mul(1_000_000_000);
        let grace_ns = i64::try_from(GRACE.as_nanos()).unwrap_or(i64::MAX);
        let mut moved = 0;
        for (path, hash, mtime_ns) in self.index.files() {
            if used.contains(hash.as_str())
                || in_versions.contains(hash.as_str())
                || !is_collectable(&path)
                || now_ns.saturating_sub(mtime_ns) < grace_ns
            {
                continue;
            }
            if trash::move_to_trash(&self.root, &path, now).is_ok() {
                self.index.forget(&path);
                locations::forget(&self.root, &hash);
                moved += 1;
            }
        }
        moved + assets::clear_incoming(&self.root, now)
    }

    /// Records where each file the items `ids` use is (every item's, with
    /// `None`), for code that draws and plays them.
    pub(crate) fn publish_locations(&self, ids: Option<&BTreeSet<ItemId>>) {
        let mut found = Vec::new();
        for record in self.files.values() {
            let Some(summary) = &record.summary else {
                continue;
            };
            if ids.is_some_and(|ids| !ids.contains(&summary.id)) {
                continue;
            }
            for (at, hash) in summary.assets.iter().enumerate() {
                let hint = summary.asset_paths.get(at).filter(|p| !p.is_empty());
                let here = hint.filter(|hint| {
                    opal_model::asset::is_library_path(hint) && absolute(&self.root, hint).is_file()
                });
                let path = here.cloned().or_else(|| {
                    self.index
                        .find(hash, None)
                        .or_else(|| waiting(&self.root, hash))
                });
                if let Some(path) = path {
                    found.push((hash.clone(), path));
                }
            }
        }
        locations::record_all(
            &self.root,
            found
                .iter()
                .map(|(hash, path)| (hash.as_str(), path.as_str())),
        );
    }
}
