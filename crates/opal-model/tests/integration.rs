//! All of this crate's integration tests, as one test program.
//!
//! Each test program is linked on its own, and linking is slow on
//! Windows, so the files under `tests/` are modules of this one
//! program rather than programs of their own.

mod support;

mod chords;
mod cover_and_footer;
mod files;
mod fluent;
mod loops;
mod placed_boxes;
mod properties;
mod resolve;
mod slide_changes;
mod styles;
mod theme_footer;
mod theme_layout;
mod theme_properties;
mod theme_validate;
mod validate;
mod versions;
