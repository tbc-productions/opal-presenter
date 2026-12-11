//! Reusable styles: style items, the fallback snapshots items carry, and
//! working out a run's effective formatting.
//!
//! A run's formatting comes from, highest first:
//!
//! 1. marks set on the run itself;
//! 2. the current theme's override for the run's style;
//! 3. the run's style: the library's copy if the library has it, otherwise
//!    the item's fallback snapshot (never a mix of the two, so a mark
//!    removed from the library's style does not come back from an old
//!    snapshot);
//! 4. the placeholder's own formatting, which the renderer applies to
//!    whatever is still unset.
//!
//! Each property is resolved on its own, and [`EffectiveMarks::sources`]
//! says which level supplied it.

pub mod starters;

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

use crate::Extra;
use crate::ids::StyleId;
use crate::item::{Body, Item};
use crate::text::{MarkProperty, Marks, Run};

/// The `content` of a `style` item.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct StyleContent {
    /// The marks the style applies.
    #[serde(default)]
    pub marks: MarkSet,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

/// A set of marks as its own object, keeping marks from newer versions.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MarkSet {
    /// The marks this version knows.
    #[serde(flatten)]
    pub marks: Marks,
    /// Marks (or other fields) this version does not know.
    #[serde(flatten)]
    pub extra: Extra,
}

/// An item's snapshot of a style it uses, so its formatting survives on a
/// computer whose library does not have the style.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct StyleFallback {
    /// The style's name when the snapshot was taken.
    pub name: String,
    /// The style's marks.
    #[serde(flatten)]
    pub marks: Marks,
    /// Marks (or other fields) this version does not know.
    #[serde(flatten)]
    pub extra: Extra,
}

/// A style as the library has it.
#[derive(Debug, Clone, PartialEq)]
pub struct StyleDefinition {
    /// The style item's id.
    pub id: StyleId,
    /// The style item's title.
    pub name: String,
    /// The marks it applies.
    pub marks: MarkSet,
}

impl StyleDefinition {
    /// The style defined by a `style` item.
    #[must_use]
    pub fn from_item(item: &Item) -> Option<Self> {
        match &item.body {
            Body::Style { content, .. } => Some(Self {
                id: item.id,
                name: item.title.clone(),
                marks: content.marks.clone(),
            }),
            _ => None,
        }
    }

    /// A snapshot of this style for an item's `styleFallbacks`.
    #[must_use]
    pub fn snapshot(&self) -> StyleFallback {
        StyleFallback {
            name: self.name.clone(),
            marks: self.marks.marks.clone(),
            extra: self.marks.extra.clone(),
        }
    }
}

/// Finds styles in the library.
pub trait StyleLookup {
    /// The library's style with this id, if it has one.
    fn style(&self, id: &StyleId) -> Option<&StyleDefinition>;
}

impl StyleLookup for BTreeMap<StyleId, StyleDefinition> {
    fn style(&self, id: &StyleId) -> Option<&StyleDefinition> {
        self.get(id)
    }
}

impl<S: std::hash::BuildHasher> StyleLookup for HashMap<StyleId, StyleDefinition, S> {
    fn style(&self, id: &StyleId) -> Option<&StyleDefinition> {
        self.get(id)
    }
}

impl StyleLookup for [StyleDefinition] {
    fn style(&self, id: &StyleId) -> Option<&StyleDefinition> {
        self.iter().find(|style| &style.id == id)
    }
}

/// No library, for items opened on their own.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoStyles;

impl StyleLookup for NoStyles {
    fn style(&self, _: &StyleId) -> Option<&StyleDefinition> {
        None
    }
}

/// Where styles come from when resolving formatting.
#[derive(Clone, Copy)]
pub struct StyleSources<'a> {
    /// The current theme's overrides, by style.
    pub theme_overrides: &'a BTreeMap<StyleId, Marks>,
    /// The library's styles.
    pub library: &'a dyn StyleLookup,
    /// The item's fallback snapshots.
    pub fallbacks: &'a BTreeMap<StyleId, StyleFallback>,
    /// The theme's palette, for colours that name one of its keys; with
    /// none they are drawn as the placeholder's text.
    pub palette: Option<&'a crate::theme::Palette>,
}

impl std::fmt::Debug for StyleSources<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StyleSources")
            .field("theme_overrides", self.theme_overrides)
            .field("fallbacks", self.fallbacks)
            .finish_non_exhaustive()
    }
}

/// Which level supplied a property.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MarkSource {
    /// Set on the run itself.
    Run,
    /// The theme's override for the run's style.
    ThemeOverride,
    /// The library's copy of the run's style.
    LibraryStyle,
    /// The item's fallback snapshot of the run's style.
    Fallback,
}

/// Where a run's style was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum StyleOrigin {
    /// In the library.
    Library,
    /// Only in the item's fallback snapshot.
    Fallback,
    /// Nowhere: neither the library nor the item has it.
    Missing,
}

/// The style a run uses, as resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppliedStyle {
    /// The style's id.
    pub id: StyleId,
    /// Its name, from the library or the snapshot.
    pub name: Option<String>,
    /// Where it was found.
    pub origin: StyleOrigin,
    /// Whether the theme overrides it.
    pub theme_override: bool,
}

/// A run's formatting after styles are applied.
#[derive(Debug, Clone, PartialEq)]
pub struct EffectiveMarks {
    /// The resolved marks. Unset properties come from the placeholder.
    pub marks: Marks,
    /// Which level supplied each set property.
    pub sources: BTreeMap<MarkProperty, MarkSource>,
    /// The run's style, if it has one.
    pub style: Option<AppliedStyle>,
}

/// Works out a run's formatting (see the module documentation for the
/// order).
#[must_use]
pub fn resolve_marks(run: &Run, sources: &StyleSources<'_>) -> EffectiveMarks {
    let mut layers: Vec<(&Marks, MarkSource)> = vec![(&run.marks, MarkSource::Run)];
    let style = run.style.map(|id| {
        let theme = sources.theme_overrides.get(&id);
        if let Some(marks) = theme {
            layers.push((marks, MarkSource::ThemeOverride));
        }
        let (name, origin) = if let Some(style) = sources.library.style(&id) {
            layers.push((&style.marks.marks, MarkSource::LibraryStyle));
            (Some(style.name.clone()), StyleOrigin::Library)
        } else if let Some(fallback) = sources.fallbacks.get(&id) {
            layers.push((&fallback.marks, MarkSource::Fallback));
            (Some(fallback.name.clone()), StyleOrigin::Fallback)
        } else {
            (None, StyleOrigin::Missing)
        };
        AppliedStyle {
            id,
            name,
            origin,
            theme_override: theme.is_some(),
        }
    });
    let mut marks = Marks::default();
    let mut found = BTreeMap::new();
    for property in MarkProperty::ALL {
        if let Some((layer, source)) = layers.iter().find(|(layer, _)| layer.is_set(property)) {
            marks.copy_from(layer, property);
            found.insert(property, *source);
        }
    }
    EffectiveMarks {
        marks,
        sources: found,
        style,
    }
}

/// Brings an item's `styleFallbacks` up to date before it is saved: every
/// style its runs use gets a fresh snapshot from the library; a style the
/// library does not have keeps its old snapshot; snapshots of styles no
/// longer used are dropped. Items of kinds Opal does not model yet keep
/// their snapshots as they are. Returns whether anything changed.
pub fn refresh_style_fallbacks(item: &mut Item, library: &dyn StyleLookup) -> bool {
    let Some(used) = item.styles_used() else {
        return false;
    };
    let mut fallbacks = BTreeMap::new();
    for id in used {
        if let Some(style) = library.style(&id) {
            fallbacks.insert(id, style.snapshot());
        } else if let Some(old) = item.style_fallbacks.get(&id) {
            fallbacks.insert(id, old.clone());
        }
    }
    let changed = fallbacks != item.style_fallbacks;
    item.style_fallbacks = fallbacks;
    changed
}
