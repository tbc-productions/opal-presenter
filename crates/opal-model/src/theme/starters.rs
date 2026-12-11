//! Opal's starter themes: ready-made themes a library can add, so a new
//! church has something good-looking on day one.
//!
//! They are ordinary theme items, kept as canonical `.opal` files in
//! `crates/opal-model/themes/` and built into Opal. They use only the fonts
//! Opal bundles and no images, so they look the same on every computer and
//! need no assets. Each has a fixed id, so adding them twice adds nothing,
//! and is marked `opal:starter` in its metadata.

use crate::item::Item;

/// The starter theme files, in the order they are offered.
pub const FILES: &[(&str, &[u8])] = &[
    ("evening.opal", include_bytes!("../../themes/evening.opal")),
    (
        "evening-bible.opal",
        include_bytes!("../../themes/evening-bible.opal"),
    ),
    ("plain.opal", include_bytes!("../../themes/plain.opal")),
    (
        "plain-bible.opal",
        include_bytes!("../../themes/plain-bible.opal"),
    ),
    ("flow.opal", include_bytes!("../../themes/flow.opal")),
    (
        "flow-bible.opal",
        include_bytes!("../../themes/flow-bible.opal"),
    ),
    ("paper.opal", include_bytes!("../../themes/paper.opal")),
    (
        "paper-bible.opal",
        include_bytes!("../../themes/paper-bible.opal"),
    ),
    (
        "lower-third.opal",
        include_bytes!("../../themes/lower-third.opal"),
    ),
];

/// The metadata key that marks a starter theme.
pub const STARTER_KEY: &str = "opal:starter";

/// Every starter theme, in the order they are offered. The first,
/// Evening, is the one a new library uses by default.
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
                .unwrap_or_else(|error| panic!("starter theme {name}: {error}"))
                .item
        })
        .collect()
}

/// The starter theme a new library uses by default (Evening).
#[must_use]
pub fn default_starter() -> Item {
    starters().remove(0)
}

/// The id of Opal's default Bible theme, Plain Bible: a library that has
/// no Bible theme gets it back.
pub const BIBLE_STARTER_ID: &str = "0193b6c2-6d1e-7c55-9a0e-5747a27e0008";

/// Opal's default Bible theme (Plain Bible).
///
/// # Panics
///
/// Never in a released build: the files are checked by Opal's tests.
#[must_use]
pub fn bible_starter() -> Item {
    starters()
        .into_iter()
        .find(|item| item.id.to_string() == BIBLE_STARTER_ID)
        .expect("Plain Bible is a starter")
}
