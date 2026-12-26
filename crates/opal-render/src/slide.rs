//! The slide model the renderer draws: blocks of formatted text over a
//! simple placeholder style.
//!
//! A [`Slide`] holds already-resolved content. Building one from a library
//! item (applying variations, languages and reusable styles) happens in
//! [`crate::content`]; this module only describes what to draw.
//!
//! Until M3 brings layered themes, every slide uses one placeholder
//! arrangement: the main lyrics centred on the canvas, with a second
//! language (if any) as a smaller block underneath. [`SlideStyle`] is that
//! placeholder's formatting, and each run's marks are applied on top of it.
//! Everything is relative to the canvas, so a slide looks the same on any
//! screen shape, and nothing is stored in pixels.

use std::hash::{Hash, Hasher};
use std::sync::Arc;

use crate::caps::Caps;
use crate::fit::{FitSpec, SizeGroup};
use crate::fonts::FontScope;

/// A colour as non-linear sRGB with straight (not premultiplied) alpha.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rgba(pub [u8; 4]);

impl Rgba {
    /// Opaque white.
    pub const WHITE: Self = Self([255, 255, 255, 255]);
    /// Opaque black.
    pub const BLACK: Self = Self([0, 0, 0, 255]);

    /// Parses `#RRGGBB` or `#RRGGBBAA`, the colour form library files use.
    /// Anything else is `None`.
    #[must_use]
    pub fn parse_hex(text: &str) -> Option<Self> {
        let hex = text.trim().strip_prefix('#')?;
        if !matches!(hex.len(), 6 | 8) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
        let alpha = if hex.len() == 8 { byte(6)? } else { 255 };
        Some(Self([byte(0)?, byte(2)?, byte(4)?, alpha]))
    }

    /// The colour with its opacity multiplied by `alpha` (0 to 1).
    #[must_use]
    pub fn with_alpha(self, alpha: f32) -> Self {
        let [r, g, b, a] = self.0;
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "clamped to a byte"
        )]
        let a = (f32::from(a) * alpha.clamp(0.0, 1.0)).round() as u8;
        Self([r, g, b, a])
    }

    pub(crate) fn to_peniko(self) -> vello::peniko::Color {
        vello::peniko::Color::from_rgba8(self.0[0], self.0[1], self.0[2], self.0[3])
    }
}

/// How lines sit horizontally in the text box.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextAlign {
    /// Against the left edge (the right edge for right-to-left text).
    Start,
    /// Centred.
    #[default]
    Centre,
    /// Against the right edge (the left edge for right-to-left text).
    End,
    /// Spread to both edges, except each paragraph's last line.
    Justify,
}

/// A shadow with its own offset, blur and colour, as a theme sets it.
/// Sizes are fractions of the font size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowStyle {
    /// Offset across.
    pub x: f32,
    /// Offset down.
    pub y: f32,
    /// How soft its edge is; zero for a hard shadow.
    pub blur: f32,
    /// Its colour, with its own transparency.
    pub colour: Rgba,
}

/// The placeholder's own formatting: the base that run marks are relative
/// to. Every size is relative, so the same style fits any output.
///
/// M3 replaces this with the theme's placeholder; until then it is the
/// one simple look every slide shares.
#[derive(Clone, Debug, PartialEq)]
pub struct SlideStyle {
    /// A CSS-style list of font families, tried in order.
    pub font_family: String,
    /// Font weight, 100 to 900 (400 is regular, 700 bold). A run marked
    /// bold is drawn at least at 700; one marked not bold at 400.
    pub font_weight: u16,
    /// Font size as a fraction of the output height.
    pub font_size: f32,
    /// Line height as a multiple of the font size.
    pub line_height: f32,
    /// Width of the text box as a fraction of the output width. Lines wrap
    /// at this width.
    pub box_width: f32,
    /// Height available to the text as a fraction of the output height. Text
    /// that would be taller is shrunk to fit.
    pub box_height: f32,
    /// Where lines sit in the box.
    pub align: TextAlign,
    /// Text colour.
    pub colour: Rgba,
    /// Outline width as a fraction of the font size; zero for none.
    pub outline_width: f32,
    /// Outline colour.
    pub outline_colour: Rgba,
    /// Drop-shadow offset as a fraction of the font size; zero for none.
    /// Used when `shadow` is not set: Opal's own soft black shadow.
    pub shadow_offset: f32,
    /// A theme's shadow, drawn as it says; it replaces `shadow_offset`.
    pub shadow: Option<ShadowStyle>,
    /// Extra space between letters, as a fraction of the font size.
    pub letter_spacing: f32,
    /// How the second language looks.
    pub secondary: SecondaryStyle,
    /// How chords look when they are shown.
    pub chords: ChordStyle,
    /// How the text is sized to its box, and whether lines are balanced.
    pub fit: FitSpec,
}

impl Default for SlideStyle {
    /// White, bold, outlined and shadowed lyrics.
    fn default() -> Self {
        Self {
            font_family: "Helvetica Neue, Segoe UI, Noto Sans, DejaVu Sans, Arial, sans-serif"
                .to_owned(),
            font_weight: 700,
            font_size: 0.075,
            line_height: 1.25,
            box_width: 0.88,
            box_height: 0.88,
            align: TextAlign::Centre,
            colour: Rgba::WHITE,
            outline_width: 0.07,
            outline_colour: Rgba([13, 13, 20, 255]),
            shadow_offset: 0.06,
            shadow: None,
            letter_spacing: 0.0,
            secondary: SecondaryStyle::default(),
            chords: ChordStyle::default(),
            fit: FitSpec::default(),
        }
    }
}

impl Eq for SlideStyle {}

impl Hash for SlideStyle {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.font_family.hash(state);
        self.font_weight.hash(state);
        hash_floats(
            state,
            &[
                self.font_size,
                self.line_height,
                self.box_width,
                self.box_height,
                self.outline_width,
                self.shadow_offset,
                self.letter_spacing,
            ],
        );
        if let Some(shadow) = &self.shadow {
            hash_floats(state, &[shadow.x, shadow.y, shadow.blur]);
            shadow.colour.hash(state);
        }
        self.align.hash(state);
        self.colour.hash(state);
        self.outline_colour.hash(state);
        self.secondary.hash(state);
        self.chords.hash(state);
        self.fit.hash(state);
    }
}

/// How a second language is drawn under the main one. A simple stand-in
/// until M3 themes place it in its own placeholder.
#[derive(Clone, Debug, PartialEq)]
pub struct SecondaryStyle {
    /// Size relative to the main text's.
    pub size: f32,
    /// Whether it is italic. Runs can still turn italic off.
    pub italic: bool,
    /// Its colour; `None` uses the main text's.
    pub colour: Option<Rgba>,
    /// Space between the two blocks as a fraction of the main font size.
    pub gap: f32,
}

impl Default for SecondaryStyle {
    fn default() -> Self {
        Self {
            size: 0.8,
            italic: true,
            colour: Some(Rgba([210, 220, 235, 255])),
            gap: 0.6,
        }
    }
}

impl Eq for SecondaryStyle {}

impl Hash for SecondaryStyle {
    fn hash<H: Hasher>(&self, state: &mut H) {
        hash_floats(state, &[self.size, self.gap]);
        self.italic.hash(state);
        self.colour.hash(state);
    }
}

/// How chords look when a slide shows them.
#[derive(Clone, Debug, PartialEq)]
pub struct ChordStyle {
    /// Size relative to the lyric they sit over.
    pub size: f32,
    /// Their colour.
    pub colour: Rgba,
}

impl Default for ChordStyle {
    fn default() -> Self {
        Self {
            size: 0.6,
            colour: Rgba([255, 214, 102, 255]),
        }
    }
}

impl Eq for ChordStyle {}

impl Hash for ChordStyle {
    fn hash<H: Hasher>(&self, state: &mut H) {
        hash_floats(state, &[self.size]);
        self.colour.hash(state);
    }
}

/// Whether chords are drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ChordDisplay {
    /// Not drawn: the audience sees only the lyrics.
    #[default]
    Hidden,
    /// Drawn above the lyric line, over the character each precedes (for a
    /// stage display or a musicians' screen).
    Above,
}

/// Raised or lowered text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Script {
    /// On the baseline.
    #[default]
    Normal,
    /// Superscript.
    Super,
    /// Subscript.
    Sub,
}

/// What part of a Bible passage a span is, so the theme can show it its
/// own way (see [`crate::theme`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TextRole {
    /// The words of Jesus.
    WordsOfJesus,
    /// A section heading.
    Heading,
    /// A footnote's caller.
    Note,
    /// A footnote's words.
    Footnote,
    /// A song section's label, as the first line of its slides.
    Label,
}

/// A span's formatting after styles are resolved. `None` (or the neutral
/// value) means "as the placeholder".
#[derive(Clone, Debug, PartialEq)]
pub struct SpanStyle {
    /// Bold, not bold, or as the placeholder.
    pub bold: Option<bool>,
    /// Italic, upright, or as the block.
    pub italic: Option<bool>,
    /// Underlined.
    pub underline: bool,
    /// Struck through.
    pub strikethrough: bool,
    /// Raised or lowered.
    pub script: Script,
    /// Text colour.
    pub colour: Option<Rgba>,
    /// Colour behind the text.
    pub highlight: Option<Rgba>,
    /// Size relative to the placeholder's; `1.0` is the same.
    pub size: f32,
    /// A font family to try before the placeholder's. If no installed or
    /// bundled font has it, the placeholder's families are used.
    pub font: Option<String>,
    /// All caps or small caps.
    pub caps: Caps,
    /// One of the font's own weights (1 to 1000), or as the placeholder.
    /// Bold still draws at least bold.
    pub weight: Option<u16>,
    /// Extra space between letters in ems, or as the placeholder.
    pub letter_spacing: Option<f32>,
    /// Distance between baselines as a multiple of the font size, or as
    /// the placeholder.
    pub line_height: Option<f32>,
    /// What part of a Bible passage the span is, if it is one.
    pub role: Option<TextRole>,
}

impl Default for SpanStyle {
    fn default() -> Self {
        Self {
            bold: None,
            italic: None,
            underline: false,
            strikethrough: false,
            script: Script::Normal,
            colour: None,
            highlight: None,
            size: 1.0,
            font: None,
            caps: Caps::Normal,
            weight: None,
            letter_spacing: None,
            line_height: None,
            role: None,
        }
    }
}

impl Eq for SpanStyle {}

impl Hash for SpanStyle {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.bold.hash(state);
        self.italic.hash(state);
        self.underline.hash(state);
        self.strikethrough.hash(state);
        self.script.hash(state);
        self.colour.hash(state);
        self.highlight.hash(state);
        hash_floats(state, &[self.size]);
        self.font.hash(state);
        self.caps.hash(state);
        self.weight.hash(state);
        self.letter_spacing.map(f32::to_bits).hash(state);
        self.line_height.map(f32::to_bits).hash(state);
        self.role.hash(state);
    }
}

/// A piece of text in one format.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Span {
    /// The text. It never contains a line break.
    pub text: String,
    /// Its formatting.
    pub style: SpanStyle,
}

impl Span {
    /// Unformatted text.
    #[must_use]
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            style: SpanStyle::default(),
        }
    }
}

/// A chord placed in a line.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Chord {
    /// The byte offset, in the line's text, of the character the chord
    /// precedes. The line's length puts it after the last character.
    pub at: usize,
    /// The chord as written, such as `D/F#`.
    pub name: String,
}

/// One line of a block. Long lines wrap.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct TextLine {
    /// The formatted pieces, in order.
    pub spans: Vec<Span>,
    /// The chords, in order of position.
    pub chords: Vec<Chord>,
}

impl TextLine {
    /// A line of unformatted text with no chords.
    #[must_use]
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            spans: vec![Span::plain(text)],
            chords: Vec::new(),
        }
    }

    /// The line's text without formatting.
    #[must_use]
    pub fn text(&self) -> String {
        self.spans.iter().map(|span| span.text.as_str()).collect()
    }

    /// Whether the line is a footnote (a caller and its words).
    #[must_use]
    pub fn is_footnote(&self) -> bool {
        self.spans
            .iter()
            .any(|span| span.style.role == Some(TextRole::Footnote))
    }

    /// Whether the line is a song section's label.
    #[must_use]
    pub fn is_label(&self) -> bool {
        self.spans
            .first()
            .is_some_and(|span| span.style.role == Some(TextRole::Label))
    }

    /// Whether the line is a section heading.
    #[must_use]
    pub fn is_heading(&self) -> bool {
        !self.spans.is_empty()
            && self
                .spans
                .iter()
                .all(|span| span.style.role == Some(TextRole::Heading))
    }
}

/// Lines drawn together: one language's text.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct TextBlock {
    /// The lines, top to bottom.
    pub lines: Vec<TextLine>,
    /// The block's language as a BCP 47 tag, for language-specific casing
    /// (all caps in Turkish or Greek); `None` if not known.
    pub language: Option<String>,
}

impl TextBlock {
    /// A block of unformatted lines, one per line of `text`.
    #[must_use]
    pub fn plain(text: &str) -> Self {
        Self {
            lines: text.lines().map(TextLine::plain).collect(),
            language: None,
        }
    }

    /// The block's text with lines joined by line breaks.
    #[must_use]
    pub fn text(&self) -> String {
        self.lines
            .iter()
            .map(TextLine::text)
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// True if there is no visible text (chords alone do not count).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.lines.iter().all(|line| line.text().trim().is_empty())
    }
}

/// One slide: the main text and, optionally, a second language.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Slide {
    /// The main text.
    pub primary: TextBlock,
    /// A second language, drawn under the main text.
    pub secondary: Option<TextBlock>,
    /// The placeholder's formatting.
    pub style: SlideStyle,
    /// Whether chords are drawn.
    pub chords: ChordDisplay,
    /// The embedded fonts this slide may use (its theme's), tried before
    /// installed fonts of the same family name.
    pub font_scope: Option<FontScope>,
    /// Slides that share one text size with this one (usually the rest of
    /// its item), so the size does not jump between them.
    pub size_group: Option<Arc<SizeGroup>>,
    /// Where the slide may be split if its text does not fit: indices into
    /// the main text's lines, each a break before that line (so between 1
    /// and the number of lines minus 1). The second language splits at the
    /// same lines when it has as many, and proportionally otherwise. See
    /// [`crate::text::TextLayout::split_to_fit`].
    pub optional_breaks: Vec<usize>,
    /// The theme this slide is part of, and which part of it the slide
    /// draws (see [`crate::theme`]). `None` draws the text alone over the
    /// placeholder style, as before themes.
    pub theme: Option<crate::theme::SlideTheme>,
    /// For a theme's foreground: the slide that draws its backdrop, shared
    /// between slides with the same backdrop so it stays still through a
    /// transition.
    pub backdrop: Option<Arc<Slide>>,
    /// For a slide whose background is an animated gradient: evaluated live
    /// in the compositor shader every frame, shared between slides with the
    /// same gradient so it carries on uninterrupted through transitions.
    pub animated_gradient: Option<Arc<AnimatedGradient>>,
    /// For a theme's foreground whose footer stays still through
    /// transitions: the slide that draws the footer, over the transition
    /// rather than in it (see [`crate::theme::ThemePart::Footer`]).
    pub footer: Option<Arc<Slide>>,
    /// The next slide's text, for a stage display's `next` placeholder.
    pub next: Option<TextBlock>,
    /// A Bible passage slide's footnotes, for the theme's `footnotes`
    /// placeholder (when it has none, they stay after the main text).
    pub footnotes: Option<TextBlock>,
    /// A presentation slide's speaker notes, for a stage display's
    /// `notes` placeholder.
    pub notes: Option<TextBlock>,
    /// A presentation's slide that Opal draws itself, in place of all the
    /// above (see [`Drawn`]).
    pub drawn: Option<DrawnSlide>,
}

/// Maximum colour stops evaluated by the GPU animated gradient shader.
pub const MAX_GRADIENT_STOPS: usize = 8;

/// Motion style for an [`AnimatedGradient`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GradientEffect {
    /// Silky undulating waves with subtle luminous depth.
    Wave,
    /// Fluid domain-warped currents drifting along the gradient.
    Flow,
    /// Slow organic swirls folding the colours together.
    Swirl,
    /// Soft luminous clouds breathing in and out.
    Pulse,
}

/// A GPU-animated gradient background evaluated in the compositor shader.
#[derive(Clone, Debug)]
pub struct AnimatedGradient {
    /// `true` for radial, `false` for linear.
    pub radial: bool,
    /// Linear: angle in degrees clockwise from up.
    pub angle_deg: f32,
    /// Radial: centre as fractions of the canvas (0..1).
    pub centre: [f32; 2],
    /// Radial: radius as a fraction of the distance to the farthest corner.
    pub radius: f32,
    /// How the gradient moves.
    pub effect: GradientEffect,
    /// Cycle duration in seconds (> 0).
    pub duration: f32,
    /// Layer opacity (0..1).
    pub opacity: f32,
    /// Canvas colour behind the gradient (for semi-transparent stops/opacity).
    pub backdrop_colour: Rgba,
    /// Sorted colour stops `(position 0..1, straight RGBA 0..1)`, up to 8.
    pub stops: Vec<(f32, [f32; 4])>,
    /// Cheap filters (brightness, contrast, saturation, tint, greyscale, vignette).
    pub filters: crate::filter::FilterChain,
}

impl PartialEq for AnimatedGradient {
    fn eq(&self, other: &Self) -> bool {
        self.radial == other.radial
            && self.angle_deg.to_bits() == other.angle_deg.to_bits()
            && self.centre[0].to_bits() == other.centre[0].to_bits()
            && self.centre[1].to_bits() == other.centre[1].to_bits()
            && self.radius.to_bits() == other.radius.to_bits()
            && self.effect == other.effect
            && self.duration.to_bits() == other.duration.to_bits()
            && self.opacity.to_bits() == other.opacity.to_bits()
            && self.backdrop_colour == other.backdrop_colour
            && self.stops.len() == other.stops.len()
            && self
                .stops
                .iter()
                .zip(&other.stops)
                .all(|((a, ca), (b, cb))| {
                    a.to_bits() == b.to_bits()
                        && ca.iter().zip(cb).all(|(x, y)| x.to_bits() == y.to_bits())
                })
            && self.filters == other.filters
    }
}

impl Eq for AnimatedGradient {}

impl std::hash::Hash for AnimatedGradient {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.radial.hash(state);
        self.angle_deg.to_bits().hash(state);
        self.centre[0].to_bits().hash(state);
        self.centre[1].to_bits().hash(state);
        self.radius.to_bits().hash(state);
        self.effect.hash(state);
        self.duration.to_bits().hash(state);
        self.opacity.to_bits().hash(state);
        self.backdrop_colour.hash(state);
        self.stops.len().hash(state);
        for (at, colour) in &self.stops {
            at.to_bits().hash(state);
            for channel in colour {
                channel.to_bits().hash(state);
            }
        }
        self.filters.hash(state);
    }
}

impl Slide {
    /// A slide in the default style, one unformatted line per line of
    /// `text`.
    #[must_use]
    pub fn from_text(text: &str) -> Self {
        Self {
            primary: TextBlock::plain(text),
            ..Self::default()
        }
    }

    /// The slide's text with lines joined by line breaks, the second
    /// language after a blank line.
    #[must_use]
    pub fn text(&self) -> String {
        match &self.secondary {
            Some(secondary) if !secondary.is_empty() => {
                format!("{}\n\n{}", self.primary.text(), secondary.text())
            }
            _ => self.primary.text(),
        }
    }

    /// True if there is nothing to draw.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.theme.is_none()
            && self.drawn.is_none()
            && self.primary.is_empty()
            && self.secondary.as_ref().is_none_or(TextBlock::is_empty)
    }

    /// What to show when blanking to the theme's background: the static
    /// backdrop slide, or an empty slide carrying the animated gradient.
    #[must_use]
    pub fn background_only(&self) -> Option<Arc<Self>> {
        if let Some(backdrop) = &self.backdrop {
            return Some(backdrop.clone());
        }
        self.animated_gradient.as_ref().map(|gradient| {
            Arc::new(Self {
                animated_gradient: Some(gradient.clone()),
                ..Self::default()
            })
        })
    }

    /// A key identifying what this slide looks like, for caching. Equal
    /// slides have equal keys; the cache also compares the slides
    /// themselves, so a collision never shows the wrong slide.
    #[must_use]
    pub fn cache_key(&self) -> u64 {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        self.hash(&mut hasher);
        hasher.finish()
    }
}

fn hash_floats<H: Hasher>(state: &mut H, values: &[f32]) {
    for value in values {
        value.to_bits().hash(state);
    }
}

/// Something that draws a whole slide itself, such as a slide read from a
/// presentation file. It lives outside this crate; a [`Slide`] carries it
/// as a [`DrawnSlide`].
pub trait Drawn: Send + Sync + std::fmt::Debug {
    /// What tells this slide from every other: slides with equal keys are
    /// taken as the same picture.
    fn key(&self) -> u64;

    /// Draws it for an output of `width` by `height` pixels. `text` has
    /// the fonts and the layout contexts.
    fn scene(&self, text: &mut crate::text::TextLayout, width: u32, height: u32) -> vello::Scene;

    /// The safe area it is drawn inside, when it keeps to one: a video
    /// on its page is placed inside the same.
    fn room(&self) -> Option<opal_model::theme::SafeArea> {
        None
    }
}

/// A slide that draws itself (see [`Drawn`]).
#[derive(Debug, Clone)]
pub struct DrawnSlide(Arc<dyn Drawn>);

impl DrawnSlide {
    /// A slide drawn by `drawn`.
    #[must_use]
    pub fn new(drawn: Arc<dyn Drawn>) -> Self {
        Self(drawn)
    }

    /// The same slide drawn whole inside `safe`, for an output that keeps
    /// its edges clear. With no insets it is the slide itself.
    #[must_use]
    pub fn inside(&self, safe: opal_model::theme::SafeArea) -> Self {
        if safe == opal_model::theme::SafeArea::NONE {
            return self.clone();
        }
        Self(Arc::new(Inset {
            slide: self.clone(),
            safe,
        }))
    }

    /// The safe area it is drawn inside (see [`Drawn::room`]).
    #[must_use]
    pub fn room(&self) -> Option<opal_model::theme::SafeArea> {
        self.0.room()
    }

    /// Draws it (see [`Drawn::scene`]).
    pub(crate) fn scene(
        &self,
        text: &mut crate::text::TextLayout,
        width: u32,
        height: u32,
    ) -> vello::Scene {
        self.0.scene(text, width, height)
    }
}

/// A slide that draws itself, kept inside an output's safe area.
#[derive(Debug)]
struct Inset {
    slide: DrawnSlide,
    safe: opal_model::theme::SafeArea,
}

impl Drawn for Inset {
    fn key(&self) -> u64 {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        self.slide.hash(&mut hasher);
        let safe = self.safe;
        for inset in [safe.top, safe.right, safe.bottom, safe.left] {
            inset.to_bits().hash(&mut hasher);
        }
        "inset".hash(&mut hasher);
        hasher.finish()
    }

    fn room(&self) -> Option<opal_model::theme::SafeArea> {
        Some(self.safe)
    }

    fn scene(&self, text: &mut crate::text::TextLayout, width: u32, height: u32) -> vello::Scene {
        use vello::kurbo::{Affine, Rect};
        let whole = Rect::new(0.0, 0.0, f64::from(width), f64::from(height));
        let safe = self
            .safe
            .rect(opal_model::theme::Size::new(whole.width(), whole.height()));
        // Nothing is drawn around it, as nothing is around a page that
        // doesn't fill its screen: a hole left in it for a video still
        // reaches what plays behind.
        let mut scene = vello::Scene::new();
        // Drawn for the room it has, so its words stay sharp.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let (wide, tall) = (safe.width.round() as u32, safe.height.round() as u32);
        if wide == 0 || tall == 0 {
            return scene;
        }
        let inner = self.slide.scene(text, wide, tall);
        let room = Rect::new(
            safe.x,
            safe.y,
            safe.x + f64::from(wide),
            safe.y + f64::from(tall),
        );
        // Nothing of it, such as a shape flying in, reaches past its room.
        scene.push_clip_layer(vello::peniko::Fill::NonZero, Affine::IDENTITY, &room);
        scene.append(&inner, Some(Affine::translate((safe.x, safe.y))));
        scene.pop_layer();
        scene
    }
}

impl PartialEq for DrawnSlide {
    fn eq(&self, other: &Self) -> bool {
        self.0.key() == other.0.key()
    }
}

impl Eq for DrawnSlide {}

impl Hash for DrawnSlide {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.key().hash(state);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_content_same_key() {
        let a = Slide::from_text("One\nTwo");
        let b = Slide::from_text("One\nTwo");
        assert_eq!(a.cache_key(), b.cache_key());
        let mut c = b.clone();
        c.style.font_size *= 1.5;
        assert_ne!(a.cache_key(), c.cache_key());
    }

    #[test]
    fn formatting_and_chords_change_the_key() {
        let plain = Slide::from_text("Amazing grace");
        let mut bold = plain.clone();
        bold.primary.lines[0].spans[0].style.bold = Some(true);
        assert_ne!(plain.cache_key(), bold.cache_key());

        let mut chord = plain.clone();
        chord.primary.lines[0].chords.push(Chord {
            at: 8,
            name: "G".into(),
        });
        assert_ne!(plain.cache_key(), chord.cache_key());
        let mut shown = chord.clone();
        shown.chords = ChordDisplay::Above;
        assert_ne!(chord.cache_key(), shown.cache_key());

        let mut two = plain.clone();
        two.secondary = Some(TextBlock::plain("Sublime gracia"));
        assert_ne!(plain.cache_key(), two.cache_key());
    }

    #[test]
    fn a_drawn_slide_inside_a_safe_area_is_drawn_for_the_room_it_has() {
        use opal_model::theme::SafeArea;
        use std::sync::Mutex;

        /// Remembers the sizes it was drawn at.
        #[derive(Debug, Default)]
        struct Sized(Mutex<Vec<(u32, u32)>>);
        impl Drawn for Sized {
            fn key(&self) -> u64 {
                7
            }
            fn scene(
                &self,
                _: &mut crate::text::TextLayout,
                width: u32,
                height: u32,
            ) -> vello::Scene {
                self.0.lock().unwrap().push((width, height));
                vello::Scene::new()
            }
        }
        let sized = Arc::new(Sized::default());
        let slide = DrawnSlide::new(Arc::clone(&sized) as Arc<dyn Drawn>);
        // With no insets it is the slide itself.
        assert_eq!(slide.inside(SafeArea::NONE), slide);
        let inset = slide.inside(SafeArea::uniform(0.1));
        assert_ne!(inset, slide);
        // The same insets give the same slide; others, another.
        assert_eq!(inset, slide.inside(SafeArea::uniform(0.1)));
        assert_ne!(inset, slide.inside(SafeArea::uniform(0.2)));
        assert_eq!(slide.room(), None);
        assert_eq!(inset.room(), Some(SafeArea::uniform(0.1)));
        let mut text = crate::text::TextLayout::new();
        let _ = inset.scene(&mut text, 1000, 500);
        assert_eq!(*sized.0.lock().unwrap(), [(800, 400)]);
    }

    #[test]
    fn blank_lines_are_empty() {
        assert!(Slide::from_text("  \n").is_empty());
        assert!(!Slide::from_text("Amen").is_empty());
        assert_eq!(Slide::from_text("a\nb").text(), "a\nb");
        let mut two = Slide::from_text("  ");
        two.secondary = Some(TextBlock::plain("Amén"));
        assert!(!two.is_empty());
        assert_eq!(two.text(), "  \n\nAmén");
    }

    #[test]
    fn colours_parse() {
        assert_eq!(Rgba::parse_hex("#F5C542"), Some(Rgba([245, 197, 66, 255])));
        assert_eq!(Rgba::parse_hex("#00000080"), Some(Rgba([0, 0, 0, 128])));
        assert_eq!(Rgba::parse_hex("F5C542"), None);
        assert_eq!(Rgba::parse_hex("#F5C54"), None);
        assert_eq!(Rgba::parse_hex("#GGGGGG"), None);
        assert_eq!(Rgba::parse_hex("#ÿÿÿ"), None);
    }
}
