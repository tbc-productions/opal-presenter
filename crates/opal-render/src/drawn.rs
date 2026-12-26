//! Draws a presentation slide that Opal read from the file itself
//! ([`opal_pptx::Drawing`]): its background, shapes, pictures and text,
//! with vello and parley.
//!
//! The slide keeps its own shape on any output: it is drawn as large as
//! fits, in the middle, and nothing of it shows outside its own edges.
//! Everything is laid out in points and placed with one transform, so a
//! slide breaks its lines in the same places at every size.

use std::borrow::Cow;
use std::collections::HashMap;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use opal_pptx::{
    Align, Anchor, Bullet, Drawing, Fill as SlideFill, Frame, Outline, Paragraph, Segment,
    ShapeKind, TextBody,
};
use parley::{
    Alignment, AlignmentOptions, FontFamily, FontStyle, FontWeight, Layout, LineHeight,
    PositionedLayoutItem, StyleProperty,
};
use vello::Scene;
use vello::kurbo::{Affine, BezPath, Rect, Shape as _, Stroke};
use vello::peniko::{Brush, Color, Fill, Gradient, ImageBrush, ImageData};

use crate::slide::Slide;
use crate::text::TextLayout;

/// The file's units (EMUs) in a point.
const POINT: f64 = 12_700.0;

/// The fonts that stand in for common ones where those aren't installed:
/// each has the same letter widths, so lines break in the same places.
const SAME_WIDTHS: &[(&str, &str)] = &[
    ("calibri", "Carlito"),
    ("cambria", "Caladea"),
    ("arial", "Liberation Sans"),
    ("helvetica", "Liberation Sans"),
    ("times new roman", "Liberation Serif"),
    ("courier new", "Liberation Mono"),
];

/// One slide of a presentation that Opal draws itself.
#[derive(Clone)]
pub struct DrawnSlide {
    /// What tells this slide from every other: its file and its place in
    /// it.
    key: u64,
    /// The slide's width and height, in the file's units.
    size: (f64, f64),
    drawing: Arc<Drawing>,
    /// The file's pictures this slide uses, decoded, by part name.
    pictures: Arc<HashMap<String, ImageData>>,
}

impl DrawnSlide {
    /// The slide `drawing` of a presentation whose slides are `size` (in
    /// the file's units), with the pictures it uses by their part names.
    /// `key` must differ for slides that look different: equal keys are
    /// taken as the same picture.
    #[must_use]
    pub fn new(
        key: u64,
        size: (f64, f64),
        drawing: Arc<Drawing>,
        pictures: Arc<HashMap<String, ImageData>>,
    ) -> Self {
        Self {
            key,
            size,
            drawing,
            pictures,
        }
    }
}

impl fmt::Debug for DrawnSlide {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DrawnSlide")
            .field("key", &self.key)
            .field("shapes", &self.drawing.shapes.len())
            .finish_non_exhaustive()
    }
}

impl PartialEq for DrawnSlide {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key
    }
}

impl Eq for DrawnSlide {}

impl Hash for DrawnSlide {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.key.hash(state);
    }
}

/// A presentation read for drawing: a slide for each one its show shows.
#[derive(Debug, Clone, Default)]
pub struct DrawnDeck {
    /// The slides, in order.
    pub slides: Vec<Slide>,
    /// For each slide, what it has that Opal doesn't draw, such as
    /// "chart"; empty for a slide drawn in full.
    pub missing: Vec<Vec<String>>,
    /// The slides' width over their height.
    pub aspect: f64,
}

/// Reads the presentation file at `path` into slides to draw. `key` must
/// change when the file does (its hash does): with the path, it tells
/// this file's slides from every other's. `None` for a file that is missing or isn't a
/// `.pptx` file.
#[must_use]
pub fn deck(path: &std::path::Path, key: u64) -> Option<DrawnDeck> {
    let deck = opal_pptx::Presentation::drawings(path)?;
    let mut wanted: Vec<String> = deck.slides.iter().flat_map(picture_parts).collect();
    wanted.sort_unstable();
    wanted.dedup();
    let pictures: HashMap<String, ImageData> = opal_pptx::parts(path, &wanted)
        .into_iter()
        .filter_map(|(part, bytes)| Some((part, crate::theme::decode_image(&bytes)?)))
        .collect();
    let pictures = Arc::new(pictures);
    let mut out = DrawnDeck {
        aspect: if deck.size.1 > 0.0 {
            deck.size.0 / deck.size.1
        } else {
            16.0 / 9.0
        },
        ..DrawnDeck::default()
    };
    for (index, drawing) in deck.slides.into_iter().enumerate() {
        let mut missing: Vec<String> = drawing.unknown.iter().cloned().collect();
        // A picture in a format Opal doesn't decode (a metafile, say).
        if picture_parts(&drawing).any(|part| !pictures.contains_key(&part)) {
            missing.push("picture".to_owned());
        }
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        (key, path, index).hash(&mut hasher);
        out.slides.push(Slide {
            drawn: Some(DrawnSlide::new(
                hasher.finish(),
                deck.size,
                Arc::new(drawing),
                Arc::clone(&pictures),
            )),
            ..Slide::default()
        });
        out.missing.push(missing);
    }
    Some(out)
}

/// The parts holding the pictures `drawing` uses.
fn picture_parts(drawing: &Drawing) -> impl Iterator<Item = String> + '_ {
    let background = match &drawing.background {
        Some(SlideFill::Picture { part, .. }) => Some(part.clone()),
        _ => None,
    };
    let shapes = drawing.shapes.iter().filter_map(|shape| match &shape.kind {
        ShapeKind::Picture { part, .. }
        | ShapeKind::Geometry {
            fill: Some(SlideFill::Picture { part, .. }),
            ..
        } => Some(part.clone()),
        ShapeKind::Geometry { .. } => None,
    });
    background.into_iter().chain(shapes)
}

fn colour(rgba: opal_pptx::Rgba) -> Color {
    Color::from_rgba8(rgba[0], rgba[1], rgba[2], rgba[3])
}

/// Draws `slide` for an output of `width` by `height` pixels.
pub(crate) fn scene(text: &mut TextLayout, slide: &DrawnSlide, width: u32, height: u32) -> Scene {
    let mut scene = Scene::new();
    let (slide_width, slide_height) = (slide.size.0 / POINT, slide.size.1 / POINT);
    if slide_width <= 0.0 || slide_height <= 0.0 {
        return scene;
    }
    let (width, height) = (f64::from(width), f64::from(height));
    let scale = (width / slide_width).min(height / slide_height);
    let onto = Affine::translate((
        (width - slide_width * scale) / 2.0,
        (height - slide_height * scale) / 2.0,
    )) * Affine::scale(scale);
    let page = Rect::new(0.0, 0.0, slide_width, slide_height);
    scene.push_clip_layer(Fill::NonZero, onto, &page);
    let mut painter = Painter {
        scene: &mut scene,
        text,
        pictures: &slide.pictures,
    };
    let white = SlideFill::Solid([255, 255, 255, 255]);
    painter.fill(
        slide.drawing.background.as_ref().unwrap_or(&white),
        onto,
        &page.to_path(0.1),
        page,
    );
    for shape in &slide.drawing.shapes {
        let frame = in_points(shape.frame);
        let own = Rect::new(0.0, 0.0, frame.width, frame.height);
        match &shape.kind {
            ShapeKind::Picture { part, crop } => {
                painter.picture(part, *crop, onto * placed(frame, true), own, None);
            }
            ShapeKind::Geometry {
                outlines,
                fill,
                line,
                text,
            } => {
                let at = onto * placed(frame, true);
                let (filled, stroked) = paths(outlines);
                if let Some(fill) = fill {
                    painter.fill(fill, at, &filled, own);
                }
                if let Some(line) = line.filter(|line| line.width > 0.0) {
                    painter.scene.stroke(
                        &Stroke::new(line.width / POINT),
                        at,
                        colour(line.colour),
                        None,
                        &stroked,
                    );
                }
                if let Some(text) = text {
                    // Text is never mirrored: a shape turned upside down
                    // by a flip turns its text with it, and that is all.
                    painter.text(text, frame, onto * placed(frame, false));
                }
            }
        }
    }
    scene.pop_layer();
    scene
}

/// A shape's box in points.
fn in_points(frame: Frame) -> Frame {
    Frame {
        x: frame.x / POINT,
        y: frame.y / POINT,
        width: frame.width / POINT,
        height: frame.height / POINT,
        ..frame
    }
}

/// Where a shape's own box (its top left at the origin) goes on the
/// slide: moved, turned about its centre and, when `flips`, mirrored.
fn placed(frame: Frame, flips: bool) -> Affine {
    let half = (frame.width / 2.0, frame.height / 2.0);
    let mirror = if flips {
        Affine::scale_non_uniform(
            if frame.flip_h { -1.0 } else { 1.0 },
            if frame.flip_v { -1.0 } else { 1.0 },
        )
    } else if frame.flip_v {
        Affine::rotate(std::f64::consts::PI)
    } else {
        Affine::IDENTITY
    };
    Affine::translate((frame.x + half.0, frame.y + half.1))
        * Affine::rotate(frame.rotation.to_radians())
        * mirror
        * Affine::translate((-half.0, -half.1))
}

/// A shape's outlines as two paths, in points: what its fill fills, and
/// what its line is drawn along.
fn paths(outlines: &[Outline]) -> (BezPath, BezPath) {
    let mut filled = BezPath::new();
    let mut stroked = BezPath::new();
    for outline in outlines {
        for path in [
            outline.filled.then_some(&mut filled),
            outline.stroked.then_some(&mut stroked),
        ]
        .into_iter()
        .flatten()
        {
            for segment in &outline.segments {
                match *segment {
                    Segment::Move(x, y) => path.move_to((x / POINT, y / POINT)),
                    Segment::Line(x, y) => path.line_to((x / POINT, y / POINT)),
                    Segment::Cubic(points) => {
                        let [ax, ay, bx, by, x, y] = points.map(|point| point / POINT);
                        path.curve_to((ax, ay), (bx, by), (x, y));
                    }
                    Segment::Close => path.close_path(),
                }
            }
        }
    }
    (filled, stroked)
}

/// One paragraph laid out, and where it goes in its text box, in points.
struct Placed {
    layout: Layout<u32>,
    /// The colour of each run, by the index its glyphs carry.
    colours: Vec<Color>,
    x: f64,
    y: f64,
    /// What starts the paragraph, and how far left of it that sits.
    bullet: Option<(Layout<u32>, f64)>,
}

struct Painter<'a> {
    scene: &'a mut Scene,
    text: &'a mut TextLayout,
    pictures: &'a HashMap<String, ImageData>,
}

impl Painter<'_> {
    /// Fills `path` (in a box `bounds`, placed by `at`) with `fill`.
    fn fill(&mut self, fill: &SlideFill, at: Affine, path: &BezPath, bounds: Rect) {
        let brush = match fill {
            SlideFill::Solid(rgba) => Brush::Solid(colour(*rgba)),
            SlideFill::Gradient {
                stops,
                angle,
                radial,
            } => {
                #[allow(clippy::cast_possible_truncation)]
                let stops: Vec<(f32, Color)> = stops
                    .iter()
                    .map(|(at, rgba)| (*at as f32, colour(*rgba)))
                    .collect();
                let centre = bounds.center();
                let gradient = if *radial {
                    #[allow(clippy::cast_possible_truncation)]
                    let radius = (bounds.width().hypot(bounds.height()) / 2.0) as f32;
                    Gradient::new_radial(centre, radius)
                } else {
                    // From edge to edge of the box, along the angle.
                    let (sin, cos) = angle.to_radians().sin_cos();
                    let reach =
                        f64::midpoint(bounds.width() * cos.abs(), bounds.height() * sin.abs());
                    Gradient::new_linear(
                        (centre.x - cos * reach, centre.y - sin * reach),
                        (centre.x + cos * reach, centre.y + sin * reach),
                    )
                };
                Brush::Gradient(gradient.with_stops(stops.as_slice()))
            }
            SlideFill::Picture { part, crop } => {
                self.picture(part, *crop, at, bounds, Some(path));
                return;
            }
        };
        self.scene.fill(Fill::NonZero, at, &brush, None, path);
    }

    /// Draws the picture in `part`, less `crop` from its edges, stretched
    /// over `bounds` and showing only inside `within` (or `bounds`).
    fn picture(
        &mut self,
        part: &str,
        crop: [f64; 4],
        at: Affine,
        bounds: Rect,
        within: Option<&BezPath>,
    ) {
        let Some(image) = self.pictures.get(part) else {
            return;
        };
        let (width, height) = (f64::from(image.width), f64::from(image.height));
        let [left, top, right, bottom] = crop;
        let shown = (width * (1.0 - left - right), height * (1.0 - top - bottom));
        if shown.0 <= 0.0 || shown.1 <= 0.0 || bounds.width() <= 0.0 || bounds.height() <= 0.0 {
            return;
        }
        let stretch = at
            * Affine::translate((bounds.x0, bounds.y0))
            * Affine::scale_non_uniform(bounds.width() / shown.0, bounds.height() / shown.1)
            * Affine::translate((-width * left, -height * top));
        match within {
            Some(path) => self.scene.push_clip_layer(Fill::NonZero, at, path),
            None => self.scene.push_clip_layer(Fill::NonZero, at, &bounds),
        }
        self.scene
            .draw_image(&ImageBrush::new(image.clone()), stretch);
        self.scene.pop_layer();
    }

    /// Draws a shape's text. `at` places the shape's own box, unmirrored.
    #[allow(clippy::cast_possible_truncation)]
    fn text(&mut self, body: &TextBody, frame: Frame, at: Affine) {
        let [left, top, right, bottom] = body.insets.map(|inset| inset / POINT);
        let inner = (
            (frame.width - left - right).max(1.0),
            (frame.height - top - bottom).max(0.0),
        );
        let mut placed = Vec::with_capacity(body.paragraphs.len());
        let mut y = 0.0;
        for (index, paragraph) in body.paragraphs.iter().enumerate() {
            if index > 0 {
                y += paragraph.space_before * body.scale;
            }
            let margin = paragraph.margin / POINT;
            let room = (inner.0 - margin).max(1.0);
            let (mut layout, colours) = self.paragraph(paragraph, body);
            layout.break_all_lines(body.wrap.then_some(room as f32));
            layout.align(
                match paragraph.align {
                    Align::Left => Alignment::Left,
                    Align::Centre => Alignment::Center,
                    Align::Right => Alignment::Right,
                    Align::Justify => Alignment::Justify,
                },
                AlignmentOptions::default(),
            );
            // Unwrapped text has no width to be set across: it is placed
            // whole, by its own.
            let slack = if body.wrap {
                0.0
            } else {
                (room - f64::from(layout.width()))
                    * match paragraph.align {
                        Align::Left | Align::Justify => 0.0,
                        Align::Centre => 0.5,
                        Align::Right => 1.0,
                    }
            };
            let bullet = paragraph.bullet.as_ref().map(|bullet| {
                let mark = match bullet {
                    Bullet::Mark(mark) => mark.clone(),
                    Bullet::Number(number) => format!("{number}."),
                };
                (
                    self.bullet(&mark, paragraph, body),
                    -paragraph.indent / POINT,
                )
            });
            let height = f64::from(layout.height());
            placed.push(Placed {
                layout,
                colours,
                x: margin + slack,
                y,
                bullet,
            });
            y += height;
        }
        let down = top
            + match body.anchor {
                Anchor::Top => 0.0,
                Anchor::Middle => (inner.1 - y) / 2.0,
                Anchor::Bottom => inner.1 - y,
            };
        for paragraph in &placed {
            let place = at * Affine::translate((left + paragraph.x, down + paragraph.y));
            draw_layout(self.scene, &paragraph.layout, place, &paragraph.colours);
            if let Some((bullet, hang)) = &paragraph.bullet {
                // On the first line's baseline, hung to its left.
                let drop = first_baseline(&paragraph.layout) - first_baseline(bullet);
                let place = place * Affine::translate((-hang, f64::from(drop)));
                let colour = paragraph.colours.first().copied().unwrap_or(Color::BLACK);
                draw_layout(self.scene, bullet, place, &[colour]);
            }
        }
    }

    /// Lays out one paragraph's runs, in points, before its lines are
    /// broken; with each run's colour.
    #[allow(clippy::cast_possible_truncation)]
    fn paragraph(&mut self, paragraph: &Paragraph, body: &TextBody) -> (Layout<u32>, Vec<Color>) {
        let mut words = String::new();
        let mut ranges = Vec::with_capacity(paragraph.runs.len());
        for run in &paragraph.runs {
            let from = words.len();
            // A vertical tab is how some files keep a line break.
            words.push_str(&run.text.replace('\u{b}', "\n"));
            ranges.push(from..words.len());
        }
        // An empty paragraph is still a line tall.
        if words.is_empty() {
            words.push(' ');
        }
        let spacing = (paragraph.line_spacing * (1.0 - body.line_reduction)) as f32;
        let (font_cx, layout_cx, fonts) = self.text.parts();
        let mut builder = layout_cx.ranged_builder(font_cx, &words, 1.0, false);
        builder.push_default(StyleProperty::Brush(0));
        builder.push_default(StyleProperty::FontSize(
            (paragraph.size * body.scale) as f32,
        ));
        builder.push_default(StyleProperty::LineHeight(LineHeight::MetricsRelative(
            spacing,
        )));
        builder.push_default(StyleProperty::FontFamily(FontFamily::List(Cow::Owned(
            fonts.families("", None),
        ))));
        let mut colours = Vec::with_capacity(paragraph.runs.len().max(1));
        for (run, range) in paragraph.runs.iter().zip(ranges) {
            let range = || range.clone();
            let index = u32::try_from(colours.len()).unwrap_or(0);
            colours.push(colour(run.colour));
            builder.push(StyleProperty::Brush(index), range());
            builder.push(
                StyleProperty::FontSize((run.size * body.scale) as f32),
                range(),
            );
            if let Some(font) = &run.font {
                builder.push(
                    StyleProperty::FontFamily(FontFamily::List(Cow::Owned(
                        fonts.families(&font_list(font), None),
                    ))),
                    range(),
                );
            }
            if run.bold {
                builder.push(StyleProperty::FontWeight(FontWeight::BOLD), range());
            }
            if run.italic {
                builder.push(StyleProperty::FontStyle(FontStyle::Italic), range());
            }
            if run.underline {
                builder.push(StyleProperty::Underline(true), range());
            }
        }
        if colours.is_empty() {
            colours.push(Color::BLACK);
        }
        (builder.build(&words), colours)
    }

    /// Lays out a paragraph's bullet, in the look of its first run.
    #[allow(clippy::cast_possible_truncation)]
    fn bullet(&mut self, mark: &str, paragraph: &Paragraph, body: &TextBody) -> Layout<u32> {
        let first = paragraph.runs.first();
        let size = first.map_or(paragraph.size, |run| run.size) * body.scale;
        let (font_cx, layout_cx, fonts) = self.text.parts();
        let mut builder = layout_cx.ranged_builder(font_cx, mark, 1.0, false);
        builder.push_default(StyleProperty::Brush(0));
        builder.push_default(StyleProperty::FontSize(size as f32));
        builder.push_default(StyleProperty::LineHeight(LineHeight::MetricsRelative(1.0)));
        let font = first.and_then(|run| run.font.as_deref()).unwrap_or("");
        builder.push_default(StyleProperty::FontFamily(FontFamily::List(Cow::Owned(
            fonts.families(&font_list(font), None),
        ))));
        let mut layout = builder.build(mark);
        layout.break_all_lines(None);
        layout
    }
}

/// The family list for a font the file names: the font itself, then the
/// one with the same widths that stands in for it where it isn't
/// installed.
fn font_list(font: &str) -> String {
    let name = font.replace(['"', ','], " ");
    let name = name.trim();
    if name.is_empty() {
        return String::new();
    }
    let lower = name.to_lowercase();
    match SAME_WIDTHS.iter().find(|(from, _)| *from == lower) {
        Some((_, stand_in)) => format!("\"{name}\", \"{stand_in}\""),
        None => format!("\"{name}\""),
    }
}

/// How far down a layout its first line's baseline is.
fn first_baseline(layout: &Layout<u32>) -> f32 {
    layout
        .lines()
        .next()
        .map_or(0.0, |line| line.metrics().baseline)
}

/// Draws a layout's glyphs, each run in the colour its index names.
fn draw_layout(scene: &mut Scene, layout: &Layout<u32>, at: Affine, colours: &[Color]) {
    for line in layout.lines() {
        for item in line.items() {
            let PositionedLayoutItem::GlyphRun(run) = item else {
                continue;
            };
            let colour = colours
                .get(run.style().brush as usize)
                .or(colours.first())
                .copied()
                .unwrap_or(Color::BLACK);
            crate::text::draw_run(scene, &run, at, colour);
        }
    }
}
