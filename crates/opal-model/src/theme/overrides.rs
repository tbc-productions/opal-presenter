//! An item's changes to its theme, for the whole item, a section or one
//! slide.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::Extra;
use crate::ids::SectionId;

use crate::ids::AssetRef;

use super::Transition;
use super::edit::BackgroundKind;
use super::layer::{Filter, Focus, Gradient, LayerPatches, MediaFit};
use super::master::MasterId;

/// The item's changes to its theme (`theme.overrides` in an item file).
///
/// Each level can choose a master, change layers by id, set the background
/// colour and set the transition into its slides. The slide's changes win
/// over the section's, which win over the item's; all of them win over the
/// theme (see [`super::patch`] for how changes merge).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ThemeOverrides {
    /// The master to use instead of the theme's choice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub master: Option<MasterId>,
    /// The background: a colour, gradient, picture or video, and its
    /// effects.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<BackgroundChange>,
    /// Whether `copyright` placeholders (the footer) show.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub footer: Option<bool>,
    /// The transition into each slide.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transition: Option<Transition>,
    /// Changes to layers, by id.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub layers: LayerPatches,
    /// Changes for particular sections, by section id.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub sections: BTreeMap<SectionId, SectionOverrides>,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

/// Changes for one section of an item.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SectionOverrides {
    /// The master to use for this section's slides.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub master: Option<MasterId>,
    /// The background: a colour, gradient, picture or video, and its
    /// effects.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<BackgroundChange>,
    /// Whether `copyright` placeholders (the footer) show.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub footer: Option<bool>,
    /// The transition into each of this section's slides.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transition: Option<Transition>,
    /// Changes to layers, by id.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub layers: LayerPatches,
    /// Changes for particular slides of the section, by their index from 0
    /// written as a string (`"0"`, `"1"`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub slides: BTreeMap<String, SlideOverrides>,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

/// Changes for one slide of a section.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SlideOverrides {
    /// The master to use for this slide.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub master: Option<MasterId>,
    /// The background: a colour, gradient, picture or video, and its
    /// effects.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<BackgroundChange>,
    /// Whether `copyright` placeholders (the footer) show.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub footer: Option<bool>,
    /// The transition into this slide.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transition: Option<Transition>,
    /// Changes to layers, by id.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub layers: LayerPatches,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

/// The parts every level of changes has, borrowed.
#[derive(Debug, Clone, Copy)]
pub struct OverrideSet<'a> {
    /// The master chosen.
    pub master: Option<&'a MasterId>,
    /// The background.
    pub background: Option<&'a BackgroundChange>,
    /// Whether the footer shows.
    pub footer: Option<bool>,
    /// The transition.
    pub transition: Option<&'a Transition>,
    /// Changes to layers.
    pub layers: &'a LayerPatches,
}

impl ThemeOverrides {
    /// Every picture and video the changes use, at every level, each once.
    #[must_use]
    pub fn assets_used(&self) -> Vec<AssetRef> {
        let sets = std::iter::once(self.set()).chain(self.sections.values().flat_map(|section| {
            std::iter::once(section.set()).chain(section.slides.values().map(SlideOverrides::set))
        }));
        let mut seen = Vec::new();
        for set in sets {
            let background = set.background.and_then(|b| b.asset.as_ref());
            let layers = set.layers.values().filter_map(|p| p.props.asset.as_ref());
            for asset in background.into_iter().chain(layers) {
                if !seen.contains(asset) {
                    seen.push(asset.clone());
                }
            }
        }
        seen
    }

    /// Whether nothing is changed.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self == &Self::default()
    }

    /// The item-wide changes.
    #[must_use]
    pub const fn set(&self) -> OverrideSet<'_> {
        OverrideSet {
            master: self.master.as_ref(),
            background: self.background.as_ref(),
            footer: self.footer,
            transition: self.transition.as_ref(),
            layers: &self.layers,
        }
    }

    /// The changes for one slide of one section, if any.
    #[must_use]
    pub fn slide(&self, section: &SectionId, index: usize) -> Option<&SlideOverrides> {
        self.sections.get(section)?.slides.get(&index.to_string())
    }

    /// Follows sections given new ids (old to new), as
    /// [`crate::LyricContent::renumber_from`] gives them.
    pub fn rename_sections(&mut self, renames: &BTreeMap<SectionId, SectionId>) {
        if renames.is_empty() {
            return;
        }
        self.sections = std::mem::take(&mut self.sections)
            .into_iter()
            .map(|(id, changes)| (renames.get(&id).cloned().unwrap_or(id), changes))
            .collect();
    }
}

impl SectionOverrides {
    /// Whether the section changes nothing itself (its slides may).
    #[must_use]
    pub fn set_is_empty(&self) -> bool {
        Self {
            slides: BTreeMap::new(),
            ..self.clone()
        } == Self::default()
    }

    /// The section's changes.
    #[must_use]
    pub const fn set(&self) -> OverrideSet<'_> {
        OverrideSet {
            master: self.master.as_ref(),
            background: self.background.as_ref(),
            footer: self.footer,
            transition: self.transition.as_ref(),
            layers: &self.layers,
        }
    }
}

impl SlideOverrides {
    /// The slide's changes.
    #[must_use]
    pub const fn set(&self) -> OverrideSet<'_> {
        OverrideSet {
            master: self.master.as_ref(),
            background: self.background.as_ref(),
            footer: self.footer,
            transition: self.transition.as_ref(),
            layers: &self.layers,
        }
    }
}

/// Whether `key` is a slide index as overrides write it: digits, with no
/// leading zero unless it is `0`.
#[must_use]
pub fn is_slide_key(key: &str) -> bool {
    !key.is_empty()
        && key.bytes().all(|b| b.is_ascii_digit())
        && (key == "0" || !key.starts_with('0'))
        && key.parse::<usize>().is_ok()
}

/// An item's change to its theme's background, for the item, a section or
/// one slide. Each member is changed on its own (a slide that sets only
/// `fit` keeps the picture its section chose); the highest level that
/// sets a member wins.
///
/// With a `kind`, the background becomes that kind for the level's slides,
/// as the theme editor makes a theme's ([`super::edit::set_background`]):
/// a colour removes the theme's background layer, and a gradient, picture
/// or video replaces it (or is added under every other layer). Without
/// one, the members change the theme's own background: `color` its canvas
/// colour, and `fit`, `focus` and `filters` its background picture or
/// video.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct BackgroundChange {
    /// What the background is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<BackgroundKind>,
    /// The canvas colour (a colour background's colour, and what shows
    /// around a picture that fits inside the screen).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// A gradient's colours and direction.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gradient: Option<Gradient>,
    /// A picture or video, from the library's assets. It must also be in
    /// the item's `assets`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<AssetRef>,
    /// What the picture or video is called, as it was chosen. Optional.
    #[serde(default, rename = "assetName", skip_serializing_if = "Option::is_none")]
    pub asset_name: Option<String>,
    /// How a picture or video fills the screen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fit: Option<MediaFit>,
    /// The point of a picture or video to keep in view.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus: Option<Focus>,
    /// A video: play from this many seconds in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<f64>,
    /// A video: play to this many seconds in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<f64>,
    /// Effects on the background, in order (blur, brightness and so on).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filters: Option<Vec<Filter>>,
    /// A live feed: the camera or capture device's name, as the computer
    /// lists it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    /// A live feed: a network stream's address.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// A live feed: an NDI source's name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ndi: Option<String>,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

impl BackgroundChange {
    /// Whether nothing is changed.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self == &Self::default()
    }

    /// `above` over this: what `above` sets replaces what this sets.
    pub fn merge(&mut self, above: &Self) {
        if above.kind.is_some() {
            self.kind.clone_from(&above.kind);
        }
        if above.color.is_some() {
            self.color.clone_from(&above.color);
        }
        if above.gradient.is_some() {
            self.gradient.clone_from(&above.gradient);
        }
        if above.asset.is_some() {
            self.asset.clone_from(&above.asset);
            // A file's name goes with it.
            self.asset_name.clone_from(&above.asset_name);
        } else if above.asset_name.is_some() {
            self.asset_name.clone_from(&above.asset_name);
        }
        if above.fit.is_some() {
            self.fit.clone_from(&above.fit);
        }
        if above.focus.is_some() {
            self.focus.clone_from(&above.focus);
        }
        if above.start.is_some() {
            self.start = above.start;
        }
        if above.end.is_some() {
            self.end = above.end;
        }
        if above.filters.is_some() {
            self.filters.clone_from(&above.filters);
        }
        // A feed is a camera, a stream or an NDI source: the one chosen
        // above replaces any below.
        if above.device.is_some() || above.url.is_some() || above.ndi.is_some() {
            self.device.clone_from(&above.device);
            self.url.clone_from(&above.url);
            self.ndi.clone_from(&above.ndi);
        }
        for (key, value) in &above.extra {
            self.extra.insert(key.clone(), value.clone());
        }
    }
}
