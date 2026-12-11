//! The words box's text, laid out with parley as the interface lays out
//! text, with each stretch of words in its own formatting.
//!
//! The sheet is split into paragraphs at line breaks, as Slint splits a
//! `TextInput`'s text, and each is a parley layout of its own, so typing
//! in one line lays out only that line again. Everything the box draws
//! and every position it works out comes from these layouts: the pieces
//! of text (each drawn by a Slint `Text`), highlights, underlines, the
//! selection, the caret, spelling marks, and which character is under the
//! pointer or a line up or down.
//!
//! Positions here are logical pixels from the top left of the text.
//! Layouts are built at the window's scale, as Slint builds its own, so
//! lines break where the interface's own text would break them.

use std::collections::HashMap;
use std::ops::Range;

use parley::fontique::GenericFamily;
use parley::{
    Affinity, Alignment, AlignmentOptions, Cursor, FontContext, FontFamily, FontFamilyName,
    FontStyle, FontWeight, Layout, LayoutContext, LineHeight, OverflowWrap, PositionedLayoutItem,
    Selection, StyleProperty, TextWrapMode, WordBreak,
};

use opal_render::Caps;

use super::colour::{Drawn, Rgb, Surface};

/// Superscript and subscript size, relative to the words around them (as
/// on slides).
const SCRIPT_SIZE: f32 = 0.65;

/// How far superscript rises and subscript drops, relative to the size of
/// the words around them. Drawn only: the line keeps its height, so lines
/// stay even.
const SUPER_RISE: f32 = 0.33;
const SUB_DROP: f32 = 0.12;

/// Weights for bold and for everything else.
const BOLD: u16 = 700;
const REGULAR: u16 = 400;

/// How many text pieces' baselines are remembered before starting again.
const BASELINES_KEPT: usize = 4096;

/// Superscript or subscript.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Script {
    /// On the line.
    #[default]
    Normal,
    /// Raised and smaller.
    Super,
    /// Lowered and smaller.
    Sub,
}

/// How a stretch of words is shown in the box: the formatting that shows
/// there. Font, size and the theme's own look don't.
#[derive(Clone, Debug, Default, PartialEq)]
#[allow(clippy::struct_excessive_bools, reason = "one for each mark")]
pub struct Look {
    /// Bold.
    pub bold: bool,
    /// Italic.
    pub italic: bool,
    /// Underlined.
    pub underline: bool,
    /// Struck through.
    pub strikethrough: bool,
    /// Superscript or subscript.
    pub script: Script,
    /// All capitals or small capitals.
    pub caps: Caps,
    /// The words' own colour.
    pub colour: Option<Rgb>,
    /// The highlight behind them, with its transparency.
    pub highlight: Option<(Rgb, f32)>,
}

/// A stretch of the sheet's text (byte offsets) and how it is shown.
#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    /// Where it is in the sheet.
    pub range: Range<usize>,
    /// How it shows.
    pub look: Look,
}

/// What the text is laid out for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Setup {
    /// The width lines break at, in logical pixels.
    pub width: f32,
    /// The interface's font size for the words, in logical pixels.
    pub size: f32,
    /// The window's scale factor.
    pub scale: f32,
}

/// A rectangle, in logical pixels from the top left of the text.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    /// Left.
    pub x: f32,
    /// Top.
    pub y: f32,
    /// Width.
    pub width: f32,
    /// Height.
    pub height: f32,
}

impl Rect {
    fn from_box(b: parley::BoundingBox, scale: f32, dy: f32) -> Self {
        #[allow(clippy::cast_possible_truncation, reason = "pixel positions")]
        Self {
            x: b.x0 as f32 / scale,
            y: b.y0 as f32 / scale + dy,
            width: (b.x1 - b.x0) as f32 / scale,
            height: (b.y1 - b.y0) as f32 / scale,
        }
    }
}

/// A piece of text drawn by one Slint `Text`: placed so that its own
/// layout puts its glyphs where this layout has them.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    /// The `Text`'s top left and size.
    pub rect: Rect,
    /// What it says.
    pub text: String,
    /// Its font size, in logical pixels.
    pub size: f32,
    /// Its weight.
    pub weight: u16,
    /// Italic.
    pub italic: bool,
    /// Its colour.
    pub colour: Rgb,
}

/// A filled rectangle: a highlight, an underline or a line through.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fill {
    /// Where.
    pub rect: Rect,
    /// Its colour.
    pub colour: Rgb,
}

/// The fonts and parley's working state.
pub struct Fonts {
    cx: FontContext,
    layouts: LayoutContext<u32>,
    families: Vec<FontFamilyName<'static>>,
    /// Each weight and slant's natural line height, relative to the size.
    ratios: HashMap<(u16, bool), f32>,
    /// Where a `Text` puts a piece's baseline, by the piece.
    baselines: HashMap<BaselineKey, (f32, f32)>,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct BaselineKey {
    text: String,
    size: u32,
    weight: u16,
    italic: bool,
    scale: u32,
}

impl Fonts {
    /// The computer's fonts, in the interface's families (as Slint asks
    /// for text without a family of its own).
    #[must_use]
    pub fn system() -> Self {
        Self::with_families(
            FontContext::new(),
            vec![
                FontFamilyName::Generic(GenericFamily::SystemUi),
                FontFamilyName::Generic(GenericFamily::SansSerif),
            ],
        )
    }

    /// One font file's family only, for tests that mustn't depend on the
    /// computer's fonts.
    #[must_use]
    pub fn only(data: &'static [u8]) -> Self {
        let mut cx = FontContext::new();
        let blob = parley::fontique::Blob::new(std::sync::Arc::new(data));
        let families = cx.collection.register_fonts(blob, None);
        let names: Vec<FontFamilyName<'static>> = families
            .iter()
            .filter_map(|(id, _)| cx.collection.family_name(*id).map(str::to_owned))
            .map(|name| FontFamilyName::Named(name.into()))
            .collect();
        Self::with_families(cx, names)
    }

    fn with_families(cx: FontContext, families: Vec<FontFamilyName<'static>>) -> Self {
        Self {
            cx,
            layouts: LayoutContext::new(),
            families,
            ratios: HashMap::new(),
            baselines: HashMap::new(),
        }
    }

    /// The style every layout starts from, as Slint's for text of `size`
    /// (physical pixels before `scale`) with line height `ratio`.
    fn builder<'a>(
        layouts: &'a mut LayoutContext<u32>,
        cx: &'a mut FontContext,
        families: &'a [FontFamilyName<'static>],
        text: &'a str,
        (size, scale, ratio): (f32, f32, Option<f32>),
        (weight, italic): (u16, bool),
    ) -> parley::RangedBuilder<'a, u32> {
        let mut builder = layouts.ranged_builder(cx, text, scale, false);
        if let Some(ratio) = ratio {
            builder.push_default(StyleProperty::LineHeight(LineHeight::FontSizeRelative(
                ratio,
            )));
        }
        builder.push_default(FontFamily::List(families.into()));
        builder.push_default(StyleProperty::FontWeight(FontWeight::new(f32::from(
            weight,
        ))));
        builder.push_default(StyleProperty::FontStyle(if italic {
            FontStyle::Italic
        } else {
            FontStyle::Normal
        }));
        builder.push_default(StyleProperty::FontSize(size));
        builder.push_default(StyleProperty::Brush(0));
        builder
    }

    /// The natural line height of the font for `weight` and `italic`,
    /// relative to its size: what Slint gives every line of its text.
    fn ratio(&mut self, weight: u16, italic: bool) -> f32 {
        if let Some(ratio) = self.ratios.get(&(weight, italic)) {
            return *ratio;
        }
        let builder = Self::builder(
            &mut self.layouts,
            &mut self.cx,
            &self.families,
            "x",
            (100.0, 1.0, None),
            (weight, italic),
        );
        let mut layout = builder.build("x");
        layout.break_all_lines(None);
        let ratio = layout
            .lines()
            .next()
            .and_then(|line| line.runs().next())
            .map_or(1.2, |run| {
                let m = run.font_metrics();
                (m.ascent + m.descent + m.leading) / 100.0
            });
        self.ratios.insert((weight, italic), ratio);
        ratio
    }

    /// Where a Slint `Text` showing `text` in this style puts its first
    /// baseline, and how tall its line is, in physical pixels: it lays the
    /// text out on its own, as Slint does.
    fn baseline(
        &mut self,
        text: &str,
        size: f32,
        (weight, italic): (u16, bool),
        scale: f32,
    ) -> (f32, f32) {
        let key = BaselineKey {
            text: text.to_owned(),
            size: size.to_bits(),
            weight,
            italic,
            scale: scale.to_bits(),
        };
        if let Some(found) = self.baselines.get(&key) {
            return *found;
        }
        let ratio = self.ratio(weight, italic);
        let mut builder = Self::builder(
            &mut self.layouts,
            &mut self.cx,
            &self.families,
            text,
            (size, scale, Some(ratio)),
            (weight, italic),
        );
        builder.push_default(StyleProperty::TextWrapMode(TextWrapMode::NoWrap));
        let mut layout = builder.build(text);
        layout.break_all_lines(None);
        layout.align(Alignment::Left, AlignmentOptions::default());
        let found = layout.lines().next().map_or((0.0, 0.0), |line| {
            let m = line.metrics();
            (m.baseline, m.line_height)
        });
        if self.baselines.len() >= BASELINES_KEPT {
            self.baselines.clear();
        }
        self.baselines.insert(key, found);
        found
    }
}

/// One stretch of a paragraph's shown text with one look.
#[derive(Clone, Debug, PartialEq)]
struct Seg {
    /// Where it is in the paragraph's shown text.
    range: Range<usize>,
    look: Look,
    /// Made-up small capitals: drawn smaller.
    small: bool,
    /// Text being composed with an input method, not yet typed.
    composing: bool,
}

impl Seg {
    fn weight(&self) -> u16 {
        if self.look.bold && !self.composing {
            BOLD
        } else {
            REGULAR
        }
    }

    fn italic(&self) -> bool {
        self.look.italic && !self.composing
    }

    /// Its size relative to the words around it.
    fn scale(&self) -> f32 {
        if self.composing {
            return 1.0;
        }
        let script = match self.look.script {
            Script::Normal => 1.0,
            Script::Super | Script::Sub => SCRIPT_SIZE,
        };
        let small = if self.small {
            opal_render::caps::SYNTHETIC_SMALL_CAPS
        } else {
            1.0
        };
        script * small
    }
}

/// A line break inside a line (Shift+Return): the words go on to a new
/// line of the same slide, and an empty line made this way doesn't start
/// a new slide.
pub const LINE_BREAK: char = '\u{2028}';
/// What the words box shows where one is.
const LINE_BREAK_MARK: char = '↵';

/// How strongly a field (the service's date) is shaded behind its text.
const FIELD_SHADE: f32 = 0.12;

/// What fields show in the box: the text for each field character, by
/// [`crate::editing::lines::field_of_char`]'s order, and the shading
/// behind them.
#[derive(Clone, Debug, Default, PartialEq)]
struct FieldLook {
    texts: Vec<String>,
    shade: Option<(Rgb, f32)>,
}

impl FieldLook {
    /// What field character `c` shows, if it is one.
    fn text_of(&self, c: char) -> Option<&str> {
        use crate::editing::lines::field_of_char;
        use opal_model::text::DATE_FORMATS;
        let format = field_of_char(c)?;
        let index = format.map_or(DATE_FORMATS.len(), |f| {
            DATE_FORMATS.iter().position(|d| *d == f).unwrap_or(0)
        });
        Some(self.texts.get(index).map_or("", String::as_str))
    }
}

/// What a paragraph is made from; a paragraph is laid out again only when
/// this changes.
#[derive(Clone, Debug, PartialEq)]
struct Input {
    source: String,
    /// Looks, by byte range in `source`.
    spans: Vec<(Range<usize>, Look)>,
    /// Text being composed at this byte of `source`.
    composing: Option<(usize, String)>,
}

/// One line of the sheet (a paragraph), laid out.
struct Para {
    /// Where it starts in the sheet.
    start: usize,
    input: Input,
    /// The text as shown: capitals made, and text being composed put in.
    shown: String,
    /// For each byte of the source (and its end), its place in `shown`.
    to_shown: Vec<usize>,
    /// For each byte of `shown` (and its end), its place in the source.
    to_source: Vec<usize>,
    segs: Vec<Seg>,
    /// Where text being composed starts in `shown`.
    composing_at: Option<usize>,
    layout: Layout<u32>,
    /// The width (physical) its lines were broken at.
    broken_at: f32,
    /// Its top and height, physical.
    y: f32,
    height: f32,
    /// What it draws, relative to its top (logical).
    pieces: Vec<Piece>,
    fills: Vec<Fill>,
    lines: Vec<Fill>,
}

/// The words box's text, laid out.
pub struct WordsLayout {
    fonts: Fonts,
    setup: Setup,
    surface: Surface,
    text: String,
    paras: Vec<Para>,
    /// What date fields show.
    fields: Vec<String>,
}

/// The paragraphs of `text`: each one's start and text.
fn paragraphs(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut start = 0;
    text.split('\n').map(move |line| {
        let at = start;
        start += line.len() + 1;
        (at, line)
    })
}

/// The text of a paragraph as shown.
#[allow(
    clippy::struct_field_names,
    reason = "its maps read best named for what they map to"
)]
struct Shown {
    text: String,
    /// For each byte of the source (and its end), its place in `text`.
    to_shown: Vec<usize>,
    /// For each byte of `text` (and its end), its place in the source.
    to_source: Vec<usize>,
    segs: Vec<Seg>,
    /// Where text being composed starts in `text`.
    composing_at: Option<usize>,
}

impl Shown {
    fn push(&mut self, text: &str, source: usize, seg: Seg) {
        let start = self.text.len();
        self.text.push_str(text);
        self.to_source
            .extend(std::iter::repeat_n(source, text.len()));
        if let Some(last) = self.segs.last_mut()
            && last.range.end == start
            && last.look == seg.look
            && last.small == seg.small
            && last.composing == seg.composing
        {
            last.range.end = self.text.len();
            return;
        }
        self.segs.push(Seg {
            range: start..self.text.len(),
            ..seg
        });
    }

    fn compose(&mut self, input: &Input, at: usize) {
        if let Some((place, text)) = &input.composing
            && *place == at
            && !text.is_empty()
        {
            self.composing_at = Some(self.text.len());
            let seg = Seg {
                range: 0..0,
                look: Look::default(),
                small: false,
                composing: true,
            };
            self.push(text, at, seg);
        }
    }
}

/// Shown text for `input`: capitals made and composed text put in, with
/// the maps between it and the source, and its segments.
fn shown(input: &Input, language: Option<&str>, fields: &FieldLook) -> Shown {
    let source = &input.source;
    let mut out = Shown {
        text: String::with_capacity(source.len()),
        to_shown: vec![0; source.len() + 1],
        to_source: Vec::with_capacity(source.len() + 1),
        segs: Vec::new(),
        composing_at: None,
    };
    let mut span = 0;
    for (at, c) in source.char_indices() {
        out.compose(input, at);
        while span < input.spans.len() && input.spans[span].0.end <= at {
            span += 1;
        }
        let mut look = input
            .spans
            .get(span)
            .filter(|(range, _)| range.start <= at)
            .map_or_else(Look::default, |(_, look)| look.clone());
        // A field shows its text, shaded, for its one character.
        let field = fields.text_of(c);
        if field.is_some() && look.highlight.is_none() {
            look.highlight = fields.shade;
        }
        // Every byte of the character maps to where it starts.
        let start = out.text.len();
        for i in 0..c.len_utf8() {
            out.to_shown[at + i] = start;
        }
        let mut one = [0; 4];
        let own: &str = c.encode_utf8(&mut one);
        let capitals = || opal_render::caps::uppercase(own, language);
        let (text, small) = match look.caps {
            _ if field.is_some() => (field.unwrap_or_default().to_owned(), false),
            // A line break typed with Shift+Return shows its mark, so it
            // can be told from a line that only wrapped.
            _ if c == LINE_BREAK => (format!("{LINE_BREAK_MARK}{LINE_BREAK}"), false),
            Caps::All => (capitals(), false),
            Caps::Small if c.is_lowercase() => (capitals(), true),
            Caps::AllSmall if c.is_alphabetic() => (capitals(), true),
            Caps::Normal | Caps::Small | Caps::AllSmall => (own.to_owned(), false),
        };
        let seg = Seg {
            range: 0..0,
            look,
            small,
            composing: false,
        };
        out.push(&text, at, seg);
    }
    out.compose(input, source.len());
    out.to_shown[source.len()] = out.text.len();
    out.to_source.push(source.len());
    out
}

impl WordsLayout {
    /// An empty layout with these fonts.
    #[must_use]
    pub fn new(fonts: Fonts) -> Self {
        Self {
            fonts,
            setup: Setup {
                width: 0.0,
                size: 16.0,
                scale: 1.0,
            },
            surface: Surface {
                background: Rgb::from_rgb8(0, 0, 0),
                selection: (Rgb::from_rgb8(0, 0, 0), 0.0),
                text: Rgb::from_rgb8(255, 255, 255),
            },
            text: String::new(),
            paras: Vec::new(),
            fields: Vec::new(),
        }
    }

    /// Sets what date fields show: the text for each field character (see
    /// [`crate::editing::lines::field_char`]). Laid out again at the next
    /// [`Self::set`] when it changed.
    pub fn set_fields(&mut self, fields: Vec<String>) {
        if fields != self.fields {
            self.fields = fields;
            self.paras.clear();
        }
    }

    /// The text laid out.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Lays `text` out with `spans` (in order, not overlapping), with
    /// `composing` (text being composed with an input method, at a byte of
    /// `text`) shown in place. Paragraphs that haven't changed are kept.
    pub fn set(
        &mut self,
        text: &str,
        spans: &[Span],
        composing: Option<(usize, &str)>,
        setup: Setup,
        surface: Surface,
    ) {
        let reshape = setup.size.to_bits() != self.setup.size.to_bits()
            || setup.scale.to_bits() != self.setup.scale.to_bits()
            || surface != self.surface;
        self.setup = setup;
        self.surface = surface;
        text.clone_into(&mut self.text);
        let mut old: HashMap<usize, Vec<Para>> = HashMap::new();
        if !reshape {
            for para in self.paras.drain(..) {
                old.entry(hash_of(&para.input)).or_default().push(para);
            }
        }
        self.paras.clear();
        let mut span = 0;
        let mut y = 0.0;
        let mut paras = Vec::new();
        for (start, line) in paragraphs(text) {
            let end = start + line.len();
            while span < spans.len() && spans[span].range.end <= start {
                span += 1;
            }
            let mut own = Vec::new();
            for s in &spans[span..] {
                if s.range.start >= end {
                    break;
                }
                let from = s.range.start.max(start) - start;
                let to = s.range.end.min(end) - start;
                if from < to {
                    own.push((from..to, s.look.clone()));
                }
            }
            let input = Input {
                source: line.to_owned(),
                spans: own,
                composing: composing
                    .filter(|(at, _)| (start..=end).contains(at))
                    .map(|(at, text)| (at - start, text.to_owned())),
            };
            let reused = old.get_mut(&hash_of(&input)).and_then(|list| {
                let i = list.iter().position(|p| p.input == input)?;
                Some(list.swap_remove(i))
            });
            let mut para = match reused {
                Some(para) => para,
                None => self.shape(input),
            };
            para.start = start;
            self.break_lines(&mut para);
            para.y = y;
            y += para.height;
            paras.push(para);
        }
        self.paras = paras;
    }

    /// Lays out a paragraph (lines not yet broken).
    fn shape(&mut self, input: Input) -> Para {
        let Shown {
            text: shown,
            to_shown,
            to_source,
            segs,
            composing_at,
        } = shown(
            &input,
            None,
            &FieldLook {
                texts: self.fields.clone(),
                shade: Some((self.surface.text, FIELD_SHADE)),
            },
        );
        let Setup { size, scale, .. } = self.setup;
        let ratio = self.fonts.ratio(REGULAR, false);
        let fonts = &mut self.fonts;
        let mut builder = Fonts::builder(
            &mut fonts.layouts,
            &mut fonts.cx,
            &fonts.families,
            &shown,
            (size, scale, Some(ratio)),
            (REGULAR, false),
        );
        builder.push_default(StyleProperty::WordBreak(WordBreak::Normal));
        builder.push_default(StyleProperty::OverflowWrap(OverflowWrap::Anywhere));
        for (index, seg) in segs.iter().enumerate() {
            let range = seg.range.clone();
            #[allow(clippy::cast_possible_truncation, reason = "a line has few segments")]
            builder.push(StyleProperty::Brush(index as u32), range.clone());
            if seg.weight() != REGULAR {
                builder.push(
                    StyleProperty::FontWeight(FontWeight::new(f32::from(seg.weight()))),
                    range.clone(),
                );
            }
            if seg.italic() {
                builder.push(StyleProperty::FontStyle(FontStyle::Italic), range.clone());
            }
            if (seg.scale() - 1.0).abs() > f32::EPSILON {
                builder.push(StyleProperty::FontSize(size * seg.scale()), range);
            }
        }
        let layout = builder.build(&shown);
        Para {
            start: 0,
            input,
            shown,
            to_shown,
            to_source,
            segs,
            composing_at,
            layout,
            broken_at: f32::NAN,
            y: 0.0,
            height: 0.0,
            pieces: Vec::new(),
            fills: Vec::new(),
            lines: Vec::new(),
        }
    }

    /// Breaks a paragraph's lines at the box's width, if not done already,
    /// and works out what it draws.
    fn break_lines(&mut self, para: &mut Para) {
        let Setup { width, size, scale } = self.setup;
        let max = (width * scale).max(1.0);
        if para.broken_at.to_bits() == max.to_bits() {
            return;
        }
        para.layout.break_all_lines(Some(max));
        para.layout
            .align(Alignment::Left, AlignmentOptions::default());
        para.broken_at = max;
        para.height = para.layout.height();
        para.pieces.clear();
        para.fills.clear();
        para.lines.clear();
        let drawn: Vec<Drawn> = para
            .segs
            .iter()
            .map(|seg| self.surface.draw(seg.look.colour, seg.look.highlight))
            .collect();
        for line in para.layout.lines() {
            let metrics = *line.metrics();
            for item in line.items() {
                let PositionedLayoutItem::GlyphRun(run) = item else {
                    continue;
                };
                let index = run.style().brush as usize;
                let (Some(seg), Some(colours)) = (para.segs.get(index), drawn.get(index)) else {
                    continue;
                };
                let range = run.run().text_range();
                let text_range = seg.range.start.max(range.start)..seg.range.end.min(range.end);
                let Some(text) = para.shown.get(text_range) else {
                    continue;
                };
                let x = run.offset() / scale;
                let advance = run.advance() / scale;
                let shift = if seg.composing {
                    0.0
                } else {
                    match seg.look.script {
                        Script::Normal => 0.0,
                        Script::Super => -SUPER_RISE * size * scale,
                        Script::Sub => SUB_DROP * size * scale,
                    }
                };
                let baseline = run.baseline() + shift;
                if let Some(fill) = colours.highlight {
                    para.fills.push(Fill {
                        rect: Rect {
                            x,
                            y: metrics.block_min_coord / scale,
                            width: advance,
                            height: (metrics.block_max_coord - metrics.block_min_coord) / scale,
                        },
                        colour: fill,
                    });
                }
                let font = run.run().font_metrics();
                let decoration = |offset: f32, thickness: f32| Rect {
                    x,
                    y: (baseline - offset) / scale,
                    width: advance,
                    height: (thickness.max(scale) / scale).max(1.0),
                };
                if seg.look.underline || seg.composing {
                    para.lines.push(Fill {
                        rect: decoration(font.underline_offset, font.underline_size),
                        colour: colours.text,
                    });
                }
                if seg.look.strikethrough && !seg.composing {
                    para.lines.push(Fill {
                        rect: decoration(font.strikethrough_offset, font.strikethrough_size),
                        colour: colours.text,
                    });
                }
                if text.trim().is_empty() {
                    continue;
                }
                // The line break itself draws nothing (a `Text` would show
                // it as a missing glyph); its mark before it shows it.
                let text = &text.replace(LINE_BREAK, "");
                let piece_size = size * seg.scale();
                let style = (seg.weight(), seg.italic());
                let (own, height) = self.fonts.baseline(text, piece_size, style, scale);
                para.pieces.push(Piece {
                    rect: Rect {
                        x,
                        y: (baseline - own) / scale,
                        width: advance + size,
                        height: height / scale,
                    },
                    text: text.to_owned(),
                    size: piece_size,
                    weight: seg.weight(),
                    italic: seg.italic(),
                    colour: colours.text,
                });
            }
        }
    }

    /// Where paragraph `index` (a line of the sheet) is, across the text.
    #[must_use]
    pub fn paragraph(&self, index: usize) -> Option<Rect> {
        let para = self.paras.get(index)?;
        let scale = self.setup.scale;
        Some(Rect {
            x: 0.0,
            y: para.y / scale,
            width: self.setup.width,
            height: para.height / scale,
        })
    }

    /// The text's height.
    #[must_use]
    pub fn height(&self) -> f32 {
        self.paras
            .last()
            .map_or(0.0, |p| (p.y + p.height) / self.setup.scale)
    }

    /// Every piece of text, with its paragraph's number, placed in the
    /// text.
    pub fn pieces(&self) -> impl Iterator<Item = (usize, Piece)> + '_ {
        self.paras.iter().enumerate().flat_map(move |(i, para)| {
            let dy = para.y / self.setup.scale;
            para.pieces.iter().map(move |piece| {
                let mut piece = piece.clone();
                piece.rect.y += dy;
                (i, piece)
            })
        })
    }

    /// Every highlight (behind the text) placed in the text.
    pub fn highlights(&self) -> impl Iterator<Item = Fill> + '_ {
        self.placed(|para| &para.fills)
    }

    /// Every underline and line through, placed in the text.
    pub fn lines(&self) -> impl Iterator<Item = Fill> + '_ {
        self.placed(|para| &para.lines)
    }

    fn placed<'a>(
        &'a self,
        of: impl Fn(&'a Para) -> &'a Vec<Fill> + 'a,
    ) -> impl Iterator<Item = Fill> + 'a {
        self.paras.iter().flat_map(move |para| {
            let dy = para.y / self.setup.scale;
            of(para).iter().map(move |fill| {
                let mut fill = *fill;
                fill.rect.y += dy;
                fill
            })
        })
    }

    /// The paragraph holding byte `offset` of the text, and the offset in
    /// its shown text.
    fn locate(&self, offset: usize) -> Option<(&Para, usize)> {
        let offset = offset.min(self.text.len());
        let index = self
            .paras
            .partition_point(|p| p.start <= offset)
            .checked_sub(1)?;
        let para = &self.paras[index];
        let local = (offset - para.start).min(para.input.source.len());
        // At the place text is being composed, before it: the composed
        // text is drawn after the caret's place.
        if let (Some((place, _)), Some(at)) = (&para.input.composing, para.composing_at)
            && *place == local
        {
            return Some((para, at));
        }
        Some((para, para.to_shown[local]))
    }

    /// Where the caret is drawn at byte `offset`; `upstream` puts it at the
    /// end of a wrapped line rather than the start of the next.
    #[must_use]
    pub fn caret(&self, offset: usize, upstream: bool) -> Rect {
        let Some((para, at)) = self.locate(offset) else {
            return Rect {
                height: self.setup.size * 1.2,
                ..Rect::default()
            };
        };
        let affinity = if upstream {
            Affinity::Upstream
        } else {
            Affinity::Downstream
        };
        let cursor = Cursor::from_byte_index(&para.layout, at, affinity);
        let b = cursor.geometry(&para.layout, 1.0);
        Rect::from_box(b, self.setup.scale, para.y / self.setup.scale)
    }

    /// The rectangles covering bytes `range` of the text, a line at a time.
    /// `newlines` adds a little after each line whose line break is
    /// covered (as a selection shows it).
    #[must_use]
    pub fn cover(&self, range: Range<usize>, newlines: bool) -> Vec<Rect> {
        let mut rects = Vec::new();
        if range.is_empty() {
            return rects;
        }
        let scale = self.setup.scale;
        for para in &self.paras {
            let end = para.start + para.input.source.len();
            if para.start > range.end || end < range.start {
                continue;
            }
            let from = para.to_shown[range.start.max(para.start) - para.start];
            let to = para.to_shown[range.end.min(end) - para.start];
            let dy = para.y / scale;
            if from < to {
                let selection = Selection::new(
                    Cursor::from_byte_index(&para.layout, from, Affinity::Downstream),
                    Cursor::from_byte_index(&para.layout, to, Affinity::Upstream),
                );
                selection.geometry_with(&para.layout, |b, _| {
                    rects.push(Rect::from_box(b, scale, dy));
                });
            }
            if newlines && range.end > end && range.start <= end {
                // The line break: a little space after the paragraph's
                // last line.
                if let Some(line) = para.layout.lines().last() {
                    let m = line.metrics();
                    rects.push(Rect {
                        x: (m.offset + m.advance) / scale,
                        y: m.block_min_coord / scale + dy,
                        width: self.setup.size * 0.3,
                        height: (m.block_max_coord - m.block_min_coord) / scale,
                    });
                }
            }
        }
        rects
    }

    /// The byte under point `(x, y)`, and whether it is the end of a
    /// wrapped line (upstream). Above the text is its start; below, its
    /// end.
    #[must_use]
    pub fn hit(&self, x: f32, y: f32) -> (usize, bool) {
        let scale = self.setup.scale;
        let y = y * scale;
        if y < 0.0 || self.paras.is_empty() {
            return (0, false);
        }
        let Some(para) = self.paras.iter().find(|p| y < p.y + p.height) else {
            return (self.text.len(), false);
        };
        let cursor = Cursor::from_point(&para.layout, x * scale, y - para.y);
        let local = para.to_source[cursor.index().min(para.shown.len())];
        let upstream = cursor.affinity() == Affinity::Upstream;
        (para.start + local, upstream)
    }

    /// The byte reached by moving from the middle of the caret at `offset`
    /// by `dy` (logical pixels: a line's height for a line, or a page) to
    /// `goal_x`. Past the first line is the start of the text; past the
    /// last, its end.
    #[must_use]
    pub fn vertical(&self, offset: usize, upstream: bool, goal_x: f32, dy: f32) -> (usize, bool) {
        let caret = self.caret(offset, upstream);
        let target = caret.y + caret.height / 2.0 + dy;
        if target < 0.0 {
            return (0, false);
        }
        if target >= self.height() {
            return (self.text.len(), false);
        }
        self.hit(goal_x, target)
    }

    /// The start and end of the visual line the caret at `offset` is on:
    /// the end is upstream when the line wraps.
    #[must_use]
    pub fn line_bounds(&self, offset: usize, upstream: bool) -> ((usize, bool), (usize, bool)) {
        let Some((para, at)) = self.locate(offset) else {
            return ((0, false), (0, false));
        };
        let affinity = if upstream {
            Affinity::Upstream
        } else {
            Affinity::Downstream
        };
        let cursor = Cursor::from_byte_index(&para.layout, at, affinity);
        let b = cursor.geometry(&para.layout, 1.0);
        #[allow(clippy::cast_possible_truncation, reason = "a pixel position")]
        let middle = f64::midpoint(b.y0, b.y1) as f32;
        let count = para.layout.len();
        let line = (0..count)
            .find_map(|i| {
                let line = para.layout.get(i)?;
                let m = line.metrics();
                (middle < m.block_max_coord).then_some((i, line.text_range()))
            })
            .or_else(|| {
                let last = para.layout.get(count.checked_sub(1)?)?;
                Some((count - 1, last.text_range()))
            });
        let Some((index, range)) = line else {
            return ((para.start, false), (para.start, false));
        };
        let source = |shown: usize| para.start + para.to_source[shown.min(para.shown.len())];
        let last = index + 1 == count;
        ((source(range.start), false), (source(range.end), !last))
    }
}

fn hash_of(input: &Input) -> usize {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    input.source.hash(&mut hasher);
    input.spans.len().hash(&mut hasher);
    input.composing.hash(&mut hasher);
    #[allow(clippy::cast_possible_truncation, reason = "a hash")]
    let hash = hasher.finish() as usize;
    hash
}

#[cfg(test)]
mod tests;
