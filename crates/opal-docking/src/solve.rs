//! Flattens a layout into rectangles for a given window size.

use crate::geometry::{Rect, Size};
use crate::tree::{Axis, Layout, Node, NodeId, PanelId, distribute};

/// Fixed sizes the solver works with, in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metrics {
    /// Thickness of a splitter between two children.
    pub splitter: f32,
    /// Height of a tab strip.
    pub tab_strip: f32,
    /// The smallest a panel's content may be.
    pub min_panel: Size,
    /// The narrowest a tab may be before tabs overflow the strip.
    pub min_tab_width: f32,
    /// The widest a tab may be.
    pub max_tab_width: f32,
    /// How wide a tab is when it shows only its icon, which tabs that are
    /// not showing fold to when their strip is too narrow for every name.
    pub icon_tab_width: f32,
    /// How wide the ⋯ button at the end of a strip is, which lists the
    /// tabs that don't fit even folded.
    pub overflow_width: f32,
    /// How close to the window's edge the pointer must be to dock against it.
    pub window_edge_band: f32,
    /// The share of a group's width or height, from each edge, that counts as
    /// "dock against this edge" rather than "add as a tab".
    pub edge_zone: f32,
}

impl Default for Metrics {
    fn default() -> Self {
        Self {
            splitter: 6.0,
            tab_strip: 34.0,
            min_panel: Size::new(180.0, 110.0),
            min_tab_width: 64.0,
            max_tab_width: 200.0,
            icon_tab_width: 40.0,
            overflow_width: 32.0,
            window_edge_band: 16.0,
            edge_zone: 0.3,
        }
    }
}

/// A tab group placed in the window.
#[derive(Clone, Debug, PartialEq)]
pub struct SolvedGroup {
    /// The group.
    pub id: NodeId,
    /// The whole group, tab strip included.
    pub rect: Rect,
    /// The tab strip along the top.
    pub tab_strip: Rect,
    /// The area below the tab strip where the active panel is drawn.
    pub content: Rect,
    /// The tabs, in order. They may overflow the strip in a very narrow group.
    pub tabs: Vec<SolvedTab>,
    /// Which tab is showing.
    pub active: usize,
}

/// One tab in a tab strip.
#[derive(Clone, Debug, PartialEq)]
pub struct SolvedTab {
    /// The panel.
    pub panel: PanelId,
    /// Where the tab is drawn (no width when hidden).
    pub rect: Rect,
    /// It doesn't fit the strip, even folded: the strip's ⋯ button lists
    /// it instead.
    pub hidden: bool,
}

/// A splitter between two children of a split.
#[derive(Clone, Debug, PartialEq)]
pub struct SolvedSplitter {
    /// The split.
    pub split: NodeId,
    /// The splitter sits between child `handle` and child `handle + 1`.
    pub handle: usize,
    /// [`Axis::Horizontal`] for a vertical bar that drags left and right.
    pub axis: Axis,
    /// Where the splitter is drawn.
    pub rect: Rect,
    /// The size of the child before it along the axis.
    pub before: f32,
    /// The size of the child after it along the axis.
    pub after: f32,
    /// The smallest the child before it may be.
    pub min_before: f32,
    /// The smallest the child after it may be.
    pub min_after: f32,
}

impl SolvedSplitter {
    /// The `position` for [`Layout::resize_splitter`] after dragging this
    /// splitter by `delta` pixels (positive is right or down), keeping both
    /// children at their minimum size or larger.
    #[must_use]
    pub fn position_for_drag(&self, delta: f32) -> f32 {
        let total = self.before + self.after;
        if total <= 0.0 {
            return 0.5;
        }
        let upper = (total - self.min_after).max(self.min_before);
        let before = (self.before + delta).clamp(self.min_before.min(upper), upper);
        before / total
    }
}

/// A layout flattened for one window size.
#[derive(Clone, Debug, PartialEq)]
pub struct SolvedLayout {
    /// The window (or dock area) size it was solved for.
    pub viewport: Size,
    /// The laid-out size. Larger than the viewport if the panels' minimum
    /// sizes do not fit, in which case the host scrolls.
    pub size: Size,
    /// Every tab group.
    pub groups: Vec<SolvedGroup>,
    /// Every splitter.
    pub splitters: Vec<SolvedSplitter>,
    /// The metrics used.
    pub metrics: Metrics,
}

impl SolvedLayout {
    /// The placed group holding `panel`.
    #[must_use]
    pub fn group_of(&self, panel: &PanelId) -> Option<&SolvedGroup> {
        self.groups
            .iter()
            .find(|group| group.tabs.iter().any(|tab| tab.panel == *panel))
    }
}

/// How wide a tab would like to be: given its panel and whether it is the
/// group's active tab.
pub type TabWidth<'a> = &'a dyn Fn(&PanelId, bool) -> f32;

/// Lays `layout` out in `viewport`. Panels never get smaller than
/// `metrics.min_panel`; if they cannot fit, [`SolvedLayout::size`] is larger
/// than the viewport. Tabs share their strip equally.
#[must_use]
pub fn solve(layout: &Layout, viewport: Size, metrics: &Metrics) -> SolvedLayout {
    let widest = metrics.max_tab_width;
    solve_with_tabs(layout, viewport, metrics, &|_, _| widest)
}

/// As [`solve`], with each tab as wide as `tab_width` would like (between
/// `metrics.min_tab_width` and `metrics.max_tab_width`). When a strip is too
/// short for them all, every tab gives up the same share of its width, down
/// to the narrowest a tab may be.
#[must_use]
pub fn solve_with_tabs(
    layout: &Layout,
    viewport: Size,
    metrics: &Metrics,
    tab_width: TabWidth<'_>,
) -> SolvedLayout {
    let viewport = Size::new(viewport.width.max(0.0), viewport.height.max(0.0));
    let min = layout
        .root()
        .map_or(Size::default(), |root| min_size(root, metrics));
    let size = Size::new(
        viewport.width.max(min.width).round(),
        viewport.height.max(min.height).round(),
    );
    let mut solved = SolvedLayout {
        viewport,
        size,
        groups: Vec::new(),
        splitters: Vec::new(),
        metrics: *metrics,
    };
    if let Some(root) = layout.root() {
        place(
            root,
            Rect::new(0.0, 0.0, size.width, size.height),
            metrics,
            tab_width,
            &mut solved,
        );
    }
    solved
}

fn min_size(node: &Node, metrics: &Metrics) -> Size {
    match node {
        // A group is as narrow as its widest panel allows.
        Node::Tabs(group) => Size::new(
            group
                .panels()
                .iter()
                .filter_map(crate::panels::min_width)
                .fold(metrics.min_panel.width, f32::max),
            metrics.tab_strip + metrics.min_panel.height,
        ),
        Node::Split(split) => {
            #[allow(clippy::cast_precision_loss)]
            let gaps = metrics.splitter * (split.children().len().saturating_sub(1)) as f32;
            let mins = split
                .children()
                .iter()
                .map(|child| min_size(child, metrics));
            match split.axis() {
                Axis::Horizontal => mins.fold(Size::new(gaps, 0.0), |acc, s| {
                    Size::new(acc.width + s.width, acc.height.max(s.height))
                }),
                Axis::Vertical => mins.fold(Size::new(0.0, gaps), |acc, s| {
                    Size::new(acc.width.max(s.width), acc.height + s.height)
                }),
            }
        }
    }
}

/// A group's tabs along its strip, each as wide as it would like. When the
/// strip is short, the tabs that aren't showing fold to their icons; when
/// it is shorter still, those that don't fit are hidden, and a ⋯ button at
/// the strip's end lists them. The showing tab always shows, with its
/// name; a lone tab narrows with its strip.
fn place_tabs(
    group: &crate::tree::TabGroup,
    rect: Rect,
    strip_height: f32,
    metrics: &Metrics,
    tab_width: TabWidth<'_>,
) -> Vec<SolvedTab> {
    let active = group.active_index();
    let mut wanted: Vec<f32> = group
        .panels()
        .iter()
        .enumerate()
        .map(|(index, panel)| {
            tab_width(panel, index == active).clamp(metrics.min_tab_width, metrics.max_tab_width)
        })
        .collect();
    // Too narrow for every name: tabs that aren't showing fold to their
    // icon, so the showing tab keeps its name.
    let mut least = vec![metrics.min_tab_width; wanted.len()];
    if wanted.iter().sum::<f32>() > rect.width && wanted.len() > 1 {
        for (index, width) in wanted.iter_mut().enumerate() {
            if index != active {
                *width = metrics.icon_tab_width;
                least[index] = metrics.icon_tab_width;
            }
        }
    }
    let total: f32 = wanted.iter().sum();
    let folded = least.iter().any(|least| *least < metrics.min_tab_width);
    let mut shown = vec![true; wanted.len()];
    let mut share = 1.0;
    if total > rect.width && total > 0.0 {
        if folded {
            // Still too narrow with the others folded: the showing tab
            // keeps its place and name, then the others in order while
            // they fit beside the ⋯ button.
            let room = rect.width - metrics.overflow_width;
            let mut used = wanted.get(active).copied().unwrap_or(0.0);
            for (index, width) in wanted.iter().enumerate() {
                if index == active {
                    continue;
                }
                shown[index] = used + width <= room;
                if shown[index] {
                    used += width;
                }
            }
            if let Some(width) = wanted.get_mut(active) {
                *width = width.min(room.max(metrics.icon_tab_width));
                least[active] = least[active].min(*width);
            }
        } else {
            share = rect.width / total;
        }
    }
    let mut x = rect.x;
    group
        .panels()
        .iter()
        .zip(wanted.into_iter().zip(least).zip(shown))
        .map(|(panel, ((wanted, least), shown))| {
            let width = if shown {
                (wanted * share).max(least).floor()
            } else {
                0.0
            };
            let tab = SolvedTab {
                panel: panel.clone(),
                rect: Rect::new(x, rect.y, width, strip_height),
                hidden: !shown,
            };
            x += width;
            tab
        })
        .collect()
}

fn place(
    node: &Node,
    rect: Rect,
    metrics: &Metrics,
    tab_width: TabWidth<'_>,
    out: &mut SolvedLayout,
) {
    match node {
        Node::Tabs(group) => {
            let strip_height = metrics.tab_strip.min(rect.height);
            let tab_strip = Rect::new(rect.x, rect.y, rect.width, strip_height);
            let content = Rect::new(
                rect.x,
                rect.y + strip_height,
                rect.width,
                rect.height - strip_height,
            );
            let tabs = place_tabs(group, rect, strip_height, metrics, tab_width);
            out.groups.push(SolvedGroup {
                id: group.id(),
                rect,
                tab_strip,
                content,
                tabs,
                active: group.active_index(),
            });
        }
        Node::Split(split) => {
            let children = split.children();
            let horizontal = split.axis() == Axis::Horizontal;
            let (start, length) = if horizontal {
                (rect.x, rect.width)
            } else {
                (rect.y, rect.height)
            };
            #[allow(clippy::cast_precision_loss)]
            let gaps = metrics.splitter * (children.len() - 1) as f32;
            let available = (length - gaps).max(0.0);
            let mins: Vec<f32> = children
                .iter()
                .map(|child| {
                    let min = min_size(child, metrics);
                    if horizontal { min.width } else { min.height }
                })
                .collect();
            let sizes = distribute(available, split.weights(), &mins);

            // Round boundaries rather than sizes so the parts always add up.
            let mut boundaries = Vec::with_capacity(children.len() + 1);
            let mut running = 0.0;
            boundaries.push(0.0);
            for size in &sizes {
                running += size;
                boundaries.push(running.round());
            }

            let mut offset = start;
            for (index, child) in children.iter().enumerate() {
                let size = boundaries[index + 1] - boundaries[index];
                let child_rect = if horizontal {
                    Rect::new(offset, rect.y, size, rect.height)
                } else {
                    Rect::new(rect.x, offset, rect.width, size)
                };
                place(child, child_rect, metrics, tab_width, out);
                offset += size;
                if index + 1 < children.len() {
                    let splitter_rect = if horizontal {
                        Rect::new(offset, rect.y, metrics.splitter, rect.height)
                    } else {
                        Rect::new(rect.x, offset, rect.width, metrics.splitter)
                    };
                    out.splitters.push(SolvedSplitter {
                        split: split.id(),
                        handle: index,
                        axis: split.axis(),
                        rect: splitter_rect,
                        before: size,
                        after: boundaries[index + 2] - boundaries[index + 1],
                        min_before: mins[index],
                        min_after: mins[index + 1],
                    });
                    offset += metrics.splitter;
                }
            }
        }
    }
}
