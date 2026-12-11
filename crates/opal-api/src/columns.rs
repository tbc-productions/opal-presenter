//! The library's tabs (Songs, Presentations, Media, Themes and Loops), what each
//! holds, and the columns each can show.
//!
//! A column is a built-in name (below) or a custom metadata key the
//! library defines, such as `org.mychurch:campus`. `library.search` returns
//! every column's value with each hit; which ones a tab shows is this
//! computer's choice (`library.set_columns`).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The title. Every tab shows it, first.
pub const TITLE: &str = "title";
/// What sort of item it is: `song`, `slides`, `countdown`, `web`,
/// `pdf`, `powerpoint`, `keynote`, `impress`, `image`, `video`, `audio`,
/// `live_feed`, `theme`, `style` or `service`.
pub const TYPE: &str = "type";
/// When the item was last changed.
pub const MODIFIED: &str = "modified";
/// When it was made.
pub const CREATED: &str = "created";

/// The song columns, besides the title and dates.
pub const SONG_COLUMNS: &[&str] = &[
    "authors",
    "ccli",
    "key",
    "tempo",
    "copyright",
    "topics",
    "alternate_titles",
];

/// The media columns, besides the title, type and dates.
pub const MEDIA_COLUMNS: &[&str] = &["duration", "size", "file_name"];

/// Where an item is in its tab (Media and Presentations): its folder, such
/// as `Backgrounds/Christmas`.
pub const FOLDER: &str = "folder";
/// Its tags.
pub const TAGS: &str = "tags";

/// How many items a loop has (the Loops tab).
pub const ITEMS: &str = "items";

/// What a theme is the default for (songs and presentations, Bible
/// passages, or both), in the Themes tab. Shown as icons; not sortable.
pub const USE_FOR: &str = "use_for";

/// One of the library's tabs.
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
pub enum LibraryTab {
    /// Songs.
    #[default]
    Songs,
    /// Custom slides, countdowns, web pages and presentation files.
    Presentations,
    /// Pictures, videos, sounds and live feeds.
    Media,
    /// Themes and text styles.
    Themes,
    /// Loops kept in the library, to use in any service.
    Loops,
}

impl LibraryTab {
    /// Every tab, in order.
    pub const ALL: [Self; 5] = [
        Self::Songs,
        Self::Presentations,
        Self::Media,
        Self::Themes,
        Self::Loops,
    ];

    /// Its name, as in `library.set_columns`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Songs => "songs",
            Self::Presentations => "presentations",
            Self::Media => "media",
            Self::Themes => "themes",
            Self::Loops => "loops",
        }
    }

    /// The kinds of item it holds.
    #[must_use]
    pub const fn kinds(self) -> &'static [&'static str] {
        match self {
            Self::Songs => &["song"],
            Self::Presentations => &["slides", "countdown", "web", "presentation"],
            Self::Media => &["media", "camera"],
            Self::Themes => &["theme", "style"],
            Self::Loops => &["loop"],
        }
    }

    /// The tab that holds items of `kind`, if one does (services are in
    /// none: the Service panel opens them).
    #[must_use]
    pub fn for_kind(kind: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|tab| tab.kinds().contains(&kind))
    }

    /// The built-in columns it can show, in the order they are offered.
    #[must_use]
    pub fn columns(self) -> Vec<&'static str> {
        let mut columns = vec![TITLE];
        match self {
            Self::Songs => columns.extend_from_slice(SONG_COLUMNS),
            Self::Media => {
                columns.push(TYPE);
                columns.extend_from_slice(MEDIA_COLUMNS);
                columns.extend([FOLDER, TAGS]);
            }
            Self::Presentations => columns.extend([TYPE, "file_name", FOLDER, TAGS]),
            Self::Themes => columns.extend([USE_FOR, TYPE]),
            Self::Loops => columns.push(ITEMS),
        }
        columns.extend([MODIFIED, CREATED]);
        columns
    }

    /// What it shows until someone chooses.
    #[must_use]
    pub const fn default_columns(self) -> &'static [&'static str] {
        match self {
            Self::Songs => &[TITLE, "authors"],
            Self::Presentations | Self::Media => &[TITLE, TYPE],
            Self::Themes => &[TITLE, USE_FOR, TYPE],
            Self::Loops => &[TITLE, ITEMS],
        }
    }
}

/// How a library tab shows its items.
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
pub enum LibraryView {
    /// A table, a row each, with the tab's columns.
    #[default]
    List,
    /// Large thumbnails with their titles beneath (Media and
    /// Presentations).
    Grid,
}

impl LibraryTab {
    /// Whether the tab can show its items in a grid of thumbnails.
    #[must_use]
    pub const fn has_grid(self) -> bool {
        matches!(self, Self::Presentations | Self::Media)
    }
}

/// Whether `column` is a custom metadata key (`namespace:name`) rather than
/// a built-in column.
#[must_use]
pub fn is_metadata_column(column: &str) -> bool {
    column
        .split_once(':')
        .is_some_and(|(namespace, name)| !namespace.is_empty() && !name.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_but_services_has_one_tab() {
        for kind in [
            "song",
            "slides",
            "media",
            "presentation",
            "theme",
            "style",
            "countdown",
            "web",
            "camera",
            "loop",
        ] {
            let tabs = LibraryTab::ALL
                .iter()
                .filter(|tab| tab.kinds().contains(&kind))
                .count();
            assert_eq!(tabs, 1, "{kind}");
        }
        assert_eq!(LibraryTab::for_kind("service"), None);
    }

    #[test]
    fn defaults_are_columns_the_tab_offers() {
        for tab in LibraryTab::ALL {
            assert_eq!(tab.default_columns()[0], TITLE);
            for column in tab.default_columns() {
                assert!(tab.columns().contains(column), "{tab:?} {column}");
            }
        }
        for tab in [LibraryTab::Presentations, LibraryTab::Media] {
            assert!(!tab.default_columns().contains(&FOLDER), "{tab:?}");
            assert!(tab.columns().contains(&FOLDER), "{tab:?}");
        }
        assert!(is_metadata_column("org.mychurch:campus"));
        assert!(!is_metadata_column("authors"));
    }
}
