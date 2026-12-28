//! Text layout with parley and scene building for vello. Needs fonts but no
//! GPU, so it can be tested anywhere.
//!
//! A slide is laid out as one or two blocks (the main text and a second
//! language), each a parley layout in which every span carries its own
//! formatting. Chords, when shown, are small layouts of their own placed
//! over the character they precede.
//!
//! **Resolution independence.** Layout happens on a canvas 1000 units high
//! (and as wide as the output's aspect ratio makes it). Each block is
//! shaped once at its style's size and cached; fitting it to its box
//! ([`crate::fit`]) only re-breaks its lines, and the result is placed with
//! a transform: canvas units to pixels, times the fitted scale. So a slide
//! breaks its lines in the same places, and has the same proportions, at
//! 720p and at 4K. Metrics are not rounded to pixels, which is what makes
//! this exact; vello draws glyphs unhinted anyway.
//!
//! **Seam for M3.** [`TextLayout::lay_out`] keeps M2's one placeholder
//! arrangement (blocks stacked and centred in the style's box).
//! [`TextLayout::lay_out_in`] lays the same content out in any
//! [`TextFrame`], which is how a theme's placeholder boxes will drive it,
//! and [`draw_text`] draws the result into whichever layer the theme puts
//! it in.

use std::borrow::Cow;
use std::collections::BTreeSet;

use parley::setting::{FontFeature, Tag};
use parley::{
    Alignment, AlignmentOptions, Cursor, FontContext, FontFamily, FontFamilyName, FontStyle,
    FontWeight, Layout, LayoutContext, LineHeight, PositionedLayoutItem, StyleProperty,
    VerticalAlign as ParleyVerticalAlign,
};
use vello::kurbo::{Affine, BezPath, Diagonal2, Join, Point, Rect, Shape as _, Stroke, Vec2};
use vello::peniko::{Color, Fill};

use crate::caps::{self, Caps, SYNTHETIC_SMALL_CAPS};
use crate::fit::{FitMode, FitOutcome, TextFrame, VerticalAlign, break_lines, largest_fitting};
use crate::fonts::{FontError, FontReport, FontScope, Fonts};
use crate::slide::{
    ChordDisplay, Rgba, Script, ShadowStyle, Slide, SlideStyle, SpanStyle, TextAlign, TextBlock,
};

/// The height of the layout canvas, in canvas units.
const CANVAS: f32 = 1000.0;

/// How many shaped slides [`TextLayout`] keeps.
const SHAPED_CAPACITY: usize = 64;

/// How far past its box text may reach and still count as fitting, in
/// canvas units (a hundredth of a pixel at 1080p): absorbs rounding only.
const FIT_SLACK: f32 = 0.01;

/// The brush parley carries for each span: its index in the block's span
/// list. [`NO_SPAN`] is text with the placeholder's formatting (line breaks
/// and chords).
pub type SpanIndex = u32;

/// Text drawn with the placeholder's formatting.
const NO_SPAN: SpanIndex = SpanIndex::MAX;

/// Superscript and subscript text size, relative to the run's own size.
const SCRIPT_SIZE: f32 = 0.65;

/// Weight used for bold runs when the placeholder is lighter than this.
const BOLD_WEIGHT: u16 = 700;

/// How much heavier than the text around it a bold run is drawn when that
/// text is already bold or close to it, so bold always shows.
const BOLDER_BY: u16 = 200;

/// The weight a run marked bold is drawn at in text of `base` weight:
/// bold, or a step heavier than text already bold (up to the heaviest).
fn bold_weight(base: u16) -> u16 {
    if base < BOLD_WEIGHT - 100 {
        BOLD_WEIGHT
    } else {
        (base + BOLDER_BY).min(1000)
    }
}

/// Weight used for runs marked not bold.
const REGULAR_WEIGHT: u16 = 400;

/// Faux bold, for fonts without a bold face, as a fraction of the font size.
const EMBOLDEN: f64 = 0.025;

/// Space between neighbouring chords, as a fraction of the chord size.
const CHORD_GAP: f32 = 0.35;

/// A rectangle in output pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    /// Left edge.
    pub x0: f32,
    /// Top edge.
    pub y0: f32,
    /// Right edge.
    pub x1: f32,
    /// Bottom edge.
    pub y1: f32,
}

impl Bounds {
    /// Width of the rectangle.
    #[must_use]
    pub fn width(&self) -> f32 {
        self.x1 - self.x0
    }

    /// Height of the rectangle.
    #[must_use]
    pub fn height(&self) -> f32 {
        self.y1 - self.y0
    }

    fn union(self, other: Self) -> Self {
        Self {
            x0: self.x0.min(other.x0),
            y0: self.y0.min(other.y0),
            x1: self.x1.max(other.x1),
            y1: self.y1.max(other.y1),
        }
    }
}

/// Which block of a slide something belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BlockKind {
    /// The main text.
    Primary,
    /// The second language.
    Secondary,
}

/// A run of glyphs as laid out, for tests and inspection.
#[derive(Clone, Debug, PartialEq)]
pub struct PlacedRun {
    /// The block it is in.
    pub block: BlockKind,
    /// The text it draws.
    pub text: String,
    /// The line it is on within its block, from 0 (after wrapping).
    pub line: usize,
    /// Left and right edges in output pixels.
    pub x0: f32,
    /// Right edge in output pixels.
    pub x1: f32,
    /// The baseline in output pixels.
    pub baseline: f32,
    /// The font size in pixels.
    pub font_size: f32,
    /// The span's formatting; `None` for text in the placeholder's.
    pub style: Option<SpanStyle>,
    /// Whether the font is being slanted to look italic.
    pub faux_italic: bool,
    /// Whether the font is being thickened to look bold.
    pub faux_bold: bool,
}

/// A chord as placed, for tests and inspection.
#[derive(Clone, Debug, PartialEq)]
pub struct PlacedChord {
    /// The block it is in.
    pub block: BlockKind,
    /// The chord as written.
    pub name: String,
    /// The left edge of the character it precedes, in output pixels.
    pub anchor_x: f32,
    /// Where the chord's text starts; to the right of the anchor only when
    /// it was moved to clear the chord before it.
    pub x: f32,
    /// The chord's baseline.
    pub baseline: f32,
    /// The baseline of the lyric line it sits over.
    pub line_baseline: f32,
}

/// Something parley laid out, with what it needs to be drawn.
#[derive(Clone)]
struct Piece {
    layout: Layout<SpanIndex>,
    /// Formatting by [`SpanIndex`].
    spans: Vec<SpanStyle>,
    /// From the layout's coordinates to output pixels.
    place: Affine,
    /// Colour for text with no colour of its own.
    colour: Rgba,
}

impl Piece {
    fn scale(&self) -> f32 {
        self.place.as_coeffs()[0] as f32
    }

    fn point(&self, x: f32, y: f32) -> (f32, f32) {
        let p = self.place * Point::new(f64::from(x), f64::from(y));
        (p.x as f32, p.y as f32)
    }
}

#[derive(Clone)]
struct Block {
    kind: BlockKind,
    piece: Piece,
    text: String,
    /// Chords as (byte offset in `text`, name).
    chords: Vec<(usize, String)>,
    /// Space reserved above the first line for its chords, in the layout's
    /// units.
    chord_room: f32,
    /// The font size the block was shaped at, in canvas units.
    font_size: f32,
}

impl Block {
    /// Height including the room above for chords, in the layout's units.
    fn height(&self) -> f32 {
        self.piece.layout.height() + self.chord_room
    }
}

struct Chord {
    block: BlockKind,
    name: String,
    /// In output pixels.
    anchor_x: f32,
    /// In output pixels.
    line_baseline: f32,
    piece: Piece,
}

/// A slide laid out for one output size.
pub struct LaidOut {
    blocks: Vec<Block>,
    chords: Vec<Chord>,
    font_size: f32,
    fit: FitOutcome,
}

impl LaidOut {
    /// The box the text's lines occupy, in output pixels (excluding chords,
    /// outline and shadow). `None` if nothing was laid out, for example
    /// because no font was found.
    #[must_use]
    pub fn bounds(&self) -> Option<Bounds> {
        self.blocks
            .iter()
            .filter_map(|block| piece_bounds(&block.piece))
            .reduce(Bounds::union)
    }

    /// The bounds of one block, as [`LaidOut::bounds`].
    #[must_use]
    pub fn block_bounds(&self, kind: BlockKind) -> Option<Bounds> {
        self.blocks
            .iter()
            .find(|block| block.kind == kind)
            .and_then(|block| piece_bounds(&block.piece))
    }

    /// The bounds of everything drawn, chords included (excluding outline
    /// and shadow).
    #[must_use]
    pub fn ink_bounds(&self) -> Option<Bounds> {
        let chords = self.chords.iter().filter_map(|c| piece_bounds(&c.piece));
        self.bounds()
            .into_iter()
            .chain(chords)
            .reduce(Bounds::union)
    }

    /// The main font size actually used, in pixels, after fitting.
    #[must_use]
    pub fn font_size(&self) -> f32 {
        self.font_size
    }

    /// How the text was fitted to its box.
    #[must_use]
    pub fn fit(&self) -> FitOutcome {
        self.fit
    }

    /// The text of each line, block by block (after wrapping, without
    /// trailing spaces).
    #[must_use]
    pub fn lines(&self) -> Vec<(BlockKind, String)> {
        let mut out = Vec::new();
        for block in &self.blocks {
            for line in block.piece.layout.lines() {
                let text = block.text[line.text_range()].trim_end();
                out.push((block.kind, text.to_owned()));
            }
        }
        out
    }

    /// Every run of glyphs, block by block and line by line.
    #[must_use]
    pub fn runs(&self) -> Vec<PlacedRun> {
        let mut out = Vec::new();
        for block in &self.blocks {
            let piece = &block.piece;
            let scale = piece.scale();
            for (index, line) in piece.layout.lines().enumerate() {
                for item in line.items() {
                    let PositionedLayoutItem::GlyphRun(glyph_run) = item else {
                        continue;
                    };
                    let run = glyph_run.run();
                    let range = run.text_range();
                    let synthesis = run.synthesis();
                    let (x0, baseline) = piece.point(glyph_run.offset(), glyph_run.baseline());
                    let (x1, _) = piece.point(glyph_run.offset() + glyph_run.advance(), 0.0);
                    out.push(PlacedRun {
                        block: block.kind,
                        text: block.text[range].to_owned(),
                        line: index,
                        x0,
                        x1,
                        baseline,
                        font_size: run.font_size() * scale,
                        style: piece.spans.get(glyph_run.style().brush as usize).cloned(),
                        faux_italic: synthesis.skew().is_some(),
                        faux_bold: synthesis.embolden(),
                    });
                }
            }
        }
        out
    }

    /// Every chord shown, in order.
    #[must_use]
    pub fn chords(&self) -> Vec<PlacedChord> {
        self.chords
            .iter()
            .map(|chord| {
                let baseline = chord
                    .piece
                    .layout
                    .lines()
                    .next()
                    .map_or(0.0, |line| line.metrics().baseline);
                let (x, baseline) = chord.piece.point(0.0, baseline);
                PlacedChord {
                    block: chord.block,
                    name: chord.name.clone(),
                    anchor_x: chord.anchor_x,
                    x,
                    baseline,
                    line_baseline: chord.line_baseline,
                }
            })
            .collect()
    }
}

/// The bounds of a piece's lines that have glyphs, in output pixels.
fn piece_bounds(piece: &Piece) -> Option<Bounds> {
    let mut bounds: Option<Bounds> = None;
    for line in piece.layout.lines() {
        let metrics = line.metrics();
        let has_glyphs = line.items().any(|item| match item {
            PositionedLayoutItem::GlyphRun(run) => run.glyphs().next().is_some(),
            PositionedLayoutItem::InlineBox(_) => false,
        });
        if !has_glyphs {
            continue;
        }
        let (x0, y0) = piece.point(metrics.offset, metrics.block_min_coord);
        // Trailing spaces hang past the end and are not drawn.
        let (x1, y1) = piece.point(
            metrics.offset + metrics.advance - metrics.hanging_advance,
            metrics.block_max_coord,
        );
        let line_bounds = Bounds { x0, y0, x1, y1 };
        bounds = Some(bounds.map_or(line_bounds, |b| b.union(line_bounds)));
    }
    bounds
}

/// How one block is formatted on top of the placeholder.
struct BlockLook<'a> {
    kind: BlockKind,
    style: &'a SlideStyle,
    families: &'a [FontFamilyName<'static>],
    scope: Option<FontScope>,
    font_size: f32,
    italic: bool,
    colour: Rgba,
    /// Extra line height for chords, as a multiple of the font size.
    chord_room: f32,
}

/// A slide's blocks shaped at its style's size, before line breaking.
struct Shaped {
    slide: Slide,
    blocks: Vec<Block>,
    last_used: u64,
}

/// The canvas a slide is laid out on, in canvas units.
#[derive(Clone, Copy)]
struct Canvas {
    width: f32,
    /// Output pixels per canvas unit.
    to_pixels: f32,
}

impl Canvas {
    fn new(width: u32, height: u32) -> Self {
        let (w, h) = (width.max(1) as f32, height.max(1) as f32);
        Self {
            width: CANVAS * w / h,
            to_pixels: h / CANVAS,
        }
    }

    fn aspect(self) -> f32 {
        self.width / CANVAS
    }
}

/// Lays slides out. Holds the fonts and the shaping cache, so keep one
/// around.
pub struct TextLayout {
    font_cx: FontContext,
    layout_cx: LayoutContext<SpanIndex>,
    fonts: Fonts,
    shaped: Vec<Shaped>,
    clock: u64,
    /// Decoded images and embedded fonts for themes.
    theme: crate::theme::DrawState,
    /// The presentations whose own fonts are loaded, by their scope.
    decks: std::collections::HashSet<FontScope>,
}

impl Default for TextLayout {
    fn default() -> Self {
        Self::new()
    }
}

impl TextLayout {
    /// Loads the system fonts and Opal's bundled fonts.
    #[must_use]
    pub fn new() -> Self {
        let mut font_cx = FontContext::new();
        let fonts = Fonts::new(&mut font_cx);
        Self {
            font_cx,
            layout_cx: LayoutContext::new(),
            fonts,
            shaped: Vec::new(),
            clock: 0,
            theme: crate::theme::DrawState::default(),
            decks: std::collections::HashSet::new(),
        }
    }

    /// Loads a presentation's own font `files` into `scope`, the first
    /// time it is asked. A file that isn't a font is passed over.
    pub fn embed_once<'a>(
        &mut self,
        scope: FontScope,
        files: impl Iterator<Item = &'a Vec<u8>>,
        named: impl Iterator<Item = (&'a str, &'a Vec<u8>)>,
    ) {
        if self.decks.insert(scope) {
            for file in files {
                let _ = self.embed_font(scope, file.clone());
            }
            for (name, file) in named {
                let _ = self.embed_font_as(scope, file.clone(), name);
            }
        }
    }

    /// Loads a font into `scope` under `name`, for a file that calls its
    /// font something other than the family name inside it. Slides whose
    /// [`Slide::font_scope`] is `scope` find it by that name too.
    pub fn embed_font_as(
        &mut self,
        scope: FontScope,
        data: Vec<u8>,
        name: &str,
    ) -> Result<(), FontError> {
        self.fonts.embed_as(&mut self.font_cx, scope, data, name)?;
        self.shaped.clear();
        Ok(())
    }

    /// True if some font provides `family`: one loaded into `scope`,
    /// bundled, registered or installed.
    pub fn has_family(&mut self, family: &str, scope: Option<FontScope>) -> bool {
        self.fonts.has_family(&mut self.font_cx, family, scope)
    }

    /// Makes the fonts in `data` (a TrueType or OpenType file or
    /// collection) available alongside the system fonts, under their own
    /// family names, and returns those names. For test fonts and files
    /// given on the command line; a theme's fonts go through
    /// [`TextLayout::embed_font`].
    pub fn register_font(&mut self, data: Vec<u8>) -> Vec<String> {
        self.shaped.clear();
        self.fonts.register(&mut self.font_cx, data)
    }

    /// Loads a font embedded in a theme into `scope` and returns its
    /// family name. Slides whose [`Slide::font_scope`] is `scope` find it
    /// by that name before any installed font of the same name; other
    /// slides never see it. Loading the same file into the same scope again
    /// does nothing.
    pub fn embed_font(&mut self, scope: FontScope, data: Vec<u8>) -> Result<String, FontError> {
        let family = self.fonts.embed(&mut self.font_cx, scope, data)?;
        self.shaped.clear();
        Ok(family)
    }

    /// Lays `slide` out for an output of `width` × `height` pixels in its
    /// style's box: centred, wrapped to the box and fitted to it.
    pub fn lay_out(&mut self, slide: &Slide, width: u32, height: u32) -> LaidOut {
        let frame = TextFrame::centred(slide.style.box_width, slide.style.box_height);
        self.lay_out_in(slide, &frame, width, height)
    }

    /// Lays `slide` out in `frame`, fitted by its style's [`crate::FitSpec`],
    /// for an output of `width` × `height` pixels. If the slide belongs to
    /// a [`crate::SizeGroup`], it gets the group's shared size.
    pub fn lay_out_in(
        &mut self,
        slide: &Slide,
        frame: &TextFrame,
        width: u32,
        height: u32,
    ) -> LaidOut {
        let canvas = Canvas::new(width, height);
        let mut blocks = self.shaped(slide);
        let own = fit_blocks(&mut blocks, slide, frame, canvas);
        let fit = match &slide.size_group {
            Some(group) => {
                let shared = if let Some(size) = group.remembered(canvas.aspect(), frame) {
                    size
                } else {
                    let size = self.fit_members(group.slides(), frame, canvas).font_size;
                    group.remember(canvas.aspect(), frame, size);
                    size
                };
                if shared < own.font_size {
                    FitOutcome {
                        font_size: shared,
                        overflows: false,
                        ..own
                    }
                } else {
                    own
                }
            }
            None => own,
        };
        self.place(slide, blocks, frame, canvas, fit)
    }

    /// How `slide` fits `frame` at this output size, without laying it out
    /// for drawing. Ignores the slide's size group.
    pub fn fit(&mut self, slide: &Slide, frame: &TextFrame, width: u32, height: u32) -> FitOutcome {
        let mut blocks = self.shaped(slide);
        fit_blocks(&mut blocks, slide, frame, Canvas::new(width, height))
    }

    /// One size at which every slide in `slides` fits `frame` at this
    /// output size: the smallest of their fitted sizes. `below_min` and
    /// `overflows` are set if any slide's are.
    pub fn fit_together(
        &mut self,
        slides: &[Slide],
        frame: &TextFrame,
        width: u32,
        height: u32,
    ) -> FitOutcome {
        self.fit_members(slides, frame, Canvas::new(width, height))
    }

    fn fit_members(&mut self, slides: &[Slide], frame: &TextFrame, canvas: Canvas) -> FitOutcome {
        let mut together: Option<FitOutcome> = None;
        for slide in slides.iter().filter(|slide| !slide.is_empty()) {
            let mut blocks = self.shaped(slide);
            let one = fit_blocks(&mut blocks, slide, frame, canvas);
            together = Some(match together {
                None => one,
                Some(all) => FitOutcome {
                    font_size: all.font_size.min(one.font_size),
                    fits_at: all.fits_at.min(one.fits_at),
                    below_min: all.below_min || one.below_min,
                    overflows: all.overflows || one.overflows,
                },
            });
        }
        together.unwrap_or(FitOutcome {
            font_size: f32::INFINITY,
            fits_at: f32::INFINITY,
            below_min: false,
            overflows: false,
        })
    }

    /// The font and layout contexts and the fonts, for laying out text
    /// that isn't a slide's own blocks.
    pub fn parts(&mut self) -> (&mut FontContext, &mut LayoutContext<SpanIndex>, &Fonts) {
        (&mut self.font_cx, &mut self.layout_cx, &self.fonts)
    }

    /// Builds the vello scene for `slide` at the given output size.
    pub fn scene(&mut self, slide: &Slide, width: u32, height: u32) -> vello::Scene {
        if let Some(drawn) = &slide.drawn {
            return drawn.scene(self, width, height);
        }
        if let Some(theme) = &slide.theme {
            let mut state = std::mem::take(&mut self.theme);
            let scene = crate::theme::scene(self, &mut state, slide, theme, width, height);
            self.theme = state;
            return scene;
        }
        let laid_out = self.lay_out(slide, width, height);
        let mut scene = vello::Scene::new();
        draw_text(&mut scene, &laid_out, &slide.style);
        scene
    }

    /// Which fonts drew `laid_out` (a layout of `slide`), and which families
    /// the slide asked for that no font provides.
    pub fn font_report(&mut self, slide: &Slide, laid_out: &LaidOut) -> FontReport {
        let mut report = FontReport::default();
        let pieces = laid_out
            .blocks
            .iter()
            .map(|block| &block.piece)
            .chain(laid_out.chords.iter().map(|chord| &chord.piece));
        for piece in pieces {
            for line in piece.layout.lines() {
                for run in line.runs() {
                    report.used.insert(self.fonts.describe(run.font()));
                }
            }
        }
        let mut asked: BTreeSet<String> = FontFamilyName::parse_css_list(&slide.style.font_family)
            .filter_map(Result::ok)
            .filter_map(|name| match name {
                FontFamilyName::Named(name) => Some(name.into_owned()),
                FontFamilyName::Generic(_) => None,
            })
            .collect();
        let blocks = std::iter::once(&slide.primary).chain(slide.secondary.as_ref());
        for line in blocks.flat_map(|block| &block.lines) {
            asked.extend(line.spans.iter().filter_map(|span| span.style.font.clone()));
        }
        for family in asked {
            if !self
                .fonts
                .has_family(&mut self.font_cx, &family, slide.font_scope)
            {
                report.missing.insert(family);
            }
        }
        report
    }

    /// The slide's blocks, shaped at its style's size (from the cache when
    /// they were shaped before).
    fn shaped(&mut self, slide: &Slide) -> Vec<Block> {
        self.clock += 1;
        let clock = self.clock;
        if let Some(entry) = self
            .shaped
            .iter_mut()
            .find(|entry| same_shaping(&entry.slide, slide))
        {
            entry.last_used = clock;
            return entry.blocks.clone();
        }
        let blocks = self.shape(slide);
        if self.shaped.len() >= SHAPED_CAPACITY
            && let Some(oldest) = self
                .shaped
                .iter()
                .enumerate()
                .min_by_key(|(_, entry)| entry.last_used)
                .map(|(i, _)| i)
        {
            self.shaped.swap_remove(oldest);
        }
        self.shaped.push(Shaped {
            slide: Slide {
                size_group: None,
                ..slide.clone()
            },
            blocks: blocks.clone(),
            last_used: clock,
        });
        blocks
    }

    /// Makes the families `slide` asks for available where only another
    /// app on this computer has them.
    fn want_fonts(&mut self, slide: &Slide) {
        let named = FontFamilyName::parse_css_list(&slide.style.font_family)
            .filter_map(Result::ok)
            .filter_map(|name| match name {
                FontFamilyName::Named(name) => Some(name.into_owned()),
                FontFamilyName::Generic(_) => None,
            });
        let blocks = std::iter::once(&slide.primary).chain(slide.secondary.as_ref());
        let spans = blocks
            .flat_map(|block| &block.lines)
            .flat_map(|line| &line.spans)
            .filter_map(|span| span.style.font.clone());
        for family in named.chain(spans).collect::<BTreeSet<String>>() {
            if self.fonts.scoped(slide.font_scope, &family).is_none() {
                self.fonts.want(&mut self.font_cx, &family);
            }
        }
    }

    fn shape(&mut self, slide: &Slide) -> Vec<Block> {
        self.want_fonts(slide);
        let style = &slide.style;
        let families = self.fonts.families(&style.font_family, slide.font_scope);
        let font_size = style.font_size * CANVAS;
        let show_chords = slide.chords == ChordDisplay::Above;
        let room = |block: &TextBlock| {
            if show_chords && block.lines.iter().any(|line| !line.chords.is_empty()) {
                style.chords.size * 1.25
            } else {
                0.0
            }
        };
        let mut blocks = vec![self.shape_block(
            &slide.primary,
            &BlockLook {
                kind: BlockKind::Primary,
                style,
                families: &families,
                scope: slide.font_scope,
                font_size,
                italic: false,
                colour: style.colour,
                chord_room: room(&slide.primary),
            },
        )];
        if let Some(secondary) = slide.secondary.as_ref().filter(|b| !b.is_empty()) {
            blocks.push(self.shape_block(
                secondary,
                &BlockLook {
                    kind: BlockKind::Secondary,
                    style,
                    families: &families,
                    scope: slide.font_scope,
                    font_size: font_size * style.secondary.size,
                    italic: style.secondary.italic,
                    colour: style.secondary.colour.unwrap_or(style.colour),
                    chord_room: room(secondary),
                },
            ));
        }
        blocks
    }

    /// Shapes one block at a given size. Lines are broken later.
    ///
    /// Small capitals use the font's own where it has them; spans whose
    /// font has none are shaped again with made-up ones.
    fn shape_block(&mut self, block: &TextBlock, look: &BlockLook<'_>) -> Block {
        let mut synthesise = BTreeSet::new();
        loop {
            let shaped = self.build_block(block, look, &synthesise);
            let missing = self.spans_without_small_caps(&shaped, &synthesise);
            if missing.is_empty() {
                return shaped;
            }
            synthesise.extend(missing);
        }
    }

    /// Spans asking for small caps (and not yet made up) that are drawn in
    /// a font without them.
    fn spans_without_small_caps(
        &mut self,
        block: &Block,
        synthesise: &BTreeSet<usize>,
    ) -> BTreeSet<usize> {
        let mut missing = BTreeSet::new();
        let spans = &block.piece.spans;
        if !spans
            .iter()
            .any(|span| matches!(span.caps, Caps::Small | Caps::AllSmall))
        {
            return missing;
        }
        let mut layout = block.piece.layout.clone();
        layout.break_all_lines(None);
        for line in layout.lines() {
            for item in line.items() {
                let PositionedLayoutItem::GlyphRun(run) = item else {
                    continue;
                };
                let index = run.style().brush as usize;
                if synthesise.contains(&index) {
                    continue;
                }
                let tags: &[[u8; 4]] = match spans.get(index).map(|span| span.caps) {
                    Some(Caps::Small) => &[*b"smcp"],
                    Some(Caps::AllSmall) => &[*b"smcp", *b"c2sc"],
                    _ => continue,
                };
                if !tags
                    .iter()
                    .all(|tag| self.fonts.has_feature(run.run().font(), *tag))
                {
                    missing.insert(index);
                }
            }
        }
        missing
    }

    /// Builds and shapes one block. Spans in `synthesise` get made-up
    /// small capitals.
    fn build_block(
        &mut self,
        block: &TextBlock,
        look: &BlockLook<'_>,
        synthesise: &BTreeSet<usize>,
    ) -> Block {
        let Written {
            text,
            spans,
            ranges,
            small,
            chords,
        } = write_block(block, synthesise);

        let style = look.style;
        let base_weight = style.font_weight.clamp(1, 1000);
        let fonts = &self.fonts;
        // Unrounded metrics, so the layout scales exactly (module notes).
        let mut builder = self
            .layout_cx
            .ranged_builder(&mut self.font_cx, &text, 1.0, false);
        builder.push_default(StyleProperty::Brush(NO_SPAN));
        builder.push_default(StyleProperty::FontFamily(FontFamily::List(Cow::Owned(
            look.families.to_vec(),
        ))));
        builder.push_default(StyleProperty::FontSize(look.font_size));
        builder.push_default(StyleProperty::FontWeight(FontWeight::new(f32::from(
            base_weight,
        ))));
        builder.push_default(StyleProperty::FontStyle(if look.italic {
            FontStyle::Italic
        } else {
            FontStyle::Normal
        }));
        builder.push_default(StyleProperty::LineHeight(LineHeight::FontSizeRelative(
            style.line_height + look.chord_room,
        )));
        if style.letter_spacing != 0.0 {
            builder.push_default(StyleProperty::LetterSpacing(
                style.letter_spacing * look.font_size,
            ));
        }
        for (range, index) in ranges {
            let span = &spans[index];
            let families = span
                .font
                .as_deref()
                .map(|font| fonts.with_first(font, look.scope, look.families));
            #[allow(clippy::cast_possible_truncation, reason = "spans are few")]
            push_span(
                &mut builder,
                span,
                families,
                (index as SpanIndex, synthesise.contains(&index)),
                range,
                look,
                base_weight,
            );
        }
        for (range, index) in small {
            let size = span_size(&spans[index], look) * SYNTHETIC_SMALL_CAPS;
            builder.push(StyleProperty::FontSize(size), range);
        }
        let layout = builder.build(&text);
        // The line box splits the chord room above and below each line;
        // give the first line the rest of its room above.
        let chord_room = look.chord_room * look.font_size / 2.0;
        Block {
            kind: look.kind,
            piece: Piece {
                layout,
                spans,
                place: Affine::IDENTITY,
                colour: look.colour,
            },
            text,
            chords,
            chord_room,
            font_size: look.font_size,
        }
    }

    /// Breaks the blocks' lines at the fitted size and places everything on
    /// the output.
    fn place(
        &mut self,
        slide: &Slide,
        mut blocks: Vec<Block>,
        frame: &TextFrame,
        canvas: Canvas,
        fit: FitOutcome,
    ) -> LaidOut {
        let style = &slide.style;
        let scale = fit.font_size / style.font_size.max(f32::EPSILON);
        let box_width = frame.width * canvas.width;
        let box_height = frame.height * CANVAS;
        let mut total = measure(&mut blocks, style, box_width, scale, style.fit.balance);
        if style.fit.balance && total.0 > box_height + FIT_SLACK {
            // A balanced line can be taller (a large run moved onto a line
            // of its own); never let balancing overflow the box.
            let greedy = measure(&mut blocks, style, box_width, scale, false);
            if greedy.0 < total.0 {
                total = greedy;
            }
        }
        let alignment = match style.align {
            TextAlign::Start => Alignment::Start,
            TextAlign::Centre => Alignment::Center,
            TextAlign::End => Alignment::End,
            TextAlign::Justify => Alignment::Justify,
        };
        let x = frame.x * canvas.width;
        let mut y = frame.y * CANVAS
            + match frame.vertical {
                VerticalAlign::Top => 0.0,
                VerticalAlign::Middle => (box_height - total.0) / 2.0,
                VerticalAlign::Bottom => box_height - total.0,
            };
        let to_pixels = Affine::scale(f64::from(canvas.to_pixels));
        let reference = style.font_size * CANVAS;
        for (index, block) in blocks.iter_mut().enumerate() {
            block.piece.layout.align(
                alignment,
                AlignmentOptions {
                    align_when_overflowing: true,
                    ..AlignmentOptions::default()
                },
            );
            if index > 0 {
                y += style.secondary.gap * reference * scale;
            }
            block.piece.place = to_pixels
                * Affine::translate((f64::from(x), f64::from(y + block.chord_room * scale)))
                * Affine::scale(f64::from(scale));
            y += block.height() * scale;
        }
        let chords = if slide.chords == ChordDisplay::Above {
            self.place_chords(&blocks, slide)
        } else {
            Vec::new()
        };
        LaidOut {
            blocks,
            chords,
            font_size: fit.font_size * CANVAS * canvas.to_pixels,
            fit: FitOutcome {
                overflows: fit.overflows
                    || total.0 > box_height + FIT_SLACK
                    || total.1 > box_width + FIT_SLACK,
                ..fit
            },
        }
    }

    /// Places each block's chords over the character they precede, moving
    /// a chord right when it would overlap the one before it.
    fn place_chords(&mut self, blocks: &[Block], slide: &Slide) -> Vec<Chord> {
        let style = &slide.style;
        let families = self.fonts.families(&style.font_family, slide.font_scope);
        let mut out = Vec::new();
        for block in blocks {
            let layout = &block.piece.layout;
            // The end of the previous chord on the same line: (line, x).
            let mut previous: Option<(usize, f32)> = None;
            for (at, name) in &block.chords {
                let caret = Cursor::from_byte_index(layout, *at, parley::Affinity::Downstream)
                    .geometry(layout, 0.0);
                let middle = f64::midpoint(caret.y0, caret.y1);
                let Some((line_index, line)) = layout.lines().enumerate().find(|(_, line)| {
                    let m = line.metrics();
                    f64::from(m.block_min_coord) <= middle && middle <= f64::from(m.block_max_coord)
                }) else {
                    continue;
                };
                // The lyric's size and ascent on this line set the chord's.
                let (lyric_size, ascent) = line
                    .runs()
                    .map(|run| (run.font_size(), run.font_metrics().ascent))
                    .fold(None, |acc: Option<(f32, f32)>, (size, ascent)| {
                        Some(acc.map_or((size, ascent), |(s, a)| (s.max(size), a.max(ascent))))
                    })
                    .unwrap_or((block.font_size, 0.0));
                let ascent = if ascent > 0.0 {
                    ascent
                } else {
                    lyric_size * 0.9
                };
                let size = lyric_size * style.chords.size;
                let chord_layout = self.chord_layout(name, &families, size);
                let chord_width = chord_layout.width();
                let anchor_x = caret.x0 as f32;
                let x = match previous {
                    Some((line, end)) if line == line_index => anchor_x.max(end),
                    _ => anchor_x,
                };
                previous = Some((line_index, x + chord_width + size * CHORD_GAP));
                let line_baseline = line.metrics().baseline;
                let chord_baseline_in_layout = chord_layout
                    .lines()
                    .next()
                    .map_or(0.0, |line| line.metrics().baseline);
                // The chord's descent clears the lyric's ascent by a little.
                let chord_descent = chord_layout.height() - chord_baseline_in_layout;
                let top =
                    line_baseline - ascent - size * 0.1 - chord_descent - chord_baseline_in_layout;
                out.push(Chord {
                    block: block.kind,
                    name: name.clone(),
                    anchor_x: block.piece.point(anchor_x, 0.0).0,
                    line_baseline: block.piece.point(0.0, line_baseline).1,
                    piece: Piece {
                        layout: chord_layout,
                        spans: Vec::new(),
                        place: block.piece.place
                            * Affine::translate((f64::from(x), f64::from(top))),
                        colour: style.chords.colour,
                    },
                });
            }
        }
        out
    }

    fn chord_layout(
        &mut self,
        name: &str,
        families: &[FontFamilyName<'static>],
        font_size: f32,
    ) -> Layout<SpanIndex> {
        let mut builder = self
            .layout_cx
            .ranged_builder(&mut self.font_cx, name, 1.0, false);
        builder.push_default(StyleProperty::Brush(NO_SPAN));
        builder.push_default(StyleProperty::FontFamily(FontFamily::List(Cow::Owned(
            families.to_vec(),
        ))));
        builder.push_default(StyleProperty::FontSize(font_size));
        builder.push_default(StyleProperty::FontWeight(FontWeight::new(f32::from(
            BOLD_WEIGHT,
        ))));
        builder.push_default(StyleProperty::LineHeight(LineHeight::FontSizeRelative(1.0)));
        let mut layout = builder.build(name);
        layout.break_all_lines(None);
        layout
    }
}

/// A block's text as drawn (cased), with each span's range and
/// formatting, the ranges to draw as made-up small capitals, and chords at
/// their places in the drawn text.
struct Written {
    text: String,
    spans: Vec<SpanStyle>,
    ranges: Vec<(std::ops::Range<usize>, usize)>,
    small: Vec<(std::ops::Range<usize>, usize)>,
    chords: Vec<(usize, String)>,
}

/// Writes out `block`'s text for shaping. Spans in `synthesise` get
/// made-up small capitals.
fn write_block(block: &TextBlock, synthesise: &BTreeSet<usize>) -> Written {
    let language = block.language.as_deref();
    let mut text = String::new();
    let mut spans: Vec<SpanStyle> = Vec::new();
    let mut ranges = Vec::new();
    // Ranges to draw as made-up small capitals, with their span.
    let mut small = Vec::new();
    let mut chords = Vec::new();
    for (index, line) in block.lines.iter().enumerate() {
        if index > 0 {
            text.push('\n');
        }
        // Each span as written (start, end) and where it is drawn.
        let mut placed: Vec<(usize, usize, usize, bool)> = Vec::new();
        let mut written = 0;
        for span in &line.spans {
            // Spans never break a line; the model promises it, but a
            // stray break would shift every chord after it.
            let raw: String = span
                .text
                .chars()
                .map(|c| if c == '\n' { ' ' } else { c })
                .collect();
            let span_start = text.len();
            let synthetic = !raw.is_empty() && synthesise.contains(&spans.len());
            let cased = caps::case(&raw, span.style.caps, language, synthetic);
            text.push_str(&cased.text);
            if !raw.is_empty() {
                let index = spans.len();
                ranges.push((span_start..text.len(), index));
                spans.push(span.style.clone());
                for range in cased.small {
                    small.push(((span_start + range.start)..(span_start + range.end), index));
                }
            }
            placed.push((written, written + raw.len(), span_start, synthetic));
            written += raw.len();
        }
        let line_end = text.len();
        for chord in &line.chords {
            let at = line
                .spans
                .iter()
                .zip(&placed)
                .find(|(_, (from, to, _, _))| *from <= chord.at && chord.at < *to)
                .map_or(line_end, |(span, (from, _, drawn, synthetic))| {
                    drawn
                        + caps::cased_offset(
                            &span.text,
                            chord.at - from,
                            span.style.caps,
                            language,
                            *synthetic,
                        )
                });
            let mut at = at.min(text.len());
            while !text.is_char_boundary(at) {
                at -= 1;
            }
            chords.push((at, chord.name.clone()));
        }
    }

    Written {
        text,
        spans,
        ranges,
        small,
        chords,
    }
}

/// True if two slides shape identically: everything but their size group.
fn same_shaping(a: &Slide, b: &Slide) -> bool {
    a.primary == b.primary
        && a.secondary == b.secondary
        && a.style == b.style
        && a.chords == b.chords
        && a.font_scope == b.font_scope
}

/// Breaks every block for a fitted `scale` and returns the stacked height
/// and the widest line, in canvas units.
fn measure(
    blocks: &mut [Block],
    style: &SlideStyle,
    box_width: f32,
    scale: f32,
    balance: bool,
) -> (f32, f32) {
    let width = box_width / scale.max(f32::EPSILON);
    let reference = style.font_size * CANVAS;
    let mut total = 0.0;
    let mut widest: f32 = 0.0;
    for (index, block) in blocks.iter_mut().enumerate() {
        break_lines(&mut block.piece.layout, width, balance);
        if index > 0 {
            total += style.secondary.gap * reference;
        }
        total += block.height();
        widest = widest.max(block.piece.layout.width());
    }
    (total * scale, widest * scale)
}

/// Finds the size the blocks get in `frame` under the style's fit spec.
/// Leaves the blocks broken for some trial size; [`TextLayout::place`]
/// breaks them again.
fn fit_blocks(
    blocks: &mut [Block],
    slide: &Slide,
    frame: &TextFrame,
    canvas: Canvas,
) -> FitOutcome {
    let style = &slide.style;
    let spec = style.fit;
    let base = style.font_size.max(f32::EPSILON);
    let box_width = frame.width * canvas.width;
    let box_height = frame.height * CANVAS;
    let mut fits = |scale: f32| {
        let (height, width) = measure(blocks, style, box_width, scale, false);
        height <= box_height + FIT_SLACK && width <= box_width + FIT_SLACK
    };
    let min = (spec.min_size / base).max(1e-3);
    let (lo, hi) = match spec.mode {
        FitMode::Fixed => (1.0, 1.0),
        FitMode::Shrink => (min.min(1.0), 1.0),
        FitMode::Fill => {
            let max = (spec.max_size / base).max(min);
            (min, max)
        }
    };
    if let Some(scale) = largest_fitting(lo, hi, &mut fits) {
        return FitOutcome {
            font_size: scale * base,
            fits_at: scale * base,
            below_min: false,
            overflows: false,
        };
    }
    // How small it would have to be, for the theme editor's warning.
    let needed = largest_fitting(lo * 0.02, lo, &mut fits).unwrap_or(lo * 0.02);
    FitOutcome {
        font_size: lo * base,
        fits_at: needed * base,
        below_min: spec.mode != FitMode::Fixed,
        overflows: true,
    }
}

/// A span's font size in the layout's units: its relative size, smaller
/// for superscript and subscript.
fn span_size(span: &SpanStyle, look: &BlockLook<'_>) -> f32 {
    let size = look.font_size * span.size;
    match span.script {
        Script::Normal => size,
        Script::Super | Script::Sub => size * SCRIPT_SIZE,
    }
}

/// Applies one span's formatting to its range of a block. `families` is
/// the span's own font list, if it names a font.
fn push_span(
    builder: &mut parley::RangedBuilder<'_, SpanIndex>,
    span: &SpanStyle,
    families: Option<Vec<FontFamilyName<'static>>>,
    (index, synthetic_small_caps): (SpanIndex, bool),
    range: std::ops::Range<usize>,
    look: &BlockLook<'_>,
    base_weight: u16,
) {
    const SMALL: [FontFeature; 1] = [FontFeature::new(Tag::new(b"smcp"), 1)];
    const ALL_SMALL: [FontFeature; 2] = [
        FontFeature::new(Tag::new(b"smcp"), 1),
        FontFeature::new(Tag::new(b"c2sc"), 1),
    ];
    let range = || range.clone();
    builder.push(StyleProperty::Brush(index), range());
    let size = span_size(span, look);
    match span.script {
        Script::Normal => {}
        Script::Super => builder.push(
            StyleProperty::VerticalAlign(ParleyVerticalAlign::SUPER),
            range(),
        ),
        Script::Sub => builder.push(
            StyleProperty::VerticalAlign(ParleyVerticalAlign::SUB),
            range(),
        ),
    }
    if !synthetic_small_caps {
        match span.caps {
            Caps::Small => builder.push(StyleProperty::FontFeatures((&SMALL).into()), range()),
            Caps::AllSmall => {
                builder.push(StyleProperty::FontFeatures((&ALL_SMALL).into()), range());
            }
            Caps::Normal | Caps::All => {}
        }
    }
    if (size - look.font_size).abs() > f32::EPSILON {
        builder.push(StyleProperty::FontSize(size), range());
    }
    // The style's own weight stands in for the placeholder's; bold still
    // draws at least bold, and not bold at regular.
    let own = span.weight.map(|w| w.clamp(1, 1000));
    let weight = match span.bold {
        Some(true) => Some(bold_weight(own.unwrap_or(base_weight))),
        Some(false) => Some(own.map_or(REGULAR_WEIGHT, |w| w.min(REGULAR_WEIGHT))),
        None => own,
    };
    if let Some(weight) = weight {
        builder.push(
            StyleProperty::FontWeight(FontWeight::new(f32::from(weight))),
            range(),
        );
    }
    if let Some(spacing) = span.letter_spacing {
        builder.push(StyleProperty::LetterSpacing(spacing * size), range());
    }
    if let Some(height) = span.line_height {
        builder.push(
            StyleProperty::LineHeight(LineHeight::FontSizeRelative(height + look.chord_room)),
            range(),
        );
    }
    if let Some(italic) = span.italic {
        let font_style = if italic {
            FontStyle::Italic
        } else {
            FontStyle::Normal
        };
        builder.push(StyleProperty::FontStyle(font_style), range());
    }
    if span.underline {
        builder.push(StyleProperty::Underline(true), range());
    }
    if span.strikethrough {
        builder.push(StyleProperty::Strikethrough(true), range());
    }
    if let Some(list) = families {
        // The run's font first; the placeholder's families after it catch a
        // font that is not installed and any missing glyphs.
        builder.push(
            StyleProperty::FontFamily(FontFamily::List(list.into())),
            range(),
        );
    }
}

/// One drawing pass over all text.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Pass {
    Highlight,
    Shadow,
    Outline,
    Fill,
}

/// Draws laid-out text into `scene`: highlights, then a soft shadow, the
/// outline and the fill, each over the whole slide so neighbouring lines'
/// outlines never cover each other's fill.
pub fn draw_text(scene: &mut vello::Scene, laid_out: &LaidOut, style: &SlideStyle) {
    let shadow = f64::from(laid_out.font_size * style.shadow_offset);
    let pieces: Vec<&Piece> = laid_out
        .blocks
        .iter()
        .map(|block| &block.piece)
        .chain(laid_out.chords.iter().map(|chord| &chord.piece))
        .collect();
    for pass in [Pass::Highlight, Pass::Shadow, Pass::Outline, Pass::Fill] {
        if (pass == Pass::Shadow && style.shadow.is_none() && style.shadow_offset <= 0.0)
            || (pass == Pass::Outline && style.outline_width <= 0.0)
        {
            continue;
        }
        for piece in &pieces {
            draw_piece(scene, piece, piece.place, pass, style, shadow);
        }
    }
}

fn draw_piece(
    scene: &mut vello::Scene,
    piece: &Piece,
    transform: Affine,
    pass: Pass,
    style: &SlideStyle,
    shadow: f64,
) {
    for line in piece.layout.lines() {
        for item in line.items() {
            let PositionedLayoutItem::GlyphRun(glyph_run) = item else {
                continue;
            };
            let span = piece.spans.get(glyph_run.style().brush as usize);
            let run = glyph_run.run();
            let font_size = f64::from(run.font_size());
            let baseline = f64::from(glyph_run.baseline());
            let x0 = f64::from(glyph_run.offset());
            let x1 = x0 + f64::from(glyph_run.advance());

            if pass == Pass::Highlight {
                if let Some(highlight) = span.and_then(|s| s.highlight) {
                    let metrics = run.font_metrics();
                    let rect = Rect::new(
                        x0,
                        baseline - f64::from(metrics.ascent),
                        x1,
                        baseline + f64::from(metrics.descent),
                    );
                    scene.fill(Fill::NonZero, transform, highlight.to_peniko(), None, &rect);
                }
                continue;
            }

            let glyphs = positioned_glyphs(&glyph_run, None);
            let coords: Vec<i16> = run
                .normalized_coords()
                .iter()
                .map(|c| c.to_bits())
                .collect();
            let synthesis = run.synthesis();
            let skew = synthesis
                .skew()
                .map(|angle| Affine::skew(f64::from(angle.to_radians().tan()), 0.0));
            let embolden = if synthesis.embolden() {
                vello::FontEmbolden::new(Diagonal2::new(font_size * EMBOLDEN, font_size * EMBOLDEN))
            } else {
                vello::FontEmbolden::default()
            };
            // Underline and strikethrough, drawn with the glyphs in every pass.
            let decorations = decorations(&glyph_run);

            let outline =
                Stroke::new(font_size * f64::from(style.outline_width)).with_join(Join::Round);
            let mut draw = |transform: Affine, colour: Color, stroke: bool| {
                let builder = scene
                    .draw_glyphs(run.font())
                    .font_size(run.font_size())
                    .normalized_coords(&coords)
                    .transform(transform)
                    .glyph_transform(skew)
                    .font_embolden(embolden)
                    .brush(colour)
                    .hint(false);
                if stroke {
                    builder.draw(&outline, glyphs.iter().copied());
                } else {
                    builder.draw(Fill::NonZero, glyphs.iter().copied());
                }
                for rect in &decorations {
                    if stroke {
                        scene.stroke(&outline, transform, colour, None, rect);
                    } else {
                        scene.fill(Fill::NonZero, transform, colour, None, rect);
                    }
                }
            };
            match pass {
                // Highlighted text sits on its own box, which a shadow
                // would only smudge.
                Pass::Shadow if span.is_some_and(|s| s.highlight.is_some()) => {}
                Pass::Shadow => {
                    for (place, colour) in shadow_places(transform, style, font_size, shadow) {
                        draw(place, colour, style.outline_width > 0.0);
                    }
                }
                Pass::Outline => draw(transform, style.outline_colour.to_peniko(), true),
                Pass::Fill => {
                    let colour = span.and_then(|s| s.colour).unwrap_or(piece.colour);
                    draw(transform, colour.to_peniko(), false);
                }
                Pass::Highlight => {}
            }
        }
    }
}

/// The copies a text shadow is drawn as: where each one goes and its
/// colour. `transform` places the glyphs, laid out at `font_size`, on the
/// output. A theme's shadow has its own offset and colour, with its blur
/// made of soft copies spread around the offset; its offsets are fractions
/// of the font size, so they are moved in layout units and scale with the
/// text (to the output's size and to the fitted size). Otherwise Opal's own
/// is a few offset, translucent black copies `shadow` output pixels down
/// and across.
fn shadow_places(
    transform: Affine,
    style: &SlideStyle,
    font_size: f64,
    shadow: f64,
) -> Vec<(Affine, Color)> {
    match &style.shadow {
        Some(spec) => shadow_copies(spec)
            .into_iter()
            .map(|(dx, dy, share)| {
                let mut colour = spec.colour.to_peniko();
                colour.components[3] *= share;
                let offset = Vec2::new(
                    f64::from(spec.x + dx) * font_size,
                    f64::from(spec.y + dy) * font_size,
                );
                (transform * Affine::translate(offset), colour)
            })
            .collect(),
        None => [0.35_f32, 0.25, 0.15]
            .into_iter()
            .enumerate()
            .map(|(i, alpha)| {
                let d = shadow * (1.0 + i as f64 * 0.35);
                (
                    transform.then_translate(Vec2::new(d, d)),
                    Color::new([0.0, 0.0, 0.0, alpha]),
                )
            })
            .collect(),
    }
}

/// Where a theme's shadow is drawn, as offsets from its own offset (in
/// fractions of the font size), and each copy's share of its colour's
/// opacity. A hard shadow is one copy; a soft one is a copy in the middle
/// and two rings around it, fainter further out, adding up to about the
/// colour's own opacity where they overlap.
fn shadow_copies(spec: &ShadowStyle) -> Vec<(f32, f32, f32)> {
    if spec.blur <= 0.0 {
        return vec![(0.0, 0.0, 1.0)];
    }
    let mut copies = vec![(0.0, 0.0, 0.35)];
    for (radius, share) in [(0.5_f32, 0.07_f32), (1.0, 0.035)] {
        for k in 0..8 {
            let angle = std::f32::consts::TAU * k as f32 / 8.0;
            let r = radius * spec.blur;
            copies.push((r * angle.cos(), r * angle.sin(), share));
        }
    }
    copies
}

/// Draws one glyph run filled with `colour`, with its underline and
/// strikethrough.
pub fn draw_run(
    scene: &mut vello::Scene,
    glyph_run: &parley::GlyphRun<'_, SpanIndex>,
    transform: Affine,
    colour: Color,
) {
    inked_run(scene, glyph_run, transform, colour, None, None);
}

/// Draws the letters of one glyph run that start from `within.0` up to
/// `within.1` along its line, filled with `colour`, with as much of its
/// underline and strikethrough: for one word or letter drawn apart from
/// the rest.
pub fn draw_run_between(
    scene: &mut vello::Scene,
    glyph_run: &parley::GlyphRun<'_, SpanIndex>,
    transform: Affine,
    colour: Color,
    within: (f32, f32),
) {
    inked_run(scene, glyph_run, transform, colour, None, Some(within));
}

/// Draws a line `width` wide in `colour` round the letters of one glyph
/// run that start from `within.0` up to `within.1` along its line.
pub fn outline_run_between(
    scene: &mut vello::Scene,
    glyph_run: &parley::GlyphRun<'_, SpanIndex>,
    transform: Affine,
    colour: Color,
    width: f64,
    within: (f32, f32),
) {
    let line = Stroke::new(width).with_join(Join::Round);
    inked_run(
        scene,
        glyph_run,
        transform,
        colour,
        Some(&line),
        Some(within),
    );
}

/// Draws a line `width` wide in `colour` round the letters of one glyph
/// run, and round its underline and strikethrough.
pub fn outline_run(
    scene: &mut vello::Scene,
    glyph_run: &parley::GlyphRun<'_, SpanIndex>,
    transform: Affine,
    colour: Color,
    width: f64,
) {
    let line = Stroke::new(width).with_join(Join::Round);
    inked_run(scene, glyph_run, transform, colour, Some(&line), None);
}

/// Draws one glyph run in `colour`: filled, or as `line` round it. With
/// `within`, only the letters that start from its first place up to its
/// second along the line, and as much of what is drawn under or through
/// them.
fn inked_run(
    scene: &mut vello::Scene,
    glyph_run: &parley::GlyphRun<'_, SpanIndex>,
    transform: Affine,
    colour: Color,
    line: Option<&Stroke>,
    within: Option<(f32, f32)>,
) {
    let run = glyph_run.run();
    let font_size = f64::from(run.font_size());
    let coords: Vec<i16> = run
        .normalized_coords()
        .iter()
        .map(|c| c.to_bits())
        .collect();
    let synthesis = run.synthesis();
    let skew = synthesis
        .skew()
        .map(|angle| Affine::skew(f64::from(angle.to_radians().tan()), 0.0));
    let embolden = if synthesis.embolden() {
        vello::FontEmbolden::new(Diagonal2::new(font_size * EMBOLDEN, font_size * EMBOLDEN))
    } else {
        vello::FontEmbolden::default()
    };
    let glyphs_drawn = scene
        .draw_glyphs(run.font())
        .font_size(run.font_size())
        .normalized_coords(&coords)
        .transform(transform)
        .glyph_transform(skew)
        .font_embolden(embolden)
        .brush(colour)
        .hint(false);
    let glyphs = positioned_glyphs(glyph_run, within).into_iter();
    match line {
        Some(line) => glyphs_drawn.draw(line, glyphs),
        None => glyphs_drawn.draw(Fill::NonZero, glyphs),
    }
    for rect in decorations(glyph_run) {
        let rect = match within {
            Some((from, to)) => rect.intersect(Rect::new(
                f64::from(from),
                f64::NEG_INFINITY,
                f64::from(to),
                f64::INFINITY,
            )),
            None => rect,
        };
        if rect.width() <= 0.0 {
            continue;
        }
        match line {
            Some(line) => scene.stroke(line, transform, colour, None, &rect),
            None => scene.fill(Fill::NonZero, transform, colour, None, &rect),
        }
    }
}

/// The outlines of one glyph run's letters, with its underline and
/// strikethrough, where the layout puts them: for letters drawn as shapes
/// rather than as text. `None` if the font can't be read.
#[must_use]
pub fn run_path(glyph_run: &parley::GlyphRun<'_, SpanIndex>) -> Option<BezPath> {
    use skrifa::MetadataProvider as _;
    let run = glyph_run.run();
    let font = run.font();
    let face = skrifa::FontRef::from_index(font.data.as_ref(), font.index).ok()?;
    let coords: Vec<skrifa::instance::NormalizedCoord> = run
        .normalized_coords()
        .iter()
        .map(|c| skrifa::instance::NormalizedCoord::from_bits(c.to_bits()))
        .collect();
    let outlines = face.outline_glyphs();
    let size = skrifa::instance::Size::new(run.font_size());
    let slant = run
        .synthesis()
        .skew()
        .map_or(0.0, |angle| f64::from(angle.to_radians().tan()));
    let mut path = BezPath::new();
    for glyph in positioned_glyphs(glyph_run, None) {
        let Some(outline) = outlines.get(skrifa::GlyphId::new(glyph.id)) else {
            continue;
        };
        let mut pen = Letter {
            path: &mut path,
            x: f64::from(glyph.x),
            y: f64::from(glyph.y),
            slant,
        };
        let settings = skrifa::outline::DrawSettings::unhinted(size, coords.as_slice());
        // A glyph that can't be outlined is left out.
        let _ = outline.draw(settings, &mut pen);
    }
    for rect in decorations(glyph_run) {
        path.extend(rect.path_elements(0.1));
    }
    Some(path)
}

/// Writes one glyph's outline into a path at its place in the layout. A
/// font's outlines run up the page, and a layout runs down it.
struct Letter<'a> {
    path: &'a mut BezPath,
    x: f64,
    y: f64,
    /// How far a point leans across for each unit it is above the
    /// baseline, for a slanted face made from an upright one.
    slant: f64,
}

impl Letter<'_> {
    fn at(&self, x: f32, y: f32) -> Point {
        let (x, y) = (f64::from(x), f64::from(y));
        Point::new(self.x + x - self.slant * y, self.y - y)
    }
}

impl skrifa::outline::OutlinePen for Letter<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.path.move_to(self.at(x, y));
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.path.line_to(self.at(x, y));
    }

    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        self.path.quad_to(self.at(cx0, cy0), self.at(x, y));
    }

    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.path
            .curve_to(self.at(cx0, cy0), self.at(cx1, cy1), self.at(x, y));
    }

    fn close(&mut self) {
        self.path.close_path();
    }
}

/// A glyph run's glyphs at their places in the layout: with `within`,
/// only those that start from its first place up to its second.
fn positioned_glyphs(
    glyph_run: &parley::GlyphRun<'_, SpanIndex>,
    within: Option<(f32, f32)>,
) -> Vec<vello::Glyph> {
    let mut pen_x = glyph_run.offset();
    let baseline = glyph_run.baseline();
    glyph_run
        .glyphs()
        .filter_map(|glyph| {
            let positioned = vello::Glyph {
                id: glyph.id,
                x: pen_x + glyph.x,
                y: baseline - glyph.y,
            };
            // A little slack, for places that were added up another way.
            let wanted = within.is_none_or(|(from, to)| pen_x >= from - 0.01 && pen_x < to - 0.01);
            pen_x += glyph.advance;
            wanted.then_some(positioned)
        })
        .collect()
}

/// A glyph run's underline and strikethrough, if it has them.
fn decorations(glyph_run: &parley::GlyphRun<'_, SpanIndex>) -> Vec<Rect> {
    let metrics = glyph_run.run().font_metrics();
    let style = glyph_run.style();
    let x0 = f64::from(glyph_run.offset());
    let x1 = x0 + f64::from(glyph_run.advance());
    let baseline = f64::from(glyph_run.baseline());
    let mut out = Vec::new();
    if let Some(underline) = &style.underline {
        let offset = underline.offset.unwrap_or(metrics.underline_offset);
        let size = underline.size.unwrap_or(metrics.underline_size).max(1.0);
        out.push(decoration(x0, x1, baseline, offset, size));
    }
    if let Some(strike) = &style.strikethrough {
        let offset = strike.offset.unwrap_or(metrics.strikethrough_offset);
        let size = strike.size.unwrap_or(metrics.strikethrough_size).max(1.0);
        out.push(decoration(x0, x1, baseline, offset, size));
    }
    out
}

/// A decoration line: `offset` above the baseline (font units are y-up),
/// `size` thick.
fn decoration(x0: f64, x1: f64, baseline: f64, offset: f32, size: f32) -> Rect {
    let top = baseline - f64::from(offset);
    Rect::new(x0, top, x1, top + f64::from(size))
}

#[cfg(test)]
mod tests {
    #[test]
    fn bold_always_shows() {
        use super::bold_weight;
        assert_eq!(bold_weight(400), 700);
        assert_eq!(bold_weight(300), 700);
        assert_eq!(bold_weight(600), 800);
        assert_eq!(bold_weight(700), 900);
        assert_eq!(bold_weight(900), 1000);
    }

    use super::*;
    use crate::slide::{Chord as SlideChord, Span, TextLine};

    /// A theme's shadow is a fraction of the font size, so it scales with
    /// the text: on a small preview, a 4K output, and text fitted smaller.
    /// (It was once moved in output pixels after scaling, so previews drew
    /// it several times too far from the letters.)
    #[test]
    fn a_theme_shadow_scales_with_the_text() {
        let style = SlideStyle {
            shadow: Some(ShadowStyle {
                x: 0.125,
                y: 0.125,
                blur: 0.0,
                colour: Rgba::BLACK,
            }),
            ..SlideStyle::default()
        };
        // 40 layout units of text; layout to pixels at three scales.
        for scale in [0.3, 1.0, 2.0] {
            let place = Affine::scale(scale) * Affine::translate((10.0, 20.0));
            let glyph = place * Point::ZERO;
            let shadows = shadow_places(place, &style, 40.0, 0.0);
            assert_eq!(shadows.len(), 1);
            let moved = (shadows[0].0 * Point::ZERO) - glyph;
            assert!(
                (moved.x - 5.0 * scale).abs() < 1e-9 && (moved.y - 5.0 * scale).abs() < 1e-9,
                "at scale {scale} the shadow moved {moved:?}"
            );
        }
    }

    const LYRIC: &str = "Amazing grace, how sweet the sound\nThat saved a wretch like me\nI once was lost, but now am found\nWas blind, but now I see";

    /// The public-domain test font, so layouts do not depend on what the
    /// machine has installed.
    const TUFFY: &[u8] = include_bytes!("../tests/fonts/Tuffy.ttf");

    fn layout_with_tuffy() -> TextLayout {
        let mut text = TextLayout::new();
        assert_eq!(text.register_font(TUFFY.to_vec()), ["Tuffy"]);
        text
    }

    fn tuffy(slide: Slide) -> Slide {
        Slide {
            style: SlideStyle {
                font_family: "Tuffy".into(),
                ..slide.style
            },
            ..slide
        }
    }

    /// Lays out on every aspect ratio we care about.
    #[test]
    fn text_stays_inside_the_box_on_every_aspect() {
        let mut text = layout_with_tuffy();
        let slide = tuffy(Slide::from_text(LYRIC));
        for (w, h) in [(1920, 1080), (1024, 768), (3840, 1080), (1080, 1920)] {
            let laid_out = text.lay_out(&slide, w, h);
            let bounds = laid_out.bounds().expect("Tuffy is registered");
            let (w, h) = (w as f32, h as f32);
            let margin_x = w * (1.0 - slide.style.box_width) / 2.0 - 1.0;
            let margin_y = h * (1.0 - slide.style.box_height) / 2.0 - 1.0;
            assert!(bounds.x0 >= margin_x, "{w}x{h}: left {bounds:?}");
            assert!(bounds.x1 <= w - margin_x, "{w}x{h}: right {bounds:?}");
            assert!(bounds.y0 >= margin_y, "{w}x{h}: top {bounds:?}");
            assert!(bounds.y1 <= h - margin_y, "{w}x{h}: bottom {bounds:?}");
            // Centred both ways, to within a pixel or two.
            assert!(
                (f32::midpoint(bounds.x0, bounds.x1) - w / 2.0).abs() < 2.0,
                "{w}x{h}: {bounds:?}"
            );
            assert!(
                (f32::midpoint(bounds.y0, bounds.y1) - h / 2.0).abs() < 2.0,
                "{w}x{h}: {bounds:?}"
            );
        }
    }

    #[test]
    fn too_much_text_is_shrunk_to_fit() {
        let mut text = layout_with_tuffy();
        let slide = tuffy(Slide::from_text(&[LYRIC; 4].join("\n")));
        let laid_out = text.lay_out(&slide, 1920, 1080);
        assert!(laid_out.font_size() < slide.style.font_size * 1080.0);
        let bounds = laid_out.bounds().unwrap();
        assert!(bounds.height() <= 1080.0 * slide.style.box_height + 1.0);
    }

    #[test]
    fn empty_slide_has_no_bounds() {
        let mut text = layout_with_tuffy();
        assert!(text.lay_out(&Slide::default(), 640, 360).bounds().is_none());
    }

    fn line(spans: Vec<Span>) -> TextLine {
        TextLine {
            spans,
            chords: Vec::new(),
        }
    }

    fn span(text: &str, edit: impl FnOnce(&mut SpanStyle)) -> Span {
        let mut span = Span::plain(text);
        edit(&mut span.style);
        span
    }

    #[test]
    fn each_span_keeps_its_formatting() {
        let mut text = layout_with_tuffy();
        let mut slide = tuffy(Slide::default());
        // Tuffy is a single weight-500 face, so a black placeholder is
        // drawn with faux bold.
        slide.style.font_weight = 900;
        slide.primary.lines = vec![line(vec![
            Span::plain("Be Thou my "),
            span("vision", |s| s.size = 1.5),
            Span::plain(" O "),
            span("Lord", |s| {
                s.italic = Some(true);
                s.bold = Some(false);
            }),
        ])];
        let laid_out = text.lay_out(&slide, 1920, 1080);
        let runs = laid_out.runs();
        let texts: Vec<_> = runs.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(texts, ["Be Thou my ", "vision", " O ", "Lord"]);
        let base = runs[0].font_size;
        assert!((runs[1].font_size / base - 1.5).abs() < 0.01);
        // Runs follow each other along one baseline.
        for pair in runs.windows(2) {
            assert!((pair[0].x1 - pair[1].x0).abs() < 0.5, "{pair:?}");
            assert!((pair[0].baseline - pair[1].baseline).abs() < 0.5);
        }
        // Tuffy has no italic or bold face, so both are synthesised.
        assert!(runs[3].faux_italic);
        assert!(!runs[3].faux_bold, "marked not bold");
        assert!(runs[0].faux_bold, "the placeholder is black");
        assert!(!runs[0].faux_italic);
        assert_eq!(runs[3].style.as_ref().unwrap().italic, Some(true));
    }

    #[test]
    fn superscript_is_raised_and_smaller_and_subscript_lowered() {
        let mut text = layout_with_tuffy();
        let mut slide = tuffy(Slide::default());
        slide.primary.lines = vec![line(vec![
            Span::plain("Psalm 119"),
            span("a", |s| s.script = Script::Super),
            Span::plain(" H"),
            span("2", |s| s.script = Script::Sub),
            Span::plain("O"),
        ])];
        let runs = text.lay_out(&slide, 1920, 1080).runs();
        let base = &runs[0];
        let sup = runs.iter().find(|r| r.text == "a").unwrap();
        let sub = runs.iter().find(|r| r.text == "2").unwrap();
        assert!(sup.baseline < base.baseline - 1.0, "{sup:?} vs {base:?}");
        assert!(sub.baseline > base.baseline + 1.0, "{sub:?} vs {base:?}");
        assert!((sup.font_size / base.font_size - SCRIPT_SIZE).abs() < 0.01);
    }

    #[test]
    fn a_missing_font_falls_back_to_the_placeholder() {
        let mut text = layout_with_tuffy();
        let mut slide = tuffy(Slide::default());
        slide.primary.lines = vec![line(vec![span("Grace", |s| {
            s.font = Some("No Such Font Anywhere".into());
        })])];
        let laid_out = text.lay_out(&slide, 640, 360);
        assert!(laid_out.bounds().is_some(), "text must still render");
        let runs = laid_out.runs();
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].text, "Grace");
    }

    #[test]
    fn the_second_language_sits_under_the_first_and_is_smaller() {
        let mut text = layout_with_tuffy();
        let mut slide = tuffy(Slide::from_text("Amazing grace, how sweet the sound"));
        slide.secondary = Some(TextBlock::plain("Sublime gracia del Señor"));
        for (w, h) in [(1920, 1080), (1024, 768), (3840, 1080)] {
            let laid_out = text.lay_out(&slide, w, h);
            let primary = laid_out.block_bounds(BlockKind::Primary).unwrap();
            let secondary = laid_out.block_bounds(BlockKind::Secondary).unwrap();
            assert!(
                secondary.y0 > primary.y1,
                "{w}x{h}: {primary:?} {secondary:?}"
            );
            let all = laid_out.bounds().unwrap();
            assert!(
                (f32::midpoint(all.y0, all.y1) - h as f32 / 2.0).abs() < 2.0,
                "{w}x{h}: both blocks are centred together: {all:?}"
            );
            let runs = laid_out.runs();
            let main = runs.iter().find(|r| r.block == BlockKind::Primary).unwrap();
            let second = runs
                .iter()
                .find(|r| r.block == BlockKind::Secondary)
                .unwrap();
            assert!((second.font_size / main.font_size - slide.style.secondary.size).abs() < 0.01);
            assert!(second.faux_italic, "the second language is italic");
        }
    }

    fn with_chords(display: ChordDisplay) -> Slide {
        let mut slide = tuffy(Slide::default());
        slide.chords = display;
        slide.primary.lines = vec![TextLine {
            spans: vec![Span::plain("Amazing grace, how sweet the sound")],
            chords: vec![
                SlideChord {
                    at: 8,
                    name: "G".into(),
                },
                SlideChord {
                    at: 19,
                    name: "C".into(),
                },
                SlideChord {
                    at: 20,
                    name: "Dsus4/F#".into(),
                },
                SlideChord {
                    at: 34,
                    name: "G".into(),
                },
            ],
        }];
        slide
    }

    #[test]
    fn chords_are_hidden_by_default() {
        let mut text = layout_with_tuffy();
        let hidden = text.lay_out(&with_chords(ChordDisplay::Hidden), 1920, 1080);
        assert_eq!(hidden.chords(), []);
        assert_eq!(hidden.bounds(), hidden.ink_bounds());
    }

    #[test]
    fn chords_sit_above_the_character_they_precede() {
        let mut text = layout_with_tuffy();
        let laid_out = text.lay_out(&with_chords(ChordDisplay::Above), 1920, 1080);
        let runs = laid_out.runs();
        let chords = laid_out.chords();
        assert_eq!(chords.len(), 4);
        let lyric = &runs[0];
        // "G" over the "g" of grace: right of the line start, above it.
        let g = &chords[0];
        assert!(g.anchor_x > lyric.x0 + 10.0);
        assert!((g.x - g.anchor_x).abs() < 0.01, "first chord is not moved");
        assert!(g.baseline < lyric.baseline - lyric.font_size * 0.6, "{g:?}");
        assert!((g.line_baseline - lyric.baseline).abs() < 0.5);
        // The last chord is after the last character, at the line's end.
        let end = &chords[3];
        assert!((end.anchor_x - lyric.x1).abs() < 1.0, "{end:?} {lyric:?}");
        // "C" and the long chord one character later would overlap, so the
        // long one is moved right.
        let (c, long) = (&chords[1], &chords[2]);
        assert!(long.anchor_x > c.anchor_x);
        assert!(long.x > long.anchor_x + 1.0, "{c:?} {long:?}");
        // The chords stay inside the output.
        let ink = laid_out.ink_bounds().unwrap();
        assert!(ink.y0 >= 0.0, "{ink:?}");
    }

    #[test]
    fn wrapped_lines_carry_their_chords_down() {
        let mut text = layout_with_tuffy();
        let mut slide = with_chords(ChordDisplay::Above);
        // A narrow box wraps the line; "sound" ends up on a later line.
        slide.style.box_width = 0.3;
        let laid_out = text.lay_out(&slide, 1920, 1080);
        let runs = laid_out.runs();
        assert!(runs.iter().map(|r| r.line).max().unwrap() >= 1);
        let chords = laid_out.chords();
        assert!(chords.last().unwrap().line_baseline > chords[0].line_baseline);
    }
}
