//! Changing an item's changes to its theme (`theme.overrides`) a property
//! at a time, for the whole item, a section or one slide: what the song
//! and slides editor's slide properties do (`editor.change_slide`).
//!
//! A change is written like one level of [items'
//! changes](../../../docs/format/theme.md#items-changes): `master`,
//! `background`, `footer`, `transition` and `layers` (changes to layers by
//! id). As for the `theme.*` commands, `null` **removes** a property, so
//! the level follows the one below again, and the objects that group
//! properties (`background`, `layers`, each layer's `frame`, `format`,
//! `format.outline`, `format.shadow`, `fitting`…) merge member by member.
//!
//! Removing a property at a level also removes it from every level under
//! it, so resetting the whole item's font leaves no section or slide with a
//! font of its own.

use serde_json::{Map, Value};

use crate::ids::{AssetRef, SectionId};
use crate::item::{Item, ThemeRef};

use super::edit::EditError;
use super::overrides::{OverrideSet, ThemeOverrides};

/// Which slides a change is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    /// Every slide of the item.
    Item,
    /// Every slide of one section.
    Section(SectionId),
    /// One slide of a section, by its index from 0.
    Slide {
        /// The section.
        section: SectionId,
        /// The slide's index within the section.
        index: usize,
    },
}

impl Scope {
    /// The section the scope is in, if it is narrower than the item.
    #[must_use]
    pub const fn section(&self) -> Option<&SectionId> {
        match self {
            Self::Item => None,
            Self::Section(section) | Self::Slide { section, .. } => Some(section),
        }
    }
}

/// The properties a level can set, and the groups among them that merge
/// member by member (beyond `layers`, each layer, and `background`).
const LEVEL_KEYS: [&str; 5] = ["master", "background", "footer", "transition", "layers"];
const LAYER_GROUPS: [&str; 8] = [
    "frame",
    "frame.x",
    "frame.y",
    "format",
    "format.outline",
    "format.shadow",
    "fitting",
    "stroke",
];

/// Whether the property at `path` (keys from the level) merges member by
/// member.
fn is_group(path: &[&str]) -> bool {
    match path {
        ["background" | "layers"] | ["layers", _] => true,
        ["layers", _, rest @ ..] => LAYER_GROUPS.contains(&rest.join(".").as_str()),
        _ => false,
    }
}

/// Applies `changes` over `target`: `null` removes, groups merge, and the
/// rest replaces whole. Groups left empty are removed.
fn merge(target: &mut Map<String, Value>, changes: &Map<String, Value>, path: &mut Vec<String>) {
    for (key, change) in changes {
        path.push(key.clone());
        let keys: Vec<&str> = path.iter().map(String::as_str).collect();
        match change {
            Value::Null => {
                target.remove(key);
            }
            Value::Object(members) if is_group(&keys) => {
                let entry = target
                    .entry(key.clone())
                    .or_insert_with(|| Value::Object(Map::new()));
                if !entry.is_object() {
                    *entry = Value::Object(Map::new());
                }
                if let Value::Object(inner) = entry {
                    merge(inner, members, path);
                    if inner.is_empty() {
                        target.remove(key);
                    }
                }
            }
            other => {
                target.insert(key.clone(), other.clone());
            }
        }
        path.pop();
    }
}

/// Only the removals in `changes` (its `null`s, with the groups they are
/// in), to make at the levels under the one changed. `None` when there are
/// none.
fn removals(changes: &Map<String, Value>, path: &mut Vec<String>) -> Option<Map<String, Value>> {
    let mut out = Map::new();
    for (key, change) in changes {
        path.push(key.clone());
        let keys: Vec<&str> = path.iter().map(String::as_str).collect();
        match change {
            Value::Null => {
                out.insert(key.clone(), Value::Null);
            }
            Value::Object(members) if is_group(&keys) => {
                if let Some(inner) = removals(members, path) {
                    out.insert(key.clone(), Value::Object(inner));
                }
            }
            _ => {}
        }
        path.pop();
    }
    (!out.is_empty()).then_some(out)
}

fn shape(error: &serde_json::Error) -> EditError {
    EditError::Shape(error.to_string())
}

/// Makes `changes` to the item's theme changes at `scope`, and removes what
/// they remove from the levels under it. The item's `assets` are brought up
/// to date with the pictures and videos its changes use.
///
/// # Errors
///
/// When `changes` is not an object, names something a level can't set, or
/// does not have the shape the format gives.
pub fn change_overrides(item: &mut Item, scope: &Scope, changes: &Value) -> Result<(), EditError> {
    let changes = changes
        .as_object()
        .ok_or_else(|| EditError::Shape("changes are a JSON object".into()))?;
    if let Some(key) = changes.keys().find(|k| !LEVEL_KEYS.contains(&k.as_str())) {
        return Err(EditError::Property(key.clone()));
    }
    let before = item
        .theme
        .as_ref()
        .map_or_else(Vec::new, |t| t.overrides.assets_used());
    let overrides = item
        .theme
        .as_ref()
        .map_or_else(ThemeOverrides::default, |t| t.overrides.clone());
    let Value::Object(mut json) = serde_json::to_value(&overrides).map_err(|e| shape(&e))? else {
        return Err(EditError::Shape("changes are an object".into()));
    };
    let below = removals(changes, &mut Vec::new());
    let level_changes = |level: &mut Map<String, Value>, changes: &Map<String, Value>| {
        merge(level, changes, &mut Vec::new());
    };
    match scope {
        Scope::Item => {
            level_changes(&mut json, changes);
            if let Some(below) = &below {
                for_each_level_under(&mut json, None, |level| level_changes(level, below));
            }
        }
        Scope::Section(section) => {
            let level = section_level(&mut json, section);
            level_changes(level, changes);
            if let Some(below) = &below {
                for_each_level_under(&mut json, Some(section), |level| {
                    level_changes(level, below);
                });
            }
        }
        Scope::Slide { section, index } => {
            let level = slide_level(section_level(&mut json, section), *index);
            level_changes(level, changes);
        }
    }
    tidy(&mut json);
    let overrides: ThemeOverrides =
        serde_json::from_value(Value::Object(json)).map_err(|e| shape(&e))?;
    set_overrides(item, overrides, &before);
    Ok(())
}

/// Removes every change at `scope` and under it: the whole item's changes
/// (keeping the theme it chose), a section's with its slides', or one
/// slide's. The item's `assets` are brought up to date.
pub fn clear_overrides(item: &mut Item, scope: &Scope) {
    let Some(theme) = &item.theme else {
        return;
    };
    let before = theme.overrides.assets_used();
    let mut overrides = theme.overrides.clone();
    match scope {
        Scope::Item => {
            overrides = ThemeOverrides {
                extra: overrides.extra,
                ..ThemeOverrides::default()
            }
        }
        Scope::Section(section) => {
            overrides.sections.remove(section);
        }
        Scope::Slide { section, index } => {
            if let Some(changes) = overrides.sections.get_mut(section) {
                changes.slides.remove(&index.to_string());
                if changes.set_is_empty() && changes.slides.is_empty() {
                    overrides.sections.remove(section);
                }
            }
        }
    }
    set_overrides(item, overrides, &before);
}

/// The changes made at `scope` itself, if any.
#[must_use]
pub fn level<'a>(overrides: &'a ThemeOverrides, scope: &Scope) -> Option<OverrideSet<'a>> {
    match scope {
        Scope::Item => Some(overrides.set()),
        Scope::Section(section) => overrides.sections.get(section).map(|s| s.set()),
        Scope::Slide { section, index } => overrides.slide(section, *index).map(|s| s.set()),
    }
}

/// Whether anything is changed at `scope` or under it.
#[must_use]
pub fn has_changes(overrides: &ThemeOverrides, scope: &Scope) -> bool {
    match scope {
        Scope::Item => !overrides.is_empty(),
        Scope::Section(section) => overrides.sections.contains_key(section),
        Scope::Slide { section, index } => overrides.slide(section, *index).is_some(),
    }
}

fn section_level<'a>(
    json: &'a mut Map<String, Value>,
    section: &SectionId,
) -> &'a mut Map<String, Value> {
    let sections = object_entry(json, "sections");
    object_entry(sections, section.as_str())
}

fn slide_level(section: &mut Map<String, Value>, index: usize) -> &mut Map<String, Value> {
    let slides = object_entry(section, "slides");
    object_entry(slides, &index.to_string())
}

fn object_entry<'a>(map: &'a mut Map<String, Value>, key: &str) -> &'a mut Map<String, Value> {
    let entry = map
        .entry(key.to_owned())
        .or_insert_with(|| Value::Object(Map::new()));
    if !entry.is_object() {
        *entry = Value::Object(Map::new());
    }
    match entry {
        Value::Object(map) => map,
        _ => unreachable!("just made an object"),
    }
}

/// Calls `f` on every level under the item (`section` `None`) or under one
/// section: the sections' and their slides', or that section's slides'.
fn for_each_level_under(
    json: &mut Map<String, Value>,
    section: Option<&SectionId>,
    mut f: impl FnMut(&mut Map<String, Value>),
) {
    let Some(Value::Object(sections)) = json.get_mut("sections") else {
        return;
    };
    for (id, changes) in sections.iter_mut() {
        if section.is_some_and(|s| s.as_str() != id) {
            continue;
        }
        let Value::Object(changes) = changes else {
            continue;
        };
        if section.is_none() {
            f(changes);
        }
        if let Some(Value::Object(slides)) = changes.get_mut("slides") {
            for slide in slides.values_mut() {
                if let Value::Object(slide) = slide {
                    f(slide);
                }
            }
        }
    }
}

/// Removes slides and sections left with no changes.
fn tidy(json: &mut Map<String, Value>) {
    let Some(Value::Object(sections)) = json.get_mut("sections") else {
        return;
    };
    for changes in sections.values_mut() {
        if let Value::Object(changes) = changes
            && let Some(Value::Object(slides)) = changes.get_mut("slides")
        {
            slides.retain(|_, slide| slide.as_object().is_none_or(|s| !s.is_empty()));
            if slides.is_empty() {
                changes.remove("slides");
            }
        }
    }
    sections.retain(|_, changes| changes.as_object().is_none_or(|c| !c.is_empty()));
    if sections.is_empty() {
        json.remove("sections");
    }
}

/// Puts `overrides` in the item, dropping its theme entirely when it
/// neither chooses a theme nor changes one, and brings its `assets` up to
/// date: pictures the changes no longer use (`before` lists what they
/// used) go, and new ones are added.
fn set_overrides(item: &mut Item, overrides: ThemeOverrides, before: &[AssetRef]) {
    let after = overrides.assets_used();
    item.assets.retain(|entry| {
        let asset = entry.asset();
        !before.contains(&asset) || after.contains(&asset)
    });
    for asset in &after {
        item.add_asset(asset);
    }
    let theme = item.theme.get_or_insert_with(ThemeRef::default);
    theme.overrides = overrides;
    if theme.theme.is_none() && theme.overrides.is_empty() && theme.extra.is_empty() {
        item.theme = None;
    }
}
