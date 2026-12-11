//! What’s new in a shared library: what others added or saved since this
//! computer last looked.
//!
//! Only item files changed since then are read, so a large library with one
//! change reads one file (and, for that item, one kept version). Removals
//! don’t count. A song’s new arrangements are listed on their own.

use std::fs;
use std::path::Path;
use std::time::SystemTime;

use opal_model::{Item, Kind};

use crate::fsio::rfc3339_utc;
use crate::library::is_item_file;

/// How an item changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// Added since this computer last looked.
    New,
    /// Saved since then.
    Updated,
    /// A song’s arrangement added since then (its name).
    Arrangement(String),
}

/// One row of What’s new.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SharedChange {
    /// The item’s id.
    pub id: opal_model::ItemId,
    /// Its title.
    pub title: String,
    /// Its kind.
    pub kind: Kind,
    /// What changed.
    pub change: Change,
    /// Who saved it, if they gave a name.
    pub by: Option<String>,
    /// When it was saved (RFC 3339).
    pub when: String,
    /// The item file’s size, in bytes.
    pub size: u64,
}

/// What changed in the library at `root` since `since`, leaving out what
/// `me` saved. Sorted by title.
#[must_use]
pub fn since(root: &Path, since: SystemTime, me: Option<&str>) -> Vec<SharedChange> {
    let mut files = Vec::new();
    walk(root, root, since, &mut files);
    let me = me
        .map(|me| me.trim().to_lowercase())
        .filter(|me| !me.is_empty());
    let looked = to_millis(since);
    let mut rows = Vec::new();
    for (path, modified, size) in files {
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        let Ok(opal_model::LoadedItem { item, .. }) = Item::from_slice(&bytes) else {
            continue;
        };
        if item.kind() == Kind::Service {
            continue;
        }
        let by = item.history.as_ref().and_then(|history| history.by.clone());
        if me.is_some() && by.as_deref().map(|by| by.trim().to_lowercase()) == me {
            continue;
        }
        let when = item
            .history
            .as_ref()
            .and_then(|history| history.at.as_ref())
            .map_or_else(|| rfc3339_utc(modified), |at| at.as_str().to_owned());
        // The version this computer could have seen: the newest kept before
        // it last looked (the list is newest first).
        let before = crate::versions::list(root, &item.id)
            .into_iter()
            .find(|version| version.arrived <= looked)
            .and_then(|version| crate::versions::read(root, &item.id, &version.file).ok());
        let row = |change| SharedChange {
            id: item.id,
            title: item.title.clone(),
            kind: item.kind(),
            change,
            by: by.clone(),
            when: when.clone(),
            size,
        };
        let Some(before) = before else {
            // With no versions kept, when it was made says which.
            let made_before = item.created.as_ref().is_some_and(|created| {
                created.as_str().get(..19).unwrap_or_default()
                    < looked.get(..19).unwrap_or_default()
            });
            rows.push(row(if made_before {
                Change::Updated
            } else {
                Change::New
            }));
            continue;
        };
        let added = added_arrangements(&before, &item);
        let mut rest = item.clone();
        if let Some(lyrics) = rest.body.lyrics_mut() {
            lyrics
                .variations
                .retain(|variation| !added.contains(&variation.name));
        }
        if opal_model::version_hash(&rest) != opal_model::version_hash(&before) {
            rows.push(row(Change::Updated));
        }
        rows.extend(added.into_iter().map(|name| row(Change::Arrangement(name))));
    }
    rows.sort_by(|a, b| {
        a.title
            .to_lowercase()
            .cmp(&b.title.to_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    });
    rows
}

/// `time` as versions record their arrival: `2026-12-08T09:14:03.120Z`.
fn to_millis(time: SystemTime) -> String {
    let millis = time
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.subsec_millis());
    let seconds = rfc3339_utc(time);
    format!("{}.{millis:03}Z", seconds.trim_end_matches('Z'))
}

/// The names of `now`’s arrangements that `before` hasn’t.
fn added_arrangements(before: &Item, now: &Item) -> Vec<String> {
    let (Some(before), Some(now)) = (before.body.lyrics(), now.body.lyrics()) else {
        return Vec::new();
    };
    now.variations
        .iter()
        .filter(|variation| !before.variations.iter().any(|old| old.id == variation.id))
        .map(|variation| variation.name.clone())
        .collect()
}

/// Item files under `dir` changed after `since`, skipping hidden files and
/// folders and an old `services` folder.
fn walk(
    root: &Path,
    dir: &Path,
    since: SystemTime,
    found: &mut Vec<(std::path::PathBuf, SystemTime, u64)>,
) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            if dir == root && name == "services" {
                continue;
            }
            walk(root, &entry.path(), since, found);
        } else if file_type.is_file()
            && is_item_file(name)
            && let Ok(metadata) = entry.metadata()
            && let Ok(modified) = metadata.modified()
            && modified > since
        {
            found.push((entry.path(), modified, metadata.len()));
        }
    }
}
