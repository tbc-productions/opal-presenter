//! Values used by the `layout.*` commands, which arrange the docked panels of
//! the operator window.
//!
//! The layout tree itself belongs to `opal-docking`; this module only
//! describes it for callers. Group and split ids come from `layout.state`
//! and are only meaningful for the layout they came from.

use std::fmt;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A panel of the operator window, such as `live`, `preview` or `library`.
#[derive(
    Debug, Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(transparent)]
pub struct PanelId(pub String);

impl PanelId {
    /// Makes a panel id.
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    /// The id as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for PanelId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// An edge of a tab group or of the window.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DockEdge {
    /// The left edge.
    Left,
    /// The right edge.
    #[default]
    Right,
    /// The top edge.
    Top,
    /// The bottom edge.
    Bottom,
}

/// Where a moved panel goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DockTarget {
    /// Into a tab group, as a tab at `index` (counted as if the moved panel
    /// had already been taken out; past the end appends).
    Tabs {
        /// The tab group's id, from `layout.state`.
        group: u32,
        /// The tab position, zero-based.
        index: usize,
    },
    /// Beside a tab group, splitting its space in half.
    Split {
        /// The tab group's id, from `layout.state`.
        group: u32,
        /// Which side of the group the panel goes.
        edge: DockEdge,
    },
    /// Along an edge of the whole window.
    Window {
        /// Which edge.
        edge: DockEdge,
    },
}

impl Default for DockTarget {
    /// The right edge of the window.
    fn default() -> Self {
        Self::Window {
            edge: DockEdge::default(),
        }
    }
}

/// Which way a split arranges its children.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SplitAxis {
    /// Side by side, left to right.
    Horizontal,
    /// One above another, top to bottom.
    Vertical,
}

/// A group of tabbed panels.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LayoutGroup {
    /// The group's id, for `layout.move_panel` targets.
    pub id: u32,
    /// Its panels, in tab order.
    pub panels: Vec<PanelId>,
    /// The panel whose tab is showing.
    pub active: PanelId,
}

/// A split between panels, which `layout.resize_split` moves.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LayoutSplit {
    /// The split's id.
    pub id: u32,
    /// Which way its children are arranged.
    pub axis: SplitAxis,
    /// Each child's share of the space, adding up to 1.
    pub weights: Vec<f32>,
}

/// The arrangement of the operator window's panels.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LayoutState {
    /// The state revision this snapshot was taken at.
    pub revision: u64,
    /// Every tab group, in reading order.
    pub groups: Vec<LayoutGroup>,
    /// Every split.
    pub splits: Vec<LayoutSplit>,
    /// Panels that are closed. `layout.show_panel` reopens them.
    pub closed: Vec<PanelId>,
    /// Every panel the operator window offers.
    pub panels: Vec<PanelId>,
    /// The full layout tree, in Opal's saved-layout format. Pass it to
    /// `layout.restore` to bring this arrangement back later.
    pub tree: serde_json::Value,
    /// The panels are locked where they are (`layout.set_locked`).
    #[serde(default)]
    pub locked: bool,
}

/// A ready-made arrangement of the panels (`layout.apply_preset`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LayoutPreset {
    /// Every panel, and where a new installation starts: the service above
    /// the library's tabs on the left, then Preview, then Live.
    #[default]
    Workspace,
    /// Getting a service ready: the library's tabs wide on the left, then
    /// the service, then Preview. Live is closed.
    Prepare,
    /// Running the service: the service and the library's tabs in a narrow
    /// column, then Preview, then Live, wide.
    Live,
}

impl LayoutPreset {
    /// Every preset, in menu order.
    pub const ALL: [Self; 3] = [Self::Workspace, Self::Prepare, Self::Live];

    /// Its name, as `layout.apply_preset` takes it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Workspace => "workspace",
            Self::Prepare => "prepare",
            Self::Live => "live",
        }
    }

    /// The preset called `name`, if it is one of Opal's.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|preset| preset.name() == name)
    }
}

/// The panel arrangements kept on this computer (`settings.get`'s
/// `layout_presets`): the operator's own, Opal's as the operator last left
/// them, and the one in use.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LayoutPresets {
    /// The preset in use: one of Opal's by name (`workspace`, `prepare`
    /// or `live`) or one of `saved` by its name; null for none. A new
    /// installation starts with `workspace`.
    #[serde(default = "LayoutPresets::first")]
    pub current: Option<String>,
    /// Opal's presets as last left, by name, in Opal's saved-layout format.
    /// One not listed starts as Opal made it.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub changed: std::collections::BTreeMap<String, serde_json::Value>,
    /// The operator's own presets, in the order they were saved.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub saved: Vec<SavedLayout>,
}

impl Default for LayoutPresets {
    fn default() -> Self {
        Self {
            current: Self::first(),
            changed: std::collections::BTreeMap::new(),
            saved: Vec::new(),
        }
    }
}

impl LayoutPresets {
    /// The preset a new installation starts with: Workspace.
    #[allow(clippy::unnecessary_wraps, reason = "serde's default for `current`")]
    fn first() -> Option<String> {
        Some(LayoutPreset::Workspace.name().to_owned())
    }
}

/// One of the operator's own panel arrangements.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SavedLayout {
    /// Its name, as the operator gave it.
    pub name: String,
    /// The arrangement, in Opal's saved-layout format.
    pub tree: serde_json::Value,
}

/// A divider in the editor window that can be moved
/// (`layout.set_editor_split`). Each sets the width of the column beside
/// the main one, which keeps that width as the window changes size.
#[derive(
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
    JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum EditorSplit {
    /// Between a theme's canvas and its inspector: the inspector's width.
    #[default]
    ThemeInspector,
    /// On the words page of a song or custom slides, between the words
    /// and the slide: the words column's width.
    Words,
    /// In the operator window, between the library's folders and its
    /// table (Media and Presentations): the folders column's width.
    LibraryFolders,
    /// In the loop editor, between the list of items and the preview: the
    /// preview's width.
    LoopPreview,
}

impl EditorSplit {
    /// The narrowest a column may be set to, in logical pixels. The editor
    /// keeps its own, larger minimums when it shows the column.
    pub const MIN_SIZE: u32 = 100;
    /// The widest a column may be set to, in logical pixels.
    pub const MAX_SIZE: u32 = 4000;
}

/// How many screen shapes the theme editor shows beside 16:9 at most
/// (`layout.set_theme_shapes`).
pub const MAX_THEME_SHAPES: usize = 8;

/// A screen shape written as width:height, such as `4:3` (or `4x3`, or
/// `4/3`), in whole numbers from 1 to 100, kept as people say it (21:9,
/// not 7:3); `None` when it isn't one.
#[must_use]
pub fn parse_shape(text: &str) -> Option<(u32, u32)> {
    let (w, h) = text.trim().split_once([':', '×', 'x', 'X', '/'])?;
    let w: u32 = w.trim().parse().ok()?;
    let h: u32 = h.trim().parse().ok()?;
    if !(1..=100).contains(&w) || !(1..=100).contains(&h) {
        return None;
    }
    Some((w, h))
}

#[cfg(test)]
mod shape_tests {
    use super::parse_shape;

    #[test]
    fn shapes_are_read_as_written() {
        assert_eq!(parse_shape("4:3"), Some((4, 3)));
        assert_eq!(parse_shape(" 32 : 9 "), Some((32, 9)));
        assert_eq!(parse_shape("21:9"), Some((21, 9)));
        assert_eq!(parse_shape("4x3"), Some((4, 3)));
        assert_eq!(parse_shape("1920x1080"), None);
        assert_eq!(parse_shape("0:3"), None);
        assert_eq!(parse_shape("wide"), None);
    }
}
