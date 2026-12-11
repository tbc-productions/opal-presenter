//! Masters: the layouts within a theme (Lyrics, Title, Blank…).

use serde::{Deserialize, Serialize};

use crate::Extra;
use crate::item::Kind;

use super::Transition;
use super::format::{Fitting, TextFormat};
use super::layer::{Layer, LayerPatches, simple_id};

simple_id! {
    /// A master's id, unique within its theme: letters, digits, `-` and
    /// `_` (`lyrics`, `title`, `blank`).
    MasterId
}

/// One layout of a theme. A slide shows the theme's shared layers, then
/// its master's own layers over them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Master {
    /// Unique within the theme.
    pub id: MasterId,
    /// Its name in the theme editor.
    #[serde(default)]
    pub name: String,
    /// Kinds of item that use this master unless they choose another. An
    /// item uses the first master that lists its kind, or else the
    /// theme's first master.
    #[serde(rename = "for", default, skip_serializing_if = "Vec::is_empty")]
    pub for_kinds: Vec<Kind>,
    /// The canvas colour, instead of the theme's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// Formatting for every text layer on this master's slides, over the
    /// theme's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<TextFormat>,
    /// Fitting for every text layer on this master's slides, over the
    /// theme's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fitting: Option<Fitting>,
    /// The transition into this master's slides, instead of the theme's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transition: Option<Transition>,
    /// Its own layers, bottom first, drawn over the theme's shared ones.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layers: Vec<Layer>,
    /// Changes to the theme's shared layers on this master's slides (hide
    /// the title on the Blank master, say).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub layer_overrides: LayerPatches,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

impl Master {
    /// A master with an id and a name, and nothing else.
    #[must_use]
    pub fn new(id: &str, name: &str) -> Self {
        Self {
            id: MasterId::from(id),
            name: name.to_owned(),
            for_kinds: Vec::new(),
            background: None,
            format: None,
            fitting: None,
            transition: None,
            layers: Vec::new(),
            layer_overrides: LayerPatches::new(),
            extra: Extra::new(),
        }
    }
}
