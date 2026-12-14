//! Alerts: short messages over the live slide on audience outputs, such as
//! a call for a child's parents. Messages used often are saved on this
//! computer with a placeholder (`<>`) for the part that changes, and the
//! way alerts look is a setting.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// What marks the part of a saved alert filled in when it is shown, such as
/// a child's number in "Parents of <> to the nursery".
pub const ALERT_PLACEHOLDER: &str = "<>";

/// The longest alert, in characters.
pub const ALERT_MAX_CHARS: usize = 300;

/// A message saved on this computer to show as an alert again
/// (`alerts.list`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SavedAlert {
    /// Its id on this computer.
    pub id: String,
    /// The words, with `<>` where a name or number goes when it is shown.
    pub text: String,
}

impl SavedAlert {
    /// Whether the words have a `<>` to fill in.
    #[must_use]
    pub fn has_placeholder(&self) -> bool {
        self.text.contains(ALERT_PLACEHOLDER)
    }
}

/// The saved alerts, in the order they were added (`alerts.list`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AlertList {
    /// Every saved alert.
    pub alerts: Vec<SavedAlert>,
}

/// Where an alert's band sits on the screen.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum AlertPosition {
    /// Along the top of the safe area.
    Top,
    /// Across the middle.
    Middle,
    /// Along the bottom of the safe area.
    #[default]
    Bottom,
}

/// How alerts look on audience outputs, and how long they stay
/// (`settings.set_alert_style`).
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(default)]
pub struct AlertStyle {
    /// Where the band sits.
    pub position: AlertPosition,
    /// The words' colour, `#RRGGBB`.
    pub text_colour: String,
    /// The band's colour, `#RRGGBB`.
    pub background: String,
    /// How opaque the band is, as a percentage (0 to 100): below 100 the
    /// slide shows through.
    pub background_opacity: f64,
    /// The font family; null for Opal's own.
    pub font: Option<String>,
    /// How tall the words are, as a percentage of the screen's height (2
    /// to 20).
    pub size: f64,
    /// The words cross the screen from right to left instead of standing
    /// still.
    pub scroll: bool,
    /// How many times scrolling words cross the screen before the alert
    /// hides (1 to 10).
    pub repeat: u32,
    /// How many seconds words that stand still stay before the alert hides
    /// (up to 3600); 0 keeps it until `live.hide_alert`.
    pub seconds: u32,
}

impl Default for AlertStyle {
    fn default() -> Self {
        Self {
            position: AlertPosition::Bottom,
            text_colour: "#FFFFFF".into(),
            background: "#101418".into(),
            background_opacity: 90.0,
            font: None,
            size: 6.0,
            scroll: false,
            repeat: 1,
            seconds: 0,
        }
    }
}

/// [`AlertStyle`] as settings files hold it. Older files gave the band's
/// transparency as two more digits on its colour (`#RRGGBBAA`); reading
/// one moves them into `background_opacity`.
#[derive(Deserialize)]
#[serde(default)]
struct StoredAlertStyle {
    position: AlertPosition,
    text_colour: String,
    background: String,
    background_opacity: Option<f64>,
    font: Option<String>,
    size: f64,
    scroll: bool,
    repeat: u32,
    seconds: u32,
}

impl Default for StoredAlertStyle {
    fn default() -> Self {
        let style = AlertStyle::default();
        Self {
            position: style.position,
            text_colour: style.text_colour,
            background: style.background,
            background_opacity: None,
            font: style.font,
            size: style.size,
            scroll: style.scroll,
            repeat: style.repeat,
            seconds: style.seconds,
        }
    }
}

impl<'de> Deserialize<'de> for AlertStyle {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let stored = StoredAlertStyle::deserialize(deserializer)?;
        let mut background = stored.background;
        let mut background_opacity = stored.background_opacity;
        let digits = background.strip_prefix('#').unwrap_or(&background);
        if digits.len() == 8
            && digits.chars().all(|c| c.is_ascii_hexdigit())
            && let Ok(alpha) = u8::from_str_radix(&digits[6..], 16)
        {
            let alpha = (f64::from(alpha) / 255.0 * 100.0).round();
            let kept = background_opacity.unwrap_or(100.0);
            background_opacity = Some((kept * alpha / 100.0).round());
            background = format!("#{}", &digits[..6]);
        }
        Ok(Self {
            position: stored.position,
            text_colour: stored.text_colour,
            background,
            background_opacity: background_opacity
                .unwrap_or_else(|| Self::default().background_opacity),
            font: stored.font,
            size: stored.size,
            scroll: stored.scroll,
            repeat: stored.repeat,
            seconds: stored.seconds,
        })
    }
}

impl AlertStyle {
    /// Whether this is the default style, which the settings file leaves
    /// out.
    #[must_use]
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// The alert on air, as the outputs draw it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ShownAlert {
    /// The words, with any `<>` filled in.
    pub text: String,
    /// How it looks: the style when it was shown.
    pub style: AlertStyle,
    /// For words that scroll, the seconds each crossing takes; null when
    /// they stand still.
    pub pass_seconds: Option<f64>,
    /// For words that scroll, how many times they cross.
    pub passes: u32,
    /// The seconds it shows for in all before hiding by itself; null when
    /// it stays until hidden.
    pub seconds: Option<f64>,
    /// Counts up with each alert shown, so the same words shown twice in a
    /// row start again.
    pub number: u64,
}

/// Fills each `<>` in `text` with `value`.
#[must_use]
pub fn fill_placeholder(text: &str, value: &str) -> String {
    text.replace(ALERT_PLACEHOLDER, value)
}

/// Seconds one crossing of the screen takes for scrolling words: about 9
/// seconds for the screen's width, plus the time the words themselves take
/// at the same speed, estimated from their length and size (`size` as a
/// percentage of the screen's height) on a 16:9 screen. Outputs move the
/// words so each crossing takes exactly this long, so the speed is about
/// the same for short and long alerts.
#[must_use]
pub fn scroll_pass_seconds(text: &str, size: f64) -> f64 {
    // Across a screen in 9 seconds; an average letter is about half as
    // wide as it is tall.
    const SCREEN: f64 = 9.0;
    const LETTER: f64 = 0.5;
    const ASPECT: f64 = 16.0 / 9.0;
    #[allow(
        clippy::cast_precision_loss,
        reason = "an alert has at most a few hundred letters"
    )]
    let letters = text.chars().count() as f64;
    let words = letters * LETTER * (size / 100.0) / ASPECT;
    (SCREEN * (1.0 + words)).clamp(4.0, 600.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholders_fill_in() {
        assert_eq!(
            fill_placeholder("Parents of <> to the nursery", "42"),
            "Parents of 42 to the nursery"
        );
        assert_eq!(fill_placeholder("<> and <>", "A"), "A and A");
        assert_eq!(fill_placeholder("No placeholder", "x"), "No placeholder");
    }

    #[test]
    fn longer_words_take_longer_to_cross() {
        let short = scroll_pass_seconds("Hi", 6.0);
        let long = scroll_pass_seconds(&"Car with its lights on ".repeat(4), 6.0);
        assert!((9.0..10.0).contains(&short), "{short}");
        assert!(long > short + 5.0, "{long}");
    }

    #[test]
    fn the_default_style_is_left_out() {
        assert!(AlertStyle::default().is_default());
        let style: AlertStyle = serde_json::from_str(r#"{"scroll": true}"#).unwrap();
        assert!(style.scroll);
        assert_eq!(style.repeat, 1);
        assert!(!style.is_default());
        // Older settings without an opacity take the default.
        assert!((style.background_opacity - 90.0).abs() < f64::EPSILON);
    }

    #[test]
    fn an_older_colour_with_transparency_moves_into_the_opacity() {
        let style: AlertStyle = serde_json::from_str(r##"{"background": "#101418E6"}"##).unwrap();
        assert_eq!(style.background, "#101418");
        assert!((style.background_opacity - 90.0).abs() < f64::EPSILON);

        let both: AlertStyle =
            serde_json::from_str(r##"{"background": "#10141880", "background_opacity": 50}"##)
                .unwrap();
        assert_eq!(both.background, "#101418");
        assert!((both.background_opacity - 25.0).abs() < f64::EPSILON);

        let plain: AlertStyle = serde_json::from_str(r##"{"background": "#8A1C1C"}"##).unwrap();
        assert_eq!(plain.background, "#8A1C1C");
        assert!((plain.background_opacity - 90.0).abs() < f64::EPSILON);
    }
}
