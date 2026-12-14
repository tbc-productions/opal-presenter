//! Alerts over the live picture: a band across the safe area holding the
//! words, at the top, in the middle or at the bottom.
//!
//! Words that stand still are part of the overlay slide, wrapped and shrunk
//! to fit the band. Words that scroll are drawn once, on one line, into a
//! texture of their own (see [`SlideCache::ticker`]); the compositor slides
//! that texture across the band every frame, clipped to it, so scrolling
//! costs no drawing and never holds up a slide change.

use std::sync::Arc;
use std::time::Duration;

use opal_model::theme::layer::{Anchor, Area, Axis, Frame, Layer as ModelLayer, LayerType, Length};
use opal_model::theme::{
    FitMode as ModelFit, Fitting, SafeArea, TextFormat, ThemeContent, ThemeSource,
};

use crate::cache::SlideCache;
use crate::fit::{FitMode, FitSpec};
use crate::renderer::{Layer, RenderError};
use crate::slide::{Rgba, Slide, SlideStyle, TextAlign, TextBlock};
use crate::theme::{NoAssets, SlideTheme, ThemePart, ThemeSpec, ThemeTarget};

/// Where the band sits.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum AlertPlace {
    /// Along the top of the safe area.
    Top,
    /// Across the middle.
    Middle,
    /// Along the bottom of the safe area.
    #[default]
    Bottom,
}

/// How an alert looks.
#[derive(Debug, Clone, PartialEq)]
pub struct AlertLook {
    /// Where the band sits.
    pub place: AlertPlace,
    /// The words' colour, `#RRGGBB`.
    pub text: String,
    /// The band's colour, `#RRGGBB` (or `#RRGGBBAA`, its alpha multiplied
    /// by `band_opacity`).
    pub band: String,
    /// How opaque the band is, from 0 to 1.
    pub band_opacity: f32,
    /// The font family; `None` for Opal's own.
    pub font: Option<String>,
    /// How tall the words are, as a fraction of the output's height.
    pub size: f32,
}

impl Default for AlertLook {
    /// White words on a dark band, a little see-through, along the
    /// bottom.
    fn default() -> Self {
        Self {
            place: AlertPlace::Bottom,
            text: "#FFFFFF".into(),
            band: "#101418".into(),
            band_opacity: 0.9,
            font: None,
            size: 0.06,
        }
    }
}

/// How scrolling words move.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AlertScroll {
    /// How long each crossing takes.
    pub pass: Duration,
    /// How many times the words cross; 0 for until the alert hides.
    pub passes: u32,
}

/// What an output draws over everything, black included, for an alert.
#[derive(Debug, Clone, PartialEq)]
pub struct Overlay {
    /// The band.
    pub slide: Arc<Slide>,
    /// The words when they stand still, drawn on their own so they can
    /// fade in once the band is there.
    pub words: Option<Arc<Slide>>,
    /// How far the band moves up (negative) or down to be out of sight, in
    /// fractions of the output's height: to its nearest edge. 0 for a band
    /// in the middle, which fades instead.
    pub shift: f32,
    /// The words, when they scroll across the band.
    pub ticker: Option<Ticker>,
    /// Which alert this is: the same words shown again start again.
    pub number: u64,
}

/// Words crossing an alert's band.
#[derive(Debug, Clone, PartialEq)]
pub struct Ticker {
    /// The words on one line, drawn at the band's height.
    pub slide: Arc<Slide>,
    /// The band, as fractions of the output: left, top, right, bottom.
    pub band: [f32; 4],
    /// How they move.
    pub scroll: AlertScroll,
}

/// An overlay's textures for one frame at one output size.
#[derive(Debug, Clone, Default)]
pub struct OverlayLayers {
    /// The band.
    pub layer: Option<Arc<Layer>>,
    /// The still words.
    pub words: Option<Arc<Layer>>,
    /// The scrolling words: their texture, the band in pixels (left, top,
    /// right, bottom) and the words' left edge in pixels.
    pub ticker: Option<(Arc<Layer>, [f32; 4], f32)>,
}

impl Overlay {
    /// The textures to composite `age` after the alert first showed, on an
    /// output of `width` × `height`.
    pub fn layers(
        &self,
        cache: &SlideCache,
        age: Duration,
        width: u32,
        height: u32,
    ) -> Result<OverlayLayers, RenderError> {
        let layer = cache.get(&self.slide, width, height)?;
        let words = match &self.words {
            Some(words) => cache.get(words, width, height)?,
            None => None,
        };
        let ticker = match &self.ticker {
            Some(ticker) => {
                let (w, h) = (width as f32, height as f32);
                let band = [
                    ticker.band[0] * w,
                    ticker.band[1] * h,
                    ticker.band[2] * w,
                    ticker.band[3] * h,
                ];
                let band_height = (band[3] - band[1]).round().max(1.0) as u32;
                cache.ticker(&ticker.slide, band_height)?.and_then(|words| {
                    let words_width = words.size().0 as f32;
                    let left = ticker.left(age, band[2] - band[0], words_width)?;
                    Some((words, band, band[0] + left))
                })
            }
            None => None,
        };
        Ok(OverlayLayers {
            layer,
            words,
            ticker,
        })
    }
}

impl Ticker {
    /// Where the words' left edge is, in pixels from the band's left edge,
    /// `age` after the alert first showed, for a band `band_width` wide and
    /// words `words_width` wide. Each crossing starts with the words just
    /// off the right edge and ends with them just off the left. `None` once
    /// they have crossed as many times as they should.
    #[must_use]
    pub fn left(&self, age: Duration, band_width: f32, words_width: f32) -> Option<f32> {
        let pass = self.scroll.pass.as_secs_f32().max(0.1);
        let crossings = age.as_secs_f32() / pass;
        if self.scroll.passes > 0 && crossings >= self.scroll.passes as f32 {
            return None;
        }
        let progress = crossings.fract();
        Some(band_width - progress * (band_width + words_width))
    }
}

/// The band's rectangle for `look` inside `safe`, as fractions of the
/// output: left, top, right, bottom. It is a little over twice as tall as
/// the words.
#[must_use]
pub fn alert_band(look: &AlertLook, safe: SafeArea) -> [f32; 4] {
    let top = safe.top.clamp(0.0, 0.45) as f32;
    let bottom = 1.0 - safe.bottom.clamp(0.0, 0.45) as f32;
    let left = safe.left.clamp(0.0, 0.45) as f32;
    let right = 1.0 - safe.right.clamp(0.0, 0.45) as f32;
    let height = (look.size.clamp(0.01, 0.4) * 2.2).min(bottom - top);
    let y = match look.place {
        AlertPlace::Top => top,
        AlertPlace::Middle => (top + bottom - height) / 2.0,
        AlertPlace::Bottom => bottom - height,
    };
    [left, y, right, y + height]
}

/// The overlay for an alert showing `text` in `look` inside `safe`; with
/// `scroll`, the words cross the band instead of standing still. `number`
/// tells one alert from the next.
#[must_use]
pub fn alert_overlay(
    text: &str,
    look: &AlertLook,
    scroll: Option<AlertScroll>,
    safe: SafeArea,
    number: u64,
) -> Overlay {
    let band = alert_band(look, safe);
    let slide = Arc::new(band_slide(look, band, None, true));
    let words = scroll
        .is_none()
        .then(|| Arc::new(band_slide(look, band, Some(text), false)));
    // Towards the nearer edge, far enough to be out of sight.
    let middle = f32::midpoint(band[1], band[3]);
    let shift = if middle < 0.4 {
        -band[3]
    } else if middle > 0.6 {
        1.0 - band[1]
    } else {
        0.0
    };
    let ticker = scroll.map(|scroll| Ticker {
        slide: Arc::new(ticker_slide(text, look, band)),
        band,
        scroll,
    });
    Overlay {
        slide,
        words,
        shift,
        ticker,
        number,
    }
}

/// The band (`with_band`), and the words in it when they stand still: a
/// theme over everything.
fn band_slide(look: &AlertLook, band: [f32; 4], words: Option<&str>, with_band: bool) -> Slide {
    use opal_model::theme::layer::{Paint, ShapeKind};
    let axis = |start: f32, end: f32| Axis {
        anchor: Some(Anchor::Start),
        start: Some(Length::Fraction(f64::from(start))),
        size: Some(Length::Fraction(f64::from((end - start).max(0.0)))),
        ..Axis::default()
    };
    let frame = |left: f32, right: f32| Frame {
        area: Some(Area::Canvas),
        x: Some(axis(left, right)),
        y: Some(axis(band[1], band[3])),
        ..Frame::default()
    };
    let mut shape = ModelLayer::new("band", LayerType::Shape);
    shape.props.frame = Some(frame(band[0], band[2]));
    shape.props.shape = Some(ShapeKind::Rectangle);
    shape.props.fill = Some(Paint::Colour(band_colour(look)));
    let mut layers = if with_band { vec![shape] } else { Vec::new() };
    if let Some(text) = words {
        let inset = (band[2] - band[0]) * 0.04;
        let mut words = ModelLayer::new("alert", LayerType::Text);
        words.props.frame = Some(frame(band[0] + inset, band[2] - inset));
        words.props.text = Some(text.to_owned());
        words.props.format = Some(TextFormat {
            font: look.font.clone(),
            size: Some(Length::Fraction(f64::from(look.size))),
            weight: Some(600.0),
            color: Some(look.text.clone()),
            ..TextFormat::default()
        });
        words.props.fitting = Some(Fitting {
            mode: Some(ModelFit::Shrink),
            ..Fitting::default()
        });
        layers.push(words);
    }
    let theme = ThemeSpec::new(
        None,
        "Alert",
        ThemeContent {
            layers,
            ..ThemeContent::default()
        },
        ThemeSource::Builtin,
        Arc::new(NoAssets),
    );
    Slide {
        theme: Some(SlideTheme::new(
            theme,
            Arc::new(ThemeTarget::default()),
            ThemePart::Overlay,
        )),
        ..Slide::default()
    }
}

/// The band's colour as `#RRGGBBAA`, with its opacity applied; an
/// unreadable colour is drawn as the default dark band.
fn band_colour(look: &AlertLook) -> String {
    let [r, g, b, a] = Rgba::parse_hex(&look.band)
        .unwrap_or(Rgba([0x10, 0x14, 0x18, 255]))
        .with_alpha(look.band_opacity)
        .0;
    format!("#{r:02X}{g:02X}{b:02X}{a:02X}")
}

/// Scrolling words: one line, centred in a texture as tall as the band,
/// with no outline or shadow (the band is behind them).
fn ticker_slide(text: &str, look: &AlertLook, band: [f32; 4]) -> Slide {
    let band_height = (band[3] - band[1]).max(0.01);
    let size = (look.size / band_height).clamp(0.05, 1.0);
    Slide {
        primary: TextBlock::plain(text),
        style: SlideStyle {
            font_family: look
                .font
                .as_ref()
                .map_or_else(String::new, |font| format!("\"{}\"", font.replace('"', ""))),
            font_weight: 600,
            font_size: size,
            line_height: 1.2,
            box_width: 1.0,
            box_height: 1.0,
            align: TextAlign::Centre,
            colour: Rgba::parse_hex(&look.text).unwrap_or(Rgba::WHITE),
            outline_width: 0.0,
            shadow_offset: 0.0,
            shadow: None,
            fit: FitSpec {
                mode: FitMode::Fixed,
                min_size: size,
                max_size: size,
                balance: false,
            },
            ..SlideStyle::default()
        },
        ..Slide::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ticker(passes: u32) -> Ticker {
        Ticker {
            slide: Arc::new(Slide::default()),
            band: [0.0, 0.8, 1.0, 1.0],
            scroll: AlertScroll {
                pass: Duration::from_secs(10),
                passes,
            },
        }
    }

    #[test]
    fn scrolling_words_cross_from_right_to_left() {
        let ticker = ticker(2);
        let at = |seconds: f32| ticker.left(Duration::from_secs_f32(seconds), 1000.0, 500.0);
        // Just off the right edge, then halfway, then nearly off the left.
        assert_eq!(at(0.0), Some(1000.0));
        assert!((at(5.0).unwrap() - 250.0).abs() < 0.01);
        assert!(at(9.999).unwrap() < -499.0);
        // The second crossing starts again from the right.
        assert!((at(10.0).unwrap() - 1000.0).abs() < 0.01);
        // Then they are gone.
        assert_eq!(at(20.0), None);
        // Without a count they carry on.
        assert!(
            super::tests::ticker(0)
                .left(Duration::from_secs(25), 1000.0, 500.0)
                .is_some()
        );
    }

    #[test]
    fn the_band_takes_its_opacity() {
        let look = |band: &str, band_opacity: f32| AlertLook {
            band: band.into(),
            band_opacity,
            ..AlertLook::default()
        };
        assert_eq!(band_colour(&AlertLook::default()), "#101418E6");
        assert_eq!(band_colour(&look("#C00000", 1.0)), "#C00000FF");
        assert_eq!(band_colour(&look("#C00000", 0.0)), "#C0000000");
        // An alpha already in the colour is multiplied.
        assert_eq!(band_colour(&look("#C0000080", 0.5)), "#C0000040");
    }

    #[test]
    fn the_band_sits_inside_the_safe_area() {
        let look = AlertLook::default();
        let safe = SafeArea {
            top: 0.05,
            right: 0.1,
            bottom: 0.05,
            left: 0.1,
        };
        let [left, top, right, bottom] = alert_band(&look, safe);
        assert!((left - 0.1).abs() < 1e-6 && (right - 0.9).abs() < 1e-6);
        assert!((bottom - 0.95).abs() < 1e-6);
        assert!((bottom - top - 0.132).abs() < 1e-6);
        let top_band = alert_band(
            &AlertLook {
                place: AlertPlace::Top,
                ..look.clone()
            },
            safe,
        );
        assert!((top_band[1] - 0.05).abs() < 1e-6);
        let middle = alert_band(
            &AlertLook {
                place: AlertPlace::Middle,
                ..look
            },
            safe,
        );
        assert!((f32::midpoint(middle[1], middle[3]) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn still_words_are_apart_from_the_band_and_scrolling_ones_cross_it() {
        let look = AlertLook::default();
        let still = alert_overlay("Hello", &look, None, SafeArea::NONE, 1);
        assert!(still.ticker.is_none());
        assert!(still.words.is_some());
        // Along the bottom, it slides up from the bottom edge.
        assert!(still.shift > 0.0);
        let scroll = AlertScroll {
            pass: Duration::from_secs(9),
            passes: 1,
        };
        let moving = alert_overlay("Hello", &look, Some(scroll), SafeArea::NONE, 1);
        assert!(moving.ticker.is_some());
        assert!(moving.words.is_none());
        // The band alone is the same either way.
        assert_eq!(still.slide, moving.slide);
        // Another alert with the same words is a different overlay.
        assert_ne!(
            moving,
            alert_overlay("Hello", &look, Some(scroll), SafeArea::NONE, 2)
        );
    }
}
