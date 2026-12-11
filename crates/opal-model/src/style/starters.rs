//! Opal's starter text styles: ready-made styles a new library gets, so
//! custom slides have headings, a speaker line and the like on day one.
//!
//! Like the starter themes they are canonical `.opal` files (in
//! `crates/opal-model/styles/`) built into Opal, each with a fixed id and
//! marked `opal:starter`. They set no fixed colours (the Speaker style uses
//! the theme's Accent), so they suit light and dark themes alike.

use crate::item::Item;

/// The starter style files, in the order they are offered.
pub const FILES: &[(&str, &[u8])] = &[
    ("heading.opal", include_bytes!("../../styles/heading.opal")),
    (
        "subheading.opal",
        include_bytes!("../../styles/subheading.opal"),
    ),
    ("speaker.opal", include_bytes!("../../styles/speaker.opal")),
    (
        "emphasis.opal",
        include_bytes!("../../styles/emphasis.opal"),
    ),
    ("quote.opal", include_bytes!("../../styles/quote.opal")),
    (
        "small-print.opal",
        include_bytes!("../../styles/small-print.opal"),
    ),
];

/// Every starter style, in the order they are offered.
///
/// # Panics
///
/// Never in a released build: the files are checked by Opal's tests.
#[must_use]
pub fn starters() -> Vec<Item> {
    FILES
        .iter()
        .map(|(name, bytes)| {
            Item::from_slice(bytes)
                .unwrap_or_else(|error| panic!("starter style {name}: {error}"))
                .item
        })
        .collect()
}
