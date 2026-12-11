//! The dock tree and the operations on it.
//!
//! A [`Layout`] is a tree of splits and tab groups. Splits arrange their
//! children side by side ([`Axis::Horizontal`]) or one above another
//! ([`Axis::Vertical`]), each child taking a share (weight) of the space. Tab
//! groups hold one or more panels, one of which is showing.
//!
//! Every operation takes `&self` and returns a new layout, so callers can keep
//! the old one for undo. After every operation these invariants hold (see
//! [`Layout::check`]):
//!
//! - every tab group holds at least one panel, and its active panel is one of
//!   them;
//! - every split has at least two children, none of which is a split on the
//!   same axis;
//! - split weights are finite, at least [`MIN_WEIGHT`] each, and sum to one;
//! - each panel appears at most once, either in the tree or in the closed list;
//! - node ids are unique.

use std::collections::HashSet;
use std::fmt;

use serde::{Deserialize, Serialize};

/// Fields this version does not know about, kept so a newer version's data
/// survives being loaded and saved by an older one.
pub type Extra = serde_json::Map<String, serde_json::Value>;

/// The smallest share of a split any child may have.
pub const MIN_WEIGHT: f32 = 0.05;

/// Share given to a panel docked against an edge of the whole window.
const WINDOW_EDGE_WEIGHT: f32 = 0.25;

/// A panel's stable identifier, such as `library` or `live`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PanelId(String);

impl PanelId {
    /// Makes a panel id.
    #[must_use]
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

impl From<&str> for PanelId {
    fn from(id: &str) -> Self {
        Self::new(id)
    }
}

/// Identifies a split or tab group within one layout. Ids are kept when the
/// layout is saved, but are only meaningful for the layout they came from.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct NodeId(u32);

impl NodeId {
    /// Makes a node id from its number, for example one passed through the
    /// interface.
    #[must_use]
    pub const fn from_raw(raw: u32) -> Self {
        Self(raw)
    }

    /// The id's number.
    #[must_use]
    pub const fn raw(self) -> u32 {
        self.0
    }
}

/// The direction a split arranges its children in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Axis {
    /// Side by side, left to right.
    Horizontal,
    /// One above another, top to bottom.
    Vertical,
}

/// An edge of a tab group or of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Edge {
    /// The left edge.
    Left,
    /// The right edge.
    Right,
    /// The top edge.
    Top,
    /// The bottom edge.
    Bottom,
}

impl Edge {
    /// The split direction that puts something against this edge.
    #[must_use]
    pub const fn axis(self) -> Axis {
        match self {
            Self::Left | Self::Right => Axis::Horizontal,
            Self::Top | Self::Bottom => Axis::Vertical,
        }
    }

    /// Whether the new part goes before (left of, or above) the old one.
    #[must_use]
    pub const fn is_leading(self) -> bool {
        matches!(self, Self::Left | Self::Top)
    }
}

/// A node of the dock tree.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Node {
    /// Children side by side or one above another.
    Split(Split),
    /// A group of tabbed panels.
    Tabs(TabGroup),
}

impl Node {
    /// The node's id.
    #[must_use]
    pub fn id(&self) -> NodeId {
        match self {
            Self::Split(split) => split.id,
            Self::Tabs(group) => group.id,
        }
    }

    fn id_mut(&mut self) -> &mut NodeId {
        match self {
            Self::Split(split) => &mut split.id,
            Self::Tabs(group) => &mut group.id,
        }
    }

    fn visit<'a>(&'a self, f: &mut impl FnMut(&'a Node)) {
        f(self);
        if let Self::Split(split) = self {
            for child in &split.children {
                child.visit(f);
            }
        }
    }

    fn visit_mut(&mut self, f: &mut impl FnMut(&mut Node)) {
        f(self);
        if let Self::Split(split) = self {
            for child in &mut split.children {
                child.visit_mut(f);
            }
        }
    }

    fn find_mut(&mut self, id: NodeId) -> Option<&mut Node> {
        if self.id() == id {
            return Some(self);
        }
        match self {
            Self::Split(split) => split
                .children
                .iter_mut()
                .find_map(|child| child.find_mut(id)),
            Self::Tabs(_) => None,
        }
    }
}

/// Children arranged along one axis, each with a share of the space.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Split {
    #[serde(default)]
    id: NodeId,
    axis: Axis,
    children: Vec<Node>,
    /// One per child; repaired on load if missing or the wrong length.
    #[serde(default)]
    weights: Vec<f32>,
    #[serde(flatten)]
    extra: Extra,
}

impl Split {
    /// The split's id.
    #[must_use]
    pub fn id(&self) -> NodeId {
        self.id
    }

    /// The direction children are arranged in.
    #[must_use]
    pub fn axis(&self) -> Axis {
        self.axis
    }

    /// The children, left to right or top to bottom.
    #[must_use]
    pub fn children(&self) -> &[Node] {
        &self.children
    }

    /// Each child's share of the space; they sum to one.
    #[must_use]
    pub fn weights(&self) -> &[f32] {
        &self.weights
    }
}

/// A group of tabbed panels, one of which is showing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TabGroup {
    #[serde(default)]
    id: NodeId,
    panels: Vec<PanelId>,
    #[serde(default)]
    active: PanelId,
    #[serde(flatten)]
    extra: Extra,
}

impl TabGroup {
    fn new(id: NodeId, panels: Vec<PanelId>) -> Self {
        let active = panels.first().cloned().unwrap_or_default();
        Self {
            id,
            panels,
            active,
            extra: Extra::new(),
        }
    }

    /// The group's id.
    #[must_use]
    pub fn id(&self) -> NodeId {
        self.id
    }

    /// The panels in tab order.
    #[must_use]
    pub fn panels(&self) -> &[PanelId] {
        &self.panels
    }

    /// The panel that is showing.
    #[must_use]
    pub fn active(&self) -> &PanelId {
        &self.active
    }

    /// The position of the showing panel in [`Self::panels`].
    #[must_use]
    pub fn active_index(&self) -> usize {
        self.panels
            .iter()
            .position(|panel| *panel == self.active)
            .unwrap_or(0)
    }
}

/// A closed panel, with enough context to put it back where it was.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ClosedPanel {
    panel: PanelId,
    /// The panels it shared a tab group with when it was closed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    neighbours: Vec<PanelId>,
    #[serde(flatten)]
    extra: Extra,
}

impl ClosedPanel {
    /// The closed panel.
    #[must_use]
    pub fn panel(&self) -> &PanelId {
        &self.panel
    }
}

/// Where a dragged panel is dropped.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DropTarget {
    /// Into a tab group's tab strip at `index`, counted as if the moved panel
    /// had already been taken out. An index past the end appends.
    Tabs {
        /// The tab group.
        group: NodeId,
        /// The tab position.
        index: usize,
    },
    /// Against an edge of a tab group, splitting it in half.
    Split {
        /// The tab group.
        group: NodeId,
        /// The edge.
        edge: Edge,
    },
    /// Against an edge of the whole window.
    Window {
        /// The edge.
        edge: Edge,
    },
}

/// A layout change, in a form that can be sent through a command bus.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum LayoutOp {
    /// See [`Layout::move_panel`].
    MovePanel {
        /// The panel to move.
        panel: PanelId,
        /// Where it goes.
        target: DropTarget,
    },
    /// See [`Layout::close_panel`].
    ClosePanel {
        /// The panel to close.
        panel: PanelId,
    },
    /// See [`Layout::reopen_panel`].
    ReopenPanel {
        /// The panel to reopen.
        panel: PanelId,
    },
    /// See [`Layout::activate_panel`].
    ActivatePanel {
        /// The panel to show.
        panel: PanelId,
    },
    /// See [`Layout::resize_splitter`].
    ResizeSplitter {
        /// The split.
        split: NodeId,
        /// The splitter between child `handle` and child `handle + 1`.
        handle: usize,
        /// The first child's share of the two children's space, 0 to 1.
        position: f32,
    },
    /// Go back to the default layout.
    Reset,
}

/// Why an operation could not be applied.
#[derive(Clone, Debug, PartialEq)]
pub enum DockError {
    /// No tab group has this id.
    UnknownGroup(NodeId),
    /// No split has this id.
    UnknownSplit(NodeId),
    /// The split has no splitter at this position.
    UnknownSplitter {
        /// The split.
        split: NodeId,
        /// The splitter position asked for.
        handle: usize,
    },
    /// The panel is not open.
    NotOpen(PanelId),
}

impl fmt::Display for DockError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownGroup(id) => write!(f, "no tab group has id {}", id.0),
            Self::UnknownSplit(id) => write!(f, "no split has id {}", id.0),
            Self::UnknownSplitter { split, handle } => {
                write!(f, "split {} has no splitter {handle}", split.0)
            }
            Self::NotOpen(panel) => write!(f, "panel `{panel}` is not open"),
        }
    }
}

impl std::error::Error for DockError {}

/// A layout description without ids, for building layouts in code.
#[derive(Clone, Debug, PartialEq)]
pub enum LayoutSpec {
    /// A tab group with these panels; the first is showing.
    Tabs(Vec<PanelId>),
    /// A split with weighted children.
    Split(Axis, Vec<(f32, LayoutSpec)>),
}

impl LayoutSpec {
    /// A tab group.
    #[must_use]
    pub fn tabs(panels: &[&str]) -> Self {
        Self::Tabs(panels.iter().map(|&panel| PanelId::new(panel)).collect())
    }

    /// Children side by side.
    #[must_use]
    pub fn row(children: Vec<(f32, Self)>) -> Self {
        Self::Split(Axis::Horizontal, children)
    }

    /// Children one above another.
    #[must_use]
    pub fn column(children: Vec<(f32, Self)>) -> Self {
        Self::Split(Axis::Vertical, children)
    }

    fn build(self, next_id: &mut u32) -> Node {
        *next_id += 1;
        let id = NodeId(*next_id);
        match self {
            Self::Tabs(panels) => Node::Tabs(TabGroup::new(id, panels)),
            Self::Split(axis, children) => {
                let (weights, children) = children
                    .into_iter()
                    .map(|(weight, child)| (weight, child.build(next_id)))
                    .unzip();
                Node::Split(Split {
                    id,
                    axis,
                    children,
                    weights,
                    extra: Extra::new(),
                })
            }
        }
    }
}

/// A complete dock layout: the tree of open panels and the closed ones.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Layout {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    root: Option<Node>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    closed: Vec<ClosedPanel>,
    #[serde(flatten)]
    extra: Extra,
}

impl Layout {
    /// Builds a layout from a description, repairing anything that breaks
    /// the invariants (such as duplicate panels or empty groups).
    #[must_use]
    pub fn from_spec(spec: LayoutSpec) -> Self {
        let mut next_id = 0;
        let mut layout = Self {
            root: Some(spec.build(&mut next_id)),
            closed: Vec::new(),
            extra: Extra::new(),
        };
        layout.normalise();
        layout
    }

    /// The root of the tree, or `None` if every panel is closed.
    #[must_use]
    pub fn root(&self) -> Option<&Node> {
        self.root.as_ref()
    }

    /// The closed panels, oldest first.
    #[must_use]
    pub fn closed(&self) -> &[ClosedPanel] {
        &self.closed
    }

    /// Every tab group, in depth-first order (left to right, top to bottom).
    #[must_use]
    pub fn groups(&self) -> Vec<&TabGroup> {
        let mut groups = Vec::new();
        if let Some(root) = &self.root {
            root.visit(&mut |node| {
                if let Node::Tabs(group) = node {
                    groups.push(group);
                }
            });
        }
        groups
    }

    /// The tab group with this id.
    #[must_use]
    pub fn group(&self, id: NodeId) -> Option<&TabGroup> {
        self.groups().into_iter().find(|group| group.id == id)
    }

    /// The tab group holding `panel`.
    #[must_use]
    pub fn group_of(&self, panel: &PanelId) -> Option<&TabGroup> {
        self.groups()
            .into_iter()
            .find(|group| group.panels.contains(panel))
    }

    /// The split with this id.
    #[must_use]
    pub fn split(&self, id: NodeId) -> Option<&Split> {
        let mut found = None;
        if let Some(root) = &self.root {
            root.visit(&mut |node| {
                if let Node::Split(split) = node
                    && split.id == id
                {
                    found = Some(split);
                }
            });
        }
        found
    }

    /// Whether `panel` is in the tree.
    #[must_use]
    pub fn is_open(&self, panel: &PanelId) -> bool {
        self.group_of(panel).is_some()
    }

    /// Whether `panel` is in the closed list.
    #[must_use]
    pub fn is_closed(&self, panel: &PanelId) -> bool {
        self.closed.iter().any(|closed| closed.panel == *panel)
    }

    /// Every open panel, in depth-first order.
    #[must_use]
    pub fn open_panels(&self) -> Vec<PanelId> {
        self.groups()
            .into_iter()
            .flat_map(|group| group.panels.iter().cloned())
            .collect()
    }

    /// Applies `op`. `default` is the layout [`LayoutOp::Reset`] goes back to.
    pub fn apply(&self, op: &LayoutOp, default: &Self) -> Result<Self, DockError> {
        match op {
            LayoutOp::MovePanel { panel, target } => self.move_panel(panel, *target),
            LayoutOp::ClosePanel { panel } => self.close_panel(panel),
            LayoutOp::ReopenPanel { panel } => Ok(self.reopen_panel(panel)),
            LayoutOp::ActivatePanel { panel } => self.activate_panel(panel),
            LayoutOp::ResizeSplitter {
                split,
                handle,
                position,
            } => self.resize_splitter(*split, *handle, *position),
            LayoutOp::Reset => Ok(default.clone()),
        }
    }

    /// Moves `panel` to `target` and shows it there. A closed panel is
    /// reopened at the target. Dropping the only panel of a group onto that
    /// same group changes nothing.
    pub fn move_panel(&self, panel: &PanelId, target: DropTarget) -> Result<Self, DockError> {
        if let DropTarget::Tabs { group, .. } | DropTarget::Split { group, .. } = target {
            let Some(target_group) = self.group(group) else {
                return Err(DockError::UnknownGroup(group));
            };
            if target_group.panels == [panel.clone()] {
                return Ok(self.clone());
            }
        }

        let mut next = self.clone();
        next.closed.retain(|closed| closed.panel != *panel);
        next.take_panel(panel);
        let new_id = next.next_id();
        let new_group = Node::Tabs(TabGroup::new(new_id, vec![panel.clone()]));

        match target {
            DropTarget::Tabs { group, index } => {
                if let Some(Node::Tabs(group)) = next.find_mut(group) {
                    let index = index.min(group.panels.len());
                    group.panels.insert(index, panel.clone());
                    group.active = panel.clone();
                }
            }
            DropTarget::Split { group, edge } => {
                let split_id = NodeId(new_id.0 + 1);
                if let Some(node) = next.find_mut(group) {
                    let old = node_take(node);
                    *node = split_pair(split_id, edge, new_group, old, 0.5);
                }
            }
            DropTarget::Window { edge } => {
                next.root = Some(match next.root.take() {
                    None => new_group,
                    Some(old) => split_pair(
                        NodeId(new_id.0 + 1),
                        edge,
                        new_group,
                        old,
                        WINDOW_EDGE_WEIGHT,
                    ),
                });
            }
        }
        next.normalise();
        Ok(next)
    }

    /// Closes `panel`, remembering its tab group so it can be reopened there.
    pub fn close_panel(&self, panel: &PanelId) -> Result<Self, DockError> {
        let mut next = self.clone();
        let Some(neighbours) = next.take_panel(panel) else {
            return Err(DockError::NotOpen(panel.clone()));
        };
        next.closed.retain(|closed| closed.panel != *panel);
        next.closed.push(ClosedPanel {
            panel: panel.clone(),
            neighbours,
            extra: Extra::new(),
        });
        next.normalise();
        Ok(next)
    }

    /// Reopens `panel` and shows it: in a group with the panels it was last
    /// grouped with if any are open, otherwise in the first group. Reopening a
    /// panel that is already open just shows it. Any panel id is accepted,
    /// including one that was never closed.
    #[must_use]
    pub fn reopen_panel(&self, panel: &PanelId) -> Self {
        if self.is_open(panel) {
            return self.activate_panel(panel).unwrap_or_else(|_| self.clone());
        }
        let mut next = self.clone();
        let neighbours = next
            .closed
            .iter()
            .find(|closed| closed.panel == *panel)
            .map_or_default(|closed| closed.neighbours.clone());
        next.closed.retain(|closed| closed.panel != *panel);
        next.insert_near(panel, &neighbours, true);
        next.normalise();
        next
    }

    /// Shows `panel` in its tab group.
    pub fn activate_panel(&self, panel: &PanelId) -> Result<Self, DockError> {
        let mut next = self.clone();
        let Some(group) = next.group_of(panel).map(TabGroup::id) else {
            return Err(DockError::NotOpen(panel.clone()));
        };
        if let Some(Node::Tabs(group)) = next.find_mut(group) {
            group.active = panel.clone();
        }
        Ok(next)
    }

    /// Moves the splitter between child `handle` and child `handle + 1` of
    /// `split`. `position` is the first child's share of the two children's
    /// combined space, from 0 to 1; it is clamped so neither child goes below
    /// [`MIN_WEIGHT`].
    pub fn resize_splitter(
        &self,
        split: NodeId,
        handle: usize,
        position: f32,
    ) -> Result<Self, DockError> {
        let mut next = self.clone();
        let Some(Node::Split(node)) = next.find_mut(split) else {
            return Err(DockError::UnknownSplit(split));
        };
        if handle + 1 >= node.children.len() {
            return Err(DockError::UnknownSplitter { split, handle });
        }
        let pair = node.weights[handle] + node.weights[handle + 1];
        let position = if position.is_finite() { position } else { 0.5 };
        let first = (pair * position).clamp(MIN_WEIGHT, (pair - MIN_WEIGHT).max(MIN_WEIGHT));
        node.weights[handle] = first;
        node.weights[handle + 1] = pair - first;
        next.normalise();
        Ok(next)
    }

    /// Makes the layout fit the panels this version of the app offers:
    /// panels not in `known` are dropped, and known panels missing from the
    /// layout (for example ones added in a newer version) are placed where
    /// `default` has them, or left closed if `default` does not show them.
    #[must_use]
    pub fn reconcile(&self, known: &[PanelId], default: &Self) -> Self {
        let known_set: HashSet<&PanelId> = known.iter().collect();
        let mut next = self.clone();
        if let Some(root) = &mut next.root {
            root.visit_mut(&mut |node| {
                if let Node::Tabs(group) = node {
                    group.panels.retain(|panel| known_set.contains(panel));
                }
            });
        }
        next.closed
            .retain(|closed| known_set.contains(&closed.panel));
        next.normalise();

        for panel in known {
            if next.is_open(panel) || next.is_closed(panel) {
                continue;
            }
            let order: Vec<PanelId> = default
                .group_of(panel)
                .map_or_default(|group| group.panels.clone());
            let neighbours: Vec<PanelId> = order
                .iter()
                .filter(|other| *other != panel)
                .cloned()
                .collect();
            if default.is_open(panel) {
                next.insert_in_order(panel, &order);
            } else {
                next.closed.push(ClosedPanel {
                    panel: panel.clone(),
                    neighbours,
                    extra: Extra::new(),
                });
            }
            next.normalise();
        }
        next
    }

    /// Checks the invariants listed in the module documentation.
    pub fn check(&self) -> Result<(), String> {
        let mut ids = HashSet::new();
        let mut panels = HashSet::new();
        let mut problems = Vec::new();
        if let Some(root) = &self.root {
            root.visit(&mut |node| {
                if !ids.insert(node.id()) {
                    problems.push(format!("duplicate node id {}", node.id().0));
                }
                match node {
                    Node::Tabs(group) => {
                        if group.panels.is_empty() {
                            problems.push(format!("empty tab group {}", group.id.0));
                        }
                        if !group.panels.contains(&group.active) {
                            problems.push(format!("group {} shows a missing panel", group.id.0));
                        }
                        for panel in &group.panels {
                            if !panels.insert(panel.clone()) {
                                problems.push(format!("panel `{panel}` appears twice"));
                            }
                        }
                    }
                    Node::Split(split) => {
                        if split.children.len() < 2 {
                            problems.push(format!("split {} has under two children", split.id.0));
                        }
                        if split.weights.len() != split.children.len() {
                            problems.push(format!("split {} has wrong weights", split.id.0));
                        }
                        let sum: f32 = split.weights.iter().sum();
                        if (sum - 1.0).abs() > 1e-3 {
                            problems.push(format!("split {} weights sum to {sum}", split.id.0));
                        }
                        if split
                            .weights
                            .iter()
                            .any(|weight| !weight.is_finite() || *weight < MIN_WEIGHT - 1e-4)
                        {
                            problems.push(format!("split {} has a tiny weight", split.id.0));
                        }
                        for child in &split.children {
                            if let Node::Split(inner) = child
                                && inner.axis == split.axis
                            {
                                problems.push(format!(
                                    "split {} nests a split on the same axis",
                                    split.id.0
                                ));
                            }
                        }
                    }
                }
            });
        }
        for closed in &self.closed {
            if !panels.insert(closed.panel.clone()) {
                problems.push(format!("panel `{}` is open and closed", closed.panel));
            }
        }
        if problems.is_empty() {
            Ok(())
        } else {
            Err(problems.join("; "))
        }
    }

    /// Repairs anything that breaks the invariants. Operations call this
    /// themselves; it is public for layouts loaded from disk.
    pub fn normalise(&mut self) {
        // Each panel at most once: the first occurrence in the tree wins.
        let mut seen = HashSet::new();
        if let Some(root) = &mut self.root {
            root.visit_mut(&mut |node| {
                if let Node::Tabs(group) = node {
                    group.panels.retain(|panel| seen.insert(panel.clone()));
                }
            });
        }
        self.root = self.root.take().and_then(normalise_node);

        // Unique, non-zero ids.
        let mut next = self.next_id().0;
        let mut used = HashSet::new();
        if let Some(root) = &mut self.root {
            root.visit_mut(&mut |node| {
                let id = node.id_mut();
                if id.0 == 0 || !used.insert(*id) {
                    *id = NodeId(next);
                    used.insert(*id);
                    next += 1;
                }
            });
        }

        // Closed panels: not also open, not listed twice.
        self.closed
            .retain(|closed| seen.insert(closed.panel.clone()));
        for closed in &mut self.closed {
            let panel = closed.panel.clone();
            closed.neighbours.retain(|other| *other != panel);
        }
    }

    fn next_id(&self) -> NodeId {
        let mut max = 0;
        if let Some(root) = &self.root {
            root.visit(&mut |node| max = max.max(node.id().0));
        }
        NodeId(max + 1)
    }

    fn find_mut(&mut self, id: NodeId) -> Option<&mut Node> {
        self.root.as_mut().and_then(|root| root.find_mut(id))
    }

    /// Takes `panel` out of its group without collapsing anything, and
    /// returns the panels left in that group.
    fn take_panel(&mut self, panel: &PanelId) -> Option<Vec<PanelId>> {
        let mut remaining = None;
        if let Some(root) = &mut self.root {
            root.visit_mut(&mut |node| {
                if let Node::Tabs(group) = node
                    && let Some(index) = group.panels.iter().position(|p| p == panel)
                {
                    group.panels.remove(index);
                    if group.active == *panel {
                        let next = index.min(group.panels.len().saturating_sub(1));
                        group.active = group.panels.get(next).cloned().unwrap_or_default();
                    }
                    remaining = Some(group.panels.clone());
                }
            });
        }
        remaining
    }

    /// Adds `panel` to the group holding the first open panel of
    /// `neighbours`, or to the first group, or as the whole tree.
    /// Puts `panel` in the group holding the others of `order` (its tabs
    /// in the default layout), in its place among them: after the nearest
    /// one before it that the group has, or else before the nearest one
    /// after it.
    fn insert_in_order(&mut self, panel: &PanelId, order: &[PanelId]) {
        let neighbours: Vec<PanelId> = order.iter().filter(|o| *o != panel).cloned().collect();
        let target = neighbours
            .iter()
            .find_map(|other| self.group_of(other).map(TabGroup::id));
        let Some(Node::Tabs(group)) = target.and_then(|id| self.find_mut(id)) else {
            self.insert_near(panel, &neighbours, false);
            return;
        };
        let at = order.iter().position(|o| o == panel).unwrap_or(0);
        let place = order[..at]
            .iter()
            .rev()
            .find_map(|before| group.panels.iter().position(|p| p == before).map(|i| i + 1))
            .or_else(|| {
                order[at + 1..]
                    .iter()
                    .find_map(|after| group.panels.iter().position(|p| p == after))
            })
            .unwrap_or(group.panels.len());
        group.panels.insert(place, panel.clone());
    }

    fn insert_near(&mut self, panel: &PanelId, neighbours: &[PanelId], activate: bool) {
        let target = neighbours
            .iter()
            .find_map(|other| self.group_of(other).map(TabGroup::id))
            .or_else(|| self.groups().first().map(|group| group.id));
        if let Some(Node::Tabs(group)) = target.and_then(|id| self.find_mut(id)) {
            group.panels.push(panel.clone());
            if activate {
                group.active = panel.clone();
            }
        } else {
            let id = self.next_id();
            self.root = Some(Node::Tabs(TabGroup::new(id, vec![panel.clone()])));
        }
    }
}

/// Swaps a placeholder into `node` and returns what was there.
fn node_take(node: &mut Node) -> Node {
    std::mem::replace(node, Node::Tabs(TabGroup::new(NodeId(0), Vec::new())))
}

/// A split of `new` and `old`, with `new` against `edge` taking
/// `new_weight` of the space.
fn split_pair(id: NodeId, edge: Edge, new: Node, old: Node, new_weight: f32) -> Node {
    let (children, weights) = if edge.is_leading() {
        (vec![new, old], vec![new_weight, 1.0 - new_weight])
    } else {
        (vec![old, new], vec![1.0 - new_weight, new_weight])
    };
    Node::Split(Split {
        id,
        axis: edge.axis(),
        children,
        weights,
        extra: Extra::new(),
    })
}

fn normalise_node(node: Node) -> Option<Node> {
    match node {
        Node::Tabs(mut group) => {
            if group.panels.is_empty() {
                return None;
            }
            if !group.panels.contains(&group.active) {
                group.active = group.panels[0].clone();
            }
            Some(Node::Tabs(group))
        }
        Node::Split(mut split) => {
            if split.weights.len() != split.children.len() {
                split.weights = vec![1.0; split.children.len()];
            }
            let mut children = Vec::with_capacity(split.children.len());
            let mut weights = Vec::with_capacity(split.children.len());
            let old_children = std::mem::take(&mut split.children);
            let old_weights = std::mem::take(&mut split.weights);
            for (child, weight) in old_children.into_iter().zip(old_weights) {
                let weight = if weight.is_finite() && weight > 0.0 {
                    weight
                } else {
                    MIN_WEIGHT
                };
                match normalise_node(child) {
                    None => {}
                    Some(Node::Split(inner)) if inner.axis == split.axis => {
                        let total: f32 = inner.weights.iter().sum();
                        for (grandchild, inner_weight) in
                            inner.children.into_iter().zip(inner.weights)
                        {
                            children.push(grandchild);
                            weights.push(weight * inner_weight / total);
                        }
                    }
                    Some(child) => {
                        children.push(child);
                        weights.push(weight);
                    }
                }
            }
            match children.len() {
                0 => None,
                1 => children.pop(),
                count => {
                    #[allow(clippy::cast_precision_loss)]
                    let floor = MIN_WEIGHT.min(0.5 / count as f32);
                    split.weights = distribute(1.0, &weights, &vec![floor; count]);
                    split.children = children;
                    Some(Node::Split(split))
                }
            }
        }
    }
}

/// Shares `total` out in proportion to `weights`, giving each part at least
/// its minimum. If the minimums do not fit, each part gets its minimum.
pub(crate) fn distribute(total: f32, weights: &[f32], mins: &[f32]) -> Vec<f32> {
    let count = weights.len();
    let min_total: f32 = mins.iter().sum();
    if total <= min_total {
        return mins.to_vec();
    }
    let mut fixed = vec![false; count];
    let mut sizes = vec![0.0; count];
    loop {
        let fixed_total: f32 = (0..count).filter(|&i| fixed[i]).map(|i| mins[i]).sum();
        let free = total - fixed_total;
        let free_weight: f32 = (0..count).filter(|&i| !fixed[i]).map(|i| weights[i]).sum();
        #[allow(clippy::cast_precision_loss)]
        let free_count = fixed.iter().filter(|f| !**f).count() as f32;
        for i in (0..count).filter(|&i| !fixed[i]) {
            sizes[i] = if free_weight > 0.0 {
                free * weights[i] / free_weight
            } else {
                free / free_count
            };
        }
        let mut changed = false;
        for i in 0..count {
            if !fixed[i] && sizes[i] < mins[i] {
                fixed[i] = true;
                sizes[i] = mins[i];
                changed = true;
            }
        }
        if !changed {
            return sizes;
        }
    }
}
