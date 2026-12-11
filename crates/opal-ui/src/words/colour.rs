//! Colours that stay legible in the words box.
//!
//! The words keep their own colours and highlights, but in the interface's
//! appearance: dark red words in a dark box would vanish. So a colour keeps
//! its hue and only its lightness (OKLCH `L`) moves, as little as it must,
//! until the words reach WCAG AA contrast (4.5:1) against everything that
//! can be behind them: the box, a highlight, and a selection over either.
//! A highlight moves the same way until it shows against the box.

/// A colour in sRGB, each channel 0 to 1, without transparency.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgb {
    /// Red.
    pub r: f32,
    /// Green.
    pub g: f32,
    /// Blue.
    pub b: f32,
}

/// The contrast words need against what is behind them (WCAG 2.2 AA,
/// 1.4.3, for text under 24px).
pub const TEXT_CONTRAST: f32 = 4.5;

/// The contrast a highlight needs against the box to be seen as one.
pub const HIGHLIGHT_CONTRAST: f32 = 1.3;

/// How finely lightness is searched: 1/400 of the range from black to
/// white, finer than a step of 8-bit colour.
const STEPS: u16 = 400;

impl Rgb {
    /// A colour from 8-bit channels.
    #[must_use]
    pub fn from_rgb8(r: u8, g: u8, b: u8) -> Self {
        Self {
            r: f32::from(r) / 255.0,
            g: f32::from(g) / 255.0,
            b: f32::from(b) / 255.0,
        }
    }

    /// `#RRGGBB` or `#RRGGBBAA` (as item files write colours), with its
    /// transparency.
    #[must_use]
    pub fn parse(text: &str) -> Option<(Self, f32)> {
        let hex = text.trim().strip_prefix('#')?;
        if !hex.is_ascii() || (hex.len() != 6 && hex.len() != 8) {
            return None;
        }
        let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
        let colour = Self::from_rgb8(byte(0)?, byte(2)?, byte(4)?);
        let alpha = if hex.len() == 8 {
            f32::from(byte(6)?) / 255.0
        } else {
            1.0
        };
        Some((colour, alpha))
    }

    /// The 8-bit channels, rounded.
    #[must_use]
    pub fn to_rgb8(self) -> [u8; 3] {
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "clamped to 0..=255 first"
        )]
        let channel = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        [channel(self.r), channel(self.g), channel(self.b)]
    }

    /// `self` drawn over `below` with transparency `alpha`.
    #[must_use]
    pub fn over(self, below: Self, alpha: f32) -> Self {
        let mix = |a: f32, b: f32| a * alpha + b * (1.0 - alpha);
        Self {
            r: mix(self.r, below.r),
            g: mix(self.g, below.g),
            b: mix(self.b, below.b),
        }
    }

    /// Relative luminance (WCAG 2.2).
    #[must_use]
    pub fn luminance(self) -> f32 {
        0.2126 * linear(self.r) + 0.7152 * linear(self.g) + 0.0722 * linear(self.b)
    }

    /// The colour in OKLCH: lightness, chroma and hue (radians).
    fn to_oklch(self) -> (f32, f32, f32) {
        let (l, a, b) = to_oklab(linear(self.r), linear(self.g), linear(self.b));
        (l, a.hypot(b), b.atan2(a))
    }
}

/// The contrast ratio between two colours (WCAG 2.2), from 1 to 21.
#[must_use]
pub fn contrast(a: Rgb, b: Rgb) -> f32 {
    let (la, lb) = (a.luminance(), b.luminance());
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// The lowest contrast `colour` has against any of `behind`.
fn worst(colour: Rgb, behind: &[Rgb]) -> f32 {
    behind
        .iter()
        .map(|&b| contrast(colour, b))
        .fold(f32::INFINITY, f32::min)
}

/// `colour` with its lightness moved as little as possible (hue kept) so
/// that it has at least `needed` contrast against every one of `behind`.
/// If no lightness manages that, the one with the best contrast.
#[must_use]
pub fn legible(colour: Rgb, behind: &[Rgb], needed: f32) -> Rgb {
    if behind.is_empty() || worst(colour, behind) >= needed {
        return colour;
    }
    let (lightness, chroma, hue) = colour.to_oklch();
    let at = |step: u16| from_oklch(f32::from(step) / f32::from(STEPS), chroma, hue);
    // The steps either side of the colour's own lightness, nearest first.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "lightness is 0 to 1"
    )]
    let own = (lightness.clamp(0.0, 1.0) * f32::from(STEPS)).round() as u16;
    let mut best = (colour, worst(colour, behind));
    for distance in 1..=STEPS {
        let candidates = [own.checked_add(distance), own.checked_sub(distance)];
        for step in candidates.into_iter().flatten().filter(|s| *s <= STEPS) {
            let candidate = at(step);
            let score = worst(candidate, behind);
            if score >= needed {
                return candidate;
            }
            if score > best.1 {
                best = (candidate, score);
            }
        }
    }
    best.0
}

/// The colours one stretch of words is drawn with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drawn {
    /// The words.
    pub text: Rgb,
    /// The highlight behind them, if they have one.
    pub highlight: Option<Rgb>,
}

/// What is behind the words in the box: its background and the selection
/// (with its transparency, as drawn over the words' background).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Surface {
    /// The box.
    pub background: Rgb,
    /// The selection colour and its transparency.
    pub selection: (Rgb, f32),
    /// The interface's text colour, for words without one of their own.
    pub text: Rgb,
}

impl Surface {
    /// How words with colour `colour` (`None`: the interface's) and
    /// highlight `highlight` (with transparency) are drawn so they stay
    /// legible, selected or not.
    #[must_use]
    pub fn draw(&self, colour: Option<Rgb>, highlight: Option<(Rgb, f32)>) -> Drawn {
        let (selection, alpha) = self.selection;
        let highlight = highlight.map(|(fill, opacity)| {
            let fill = fill.over(self.background, opacity);
            legible(fill, &[self.background], HIGHLIGHT_CONTRAST)
        });
        let under = highlight.unwrap_or(self.background);
        let behind = [under, selection.over(under, alpha)];
        let text = match colour {
            // The interface's own colour is already legible on the box.
            None if highlight.is_none() => self.text,
            other => legible(other.unwrap_or(self.text), &behind, TEXT_CONTRAST),
        };
        Drawn { text, highlight }
    }
}

fn linear(channel: f32) -> f32 {
    if channel <= 0.040_45 {
        channel / 12.92
    } else {
        ((channel + 0.055) / 1.055).powf(2.4)
    }
}

fn gamma(channel: f32) -> f32 {
    if channel <= 0.003_130_8 {
        channel * 12.92
    } else {
        1.055 * channel.powf(1.0 / 2.4) - 0.055
    }
}

/// Linear sRGB to `OKLab` (Björn Ottosson's matrices).
#[allow(
    clippy::many_single_char_names,
    reason = "the colour space's own names"
)]
fn to_oklab(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let l = (0.412_221_47 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    (
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    )
}

/// `OKLab` to linear sRGB, possibly outside 0 to 1.
fn from_oklab(l: f32, a: f32, b: f32) -> [f32; 3] {
    let l_ = (l + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m_ = (l - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s_ = (l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    [
        4.076_741_7 * l_ - 3.307_711_6 * m_ + 0.230_969_94 * s_,
        -1.268_438 * l_ + 2.609_757_4 * m_ - 0.341_319_38 * s_,
        -0.004_196_086_3 * l_ - 0.703_418_6 * m_ + 1.707_614_7 * s_,
    ]
}

/// An OKLCH colour in sRGB, with its chroma reduced (hue and lightness
/// kept) as far as it takes to be one.
fn from_oklch(lightness: f32, chroma: f32, hue: f32) -> Rgb {
    let rgb = |c: f32| from_oklab(lightness, c * hue.cos(), c * hue.sin());
    let inside = |v: [f32; 3]| v.iter().all(|c| (-1e-4..=1.0 + 1e-4).contains(c));
    let mut fits = 0.0;
    if inside(rgb(chroma)) {
        fits = chroma;
    } else {
        let mut over = chroma;
        for _ in 0..24 {
            let mid = f32::midpoint(fits, over);
            if inside(rgb(mid)) {
                fits = mid;
            } else {
                over = mid;
            }
        }
    }
    let [r, g, b] = rgb(fits);
    Rgb {
        r: gamma(r.clamp(0.0, 1.0)),
        g: gamma(g.clamp(0.0, 1.0)),
        b: gamma(b.clamp(0.0, 1.0)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(text: &str) -> Rgb {
        Rgb::parse(text).unwrap().0
    }

    fn hue(colour: Rgb) -> f32 {
        colour.to_oklch().2
    }

    /// The words box in dark and light, with Opal's selection colours
    /// (`FluentTheme.drop-fill`) and text colours.
    fn surfaces() -> [Surface; 2] {
        [
            Surface {
                background: hex("#1b1c21"),
                selection: (hex("#60cdff"), f32::from(0x38_u8) / 255.0),
                text: hex("#ffffff"),
            },
            Surface {
                background: hex("#fbfbfc"),
                selection: (hex("#005fb8"), f32::from(0x2e_u8) / 255.0),
                text: hex("#000000").over(hex("#fbfbfc"), 0.9),
            },
        ]
    }

    const TEST_COLOURS: [&str; 6] = [
        "#e02020", // red
        "#1a2a80", // dark blue
        "#f5e030", // yellow
        "#000000", // black
        "#ffffff", // white
        "#808080", // mid-grey
    ];

    #[test]
    fn every_test_colour_is_legible_on_every_background() {
        for surface in surfaces() {
            let (selection, alpha) = surface.selection;
            for colour in TEST_COLOURS {
                let drawn = surface.draw(Some(hex(colour)), None);
                for behind in [
                    surface.background,
                    selection.over(surface.background, alpha),
                ] {
                    let ratio = contrast(drawn.text, behind);
                    assert!(
                        ratio >= TEXT_CONTRAST,
                        "{colour} on {behind:?}: {ratio} ({:?})",
                        drawn.text
                    );
                }
            }
        }
    }

    #[test]
    fn every_test_colour_is_legible_on_every_highlight() {
        for surface in surfaces() {
            let (selection, alpha) = surface.selection;
            for highlight in TEST_COLOURS {
                for colour in TEST_COLOURS.iter().map(|c| Some(hex(c))).chain([None]) {
                    let drawn = surface.draw(colour, Some((hex(highlight), 1.0)));
                    let fill = drawn.highlight.unwrap();
                    let shows = contrast(fill, surface.background);
                    assert!(
                        shows >= HIGHLIGHT_CONTRAST,
                        "highlight {highlight} doesn't show: {shows}"
                    );
                    for behind in [fill, selection.over(fill, alpha)] {
                        let ratio = contrast(drawn.text, behind);
                        assert!(
                            ratio >= TEXT_CONTRAST,
                            "{colour:?} on highlight {highlight}: {ratio}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn colours_keep_their_hue() {
        let [dark, light] = surfaces();
        // Dark blue on dark and yellow on light have to move a long way.
        for (surface, colour) in [(dark, "#1a2a80"), (light, "#f5e030"), (dark, "#e02020")] {
            let drawn = surface.draw(Some(hex(colour)), None);
            assert_ne!(drawn.text, hex(colour), "{colour} should have moved");
            let turned = (hue(drawn.text) - hue(hex(colour))).abs();
            assert!(turned < 0.06, "{colour} turned by {turned} radians");
        }
    }

    #[test]
    fn legible_colours_and_the_interface_colour_stay_as_they_are() {
        let [dark, light] = surfaces();
        assert_eq!(dark.draw(Some(hex("#f5e030")), None).text, hex("#f5e030"));
        assert_eq!(light.draw(Some(hex("#1a2a80")), None).text, hex("#1a2a80"));
        assert_eq!(dark.draw(None, None).text, dark.text);
        assert_eq!(light.draw(None, None).text, light.text);
    }

    #[test]
    fn black_in_dark_and_white_in_light_come_out_legible() {
        let [dark, light] = surfaces();
        let black = dark.draw(Some(hex("#000000")), None).text;
        assert!(black.luminance() > 0.2, "{black:?}");
        let white = light.draw(Some(hex("#ffffff")), None).text;
        assert!(white.luminance() < 0.2, "{white:?}");
    }

    #[test]
    fn a_pale_highlight_darkens_just_enough_to_show() {
        let [_, light] = surfaces();
        let drawn = light.draw(None, Some((hex("#f5e030"), 1.0)));
        let fill = drawn.highlight.unwrap();
        let shows = contrast(fill, light.background);
        assert!((HIGHLIGHT_CONTRAST..HIGHLIGHT_CONTRAST + 0.05).contains(&shows));
        assert!((hue(fill) - hue(hex("#f5e030"))).abs() < 0.06);
    }

    #[test]
    fn parsing() {
        assert_eq!(
            Rgb::parse("#FF0000"),
            Some((Rgb::from_rgb8(255, 0, 0), 1.0))
        );
        assert_eq!(Rgb::parse("#00000080").map(|(_, a)| a), Some(128.0 / 255.0));
        assert_eq!(Rgb::parse("red"), None);
        assert_eq!(Rgb::parse("#12345"), None);
        assert_eq!(hex("#336699").to_rgb8(), [0x33, 0x66, 0x99]);
    }
}
