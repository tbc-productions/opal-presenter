//! How text placeholders look and fit their boxes.

use serde::{Deserialize, Serialize};

use crate::Extra;
use crate::names::named_enum;
use crate::text::{Caps, TextPosition};

use super::layer::Length;
use super::patch::patchable;

/// A text placeholder's formatting: the base that styles and run marks sit
/// on. The theme, the master and the layer each give some of it; every
/// property left unset everywhere has Opal's default.
///
/// Nothing is in pixels. `size` is a [`Length`] whose bare number is a
/// fraction of the canvas height (`{"min": 0.07}` uses the shorter side,
/// for themes that should suit portrait screens); outline widths and
/// shadow offsets and blur are fractions of the font size, letter spacing
/// is in ems, and line height is a multiple of the font size. So text
/// keeps its proportions on any screen, and outlines and shadows keep
/// theirs when text is fitted smaller.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextFormat {
    /// A font family. Opal tries the theme's fallbacks for it, then its
    /// own bundled fonts. Default: Opal's bundled sans-serif.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    /// Weight, 1 to 1000 (400 regular, 700 bold). Default 400. A run
    /// marked bold is drawn at least at 700, one marked not bold at 400.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weight: Option<f64>,
    /// Italic. Default `false`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub italic: Option<bool>,
    /// Font size (a bare number is a fraction of the canvas height).
    /// Default 0.075.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<Length>,
    /// Text colour. Default white.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// A colour behind the text. None by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub highlight: Option<String>,
    /// Underlined. Default `false`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub underline: Option<bool>,
    /// Struck through. Default `false`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strikethrough: Option<bool>,
    /// Distance between baselines, as a multiple of the font size. Default
    /// 1.2.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_height: Option<f64>,
    /// Extra space between letters, in ems. Default 0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub letter_spacing: Option<f64>,
    /// How lines sit across the box. Default `centre`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align: Option<Align>,
    /// Where the block of text sits in the box. Default `centre`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vertical_align: Option<VerticalAlign>,
    /// All capitals or small capitals. Default `none` (as written). Runs
    /// can change it with their `caps` mark.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caps: Option<Caps>,
    /// Superscript or subscript for the whole placeholder. Default
    /// `normal`. Runs can change it with their `sup` and `sub` marks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<TextPosition>,
    /// An outline around each letter. None by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outline: Option<Outline>,
    /// A shadow behind the text. None by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow: Option<Shadow>,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

patchable!(TextFormat {
    leaf font = "font",
    leaf weight = "weight",
    leaf italic = "italic",
    leaf size = "size",
    leaf color = "color",
    leaf highlight = "highlight",
    leaf underline = "underline",
    leaf strikethrough = "strikethrough",
    leaf line_height = "lineHeight",
    leaf letter_spacing = "letterSpacing",
    leaf align = "align",
    leaf vertical_align = "verticalAlign",
    leaf caps = "caps",
    leaf position = "position",
    nested outline = "outline",
    nested shadow = "shadow",
} extra extra);

/// An outline around letters.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Outline {
    /// Width as a fraction of the font size; 0 for none. Default 0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f64>,
    /// Colour. Default black.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

patchable!(Outline {
    leaf width = "width",
    leaf color = "color",
} extra extra);

/// A shadow behind text. Offsets and blur are fractions of the font size.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Shadow {
    /// Colour; a transparent colour turns the shadow off. Default
    /// `#000000B3`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// Offset to the right. Default 0.04.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<f64>,
    /// Offset down. Default 0.04.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<f64>,
    /// Blur radius. Default 0.06.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blur: Option<f64>,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

patchable!(Shadow {
    leaf color = "color",
    leaf x = "x",
    leaf y = "y",
    leaf blur = "blur",
} extra extra);

named_enum! {
    /// How lines sit across a text box.
    pub enum Align {
        /// At the start (left in left-to-right text).
        Start = "start",
        /// Centred.
        Centre = "centre",
        /// At the end.
        End = "end",
        /// Spread to both edges, except the last line of each paragraph.
        Justify = "justify",
    }
}

named_enum! {
    /// Where a block of text sits in its box.
    pub enum VerticalAlign {
        /// At the top.
        Start = "start",
        /// In the middle.
        Centre = "centre",
        /// At the bottom.
        End = "end",
    }
}

/// How a text placeholder fits its box. Author line breaks are always kept;
/// fitting only changes the size and where long lines wrap.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Fitting {
    /// `fixed`, `shrink` or `fill`. Default `shrink`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<FitMode>,
    /// The smallest the font may become (a bare number is a fraction of the
    /// canvas height, like `format.size`). Default 0.025. Text that still
    /// does not fit is clipped to the box.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<Length>,
    /// The largest `fill` may make the font. Default: no limit but the box.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<Length>,
    /// Use one size for every slide of the item: the size the slide that
    /// needs the smallest would get. Default `false`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub consistent: Option<bool>,
    /// Even out the lengths of wrapped lines rather than filling each line
    /// before wrapping. Default `false`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub balance: Option<bool>,
    /// Placeholders with the same group name are fitted together: all are
    /// scaled by the factor the tightest one needs, so the main and second
    /// language keep their sizes relative to each other.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

patchable!(Fitting {
    leaf mode = "mode",
    leaf min = "min",
    leaf max = "max",
    leaf consistent = "consistent",
    leaf balance = "balance",
    leaf group = "group",
} extra extra);

named_enum! {
    /// How text is sized to its box.
    pub enum FitMode {
        /// Always the set size; text that does not fit is clipped.
        Fixed = "fixed",
        /// The set size, made smaller when the text would not fit.
        Shrink = "shrink",
        /// As large as fits the box (up to `max`), larger or smaller than
        /// the set size.
        Fill = "fill",
    }
}
