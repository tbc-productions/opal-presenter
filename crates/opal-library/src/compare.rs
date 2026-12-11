//! Compare libraries: what one library has that another hasn't.
//!
//! Items match by id. An item of the same kind and title (letter case and
//! spaces aside) counts as there too, so a song added separately to each
//! library isn't offered twice. Where both have a song, its arrangements
//! the other hasn't are listed on their own rows.

use opal_model::AssetRef;

use crate::library::{ItemEntry, Library};

/// A row of Compare libraries: an item, or one arrangement of a song, that
/// `from` has and `other` hasn't.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Missing {
    /// The item's id in `from`.
    pub id: opal_model::ItemId,
    /// Its title.
    pub title: String,
    /// Its kind.
    pub kind: opal_model::Kind,
    /// For an arrangement row, the arrangement's name.
    pub arrangement: Option<String>,
    /// What copying it adds to `other`, in bytes: the item's file and the
    /// files it uses that `other` hasn't.
    pub size: u64,
    /// Who saved it last, if known.
    pub by: Option<String>,
    /// When it was last changed, as written.
    pub changed: Option<String>,
}

/// What `from` has that `other` hasn't, sorted by title.
#[must_use]
pub fn missing(from: &Library, other: &Library) -> Vec<Missing> {
    let theirs = other.entries();
    let key = |entry: &ItemEntry| {
        (
            entry.summary.kind.clone(),
            entry.summary.title.trim().to_lowercase(),
        )
    };
    let their_keys: std::collections::HashSet<_> = theirs.iter().map(key).collect();
    let mut rows = Vec::new();
    for entry in from.entries() {
        if entry.problem.is_some() || entry.summary.kind == opal_model::Kind::Service {
            continue;
        }
        let id = entry.summary.id;
        let read = from.read_item(&id).ok().map(|read| read.item);
        let by = read
            .as_ref()
            .and_then(|item| item.history.as_ref())
            .and_then(|history| history.by.clone());
        if other.entry(&id).is_some() {
            // Both have it: the arrangements only `from` has.
            let (Some(mine), Ok(there)) = (read.as_ref(), other.read_item(&id)) else {
                continue;
            };
            let (Some(mine), Some(there)) = (mine.body.lyrics(), there.item.body.lyrics()) else {
                continue;
            };
            for variation in &mine.variations {
                if !there.variations.iter().any(|v| v.id == variation.id) {
                    rows.push(Missing {
                        id,
                        title: entry.summary.title.clone(),
                        kind: entry.summary.kind.clone(),
                        arrangement: Some(variation.name.clone()),
                        size: 0,
                        by: by.clone(),
                        changed: entry.summary.modified.clone(),
                    });
                }
            }
            continue;
        }
        if their_keys.contains(&key(&entry)) {
            continue;
        }
        let file = std::fs::metadata(from.root().join(&entry.path)).map_or(0, |m| m.len());
        let files: u64 = entry
            .summary
            .assets
            .iter()
            .filter(|hash| !other.has_asset(hash))
            .filter_map(|hash| from.find_asset(&AssetRef::blake3(hash), None))
            .filter_map(|path| std::fs::metadata(from.root().join(path)).ok())
            .map(|m| m.len())
            .sum();
        rows.push(Missing {
            id,
            title: entry.summary.title.clone(),
            kind: entry.summary.kind.clone(),
            arrangement: None,
            size: file + files,
            by,
            changed: entry.summary.modified.clone(),
        });
    }
    rows.sort_by(|a, b| {
        a.title
            .to_lowercase()
            .cmp(&b.title.to_lowercase())
            .then_with(|| a.arrangement.cmp(&b.arrangement))
    });
    rows
}
