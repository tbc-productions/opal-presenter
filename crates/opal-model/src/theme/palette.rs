//! A theme's colours: six named colours (`content.palette`) that any
//! colour in the theme may name instead of giving `#RRGGBB`.
//!
//! A colour that names one stays linked to it, so changing the palette
//! recolours everything that uses it. Style marks may name one too
//! (`"color": "accent"`), drawn with the colour of the theme the slide is
//! shown with, so one style suits every theme. A name the theme's palette
//! lacks is drawn with its Text colour.

use std::borrow::Cow;

use serde::{Deserialize, Serialize};

use crate::Extra;
use crate::names::named_enum;
use crate::theme::{Colour, ThemeContent};

named_enum! {
    /// One of a theme's six named colours.
    pub enum PaletteKey {
        /// The background's colour.
        Background = "background",
        /// Body text.
        Text = "text",
        /// Second language, verse numbers, footnotes and the footer.
        Subtle = "subtle",
        /// Section labels, the reference, section headings.
        Accent = "accent",
        /// Jesus' words; a second highlight.
        Accent2 = "accent2",
        /// Bands, panels, rules and shapes.
        Surface = "surface",
    }
}

impl PaletteKey {
    /// The six, in the order they are shown.
    pub const ALL: [Self; 6] = [
        Self::Background,
        Self::Text,
        Self::Subtle,
        Self::Accent,
        Self::Accent2,
        Self::Surface,
    ];

    /// The key `text` names, if it names one this version knows.
    #[must_use]
    pub fn named(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|key| key.as_str() == text)
    }
}

/// A theme's six named colours, each `#RRGGBB` or `#RRGGBBAA`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Palette {
    /// The background's colour.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// Body text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Quieter text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtle: Option<String>,
    /// The first highlight.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent: Option<String>,
    /// The second highlight.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent2: Option<String>,
    /// Bands, panels and shapes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface: Option<String>,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

/// The Default palette, neutral on black: every theme made from scratch
/// starts with it. Every colour passes 4.5:1 on its background.
pub const DEFAULT_PALETTE: [(PaletteKey, &str); 6] = [
    (PaletteKey::Background, "#000000"),
    (PaletteKey::Text, "#FFFFFF"),
    (PaletteKey::Subtle, "#A6A6A6"),
    (PaletteKey::Accent, "#E0E0E0"),
    (PaletteKey::Accent2, "#FF8F8F"),
    (PaletteKey::Surface, "#262626"),
];

/// The colours a key falls back to when nothing else gives it one.
const FALLBACK: &str = "#FFFFFF";

/// The fields whose string values are colours.
const COLOUR_FIELDS: [&str; 4] = ["color", "background", "fill", "highlight"];

impl Palette {
    /// The Default palette.
    #[must_use]
    pub fn default_palette() -> Self {
        let mut palette = Self::default();
        for (key, hex) in DEFAULT_PALETTE {
            palette.set(&key, Some(hex.to_owned()));
        }
        palette
    }

    /// The colour `key` names here, as written.
    #[must_use]
    pub fn get(&self, key: &PaletteKey) -> Option<&str> {
        match key {
            PaletteKey::Background => self.background.as_deref(),
            PaletteKey::Text => self.text.as_deref(),
            PaletteKey::Subtle => self.subtle.as_deref(),
            PaletteKey::Accent => self.accent.as_deref(),
            PaletteKey::Accent2 => self.accent2.as_deref(),
            PaletteKey::Surface => self.surface.as_deref(),
            PaletteKey::Unknown(_) => None,
        }
    }

    /// Sets (or with `None` clears) the colour `key` names.
    pub fn set(&mut self, key: &PaletteKey, value: Option<String>) {
        let slot = match key {
            PaletteKey::Background => &mut self.background,
            PaletteKey::Text => &mut self.text,
            PaletteKey::Subtle => &mut self.subtle,
            PaletteKey::Accent => &mut self.accent,
            PaletteKey::Accent2 => &mut self.accent2,
            PaletteKey::Surface => &mut self.surface,
            PaletteKey::Unknown(_) => return,
        };
        *slot = value;
    }

    /// The hex colour `key` gives: its own, or the Text colour when it has
    /// none, or white.
    #[must_use]
    pub fn hex(&self, key: &PaletteKey) -> &str {
        self.get(key)
            .filter(|value| crate::text::is_colour(value))
            .or_else(|| self.text.as_deref().filter(|t| crate::text::is_colour(t)))
            .unwrap_or(FALLBACK)
    }

    /// `text` as a colour: a hex colour as it is, or the colour a palette
    /// key names.
    #[must_use]
    pub fn colour(&self, text: &str) -> Option<Colour> {
        Colour::parse(text)
            .or_else(|| PaletteKey::named(text).and_then(|k| Colour::parse(self.hex(&k))))
    }
}

/// Whether `text` is a colour a theme or style may hold: `#RRGGBB`,
/// `#RRGGBBAA` or one of the palette's keys.
#[must_use]
pub fn is_theme_colour(text: &str) -> bool {
    crate::text::is_colour(text) || PaletteKey::named(text).is_some()
}

impl ThemeContent {
    /// The theme's palette, or an empty one.
    #[must_use]
    pub fn palette_or_empty(&self) -> Cow<'_, Palette> {
        self.palette
            .as_ref()
            .map_or_else(|| Cow::Owned(Palette::default()), Cow::Borrowed)
    }

    /// `text` as a colour, with palette keys looked up in this theme.
    #[must_use]
    pub fn colour(&self, text: &str) -> Option<Colour> {
        self.palette_or_empty().colour(text)
    }

    /// The theme with every palette key in its colours replaced by the
    /// colour it names, ready to lay out. Borrowed when it names none.
    #[must_use]
    pub fn with_palette_applied(&self) -> Cow<'_, Self> {
        let Some(palette) = &self.palette else {
            return Cow::Borrowed(self);
        };
        let Ok(mut value) = serde_json::to_value(self) else {
            return Cow::Borrowed(self);
        };
        if !replace_keys(&mut value, palette) {
            return Cow::Borrowed(self);
        }
        serde_json::from_value(value).map_or(Cow::Borrowed(self), Cow::Owned)
    }
}

/// Replaces palette keys in colour fields below `value`; whether it
/// replaced any. The palette itself is left alone.
fn replace_keys(value: &mut serde_json::Value, palette: &Palette) -> bool {
    use serde_json::Value;
    let mut any = false;
    match value {
        Value::Object(map) => {
            for (field, child) in map.iter_mut() {
                if field == "palette" {
                    continue;
                }
                if COLOUR_FIELDS.contains(&field.as_str())
                    && let Value::String(text) = child
                    && let Some(key) = PaletteKey::named(text)
                {
                    palette.hex(&key).clone_into(text);
                    any = true;
                } else {
                    any |= replace_keys(child, palette);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                any |= replace_keys(item, palette);
            }
        }
        _ => {}
    }
    any
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_name_the_palette_and_fall_back_to_text() {
        let mut palette = Palette::default_palette();
        assert_eq!(palette.colour("accent"), Colour::parse("#E0E0E0"));
        assert_eq!(palette.colour("#123456"), Colour::parse("#123456"));
        assert_eq!(palette.colour("nonsense"), None);
        palette.accent = None;
        assert_eq!(palette.colour("accent"), Some(Colour::WHITE));
        assert!(is_theme_colour("accent2") && !is_theme_colour("red"));
    }

    #[test]
    fn applying_the_palette_replaces_keys_in_colours_only() {
        let content: ThemeContent = serde_json::from_value(serde_json::json!({
            "palette": {"background": "#102030", "accent": "#FFAA00"},
            "background": "background",
            "format": {"color": "accent"},
            "bible": {"headings": {"color": "accent", "continued": "accent"}},
            "layers": [{"id": "band", "type": "shape", "fill": "surface"}]
        }))
        .unwrap();
        let applied = content.with_palette_applied();
        assert_eq!(applied.background.as_deref(), Some("#102030"));
        assert_eq!(
            applied.format.as_ref().unwrap().color.as_deref(),
            Some("#FFAA00")
        );
        let headings = applied.bible.as_ref().unwrap().headings.as_ref().unwrap();
        assert_eq!(headings.color.as_deref(), Some("#FFAA00"));
        assert_eq!(headings.continued.as_deref(), Some("accent"));
        // Surface is not set: it falls back to white (no Text either).
        let fill = serde_json::to_value(&applied.layers[0]).unwrap()["fill"].clone();
        assert_eq!(fill, "#FFFFFF");
        // The palette itself stays as it is.
        assert_eq!(
            applied.palette.as_ref().unwrap().background.as_deref(),
            Some("#102030")
        );
    }
}
