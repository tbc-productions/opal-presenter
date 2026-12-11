//! How a theme shows the parts of Bible passages (Jesus' words, section
//! headings, footnotes) and songs' section labels: `content.bible` and
//! `content.song`.
//!
//! An unset field takes the body text's value. A `size` is a length like
//! `format.size`, and shrinks with the body text when it is fitted.

use serde::{Deserialize, Serialize};

use crate::Extra;
use crate::text::{Caps, Marks};
use crate::theme::layer::Length;

/// How one part looks.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PartLook {
    /// Shown or not. Its default depends on the part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show: Option<bool>,
    /// Text colour, `#RRGGBB` or `#RRGGBBAA`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// Weight, 1 to 1000.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weight: Option<f64>,
    /// Italic.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub italic: Option<bool>,
    /// Size, a length like `format.size`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<Length>,
    /// A font family.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    /// All capitals or small capitals.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caps: Option<Caps>,
    /// Footnotes: a short line above them. Default on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule: Option<bool>,
    /// Section labels: what follows the label on the second and later
    /// slides of a section. Default `(cont.)`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continued: Option<String>,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

impl PartLook {
    /// The marks the part's text gets over the body text's (all but its
    /// size).
    #[must_use]
    pub fn marks(&self) -> Marks {
        Marks {
            color: self.color.clone(),
            weight: self.weight,
            i: self.italic,
            font: self
                .font
                .as_deref()
                .map(str::trim)
                .filter(|f| !f.is_empty())
                .map(str::to_owned),
            caps: self.caps.clone(),
            ..Marks::default()
        }
    }
}

/// `content.bible`: how Bible passages' parts look.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct BibleLook {
    /// The words of Jesus. Shown by default; with no colour they are drawn
    /// as the body text.
    #[serde(
        default,
        rename = "wordsOfJesus",
        skip_serializing_if = "Option::is_none"
    )]
    pub words_of_jesus: Option<PartLook>,
    /// Section headings. Shown by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub headings: Option<PartLook>,
    /// Footnotes and their callers. Shown by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub footnotes: Option<PartLook>,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

impl BibleLook {
    /// Whether Jesus' words are drawn their own way.
    #[must_use]
    pub fn shows_words_of_jesus(&self) -> bool {
        self.words_of_jesus
            .as_ref()
            .is_none_or(|l| l.show != Some(false))
    }

    /// Whether section headings are shown.
    #[must_use]
    pub fn shows_headings(&self) -> bool {
        self.headings.as_ref().is_none_or(|l| l.show != Some(false))
    }

    /// Whether footnotes and their callers are shown.
    #[must_use]
    pub fn shows_footnotes(&self) -> bool {
        self.footnotes
            .as_ref()
            .is_none_or(|l| l.show != Some(false))
    }

    /// Whether a short line goes above the footnotes.
    #[must_use]
    pub fn footnote_rule(&self) -> bool {
        self.footnotes
            .as_ref()
            .is_none_or(|l| l.rule != Some(false))
    }
}

/// `content.song`: how songs' parts look.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SongLook {
    /// The section's label as the first line of each slide. Hidden by
    /// default.
    #[serde(
        default,
        rename = "sectionLabel",
        skip_serializing_if = "Option::is_none"
    )]
    pub section_label: Option<PartLook>,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

/// What follows a section's label on its second and later slides when the
/// theme doesn't say.
pub const DEFAULT_CONTINUED: &str = "(cont.)";

impl SongLook {
    /// Whether section labels are shown.
    #[must_use]
    pub fn shows_labels(&self) -> bool {
        self.section_label
            .as_ref()
            .is_some_and(|l| l.show == Some(true))
    }

    /// What follows the label on a section's later slides (empty for
    /// nothing).
    #[must_use]
    pub fn continued(&self) -> &str {
        self.section_label
            .as_ref()
            .and_then(|l| l.continued.as_deref())
            .unwrap_or(DEFAULT_CONTINUED)
    }
}
