//! Earlier versions of items, kept in `.history/<item id>/`.
//!
//! Each version is a full copy of the item file, named by when it arrived
//! in this library and the start of its version hash:
//! `2026-12-08T09-14-03.120Z--3f9a1c2e.opal`. A computer only ever adds
//! files with new names, so sync services never see two computers write the
//! same file. The folder is hidden, so the scan and the search index never
//! see it. See `docs/format/library-item.md` (Versions).

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use opal_model::{Item, ItemHistory, ItemId, VersionHash, version_hash};

use crate::fsio;

/// The hidden folder that holds every item's versions.
pub const HISTORY_DIR: &str = ".history";

/// One kept version of an item.
#[derive(Debug, Clone, PartialEq)]
pub struct Version {
    /// The version file's name, which sorts by when it arrived.
    pub file: String,
    /// When it arrived in this library (UTC, RFC 3339).
    pub arrived: String,
    /// Its version hash.
    pub hash: VersionHash,
    /// Who wrote it and when, as recorded in the item.
    pub history: Option<ItemHistory>,
}

/// How a save is recorded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Record {
    /// An ordinary save: a run of saves by one person keeps one version.
    Save,
    /// A version that came from somewhere else (a copy, or undo putting an
    /// earlier version back): added unless an identical version is kept.
    Keep,
}

/// The folder holding the versions of item `id`.
#[must_use]
pub fn folder(root: &Path, id: &ItemId) -> PathBuf {
    root.join(HISTORY_DIR).join(id.to_string())
}

/// The kept versions of item `id`, newest first. A file that can't be read
/// is left out.
#[must_use]
pub fn list(root: &Path, id: &ItemId) -> Vec<Version> {
    let mut versions: Vec<Version> = file_names(&folder(root, id))
        .into_iter()
        .filter_map(|file| {
            let bytes = fs::read(folder(root, id).join(&file)).ok()?;
            let item = Item::from_slice(&bytes).ok()?.item;
            Some(Version {
                arrived: arrived_from_name(&file)?,
                hash: version_hash(&item),
                history: item.history,
                file,
            })
        })
        .collect();
    versions.sort_by(|a, b| b.file.cmp(&a.file));
    versions
}

/// Reads one kept version of item `id`.
pub fn read(root: &Path, id: &ItemId, file: &str) -> io::Result<Item> {
    if file.contains(['/', '\\']) || !is_opal_file(file) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "not a version file",
        ));
    }
    let bytes = fs::read(folder(root, id).join(file))?;
    Item::from_slice(&bytes)
        .map(|loaded| loaded.item)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error.to_string()))
}

/// Records `bytes`, the item just written, as its newest version, then
/// keeps at most `keep` versions (never removing the one matching the
/// item). With `keep` 0 the item keeps no versions at all.
pub(crate) fn record(
    root: &Path,
    item: &Item,
    bytes: &[u8],
    keep: usize,
    how: Record,
    now: SystemTime,
) -> io::Result<()> {
    let dir = folder(root, &item.id);
    let hash = version_hash(item);
    if keep == 0 {
        if dir.exists() {
            fs::remove_dir_all(&dir)?;
        }
        return Ok(());
    }
    let kept = list(root, &item.id);
    match how {
        Record::Keep => {
            if kept.iter().any(|version| version.hash == hash) {
                return prune(root, &item.id, keep, &hash);
            }
        }
        Record::Save => {
            // A run of saves by one person leaves one version.
            if let Some(newest) = kept.first()
                && same_author(newest.history.as_ref(), item.history.as_ref())
            {
                fs::remove_file(dir.join(&newest.file))?;
            }
        }
    }
    fs::create_dir_all(&dir)?;
    let mut name = file_name(now, &hash);
    // Two saves in the same millisecond: the later one sorts after.
    let mut n = 2;
    while dir.join(&name).exists() {
        name = format!("{}-{n}--{}.opal", stamp(now), hash.short());
        n += 1;
    }
    fsio::write_atomic(&dir.join(name), bytes)?;
    prune(root, &item.id, keep, &hash)
}

/// Whether the newest version was written by the same person as the item
/// being saved now, and wasn't a copy (a copied version is kept, so the
/// copy can be undone).
fn same_author(newest: Option<&ItemHistory>, now: Option<&ItemHistory>) -> bool {
    let (Some(newest), Some(now)) = (newest, now) else {
        return newest.is_none() && now.is_some_and(|h| h.by.is_none());
    };
    newest.copied.is_none() && now.copied.is_none() && newest.by == now.by
}

/// Removes the oldest versions of item `id` beyond `keep`, never the one
/// with hash `current`.
fn prune(root: &Path, id: &ItemId, keep: usize, current: &VersionHash) -> io::Result<()> {
    let dir = folder(root, id);
    let versions = list(root, id);
    let mut kept = 0;
    let mut current_kept = false;
    let mut remove = Vec::new();
    for version in &versions {
        let is_current = !current_kept && &version.hash == current;
        if kept < keep || is_current {
            kept += 1;
            current_kept |= is_current;
        } else {
            remove.push(version.file.clone());
        }
    }
    // If the current version was kept past the limit, drop the oldest
    // other one instead.
    while kept > keep {
        let Some(oldest) = versions
            .iter()
            .rev()
            .find(|v| &v.hash != current && !remove.contains(&v.file))
        else {
            break;
        };
        remove.push(oldest.file.clone());
        kept -= 1;
    }
    for file in remove {
        fs::remove_file(dir.join(file))?;
    }
    Ok(())
}

/// The file hashes (64 hex digits) that kept versions use, so files only
/// old versions need aren't taken for unused.
#[must_use]
pub(crate) fn assets_in_use(root: &Path) -> BTreeSet<String> {
    let mut used = BTreeSet::new();
    let Ok(items) = fs::read_dir(root.join(HISTORY_DIR)) else {
        return used;
    };
    for dir in items.flatten() {
        for file in file_names(&dir.path()) {
            if let Ok(bytes) = fs::read(dir.path().join(file))
                && let Ok(loaded) = Item::from_slice(&bytes)
            {
                used.extend(
                    loaded
                        .item
                        .asset_refs()
                        .iter()
                        .filter_map(|asset| asset.hash().map(str::to_owned)),
                );
            }
        }
    }
    used
}

/// Removes the versions of items that are neither in the library nor in
/// the trash. Returns how many items' versions went.
pub(crate) fn remove_orphans(root: &Path, keep_ids: &BTreeSet<ItemId>) -> usize {
    let Ok(items) = fs::read_dir(root.join(HISTORY_DIR)) else {
        return 0;
    };
    let mut removed = 0;
    for dir in items.flatten() {
        let id = dir
            .file_name()
            .to_str()
            .and_then(|name| name.parse::<ItemId>().ok());
        if let Some(id) = id
            && !keep_ids.contains(&id)
            && fs::remove_dir_all(dir.path()).is_ok()
        {
            removed += 1;
        }
    }
    removed
}

/// Whether `name` is an item file's name.
fn is_opal_file(name: &str) -> bool {
    Path::new(name)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("opal"))
}

fn file_names(dir: &Path) -> Vec<String> {
    fs::read_dir(dir).map_or_default(|entries| {
        entries
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|name| is_opal_file(name) && !name.starts_with('.'))
            .collect()
    })
}

/// `2026-12-08T09-14-03.120Z`: a time that sorts as text and is a valid
/// file name everywhere.
fn stamp(time: SystemTime) -> String {
    let rfc = fsio::rfc3339_utc(time);
    let millis = time
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.subsec_millis());
    let base = rfc.trim_end_matches('Z').replace(':', "-");
    let base = base.split('.').next().unwrap_or(&base).to_owned();
    format!("{base}.{millis:03}Z")
}

fn file_name(time: SystemTime, hash: &VersionHash) -> String {
    format!("{}--{}.opal", stamp(time), hash.short())
}

/// The RFC 3339 time in a version file's name.
fn arrived_from_name(name: &str) -> Option<String> {
    let (time, _) = name.split_once("--")?;
    let time = time.split('-').take(5).collect::<Vec<_>>();
    if time.len() < 5 {
        return None;
    }
    // 2026, 12, 08T09, 14, 03.120Z → 2026-12-08T09:14:03.120Z
    Some(format!(
        "{}-{}-{}:{}:{}",
        time[0], time[1], time[2], time[3], time[4]
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn stamps_sort_and_read_back() {
        let time = UNIX_EPOCH + Duration::from_millis(1_796_651_276_120);
        let stamp = stamp(time);
        assert!(!stamp.contains(':'), "{stamp}");
        let name = format!("{stamp}--3f9a1c2e.opal");
        let arrived = arrived_from_name(&name).unwrap();
        assert_eq!(arrived, "2026-12-07T13:47:56.120Z");
        let later = super::stamp(time + Duration::from_millis(5));
        assert!(later > stamp);
    }
}
