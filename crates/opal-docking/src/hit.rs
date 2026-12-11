//! Works out where a dragged panel would land.

use crate::geometry::{Point, Rect};
use crate::solve::{SolvedGroup, SolvedLayout};
use crate::tree::{DropTarget, Edge, PanelId};

/// Width of the insertion marker drawn between tabs.
const TAB_MARKER_WIDTH: f32 = 3.0;

/// Share of the window used to preview docking against a window edge.
const WINDOW_PREVIEW_SHARE: f32 = 0.25;

/// A drop target under the pointer, and the area to highlight for it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DropHit {
    /// What dropping here does.
    pub target: DropTarget,
    /// The area to highlight while hovering.
    pub preview: Rect,
    /// Whether `preview` is a thin insertion marker between tabs rather
    /// than an area.
    pub marker: bool,
}

/// Returns where `dragged` would land if dropped at `pointer`, or `None` if
/// dropping there would do nothing (over a splitter, outside the layout, or
/// back onto the group it is already alone in).
#[must_use]
pub fn hit_test(solved: &SolvedLayout, dragged: &PanelId, pointer: Point) -> Option<DropHit> {
    let bounds = Rect::new(0.0, 0.0, solved.size.width, solved.size.height);
    if !bounds.contains(pointer) {
        return None;
    }
    let alone = |group: &SolvedGroup| group.tabs.len() == 1 && group.tabs[0].panel == *dragged;

    let group = solved
        .groups
        .iter()
        .find(|group| group.rect.contains(pointer));

    // Tab strips win over the window's edge bands, so tabs along the top can
    // always be reached.
    if let Some(group) = group
        && group.tab_strip.contains(pointer)
    {
        return (!alone(group)).then(|| tab_insert(group, dragged, pointer));
    }

    if let Some(hit) = window_edge(solved, pointer, bounds)
        && !(solved.groups.len() == 1 && alone(&solved.groups[0]))
    {
        return Some(hit);
    }

    let group = group?;
    if alone(group) {
        return None;
    }

    let content = group.content;
    let from_left = (pointer.x - content.x) / content.width.max(1.0);
    let from_top = (pointer.y - content.y) / content.height.max(1.0);
    let (edge, distance) = [
        (Edge::Left, from_left),
        (Edge::Right, 1.0 - from_left),
        (Edge::Top, from_top),
        (Edge::Bottom, 1.0 - from_top),
    ]
    .into_iter()
    .min_by(|a, b| a.1.total_cmp(&b.1))?;

    if distance < solved.metrics.edge_zone {
        return Some(DropHit {
            target: DropTarget::Split {
                group: group.id,
                edge,
            },
            preview: half(group.rect, edge, 0.5),
            marker: false,
        });
    }

    let in_group = group.tabs.iter().any(|tab| tab.panel == *dragged);
    if in_group {
        // Already a tab here; dropping in the middle changes nothing.
        return None;
    }
    Some(DropHit {
        target: DropTarget::Tabs {
            group: group.id,
            index: group.tabs.len(),
        },
        preview: content,
        marker: false,
    })
}

fn window_edge(solved: &SolvedLayout, pointer: Point, bounds: Rect) -> Option<DropHit> {
    let band = solved.metrics.window_edge_band;
    let edge = if pointer.x < bounds.x + band {
        Edge::Left
    } else if pointer.x >= bounds.right() - band {
        Edge::Right
    } else if pointer.y < bounds.y + band {
        Edge::Top
    } else if pointer.y >= bounds.bottom() - band {
        Edge::Bottom
    } else {
        return None;
    };
    Some(DropHit {
        target: DropTarget::Window { edge },
        preview: half(bounds, edge, WINDOW_PREVIEW_SHARE),
        marker: false,
    })
}

fn tab_insert(group: &SolvedGroup, dragged: &PanelId, pointer: Point) -> DropHit {
    // Positions are counted without the dragged tab, matching
    // `DropTarget::Tabs`.
    let others: Vec<&Rect> = group
        .tabs
        .iter()
        .filter(|tab| tab.panel != *dragged)
        .map(|tab| &tab.rect)
        .collect();
    let index = others
        .iter()
        .filter(|rect| rect.x + rect.width / 2.0 < pointer.x)
        .count();
    let marker_x = match index {
        0 => others.first().map_or(group.tab_strip.x, |rect| rect.x),
        _ => others[index - 1].right(),
    };
    let strip = group.tab_strip;
    let left = (marker_x - (TAB_MARKER_WIDTH / 2.0).floor())
        .clamp(strip.x, (strip.right() - TAB_MARKER_WIDTH).max(strip.x));
    DropHit {
        target: DropTarget::Tabs {
            group: group.id,
            index,
        },
        preview: Rect::new(left, strip.y, TAB_MARKER_WIDTH, strip.height),
        marker: true,
    }
}

/// The part of `rect` against `edge` taking `share` of it.
fn half(rect: Rect, edge: Edge, share: f32) -> Rect {
    let width = (rect.width * share).round();
    let height = (rect.height * share).round();
    match edge {
        Edge::Left => Rect::new(rect.x, rect.y, width, rect.height),
        Edge::Right => Rect::new(rect.right() - width, rect.y, width, rect.height),
        Edge::Top => Rect::new(rect.x, rect.y, rect.width, height),
        Edge::Bottom => Rect::new(rect.x, rect.bottom() - height, rect.width, height),
    }
}
