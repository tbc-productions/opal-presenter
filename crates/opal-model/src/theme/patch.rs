//! Merging layered properties, and recording which level set each one.
//!
//! Every level of a theme (Opal's defaults, the theme, the master, the
//! layer itself, the per-aspect layout, the item, the section and the slide)
//! is written with the same optional properties. Resolution starts from
//! nothing and applies each level in turn, lowest first:
//!
//! - a property a level sets replaces the one below it;
//! - a property it leaves out (or writes as `null`) is untouched;
//! - nested objects (`frame`, `frame.x`, `format`, `format.outline`, …) merge
//!   member by member, so a level that sets `format.size` keeps the colour
//!   from below;
//! - everything else (numbers, strings, lengths, paints, focal points,
//!   transitions, filter lists) is a single value and replaces whole.
//!
//! [`Sources`] records, for every property, each level that set it (the last
//! one won), keyed by its path of JSON keys (`format.color`, `frame.x.size`).
//!
//! The levels' order is [`Level`]'s order: a level later in the enum wins
//! over an earlier one.

use std::collections::BTreeMap;

use crate::ids::SectionId;

/// A level that can supply a property.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Level {
    /// Opal's own default: nothing set it.
    Default,
    /// The theme's defaults (`content.format`, `content.fitting`,
    /// `content.transition`, `content.background`).
    Theme,
    /// The master: its defaults, or its change to one of the theme's
    /// shared layers.
    Master,
    /// The layer as the theme defines it.
    Layer,

    /// The item's changes to the theme.
    Item,
    /// The item's changes for one section.
    Section(SectionId),
    /// The item's changes for one slide of a section.
    Slide {
        /// The section.
        section: SectionId,
        /// The slide's index within the section, from 0.
        index: usize,
    },
}

/// Which level set each property, by its path of JSON keys. Every level
/// that set a property is kept, lowest first, so the theme editor can show a
/// change that a higher level replaced.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sources(BTreeMap<String, Vec<Level>>);

impl Sources {
    /// The level that set `path` (`format.color`) in the end, if any did.
    #[must_use]
    pub fn get(&self, path: &str) -> Option<&Level> {
        self.0.get(path).and_then(|levels| levels.last())
    }

    /// The level that set `path`, or [`Level::Default`].
    #[must_use]
    pub fn level(&self, path: &str) -> Level {
        self.get(path).cloned().unwrap_or(Level::Default)
    }

    /// Every level that set `path`, lowest first.
    #[must_use]
    pub fn history(&self, path: &str) -> &[Level] {
        self.0.get(path).map_or(&[], Vec::as_slice)
    }

    /// Records that `level` set `path`.
    pub fn set(&mut self, path: String, level: &Level) {
        let levels = self.0.entry(path).or_default();
        if levels.last() != Some(level) {
            levels.push(level.clone());
        }
    }
}

/// A set of optional properties that a higher level can patch.
pub trait Patch {
    /// Applies `patch` over `self`, recording what it set under `path`.
    fn patch(&mut self, patch: &Self, level: &Level, path: &str, sources: &mut Sources);
}

pub(crate) fn join(path: &str, key: &str) -> String {
    if path.is_empty() {
        key.to_owned()
    } else {
        format!("{path}.{key}")
    }
}

/// Implements [`Patch`] for a struct of `Option` fields: `leaf` fields
/// replace whole, `nested` fields merge member by member. Unknown fields in
/// `extra` replace by key.
macro_rules! patchable {
    ($ty:ty { $($kind:ident $field:ident = $key:literal),* $(,)? } $(extra $extra:ident)?) => {
        impl $crate::theme::patch::Patch for $ty {
            fn patch(
                &mut self,
                patch: &Self,
                level: &$crate::theme::patch::Level,
                path: &str,
                sources: &mut $crate::theme::patch::Sources,
            ) {
                $( $crate::theme::patch::patchable!(@$kind self, patch, $field, $key, level, path, sources); )*
                $(
                    for (key, value) in &patch.$extra {
                        self.$extra.insert(key.clone(), value.clone());
                    }
                )?
            }
        }
    };
    (@leaf $self:ident, $patch:ident, $field:ident, $key:literal, $level:ident, $path:ident, $sources:ident) => {
        if let Some(value) = &$patch.$field {
            $self.$field = Some(value.clone());
            $sources.set($crate::theme::patch::join($path, $key), $level);
        }
    };
    (@nested $self:ident, $patch:ident, $field:ident, $key:literal, $level:ident, $path:ident, $sources:ident) => {
        if let Some(value) = &$patch.$field {
            $crate::theme::patch::Patch::patch(
                $self.$field.get_or_insert_with(Default::default),
                value,
                $level,
                &$crate::theme::patch::join($path, $key),
                $sources,
            );
        }
    };
}

pub(crate) use patchable;
