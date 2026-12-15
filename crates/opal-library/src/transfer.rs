//! Copying items from one library to another (Copy to library).
//!
//! The items and what they use (themes, styles, pictures and other files)
//! go through an Opal file in a staging folder outside both libraries.
//! What they use is imported the way a pack is, except that a theme or
//! style the target already has by id is left as it is. Each item is then
//! saved in the target as a version that came from the source library,
//! keeping who made it and when:
//!
//! - the target hasn't the item: **added**;
//! - the target's item is the same version: **already current**;
//! - the target kept that version in its history: **made current**;
//! - otherwise the copy is a new version there: **added version**.
//!
//! Arrangements are merged: the target's own stay and the copy's new ones
//! are added. One both have that differs stops the copy until the person
//! chooses for it ([`ArrangementKeep`]): keep both (the copy's renamed
//! "… (from <library>)"), use the copied one, or keep the target's. Copying
//! never removes an arrangement, so nothing anyone planned is lost.

use std::collections::BTreeMap;
use std::path::Path;

use opal_model::{ItemId, Kind, arrangement_hash, version_hash};

use crate::LibraryError;
use crate::library::{Library, Outcome};
use crate::pack::{ImportChoices, ItemChoice, PackLimits, PackReader};

/// What copying did with one item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyOutcome {
    /// The target hadn't it.
    Added,
    /// The target's item was already this version.
    AlreadyCurrent,
    /// The target had kept this version and made it current again.
    MadeCurrent,
    /// The copy is the target's newest version.
    AddedVersion,
}

/// One copied item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopiedItem {
    /// The item's id (the same in both libraries).
    pub id: ItemId,
    /// Its title.
    pub title: String,
    /// What copying did.
    pub outcome: CopyOutcome,
    /// How many arrangements were kept twice because they differed.
    pub kept_both: usize,
}

/// An item the target hasn't by id but has something like: a song with
/// the same CCLI number, or an item of the same kind and title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lookalike {
    /// The item being copied.
    pub id: ItemId,
    /// Its title.
    pub title: String,
    /// The target's item.
    pub theirs: ItemId,
    /// The target item's title.
    pub theirs_title: String,
    /// Whether they share a CCLI number (otherwise a title).
    pub same_ccli: bool,
}

/// What to do with an arrangement both libraries have that differs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArrangementKeep {
    /// Keep the target's, and add the copy's beside it as
    /// "… (from <library>)".
    Both,
    /// Use the copied one; the target's stays in its history.
    Copied,
    /// Keep the target's and leave the copy's out.
    Mine,
}

/// How to copy: whether to add lookalikes, and the choice made for each
/// arrangement that differs, by item and arrangement id.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CopyChoices {
    /// Add items that look like ones the target has as well.
    pub add_anyway: bool,
    /// What to do with each arrangement that differs.
    pub arrangements: BTreeMap<(ItemId, String), ArrangementKeep>,
}

impl CopyChoices {
    /// The choice for arrangement `arrangement` of item `item`.
    fn keep(&self, item: ItemId, arrangement: &str) -> Option<ArrangementKeep> {
        self.arrangements
            .get(&(item, arrangement.to_owned()))
            .copied()
    }
}

/// One side of an arrangement that differs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArrangementSide {
    /// Its name.
    pub name: String,
    /// Its key, if it sets one.
    pub key: Option<String>,
    /// Its sections in order, by label (such as `V1`).
    pub order: Vec<String>,
}

/// A song's arrangement that both libraries have, by id, and that differs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DifferingArrangement {
    /// The song.
    pub item: ItemId,
    /// Its title (the copy's).
    pub title: String,
    /// The arrangement's id.
    pub arrangement: String,
    /// The target's.
    pub mine: ArrangementSide,
    /// The copy's.
    pub copied: ArrangementSide,
}

/// What [`copy_items`] did, or why it stopped.
#[derive(Debug, Clone, PartialEq)]
pub enum CopyResult {
    /// The items were copied.
    Copied {
        /// Each item, in the order asked.
        items: Vec<CopiedItem>,
        /// The target's changes, for events.
        outcomes: Vec<Outcome>,
    },
    /// Nothing was copied: these items look like ones the target has.
    /// Copy again with `add_anyway` to add them as well.
    Lookalikes(Vec<Lookalike>),
    /// Nothing was copied: these arrangements differ and have no choice
    /// in [`CopyChoices::arrangements`].
    ArrangementsDiffer(Vec<DifferingArrangement>),
}

/// Copies items `ids` from `source` into `target`, through `staging` (a
/// folder outside both libraries, emptied first). `from` names the source
/// library in the copies' history. `version` copies one kept version of
/// the only item instead of its current one: the copy carries that
/// version alone, with who made it and when. `choices` says whether to add
/// lookalikes and what to do with arrangements that differ.
///
/// # Errors
/// When an item or the version can't be read, the Opal file can't be
/// written, or the target can't be written.
pub fn copy_items(
    source: &Library,
    target: &mut Library,
    ids: &[ItemId],
    version: Option<&str>,
    from: &str,
    staging: &Path,
    choices: &CopyChoices,
) -> Result<CopyResult, LibraryError> {
    let items = items_to_copy(source, target, ids, version)?;

    if !choices.add_anyway {
        let lookalikes = lookalikes(target, &items);
        if !lookalikes.is_empty() {
            return Ok(CopyResult::Lookalikes(lookalikes));
        }
    }
    let unchosen: Vec<DifferingArrangement> = differing(target, &items)
        .into_iter()
        .filter(|row| choices.keep(row.item, &row.arrangement).is_none())
        .collect();
    if !unchosen.is_empty() {
        return Ok(CopyResult::ArrangementsDiffer(unchosen));
    }

    // What the items use, through an Opal file outside both libraries.
    let _ = std::fs::remove_dir_all(staging);
    std::fs::create_dir_all(staging).map_err(|error| LibraryError::io(staging, error))?;
    let file = staging.join("copy.opal");
    source.export_pack(ids, &file)?;
    let mut reader = PackReader::open(&file, PackLimits::default())?;
    reader
        .items
        .retain(|item| !ids.contains(&item.id) && item.kind() != Kind::Service);
    let mut import = ImportChoices::default();
    for item in &reader.items {
        if target.entry(&item.id).is_some() {
            import.items.insert(item.id, ItemChoice::Skip);
        }
    }
    let (imported, _, _, _) = target.import_reader(&mut reader, &import, None)?;
    drop(reader);
    let _ = std::fs::remove_dir_all(staging);

    let mut outcomes = vec![imported];
    let mut copied = Vec::new();
    for item in items {
        let theirs = target.read_item(&item.id).ok().map(|read| read.item);
        let (outcome, kept_both, merged) = match theirs {
            None => (CopyOutcome::Added, 0, item),
            Some(theirs) => {
                let (merged, kept_both) = merge_arrangements(&theirs, item, from, choices);
                let merged_hash = version_hash(&merged);
                if version_hash(&theirs) == merged_hash {
                    copied.push(CopiedItem {
                        id: merged.id,
                        title: merged.title.clone(),
                        outcome: CopyOutcome::AlreadyCurrent,
                        kept_both,
                    });
                    continue;
                }
                let kept = target
                    .versions(&merged.id)
                    .iter()
                    .any(|version| version.hash == merged_hash);
                let outcome = if kept {
                    CopyOutcome::MadeCurrent
                } else {
                    CopyOutcome::AddedVersion
                };
                (outcome, kept_both, merged)
            }
        };
        let id = merged.id;
        let title = merged.title.clone();
        outcomes.push(target.save_copied_item(merged, from)?);
        copied.push(CopiedItem {
            id,
            title,
            outcome,
            kept_both,
        });
    }
    Ok(CopyResult::Copied {
        items: copied,
        outcomes,
    })
}

/// The arrangements that copying `ids` (or `version` of the one item) from
/// `source` into `target` would find differing: ones both have by id whose
/// sections, order or words aren't the same. The copy asks what to do with
/// each ([`CopyChoices::arrangements`]).
///
/// # Errors
/// When an item or the version can't be read.
pub fn differing_arrangements(
    source: &Library,
    target: &Library,
    ids: &[ItemId],
    version: Option<&str>,
) -> Result<Vec<DifferingArrangement>, LibraryError> {
    let items = items_to_copy(source, target, ids, version)?;
    Ok(differing(target, &items))
}

/// The items to copy, read from `source`.
fn items_to_copy(
    source: &Library,
    target: &Library,
    ids: &[ItemId],
    version: Option<&str>,
) -> Result<Vec<opal_model::Item>, LibraryError> {
    if source.root() == target.root() {
        return Err(LibraryError::BadRequest(
            "an item can't be copied into its own library".into(),
        ));
    }
    let mut items = Vec::new();
    match (version, ids) {
        (None, _) => {
            for id in ids {
                items.push(source.read_item(id)?.item);
            }
        }
        (Some(version), [id]) => items.push(source.read_version(id, version)?),
        (Some(_), _) => {
            return Err(LibraryError::BadRequest(
                "a version can be copied for one item only".into(),
            ));
        }
    }
    Ok(items)
}

/// The arrangements of `items` that `target` has too, by id, and that
/// differ.
fn differing(target: &Library, items: &[opal_model::Item]) -> Vec<DifferingArrangement> {
    let mut found = Vec::new();
    for item in items {
        let Some(copied) = item.body.lyrics() else {
            continue;
        };
        let Ok(theirs) = target.read_item(&item.id) else {
            continue;
        };
        let Some(mine) = theirs.item.body.lyrics() else {
            continue;
        };
        for other in &copied.variations {
            let Some(own) = mine.variations.iter().find(|v| v.id == other.id) else {
                continue;
            };
            if arrangement_hash(own) != arrangement_hash(other) {
                found.push(DifferingArrangement {
                    item: item.id,
                    title: item.title.clone(),
                    arrangement: other.id.as_str().to_owned(),
                    mine: side(mine, own),
                    copied: side(copied, other),
                });
            }
        }
    }
    found
}

/// How `variation` of `lyrics` looks for choosing between two.
fn side(lyrics: &opal_model::LyricContent, variation: &opal_model::Variation) -> ArrangementSide {
    let label = |section: &opal_model::Section| {
        section
            .label
            .clone()
            .filter(|label| !label.trim().is_empty())
            .unwrap_or_else(|| section.id.as_str().to_owned())
    };
    let order = variation.order.as_ref().map_or_else(
        || lyrics.sections.iter().map(label).collect(),
        |order| {
            order
                .iter()
                .map(|id| {
                    lyrics
                        .section(id)
                        .map_or_else(|| id.as_str().to_owned(), label)
                })
                .collect()
        },
    );
    ArrangementSide {
        name: variation.name.clone(),
        key: variation.key.clone().filter(|key| !key.trim().is_empty()),
        order,
    }
}

/// `copy` with `theirs`' arrangements merged in: theirs that the copy
/// hasn't stay. One both have that differs goes as `choices` says: theirs
/// stays and the copy's is added beside it with a new id and "(from
/// <library>)" (kept both, the default), the copy's replaces theirs, or
/// theirs stays alone. Returns how many were kept twice.
fn merge_arrangements(
    theirs: &opal_model::Item,
    mut copy: opal_model::Item,
    from: &str,
    choices: &CopyChoices,
) -> (opal_model::Item, usize) {
    let item = copy.id;
    let (Some(target), Some(copied)) = (theirs.body.lyrics(), copy.body.lyrics_mut()) else {
        return (copy, 0);
    };
    let mut kept_both = 0;
    let mut merged = Vec::new();
    let mut extra = Vec::new();
    for mine in &target.variations {
        match copied.variations.iter().find(|v| v.id == mine.id) {
            None => merged.push(mine.clone()),
            Some(other) if arrangement_hash(other) == arrangement_hash(mine) => {
                merged.push(other.clone());
            }
            Some(other) => match choices.keep(item, other.id.as_str()) {
                Some(ArrangementKeep::Copied) => merged.push(other.clone()),
                Some(ArrangementKeep::Mine) => merged.push(mine.clone()),
                Some(ArrangementKeep::Both) | None => {
                    merged.push(mine.clone());
                    let mut renamed = other.clone();
                    renamed.id =
                        fresh_variation_id(&target.variations, &copied.variations, &other.id);
                    renamed.name = format!("{} (from {from})", other.name);
                    extra.push(renamed);
                    kept_both += 1;
                }
            },
        }
    }
    for other in &copied.variations {
        if !target.variations.iter().any(|v| v.id == other.id) {
            merged.push(other.clone());
        }
    }
    merged.extend(extra);
    // The same arrangements as the copy (in any order) keep its order.
    let same = merged.len() == copied.variations.len()
        && merged.iter().all(|a| {
            copied
                .variations
                .iter()
                .any(|b| a.id == b.id && arrangement_hash(a) == arrangement_hash(b))
        });
    if same {
        return (copy, 0);
    }
    copied.variations = merged;
    (copy, kept_both)
}

/// An arrangement id neither side uses: `<id>-2`, `<id>-3`…
fn fresh_variation_id(
    a: &[opal_model::Variation],
    b: &[opal_model::Variation],
    id: &opal_model::VariationId,
) -> opal_model::VariationId {
    (2..)
        .map(|n| format!("{}-{n}", id.as_str()))
        .find_map(|candidate| {
            let taken = a.iter().chain(b).any(|v| v.id.as_str() == candidate);
            if taken {
                None
            } else {
                Some(opal_model::VariationId::new(candidate))
            }
        })
        .unwrap_or_else(|| id.clone())
}

/// Items being copied that the target hasn't by id but has something
/// like: the same CCLI number (songs), or the same kind and title.
fn lookalikes(target: &Library, items: &[opal_model::Item]) -> Vec<Lookalike> {
    let new: Vec<&opal_model::Item> = items
        .iter()
        .filter(|item| target.entry(&item.id).is_none())
        .collect();
    if new.is_empty() {
        return Vec::new();
    }
    let entries = target.entries();
    let mut ccli: BTreeMap<String, (ItemId, String)> = BTreeMap::new();
    if new.iter().any(|item| ccli_of(item).is_some()) {
        for entry in entries.iter().filter(|e| e.summary.kind == Kind::Song) {
            if let Ok(read) = target.read_item(&entry.summary.id)
                && let Some(number) = ccli_of(&read.item)
            {
                ccli.entry(number)
                    .or_insert((entry.summary.id, entry.summary.title.clone()));
            }
        }
    }
    let mut found = Vec::new();
    for item in new {
        if let Some((theirs, title)) = ccli_of(item).and_then(|number| ccli.get(&number)) {
            found.push(Lookalike {
                id: item.id,
                title: item.title.clone(),
                theirs: *theirs,
                theirs_title: title.clone(),
                same_ccli: true,
            });
            continue;
        }
        let wanted = item.title.trim().to_lowercase();
        if let Some(entry) = entries.iter().find(|entry| {
            entry.summary.kind == item.kind() && entry.summary.title.trim().to_lowercase() == wanted
        }) {
            found.push(Lookalike {
                id: item.id,
                title: item.title.clone(),
                theirs: entry.summary.id,
                theirs_title: entry.summary.title.clone(),
                same_ccli: false,
            });
        }
    }
    found
}

/// A song's CCLI number, if it has one.
fn ccli_of(item: &opal_model::Item) -> Option<String> {
    let bytes = item.to_canonical_bytes();
    let json: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    json["core"]["ccli"]
        .as_str()
        .map(str::trim)
        .filter(|number| !number.is_empty())
        .map(str::to_owned)
}
