//! Dockable panel layout: split and tab tree, layout solver and persistence.
//!
//! This crate is plain Rust with no interface toolkit. The interface asks it
//! to [`solve`] a [`Layout`] for the window size, draws the rectangles it gets
//! back, and turns pointer drags into [`hit_test`] calls and layout
//! operations ([`LayoutOp`]). Every operation returns a new layout, which
//! makes undo and routing through the command bus straightforward.
//!
//! Floating panels (later) will be separate windows, each with its own tree.

mod geometry;
mod hit;
pub mod panels;
mod solve;
pub mod store;
mod tree;

pub use geometry::{Point, Rect, Size};
pub use hit::{DropHit, hit_test};
pub use solve::{
    Metrics, SolvedGroup, SolvedLayout, SolvedSplitter, SolvedTab, TabWidth, solve, solve_with_tabs,
};
pub use tree::{
    Axis, ClosedPanel, DockError, DropTarget, Edge, Extra, Layout, LayoutOp, LayoutSpec,
    MIN_WEIGHT, Node, NodeId, PanelId, Split, TabGroup,
};

#[cfg(test)]
mod tests;
