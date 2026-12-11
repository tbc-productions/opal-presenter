//! The operator window's panel layout, owned by the core like the rest of
//! the state.
//!
//! The tree and its operations come from `opal-docking`; this module checks
//! requests from the command bus, applies them, and describes the result in
//! `opal-api` terms. Saving layouts is not the core's job (it does no IO):
//! the app listens for `layout_changed` and saves them per screen
//! arrangement.

use opal_api::{
    ApiError, DockEdge, DockTarget, LayoutGroup, LayoutSplit, LayoutState, PanelId, SplitAxis,
};
use opal_docking::{self as docking, DropTarget, Edge, Layout, Node, NodeId};

/// The layout and what it may contain.
#[derive(Debug, Clone)]
pub(crate) struct Panels {
    pub layout: Layout,
    pub default: Layout,
    pub known: Vec<docking::PanelId>,
}

impl Default for Panels {
    fn default() -> Self {
        let default = docking::panels::default_layout();
        Self {
            layout: default.clone(),
            default,
            known: docking::panels::operator_panels(),
        }
    }
}

impl Panels {
    /// The operator window's panels, starting from `layout` (for example one
    /// saved last time), fitted to the panels this version offers.
    pub fn starting_with(layout: &Layout) -> Self {
        let mut panels = Self::default();
        panels.layout = panels.fit(layout);
        panels
    }

    /// `layout`, minus unknown panels and plus missing ones (closed where
    /// the default closes them); the default if the result is broken.
    fn fit(&self, layout: &Layout) -> Layout {
        let fitted = layout.reconcile(&self.known, &self.default);
        if fitted.check().is_ok() {
            fitted
        } else {
            self.default.clone()
        }
    }

    /// Checks that `panel` is one the operator window offers.
    pub fn known_panel(&self, panel: &PanelId) -> Result<docking::PanelId, ApiError> {
        let id = docking::PanelId::new(panel.as_str());
        if self.known.contains(&id) {
            Ok(id)
        } else {
            Err(ApiError::UnknownPanel {
                panel: panel.clone(),
            })
        }
    }

    /// Whether `panel` is open.
    pub fn is_open(&self, panel: &PanelId) -> Result<bool, ApiError> {
        let id = self.known_panel(panel)?;
        Ok(self.layout.is_open(&id))
    }

    /// Opens `panel` if it is closed and brings its tab to the front.
    pub fn show(&self, panel: &PanelId) -> Result<Layout, ApiError> {
        let id = self.known_panel(panel)?;
        Ok(self.layout.reopen_panel(&id))
    }

    /// Closes `panel`. Closing a closed panel changes nothing.
    pub fn close(&self, panel: &PanelId) -> Result<Layout, ApiError> {
        let id = self.known_panel(panel)?;
        if !self.layout.is_open(&id) {
            return Ok(self.layout.clone());
        }
        self.layout.close_panel(&id).map_err(invalid)
    }

    /// Moves `panel` to `target`.
    pub fn move_to(&self, panel: &PanelId, target: DockTarget) -> Result<Layout, ApiError> {
        let id = self.known_panel(panel)?;
        let target = match target {
            DockTarget::Tabs { group, index } => DropTarget::Tabs {
                group: NodeId::from_raw(group),
                index,
            },
            DockTarget::Split { group, edge } => DropTarget::Split {
                group: NodeId::from_raw(group),
                edge: edge_to_docking(edge),
            },
            DockTarget::Window { edge } => DropTarget::Window {
                edge: edge_to_docking(edge),
            },
        };
        self.layout.move_panel(&id, target).map_err(invalid)
    }

    /// Moves a divider.
    pub fn resize(&self, split: u32, handle: usize, position: f32) -> Result<Layout, ApiError> {
        if !position.is_finite() {
            return Err(ApiError::InvalidLayout {
                problem: format!("the position must be a number from 0 to 1, not {position}"),
            });
        }
        self.layout
            .resize_splitter(NodeId::from_raw(split), handle, position.clamp(0.0, 1.0))
            .map_err(invalid)
    }

    /// A saved tree, fitted to the panels this version offers.
    pub fn restore(&self, tree: serde_json::Value) -> Result<Layout, ApiError> {
        let layout: Layout =
            serde_json::from_value(tree).map_err(|error| ApiError::InvalidLayout {
                problem: format!("the tree is not a saved layout: {error}"),
            })?;
        let fitted = layout.reconcile(&self.known, &self.default);
        fitted
            .check()
            .map_err(|problem| ApiError::InvalidLayout { problem })?;
        Ok(fitted)
    }

    /// One of Opal's ready-made arrangements.
    pub fn named_preset(&self, preset: opal_api::LayoutPreset) -> Layout {
        match preset {
            opal_api::LayoutPreset::Workspace => self.default.clone(),
            // Getting ready needs no Live panel.
            opal_api::LayoutPreset::Prepare => self.fit(&docking::panels::prepare_layout()),
            opal_api::LayoutPreset::Live => self.fit(&docking::panels::live_layout()),
        }
    }

    /// The layout tree as JSON, for events and `layout.state`.
    pub fn tree(&self) -> serde_json::Value {
        // A layout is plain data; serialising it cannot fail.
        serde_json::to_value(&self.layout).unwrap_or_default()
    }

    /// The answer to `layout.state`.
    pub fn state(&self, revision: u64) -> LayoutState {
        let mut splits = Vec::new();
        if let Some(root) = self.layout.root() {
            collect_splits(root, &mut splits);
        }
        LayoutState {
            revision,
            groups: self
                .layout
                .groups()
                .into_iter()
                .map(|group| LayoutGroup {
                    id: group.id().raw(),
                    panels: group.panels().iter().map(api_panel).collect(),
                    active: api_panel(group.active()),
                })
                .collect(),
            splits,
            // The state knows whether they are locked, from the settings.
            locked: false,
            closed: self
                .layout
                .closed()
                .iter()
                .map(|closed| api_panel(closed.panel()))
                .collect(),
            panels: self.known.iter().map(api_panel).collect(),
            tree: self.tree(),
        }
    }
}

fn collect_splits(node: &Node, out: &mut Vec<LayoutSplit>) {
    if let Node::Split(split) = node {
        out.push(LayoutSplit {
            id: split.id().raw(),
            axis: match split.axis() {
                docking::Axis::Horizontal => SplitAxis::Horizontal,
                docking::Axis::Vertical => SplitAxis::Vertical,
            },
            weights: split.weights().to_vec(),
        });
        for child in split.children() {
            collect_splits(child, out);
        }
    }
}

fn api_panel(panel: &docking::PanelId) -> PanelId {
    PanelId::new(panel.as_str())
}

const fn edge_to_docking(edge: DockEdge) -> Edge {
    match edge {
        DockEdge::Left => Edge::Left,
        DockEdge::Right => Edge::Right,
        DockEdge::Top => Edge::Top,
        DockEdge::Bottom => Edge::Bottom,
    }
}

#[allow(clippy::needless_pass_by_value, reason = "used with map_err")]
fn invalid(error: docking::DockError) -> ApiError {
    ApiError::InvalidLayout {
        problem: error.to_string(),
    }
}
