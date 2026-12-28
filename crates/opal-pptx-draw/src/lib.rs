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
    Align, Anchor, Blend, Bullet, Drawing, EndKind, Fill as SlideFill, Frame, Outline, Paragraph,
    Segment, ShapeKind, TabAlign, TextBody, Turn, Warp,
};
use opal_pptx::{Capitals, EffectKind, PartState, Run, Shadow, Side};
use parley::{
    Alignment, AlignmentOptions, FontFamily, FontStyle, FontWeight, InlineBox, InlineBoxKind,
    Layout, LineHeight, PositionedLayoutItem, StyleProperty, VerticalAlign,
};
use vello::Scene;
use vello::kurbo::Circle;
use vello::kurbo::{
    Affine, BezPath, Cap, Ellipse, Join, PathEl, Point, Rect, Shape as _, Stroke, Vec2,
};
use vello::peniko::{
    BlendMode, Blob, Brush, Color, Compose, Extend, Fill, Gradient, ImageAlphaType, ImageBrush,
    ImageData, ImageFormat, ImageQuality, Mix,
};

mod chart;
mod morph;
mod recolour;

use opal_render::text::TextLayout;
use opal_render::{DrawnSlide, FontScope, Slide};

/// The file's units (EMUs) in a point.
const POINT: f64 = 12_700.0;

/// How large a small capital is drawn, beside a capital.
const SMALL_CAPITAL: f64 = 0.8;

/// How a run of text is inked.
#[derive(Clone)]
struct Ink {
    colour: Color,
    /// The colours that run through its letters in place of `colour`.
    blend: Option<Blend>,
    /// How far it is raised, in points.
    rise: f64,
    /// The highlight behind it.
    behind: Option<Color>,
    /// The shadow it casts: its colour, how far it is softened, and how
    /// far across and down it falls, in points.
    shadow: Option<(Color, f64, Vec2)>,
    /// The line round its letters: its colour, and its width in points.
    outline: Option<(Color, f64)>,
}

impl Ink {
    /// How `run` is inked, in text shrunk by `scale`.
    fn of(run: &Run, scale: f64) -> Self {
        Self {
            colour: colour(run.colour),
            blend: run.blend.clone(),
            rise: run.rise * run.size * scale,
            behind: run.highlight.map(colour),
            shadow: run.shadow.map(|shadow| {
                (
                    colour(shadow.colour),
                    shadow.blur / POINT,
                    Vec2::new(shadow.x / POINT, shadow.y / POINT),
                )
            }),
            outline: run
                .outline
                .map(|(line, width)| (colour(line), width * scale)),
        }
    }

    fn plain(colour: Color) -> Self {
        Self {
            colour,
            blend: None,
            rise: 0.0,
            behind: None,
            shadow: None,
            outline: None,
        }
    }
}

/// How large superscript and subscript are drawn, beside their size.
const RAISED: f64 = 2.0 / 3.0;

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
pub struct Page {
    /// What tells this slide from every other: its file and its place in
    /// it.
    key: u64,
    /// The slide's width and height, in the file's units.
    size: (f64, f64),
    drawing: Arc<Drawing>,
    /// The file's pictures this slide uses, decoded, by part name.
    pictures: Arc<HashMap<String, ImageData>>,
    /// The presentation's own fonts and the ones chosen in place of
    /// others.
    fonts: Arc<DeckFonts>,
    /// The shapes left out, with a hole through the slide where each is:
    /// a video's poster while the video plays behind the slide.
    holes: Vec<usize>,
    /// The step of the slide's animations it is drawn at: 0 is what
    /// starts with the slide, 1 its first click. `None` is the last.
    step: Option<usize>,
    /// How many thousandths of a second into that step it is drawn;
    /// `None` is with the step played out.
    into: Option<u32>,
    /// Where it is in coming in by Morph, while it is.
    morph: Option<morph::Morph>,
}

/// A video or sound on a slide, played by Opal where its picture is.
#[derive(Debug, Clone)]
pub struct SlideMedia {
    /// The part of the file that holds it; empty for one the file links
    /// to.
    pub part: String,
    /// For one the file links to, the link as the file writes it.
    pub link: Option<String>,
    /// How many slides a sound plays for, counting this one.
    pub slides: usize,
    /// Whether it has pictures.
    pub video: bool,
    /// Where it is on the slide: its left, top, width and height as
    /// fractions of the slide's.
    pub place: [f64; 4],
    /// The seconds left off its start and its end.
    pub trim: (f64, f64),
    /// Whether it starts again when it ends.
    pub looped: bool,
    /// How loud it plays, from 0 to 1.
    pub volume: f64,
    /// Which click of the slide's animations starts it: 0 when it starts
    /// with the slide.
    pub click: usize,
    /// The clicks that pause it and carry on with it, in turn: the first
    /// pauses, the next carries on.
    pub pauses: Vec<usize>,
    /// The click that stops it, when one does.
    pub stop: Option<usize>,
    /// Which of the slide's shapes it is, counting from 0.
    pub shape: usize,
    /// The slide to show while a video plays behind it: the same, with a
    /// hole where the video is. `None` for a sound.
    pub playing: Option<Slide>,
    /// The same for each of the slide's builds (see
    /// [`DrawnDeck::builds`]); empty for a sound.
    pub playing_builds: Vec<Slide>,
}

/// The fonts a presentation brings and the ones its item chose.
#[derive(Default)]
pub struct DeckFonts {
    /// What tells this presentation's fonts from every other's.
    scope: FontScope,
    /// The font files saved in the presentation.
    carried: Vec<Vec<u8>>,
    /// What the presentation calls each font it saved, and which of
    /// `carried` are its faces.
    named: Vec<(String, Vec<usize>)>,
    /// The font files its item added.
    added: Vec<Vec<u8>>,
    /// The fonts those files were added for, by name in lower case.
    added_for: std::collections::HashSet<String>,
    /// The font to use in place of another, by that one's name in lower
    /// case.
    replacements: HashMap<String, String>,
}

impl DeckFonts {
    /// Each saved font file with the name the presentation calls it.
    fn named(&self) -> impl Iterator<Item = (&str, &Vec<u8>)> {
        self.named.iter().flat_map(|(name, faces)| {
            faces
                .iter()
                .filter_map(|at| self.carried.get(*at))
                .map(|file| (name.as_str(), file))
        })
    }

    /// The family list for a font the file names: the one chosen in its
    /// place if there is one, else the font itself; then the font with
    /// the same widths that stands in where that isn't installed.
    fn list(&self, font: &str) -> String {
        let name = font.replace(['"', ','], " ");
        let name = name.trim();
        if name.is_empty() {
            return String::new();
        }
        let name = self
            .replacements
            .get(&name.to_lowercase())
            .map_or(name, |replacement| replacement.trim());
        match stand_in(name) {
            Some(stand_in) => format!("\"{name}\", \"{stand_in}\""),
            None => format!("\"{name}\""),
        }
    }
}

/// The font with the same letter widths as `font`, where there is one.
fn stand_in(font: &str) -> Option<&'static str> {
    let lower = font.trim().to_lowercase();
    SAME_WIDTHS
        .iter()
        .find(|(from, _)| *from == lower)
        .map(|(_, stand_in)| *stand_in)
}

/// What an item says about its presentation's fonts.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct FontChoices {
    /// The font to use in place of another, by that one's name.
    pub replacements: std::collections::BTreeMap<String, String>,
    /// Font files the item added, each with the name of the font the
    /// presentation names that it is for.
    pub files: Vec<(String, Vec<u8>)>,
    /// The links to videos and sounds, as the presentation writes them,
    /// whose files the item keeps: only these play.
    pub links: Vec<String>,
}

/// Where a font a presentation names comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FontSource {
    /// This computer has it, or Opal does.
    Installed,
    /// This font with the same letter widths is used instead.
    StandIn(String),
    /// The presentation carries it.
    InFile,
    /// Its item added the font's file.
    Added,
    /// Its item chose this font instead.
    Replaced(String),
    /// Nothing has it: Opal's own font shows instead.
    Missing,
}

/// A font a presentation names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeckFont {
    /// Its family name, as the file has it.
    pub name: String,
    /// How many slides use it.
    pub slides: usize,
    /// Where it comes from.
    pub source: FontSource,
}

impl Page {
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
            fonts: Arc::default(),
            holes: Vec::new(),
            step: None,
            into: None,
            morph: None,
        }
    }
}

impl fmt::Debug for Page {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Page")
            .field("key", &self.key)
            .field("shapes", &self.drawing.shapes.len())
            .finish_non_exhaustive()
    }
}

impl opal_render::Drawn for Page {
    fn key(&self) -> u64 {
        self.key
    }

    fn scene(&self, text: &mut TextLayout, width: u32, height: u32) -> Scene {
        scene(text, self, width, height)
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
    /// For each slide, the video or sound it plays: one the slide starts
    /// itself before one that waits for a click on it, and a video before
    /// a sound.
    pub media: Vec<Option<SlideMedia>>,
    /// For each slide whose `media` is a video, the sound it plays as
    /// well, if it has one.
    pub sounds: Vec<Option<SlideMedia>>,
    /// For each slide, the other videos and sounds it has, in the file's
    /// order.
    pub others: Vec<Vec<SlideMedia>>,
    /// For each slide, how it looks before each click of its animations:
    /// first as it comes up, then after one click, and so on. After the
    /// last click it is the slide in `slides`. Empty for a slide with
    /// nothing to click through.
    pub builds: Vec<Vec<Slide>>,
    /// The slides' width over their height.
    pub aspect: f64,
    /// Each font the slides name, with how many slides use it, by name.
    pub used: Vec<(String, usize)>,
    /// For each slide, how long each click's effects play, in seconds.
    pub lengths: Vec<Vec<f64>>,
    /// For each slide, how long the animations that start with it play,
    /// in seconds.
    pub openings: Vec<f64>,
    /// For each slide, how many seconds it takes to come in, when it
    /// comes in by Morph.
    pub morphs: Vec<Option<f64>>,
    fonts: Arc<DeckFonts>,
    /// Each slide's page, for drawing it part-way through a click.
    pages: Vec<Page>,
}

impl DrawnDeck {
    /// Slide `index` as it looks `millis` thousandths of a second into
    /// the click after its first `clicks` clicks. `None` when the slide
    /// has no such click.
    #[must_use]
    pub fn moving(&self, index: usize, clicks: usize, millis: u32) -> Option<Slide> {
        self.playing(index, clicks + 1, millis, None)
    }

    /// Slide `index` as it looks `millis` thousandths of a second after
    /// it comes up, while the animations that start with it play. `None`
    /// when it has none that take any time.
    #[must_use]
    pub fn opening(&self, index: usize, millis: u32) -> Option<Slide> {
        self.playing(index, 0, millis, None)
    }

    /// Slide `index` as it looks `millis` thousandths of a second into
    /// coming in by Morph after slide `from`. `None` when it doesn't come
    /// in that way, or has by then.
    #[must_use]
    pub fn morphing(&self, index: usize, from: usize, millis: u32) -> Option<Slide> {
        let seconds = (*self.morphs.get(index)?)?;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let length = (seconds.clamp(0.0, 60.0) * 1000.0) as u32;
        let (page, before) = (self.pages.get(index)?, self.pages.get(from)?);
        if millis >= length || index == from {
            return None;
        }
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        (page.key, "morph", from, millis).hash(&mut hasher);
        Some(Slide {
            drawn: Some(DrawnSlide::new(Arc::new(Page {
                key: hasher.finish(),
                morph: Some(morph::Morph {
                    from: Arc::clone(&before.drawing),
                    at: millis,
                    length,
                }),
                ..page.clone()
            }))),
            ..Slide::default()
        })
    }

    /// Slide `index`, `millis` thousandths of a second into step `step`
    /// of its animations: 0 is what starts with the slide, 1 its first
    /// click. `hole` leaves a hole where that one of the slide's shapes
    /// is, for its video to play behind, and one for each of the slide's
    /// other videos that plays at that step. `None` when the slide has no such step, or nothing
    /// that takes any time starts with it.
    #[must_use]
    pub fn playing(
        &self,
        index: usize,
        step: usize,
        millis: u32,
        hole: Option<usize>,
    ) -> Option<Slide> {
        match step.checked_sub(1) {
            Some(click) => {
                self.lengths.get(index)?.get(click)?;
            }
            None if *self.openings.get(index)? > 0.0 => {}
            None => return None,
        }
        let page = self.pages.get(index)?;
        let holes = hole.map_or_else(Vec::new, |hole| {
            let main = self.media.get(index).and_then(Option::as_ref);
            let others = self.others.get(index).into_iter().flatten();
            holes(hole, step, main.into_iter().chain(others))
        });
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        (page.key, step, millis, &holes).hash(&mut hasher);
        Some(Slide {
            drawn: Some(DrawnSlide::new(Arc::new(Page {
                key: hasher.finish(),
                step: Some(step),
                into: Some(millis),
                holes,
                ..page.clone()
            }))),
            ..Slide::default()
        })
    }
}

impl fmt::Debug for DeckFonts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeckFonts")
            .field("carried", &self.carried.len())
            .field("added", &self.added.len())
            .field("replacements", &self.replacements)
            .finish_non_exhaustive()
    }
}

impl DrawnDeck {
    /// Where each font the slides name comes from on this computer.
    /// Reading the computer's fonts takes a moment.
    #[must_use]
    pub fn fonts(&self) -> Vec<DeckFont> {
        let mut text = TextLayout::new();
        let scope = Some(self.fonts.scope);
        let mut families = |files: &[Vec<u8>]| -> Vec<String> {
            files
                .iter()
                .filter_map(|file| text.embed_font(self.fonts.scope, file.clone()).ok())
                .map(|family| family.to_lowercase())
                .collect()
        };
        let (mut carried, added) = (families(&self.fonts.carried), families(&self.fonts.added));
        // A font saved under another name than the one inside it.
        for (name, file) in self.fonts.named() {
            if text
                .embed_font_as(self.fonts.scope, file.clone(), name)
                .is_ok()
            {
                carried.push(name.to_lowercase());
            }
        }
        self.used
            .iter()
            .map(|(name, slides)| {
                let lower = name.to_lowercase();
                let source = if self.fonts.added_for.contains(&lower) && !added.is_empty() {
                    FontSource::Added
                } else if let Some(other) = self.fonts.replacements.get(&lower) {
                    FontSource::Replaced(other.clone())
                } else if carried.contains(&lower) {
                    FontSource::InFile
                } else if text.has_family(name, scope) {
                    FontSource::Installed
                } else {
                    match stand_in(name) {
                        Some(other) if text.has_family(other, scope) => {
                            FontSource::StandIn(other.to_owned())
                        }
                        _ => FontSource::Missing,
                    }
                };
                DeckFont {
                    name: name.clone(),
                    slides: *slides,
                    source,
                }
            })
            .collect()
    }
}

/// Reads the presentation file at `path` into slides to draw. `key` must
/// change when the file does (its hash does): with the path, it tells
/// this file's slides from every other's. `None` for a file that is missing or isn't a
/// `.pptx` file. `choices` are its item's: the fonts it added and the ones
/// it uses in place of others.
#[must_use]
pub fn deck(path: &std::path::Path, key: u64, choices: &FontChoices) -> Option<DrawnDeck> {
    let mut deck = opal_pptx::Presentation::drawings(path)?;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (key, path, choices).hash(&mut hasher);
    let key = hasher.finish();
    let mut replacements: HashMap<String, String> = choices
        .replacements
        .iter()
        .map(|(from, to)| (from.trim().to_lowercase(), to.clone()))
        .collect();
    let mut added_for = std::collections::HashSet::new();
    for (name, file) in &choices.files {
        // A file whose font has another name serves under its own.
        let families = opal_render::fonts::family_names(file);
        let Some(first) = families.first() else {
            continue;
        };
        let lower = name.trim().to_lowercase();
        if families.iter().any(|family| family.to_lowercase() == lower) {
            replacements.remove(&lower);
        } else {
            replacements.insert(lower.clone(), first.clone());
        }
        added_for.insert(lower);
    }
    let fonts = Arc::new(DeckFonts {
        scope: FontScope(key),
        carried: std::mem::take(&mut deck.fonts.files),
        named: std::mem::take(&mut deck.fonts.named),
        added: choices.files.iter().map(|(_, file)| file.clone()).collect(),
        added_for,
        replacements,
    });
    let used = used_fonts(&deck);
    let pictures = decoded(path, &deck);
    let pictures = Arc::new(pictures);
    let mut out = DrawnDeck {
        aspect: aspect(deck.size),
        used,
        fonts: Arc::clone(&fonts),
        ..DrawnDeck::default()
    };
    for (index, drawing) in deck.slides.into_iter().enumerate() {
        let mut missing: Vec<String> = drawing.unknown.iter().cloned().collect();
        // A picture in a format Opal doesn't decode (a metafile, say).
        if picture_parts(&drawing).any(|part| !pictures.contains_key(&part)) {
            missing.push("picture".to_owned());
        }
        let plain = |holes: Vec<usize>, step: Option<usize>, drawing: &Arc<Drawing>| {
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            (key, path, index, &holes, step).hash(&mut hasher);
            Page {
                key: hasher.finish(),
                size: deck.size,
                drawing: Arc::clone(drawing),
                pictures: Arc::clone(&pictures),
                fonts: Arc::clone(&fonts),
                holes,
                step,
                into: None,
                morph: None,
            }
        };
        let page = |holes, step, drawing: &Arc<Drawing>| Slide {
            drawn: Some(DrawnSlide::new(Arc::new(plain(holes, step, drawing)))),
            ..Slide::default()
        };
        let drawing = Arc::new(drawing);
        let clicks = drawing.timeline.clicks();
        let played = slide_media(&drawing, deck.size, &choices.links);
        // A video or sound that doesn't play.
        for thing in left_out(&drawing, &choices.links) {
            if !missing.iter().any(|known| known == thing) {
                missing.push(thing.to_owned());
            }
        }
        let found = played.map(|found| (Some(found.main), found.sound, found.others));
        let (played, sound, others) = found.unwrap_or_default();
        let (main, others) = (played.map(|(_, media)| media), others);
        let all: Vec<SlideMedia> = main.iter().chain(&others).cloned().collect();
        let holed = |media| {
            holed(media, &all, clicks, |holes, step| {
                page(holes, step, &drawing)
            })
        };
        out.sounds.push(sound);
        out.others.push(others.into_iter().map(holed).collect());
        out.media.push(main.map(holed));
        out.builds.push(
            (0..clicks)
                .map(|played| page(Vec::new(), Some(played), &drawing))
                .collect(),
        );
        out.slides.push(page(Vec::new(), None, &drawing));
        out.lengths.push(drawing.timeline.lengths());
        out.openings.push(drawing.timeline.opening());
        out.morphs.push(drawing.morph);
        out.pages.push(plain(Vec::new(), None, &drawing));
        out.missing.push(missing);
    }
    Some(out)
}

/// The fonts the slides of `deck` use, with how many slides use each.
fn used_fonts<T: FromIterator<(String, usize)>>(deck: &opal_pptx::Deck) -> T {
    let mut used: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    for drawing in &deck.slides {
        for font in drawing.fonts() {
            *used.entry(font).or_default() += 1;
        }
    }
    used.into_iter().collect()
}

/// The width of slides of `size` over their height.
fn aspect(size: (f64, f64)) -> f64 {
    if size.1 > 0.0 {
        size.0 / size.1
    } else {
        16.0 / 9.0
    }
}

/// How many pieces across and down a shape seen in perspective is drawn
/// in.
const FACE_PIECES: usize = 5;

/// The turn that takes the three points `from` to the three points `to`:
/// `None` when the first three are in a line.
fn turn_between(from: [Point; 3], to: [Point; 3]) -> Option<Affine> {
    let (a, b) = (from[1] - from[0], from[2] - from[0]);
    let (c, d) = (to[1] - to[0], to[2] - to[0]);
    let across = a.x * b.y - b.x * a.y;
    if across.abs() < 1e-12 {
        return None;
    }
    // What takes `a` to `c` and `b` to `d`.
    let turn = [
        (c.x * b.y - d.x * a.y) / across,
        (c.y * b.y - d.y * a.y) / across,
        (d.x * a.x - c.x * b.x) / across,
        (d.y * a.x - c.y * b.x) / across,
    ];
    Some(
        Affine::translate(to[0].to_vec2())
            * Affine::new([turn[0], turn[1], turn[2], turn[3], 0.0, 0.0])
            * Affine::translate(-from[0].to_vec2()),
    )
}

/// Whether Opal plays `media`: one the file keeps, one it links to whose
/// file is among `links`, or one it links to as a file on the web. Not a
/// MIDI file, which has no sound of its own.
fn plays(media: &opal_pptx::Media, links: &[String]) -> bool {
    let name = media.link.as_deref().unwrap_or(&media.part);
    !opal_pptx::is_midi(name)
        && media
            .link
            .as_ref()
            .is_none_or(|link| links.contains(link) || opal_pptx::linked_address(link).is_some())
}

/// What the videos and sounds of `drawing` that don't play are: a MIDI
/// sound, a video on a web page, or one whose file isn't with the item.
fn left_out(drawing: &Drawing, links: &[String]) -> Vec<&'static str> {
    let media = drawing.shapes.iter().filter_map(|shape| match &shape.kind {
        ShapeKind::Picture {
            media: Some(media), ..
        } => Some(media),
        _ => None,
    });
    media
        .filter(|media| !plays(media, links))
        .map(|media| {
            let name = media.link.as_deref().unwrap_or(&media.part);
            if opal_pptx::is_midi(name) {
                "MIDI sound"
            } else if media.link.as_deref().is_some_and(opal_pptx::linked_on_web) {
                "online video"
            } else {
                "linked media"
            }
        })
        .collect()
}

impl DrawnDeck {
    /// Every video and sound of every slide.
    pub fn all_media(&self) -> impl Iterator<Item = &SlideMedia> {
        self.media
            .iter()
            .chain(&self.sounds)
            .flatten()
            .chain(self.others.iter().flatten())
    }
}

/// The videos and sounds of one slide.
struct Found {
    /// The one it plays, with which of its shapes it is.
    main: (usize, SlideMedia),
    /// The sound it plays beside a video.
    sound: Option<SlideMedia>,
    /// The rest, in the file's order.
    others: Vec<SlideMedia>,
}

impl SlideMedia {
    /// Whether it plays once `build` of its slide's clicks have played:
    /// its own click has come, and the click that stops it has not.
    #[must_use]
    pub fn plays_at(&self, build: usize) -> bool {
        self.click <= build && self.stop.is_none_or(|stop| build < stop)
    }
}

/// A video with the slide as it is while it plays, whole and before each
/// of its `clicks`: with a hole where the video is, to play behind, and
/// one for each other video among `all` that plays then. A sound as it is.
fn holed(
    mut media: SlideMedia,
    all: &[SlideMedia],
    clicks: usize,
    page: impl Fn(Vec<usize>, Option<usize>) -> Slide,
) -> SlideMedia {
    if media.video {
        let at = |step| holes(media.shape, step, all.iter());
        media.playing = Some(page(at(clicks), None));
        media.playing_builds = (0..clicks)
            .map(|played| page(at(played), Some(played)))
            .collect();
    }
    media
}

/// The shapes a slide has holes for while the video that is its shape
/// `hole` plays, at `step` of its clicks: that one, and each other video
/// among `media` that plays then.
fn holes<'a>(hole: usize, step: usize, media: impl Iterator<Item = &'a SlideMedia>) -> Vec<usize> {
    let mut holes: Vec<usize> = media
        .filter(|media| media.video && media.plays_at(step))
        .map(|media| media.shape)
        .chain([hole])
        .collect();
    holes.sort_unstable();
    holes.dedup();
    holes
}

/// The video or sound `drawing` plays, with which of its shapes it is,
/// the sound it plays beside a video, and its others. One the file only
/// links to counts when its link is among `links`.
fn slide_media(drawing: &Drawing, size: (f64, f64), links: &[String]) -> Option<Found> {
    if size.0 <= 0.0 || size.1 <= 0.0 {
        return None;
    }
    let all = || {
        drawing.shapes.iter().enumerate().filter_map(|(at, shape)| {
            let ShapeKind::Picture {
                media: Some(media), ..
            } = &shape.kind
            else {
                return None;
            };
            plays(media, links).then_some((at, shape.frame, media))
        })
    };
    let played = |(at, frame, media): (usize, opal_pptx::Frame, &opal_pptx::Media)| SlideMedia {
        part: media.part.clone(),
        link: media.link.clone(),
        slides: media.slides,
        video: media.video,
        place: [
            frame.x / size.0,
            frame.y / size.1,
            frame.width / size.0,
            frame.height / size.1,
        ],
        trim: (media.trim_start, media.trim_end),
        looped: media.looped,
        volume: media.volume,
        click: drawing
            .timeline
            .started(&drawing.shapes[at].ids)
            .unwrap_or(0),
        pauses: drawing.timeline.pauses(&drawing.shapes[at].ids),
        stop: drawing.timeline.stopped(&drawing.shapes[at].ids),
        shape: at,
        playing: None,
        playing_builds: Vec::new(),
    };
    // One the slide starts itself comes before one that waits for a click
    // on it, and a video before a sound.
    let main = all().min_by_key(|(.., media)| (media.waits, !media.video))?;
    // Beside a video, the first of the slide's sounds plays too.
    let sound = Some(main.2).filter(|main| main.video).and_then(|_| {
        all()
            .filter(|(.., media)| !media.video)
            .min_by_key(|(.., media)| media.waits)
    });
    // Another that waits for a click on itself plays on the click the
    // slide gives it, after its own.
    let clicked = |at: usize| drawing.timeline.started(&drawing.shapes[at].ids).is_some();
    let others = all()
        .filter(|(at, .., media)| {
            *at != main.0
                && sound.is_none_or(|sound| sound.0 != *at)
                && (!media.waits || clicked(*at))
        })
        .map(played)
        .collect();
    Some(Found {
        main: (main.0, played(main)),
        sound: sound.map(played),
        others,
    })
}

/// The pictures the slides of `deck` use, decoded, by part name; one whose
/// colours the file changes is there again, changed.
fn decoded(path: &std::path::Path, deck: &opal_pptx::Deck) -> HashMap<String, ImageData> {
    let mut wanted: Vec<String> = deck.slides.iter().flat_map(picture_parts).collect();
    wanted.sort_unstable();
    wanted.dedup();
    // Decoding is most of reading a presentation full of photos, so it is
    // shared among this computer's processors.
    let parts = opal_pptx::parts(path, &wanted);
    let workers = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    let share = parts.len().div_ceil(workers.min(8)).max(1);
    let mut pictures: HashMap<String, ImageData> = std::thread::scope(|scope| {
        let decoding: Vec<_> = parts
            .chunks(share)
            .map(|some| {
                scope.spawn(move || {
                    let decode = |(part, bytes): &(String, Vec<u8>)| {
                        Some((part.clone(), opal_render::theme::decode_image(bytes)?))
                    };
                    some.iter().filter_map(decode).collect::<Vec<_>>()
                })
            })
            .collect();
        decoding
            .into_iter()
            .flat_map(|some| some.join().unwrap_or_default())
            .collect()
    });
    let shapes = deck.slides.iter().flat_map(|drawing| &drawing.shapes);
    recolour::keep(&mut pictures, shapes);
    pictures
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
        ShapeKind::Geometry { .. } | ShapeKind::Chart(_) => None,
    });
    background.into_iter().chain(shapes)
}

fn colour(rgba: opal_pptx::Rgba) -> Color {
    Color::from_rgba8(rgba[0], rgba[1], rgba[2], rgba[3])
}

/// Draws `slide` for an output of `width` by `height` pixels.
fn scene(text: &mut TextLayout, slide: &Page, width: u32, height: u32) -> Scene {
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
    text.embed_once(
        slide.fonts.scope,
        slide.fonts.carried.iter().chain(&slide.fonts.added),
        slide.fonts.named(),
    );
    let mut painter = Painter {
        scene: &mut scene,
        text,
        pictures: &slide.pictures,
        fonts: &slide.fonts,
        seen: None,
        lines: None,
    };
    if let Some(morph) = &slide.morph {
        morph::draw(&mut painter, slide, morph, onto, scale, page);
    } else {
        let white = SlideFill::Solid([255, 255, 255, 255]);
        painter.fill(
            slide.drawing.background.as_ref().unwrap_or(&white),
            onto,
            &page.to_path(0.1),
            page,
        );
        for (index, shape) in slide.drawing.shapes.iter().enumerate() {
            one(&mut painter, slide, (index, shape), onto, scale, page);
        }
    }
    scene.pop_layer();
    scene
}

/// Draws one shape of `slide`, the one at `index`, as the slide's step
/// has it: `onto` places the slide on the output, whose pixels are `scale`
/// to a point, and `page` is the slide's box.
fn one(
    painter: &mut Painter<'_>,
    slide: &Page,
    (index, shape): (usize, &opal_pptx::Shape),
    onto: Affine,
    scale: f64,
    page: Rect,
) {
    let frame = in_points(shape.frame);
    let own = Rect::new(0.0, 0.0, frame.width, frame.height);
    if slide.holes.contains(&index) {
        // Cut through everything drawn so far, so what plays behind
        // the slide shows here; later shapes still go over it.
        let at = onto * placed(frame, true);
        painter.scene.push_layer(
            Fill::NonZero,
            BlendMode::new(Mix::Normal, Compose::DestOut),
            1.0,
            at,
            &own,
        );
        painter
            .scene
            .fill(Fill::NonZero, at, Color::BLACK, None, &own);
        painter.scene.pop_layer();
        return;
    }
    // What an animation has yet to bring in, or has taken out, is
    // left off.
    let paragraphs = match &shape.kind {
        ShapeKind::Geometry {
            text: Some(text), ..
        } => text.paragraphs.len(),
        _ => 0,
    };
    let timeline = &slide.drawing.timeline;
    let animated = !timeline.is_empty() && !shape.ids.is_empty();
    if animated {
        // Part-way through a step, or with it played out.
        let seconds = slide
            .into
            .map_or(f64::INFINITY, |millis| f64::from(millis) / 1000.0);
        let moving = timeline.at(slide.step, seconds, &shape.ids, paragraphs);
        let within = onto.transform_rect_bbox(page);
        painter.moving(shape, frame, onto, scale, &moving, within);
        return;
    }
    painter.shape(shape, frame, onto, scale);
}

/// `shape` in the colours an emphasis has changed it to, or is changing
/// it to; `None` when none has.
fn tinted(shape: &opal_pptx::Shape, changed: &opal_pptx::Changed) -> Option<opal_pptx::Shape> {
    if [changed.fill, changed.line, changed.text]
        .iter()
        .all(Option::is_none)
        && [changed.fill_by, changed.line_by, changed.text_by]
            .iter()
            .all(Option::is_none)
    {
        return None;
    }
    let mix = |from: opal_pptx::Rgba, (to, much): (opal_pptx::Rgba, f64)| {
        let mut mixed = to;
        for (mixed, from) in mixed.iter_mut().zip(from) {
            let between = f64::from(from) + (f64::from(*mixed) - f64::from(from)) * much;
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            {
                *mixed = between.round().clamp(0.0, 255.0) as u8;
            }
        }
        mixed
    };
    let mut shape = shape.clone();
    let ShapeKind::Geometry {
        fill, line, text, ..
    } = &mut shape.kind
    else {
        return None;
    };
    if let Some(to) = changed.fill {
        match fill {
            Some(SlideFill::Solid(from)) => *from = mix(*from, to),
            // An empty shape fills in from clear.
            None => {
                let [red, green, blue, _] = to.0;
                *fill = Some(SlideFill::Solid(mix([red, green, blue, 0], to)));
            }
            // Any other fill gives way half-way through.
            Some(_) if to.1 >= 0.5 => *fill = Some(SlideFill::Solid(to.0)),
            Some(_) => {}
        }
    }
    if let (Some(by), Some(fill)) = (changed.fill_by, fill.as_mut()) {
        match fill {
            SlideFill::Solid(colour) => *colour = shifted(*colour, by),
            SlideFill::Gradient { stops, .. } => {
                for (_, colour) in stops {
                    *colour = shifted(*colour, by);
                }
            }
            SlideFill::Pattern { fore, back, .. } => {
                (*fore, *back) = (shifted(*fore, by), shifted(*back, by));
            }
            SlideFill::Picture { .. } => {}
        }
    }
    if let (Some(to), Some(line)) = (changed.line, line.as_mut()) {
        line.colour = mix(line.colour, to);
    }
    if let (Some(by), Some(line)) = (changed.line_by, line.as_mut()) {
        line.colour = shifted(line.colour, by);
    }
    if let (Some(by), Some(text)) = (changed.text_by, text.as_mut()) {
        for run in text
            .paragraphs
            .iter_mut()
            .flat_map(|paragraph| &mut paragraph.runs)
        {
            run.colour = shifted(run.colour, by);
        }
    }
    if let (Some(to), Some(text)) = (changed.text, text.as_mut()) {
        for run in text
            .paragraphs
            .iter_mut()
            .flat_map(|paragraph| &mut paragraph.runs)
        {
            run.colour = mix(run.colour, to);
        }
    }
    Some(shape)
}

/// `colour` with its hue turned and its strength and lightness moved by
/// `much` of `by`: degrees, and hundredths.
fn shifted(colour: opal_pptx::Rgba, (by, much): ([i32; 3], f64)) -> opal_pptx::Rgba {
    let [red, green, blue] = [colour[0], colour[1], colour[2]].map(|part| f64::from(part) / 255.0);
    let (most, least) = (red.max(green).max(blue), red.min(green).min(blue));
    let light = f64::midpoint(most, least);
    let spread = most - least;
    let (hue, strong) = if spread <= f64::EPSILON {
        (0.0, 0.0)
    } else {
        let sixth = if (most - red).abs() <= f64::EPSILON {
            ((green - blue) / spread).rem_euclid(6.0)
        } else if (most - green).abs() <= f64::EPSILON {
            (blue - red) / spread + 2.0
        } else {
            (red - green) / spread + 4.0
        };
        (sixth * 60.0, spread / (1.0 - (2.0 * light - 1.0).abs()))
    };
    let hue = (hue + f64::from(by[0]) * much).rem_euclid(360.0);
    let strong = (strong + f64::from(by[1]) / 100.0 * much).clamp(0.0, 1.0);
    let light = (light + f64::from(by[2]) / 100.0 * much).clamp(0.0, 1.0);
    // Back to red, green and blue.
    let reach = strong * light.min(1.0 - light);
    let part = |turn: f64| {
        let place = (turn + hue / 30.0).rem_euclid(12.0);
        let value = light - reach * (place - 3.0).min(9.0 - place).clamp(-1.0, 1.0);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        {
            (value * 255.0).round().clamp(0.0, 255.0) as u8
        }
    };
    [part(0.0), part(8.0), part(4.0), colour[3]]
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

/// Softens an edge: `path` again in ever wider lines of `shade`, widest
/// and faintest first, so each step out is a little lighter, as far as
/// `reach` points either side of a line of `width`. `scale` is how many
/// pixels a point is.
fn soften(
    scene: &mut Scene,
    at: Affine,
    shade: Color,
    (reach, width): (f64, f64),
    path: &BezPath,
    scale: f64,
) {
    if reach <= 0.0 {
        return;
    }
    let dark = f64::from(shade.components[3]);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let steps = ((reach * scale / 2.0).ceil() as usize).clamp(3, 16);
    // How dark it is at each step out, the edge first.
    #[allow(clippy::cast_precision_loss)]
    let darkness = |step: usize| {
        let out = (step as f64 - 0.5) / steps as f64;
        dark * (1.0 - out).powi(2)
    };
    for step in (1..=steps).rev() {
        let outside = if step == steps {
            0.0
        } else {
            darkness(step + 1)
        };
        let alpha = 1.0 - (1.0 - darkness(step)) / (1.0 - outside).max(1e-6);
        #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
        let (wide, alpha) = (
            width + 2.0 * reach * step as f64 / steps as f64,
            alpha.clamp(0.0, 1.0) as f32,
        );
        let pen = Stroke::new(wide)
            .with_join(Join::Round)
            .with_caps(Cap::Round);
        scene.stroke(&pen, at, shade.with_alpha(alpha), None, path);
    }
}

/// Draws the shadow that `path` casts: filled, or a line of `width`
/// points when it has one. `places` are the slide's place on the output
/// and the shape's on the slide, and `scale` is how many pixels a point
/// is.
fn cast_shadow(
    scene: &mut Scene,
    shadow: &Shadow,
    places: (Affine, Affine),
    path: &BezPath,
    width: Option<f64>,
    scale: f64,
) {
    let fall = Affine::translate((shadow.x / POINT, shadow.y / POINT));
    let at = if shadow.turns {
        places.0 * places.1 * fall
    } else {
        places.0 * fall * places.1
    };
    let shade = colour(shadow.colour);
    let reach = shadow.blur / POINT;
    if let Some(width) = width {
        soften(scene, at, shade, (reach, width), path, scale);
        scene.stroke(&Stroke::new(width), at, shade, None, path);
    } else {
        scene.fill(Fill::NonZero, at, shade, None, path);
        // Only outside the shape, where the fill has not been.
        let mut outside = Rect::new(-1e5, -1e5, 1e5, 1e5).to_path(0.1);
        outside.extend(path.iter());
        scene.push_clip_layer(Fill::EvenOdd, at, &outside);
        soften(scene, at, shade, (reach, 0.0), path, scale);
        scene.pop_layer();
    }
}

/// Draws the shadow that the edge of `path` casts inside it, over what
/// fills it: the shape's own outside, moved the way the shadow falls and
/// seen only within the shape. `at` is the shape's place on the output.
fn inner_shadow(scene: &mut Scene, shadow: &Shadow, at: Affine, path: &BezPath, scale: f64) {
    let fallen = at * Affine::translate((shadow.x / POINT, shadow.y / POINT));
    let shade = colour(shadow.colour);
    let mut outside = Rect::new(-1e5, -1e5, 1e5, 1e5).to_path(0.1);
    outside.extend(path.iter());
    scene.push_clip_layer(Fill::NonZero, at, path);
    scene.fill(Fill::EvenOdd, fallen, shade, None, &outside);
    // Softened inwards only, where the outside has not been.
    scene.push_clip_layer(Fill::NonZero, fallen, path);
    soften(
        scene,
        fallen,
        shade,
        (shadow.blur / POINT, 0.0),
        path,
        scale,
    );
    scene.pop_layer();
    scene.pop_layer();
}

/// The most tabs in one paragraph that are taken to their stops.
const MOST_TABS: usize = 32;

/// How wide the gap of `layout`'s tab number `tab` is for the text after
/// it to sit at its tab stop, the tabs after it having no gap yet.
#[allow(clippy::cast_possible_truncation)]
fn tab_gap(layout: &Layout<u32>, tab: usize, paragraph: &Paragraph) -> f32 {
    let margin = paragraph.margin / POINT;
    for line in layout.lines() {
        let mut found = None;
        // Where the text after the tab ends: at the next tab, or the
        // line's last letter.
        let metrics = line.metrics();
        let mut end = f64::from(metrics.advance - metrics.hanging_advance);
        for item in line.items() {
            let PositionedLayoutItem::InlineBox(gap) = item else {
                continue;
            };
            if gap.id == tab as u64 {
                found = Some(f64::from(gap.x));
            } else if found.is_some() && gap.id > tab as u64 {
                end = end.min(f64::from(gap.x));
            }
        }
        let Some(x) = found else {
            continue;
        };
        // Stops are measured from the text's left edge, the paragraph
        // from its margin.
        let from = margin + x;
        let after = (end - x).max(0.0);
        let own = paragraph
            .tabs
            .iter()
            .map(|(stop, align)| (stop / POINT, *align))
            .find(|(stop, _)| *stop > from + 0.01);
        let (stop, align) = own.unwrap_or_else(|| {
            let size = (paragraph.tab_size / POINT).max(1.0);
            (((from + 0.01) / size).floor() * size + size, TabAlign::Left)
        });
        let gap = stop
            - from
            - match align {
                TabAlign::Left => 0.0,
                TabAlign::Centre => after / 2.0,
                TabAlign::Right => after,
            };
        return gap.max(0.0) as f32;
    }
    0.0
}

/// The brush for colours that run into each other across `bounds`: along
/// `angle`, in degrees, or out from the middle when `radial`.
fn blended(stops: &[(f64, opal_pptx::Rgba)], angle: f64, radial: bool, bounds: Rect) -> Brush {
    #[allow(clippy::cast_possible_truncation)]
    let stops: Vec<(f32, Color)> = stops
        .iter()
        .map(|(at, rgba)| (*at as f32, colour(*rgba)))
        .collect();
    let centre = bounds.center();
    let gradient = if radial {
        #[allow(clippy::cast_possible_truncation)]
        let radius = (bounds.width().hypot(bounds.height()) / 2.0) as f32;
        Gradient::new_radial(centre, radius)
    } else {
        // From edge to edge of the box, along the angle.
        let (sin, cos) = angle.to_radians().sin_cos();
        let reach = f64::midpoint(bounds.width() * cos.abs(), bounds.height() * sin.abs());
        Gradient::new_linear(
            (centre.x - cos * reach, centre.y - sin * reach),
            (centre.x + cos * reach, centre.y + sin * reach),
        )
    };
    Brush::Gradient(gradient.with_stops(stops.as_slice()))
}

/// How large one square of a pattern fill is, in points.
const PATTERN_SQUARE: f64 = 0.75;

/// A pattern fill's eight by eight squares as a picture to repeat.
fn pattern_tile(rows: [u8; 8], fore: opal_pptx::Rgba, back: opal_pptx::Rgba) -> ImageData {
    let mut pixels = Vec::with_capacity(8 * 8 * 4);
    for row in rows {
        for square in 0..8 {
            let set = row & (0x80 >> square) != 0;
            pixels.extend(if set { fore } else { back });
        }
    }
    ImageData {
        data: Blob::new(Arc::new(pixels)),
        format: ImageFormat::Rgba8,
        alpha_type: ImageAlphaType::Alpha,
        width: 8,
        height: 8,
    }
}

/// Strokes `path` as `line` says: its width and dashes, and whatever its
/// two ends carry when it is one open figure.
fn draw_line(scene: &mut Scene, line: &opal_pptx::Line, at: Affine, mut path: BezPath) {
    let width = line.width / POINT;
    let paint = colour(line.colour);
    let mut heads = BezPath::new();
    let mut open = BezPath::new();
    let figures = path
        .elements()
        .iter()
        .filter(|step| matches!(step, PathEl::MoveTo(_)))
        .count();
    let closed = path
        .elements()
        .iter()
        .any(|step| matches!(step, PathEl::ClosePath));
    if figures == 1 && !closed && line.ends.iter().any(Option::is_some) {
        let mut steps = path.elements().to_vec();
        for (end, at_start) in line.ends.iter().zip([true, false]) {
            let Some(end) = end else { continue };
            let Some((tip, back)) = end_of(&steps, at_start) else {
                continue;
            };
            let along = tip - back;
            let Some(along) = (along.hypot() > 1e-9).then(|| along / along.hypot()) else {
                continue;
            };
            // A thin line still gets a head that can be seen.
            let unit = width.max(2.0);
            let (length, half) = (end.length * unit, end.width * unit / 2.0);
            let across = Vec2::new(-along.y, along.x);
            let base = tip - along * length;
            let mut pulled = 0.0;
            match end.kind {
                EndKind::Triangle | EndKind::Stealth => {
                    heads.move_to(tip);
                    heads.line_to(base + across * half);
                    if end.kind == EndKind::Stealth {
                        heads.line_to(tip - along * (length * 0.6));
                    }
                    heads.line_to(base - across * half);
                    heads.close_path();
                    // The line stops inside the head, not at its point.
                    pulled = length * 0.5;
                }
                EndKind::Arrow => {
                    open.move_to(base + across * half);
                    open.line_to(tip);
                    open.line_to(base - across * half);
                }
                EndKind::Diamond => {
                    heads.move_to(tip + along * (length / 2.0));
                    heads.line_to(tip + across * half);
                    heads.line_to(tip - along * (length / 2.0));
                    heads.line_to(tip - across * half);
                    heads.close_path();
                }
                EndKind::Oval => {
                    let oval = Ellipse::new(tip, (length / 2.0, half), along.atan2());
                    heads.extend(oval.to_path(0.05));
                }
            }
            if pulled > 0.0 {
                pull_back(&mut steps, at_start, tip - along * pulled);
            }
        }
        path = BezPath::from_vec(steps);
    }
    let pattern: Vec<f64> = line
        .dash
        .pattern()
        .iter()
        .map(|part| part * width)
        .collect();
    let stroke = Stroke::new(width);
    // A line too long for its dashes to be counted is drawn solid.
    let period: f64 = pattern.iter().sum();
    let dashed = if pattern.is_empty() || reach(&path) > period * MOST_DASHES {
        stroke.clone()
    } else {
        stroke.clone().with_dashes(0.0, pattern)
    };
    scene.stroke(&dashed, at, paint, None, &path);
    if !heads.elements().is_empty() {
        scene.fill(Fill::NonZero, at, paint, None, &heads);
    }
    if !open.elements().is_empty() {
        scene.stroke(&stroke, at, paint, None, &open);
    }
}

/// How much of the room to spare on a line goes to its left, for text
/// set to `align`.
fn share(align: Align) -> f64 {
    match align {
        Align::Left | Align::Justify => 0.0,
        Align::Centre => 0.5,
        Align::Right => 1.0,
    }
}

/// How many pieces a straight edge as long as bent words are wide is cut
/// into, so that it follows the bend.
const BEND_STEPS: f64 = 256.0;

/// `path` with every point moved by `bend`, its curves and its longer
/// straight edges cut into pieces no longer than `step` so that they
/// follow it.
fn bend_path(path: &BezPath, bend: &impl Fn(Point) -> Point, step: f64) -> BezPath {
    let mut shaped = BezPath::new();
    let (mut from, mut start) = (Point::ZERO, Point::ZERO);
    let edge = |shaped: &mut BezPath, from: Point, to: Point| {
        let pieces = (from.distance(to) / step.max(1e-6))
            .ceil()
            .clamp(1.0, BEND_STEPS);
        let mut piece = 1.0;
        while piece <= pieces {
            shaped.line_to(bend(from.lerp(to, piece / pieces)));
            piece += 1.0;
        }
    };
    vello::kurbo::flatten(path.elements().iter().copied(), 0.02, |step| match step {
        PathEl::MoveTo(to) => {
            shaped.move_to(bend(to));
            (from, start) = (to, to);
        }
        PathEl::LineTo(to) => {
            edge(&mut shaped, from, to);
            from = to;
        }
        PathEl::ClosePath => {
            if from != start {
                edge(&mut shaped, from, start);
            }
            shaped.close_path();
            from = start;
        }
        // Flattening leaves no curves.
        PathEl::QuadTo(..) | PathEl::CurveTo(..) => {}
    });
    shaped
}

/// The most dashes one line is cut into. No slide's line comes near it;
/// a damaged file's can ask for millions.
const MOST_DASHES: f64 = 20_000.0;

/// How long `path` is at most: the length of the straight lines through
/// all its points, which is quick to add up and never less than its own.
fn reach(path: &BezPath) -> f64 {
    let (mut length, mut from, mut start) = (0.0, Point::ZERO, Point::ZERO);
    let on = |length: &mut f64, from: &mut Point, to: Point| {
        *length += from.distance(to);
        *from = to;
    };
    for step in path.elements() {
        match *step {
            PathEl::MoveTo(p) => (from, start) = (p, p),
            PathEl::LineTo(p) => on(&mut length, &mut from, p),
            PathEl::QuadTo(a, p) => {
                on(&mut length, &mut from, a);
                on(&mut length, &mut from, p);
            }
            PathEl::CurveTo(a, b, p) => {
                on(&mut length, &mut from, a);
                on(&mut length, &mut from, b);
                on(&mut length, &mut from, p);
            }
            PathEl::ClosePath => on(&mut length, &mut from, start),
        }
    }
    length
}

/// The point at one end of an open figure, and the point the figure comes
/// to it from: the next point along that is somewhere else.
fn end_of(steps: &[PathEl], at_start: bool) -> Option<(Point, Point)> {
    let mut points: Vec<Point> = Vec::new();
    for step in steps {
        match *step {
            PathEl::MoveTo(p) | PathEl::LineTo(p) => points.push(p),
            PathEl::QuadTo(a, p) => points.extend([a, p]),
            PathEl::CurveTo(a, b, p) => points.extend([a, b, p]),
            PathEl::ClosePath => {}
        }
    }
    if at_start {
        points.reverse();
    }
    let tip = *points.last()?;
    let back = points
        .iter()
        .rev()
        .find(|point| point.distance(tip) > 1e-6)?;
    Some((tip, *back))
}

/// Moves one end of an open figure to `to`.
fn pull_back(steps: &mut [PathEl], at_start: bool, to: Point) {
    let step = if at_start {
        steps.first_mut()
    } else {
        steps.last_mut()
    };
    if let Some(
        PathEl::MoveTo(p) | PathEl::LineTo(p) | PathEl::QuadTo(_, p) | PathEl::CurveTo(_, _, p),
    ) = step
    {
        *p = to;
    }
}

/// One paragraph laid out, and where it goes in its text box, in points.
struct Placed {
    layout: Layout<u32>,
    /// The colour of each run and how far it is raised, by the index its
    /// glyphs carry.
    colours: Vec<Ink>,
    x: f64,
    y: f64,
    /// What starts the paragraph, and how far left of it that sits.
    bullet: Option<(Layout<u32>, f64)>,
    /// Its text as it was laid out.
    said: String,
}

impl Placed {
    /// The box round its lines, as far each way as the words go, and its
    /// bullet: in points, from where it is placed.
    fn lines(&self) -> Rect {
        let (mut from, mut to) = (f64::MAX, f64::MIN);
        for line in self.layout.lines() {
            let metrics = line.metrics();
            from = from.min(f64::from(metrics.offset));
            to = to.max(f64::from(metrics.offset + metrics.advance));
        }
        if let Some((_, hang)) = &self.bullet {
            from = from.min(first_offset(&self.layout) - hang);
        }
        let high = f64::from(self.layout.height());
        Rect::new(from.min(to), 0.0, to.max(from), high)
    }
}

/// A shape's words laid out in its box.
struct Laid {
    /// Each paragraph, placed from the first one's corner.
    placed: Vec<Placed>,
    /// Where that corner is in the box the words are laid out in.
    from: Vec2,
    /// How that box sits in the shape's own, for words turned on their
    /// side.
    turned: Affine,
}

impl Laid {
    /// Where paragraph `index` is put, in the shape's box.
    fn place(&self, index: usize) -> Affine {
        let paragraph = &self.placed[index];
        self.turned * Affine::translate(self.from + Vec2::new(paragraph.x, paragraph.y))
    }

    /// Draws what starts paragraph `index`, if anything does: `at` places
    /// the shape's box.
    fn bullet(&self, scene: &mut Scene, index: usize, at: Affine) {
        let paragraph = &self.placed[index];
        if let Some((bullet, hang)) = &paragraph.bullet {
            // On the first line's baseline, hung to the left of where its
            // words start: in from the edge, for a centred line.
            let drop = first_baseline(&paragraph.layout) - first_baseline(bullet);
            let left = first_offset(&paragraph.layout) - hang;
            let place = at * self.place(index) * Affine::translate((left, f64::from(drop)));
            let colour = paragraph
                .colours
                .first()
                .map_or(Color::BLACK, |look| look.colour);
            draw_layout(scene, bullet, place, &[Ink::plain(colour)], None);
        }
    }
}

/// The room a shape's words have inside its box `frame`, and how that
/// room sits in the box: turned text is laid out in the box turned the
/// other way, each inset staying with its side of the shape.
fn room_in(body: &TextBody, frame: Frame) -> (Rect, Affine) {
    let [left, top, right, bottom] = body.insets.map(|inset| inset / POINT);
    let quarter = std::f64::consts::FRAC_PI_2;
    let ([left, top, right, bottom], (width, height), turned) = match body.turn {
        Turn::None => (
            [left, top, right, bottom],
            (frame.width, frame.height),
            Affine::IDENTITY,
        ),
        Turn::Down => (
            [top, right, bottom, left],
            (frame.height, frame.width),
            Affine::translate((frame.width, 0.0)) * Affine::rotate(quarter),
        ),
        Turn::Up => (
            [bottom, left, top, right],
            (frame.height, frame.width),
            Affine::translate((0.0, frame.height)) * Affine::rotate(-quarter),
        ),
    };
    let inner = (
        (width - left - right).max(1.0),
        (height - top - bottom).max(0.0),
    );
    (Rect::new(left, top, left + inner.0, top + inner.1), turned)
}

struct Painter<'a> {
    scene: &'a mut Scene,
    text: &'a mut TextLayout,
    pictures: &'a HashMap<String, ImageData>,
    fonts: &'a DeckFonts,
    /// Which of the shape being drawn is seen, when not all of it is.
    seen: Option<opal_pptx::Seen>,
    /// The box round the lines of text drawn so far, in pixels.
    lines: Option<Rect>,
}

/// How a part of a shape is put on the slide while an effect plays on
/// it, or once effects have changed it.
struct Look {
    /// How solid it is, from 0 to 1.
    opacity: f64,
    /// Where it is moved, turned or scaled from its place, in pixels.
    place: Affine,
    /// What of it shows.
    clip: BezPath,
    /// Whether `clip` leaves out what two of its outlines both hold: a
    /// shape with a hole in it.
    holed: bool,
}

/// A number from 0 to 1 that is always the same for `a` and `b`, and
/// scattered between neighbours.
fn speck(a: u32, b: u32) -> f64 {
    let mixed =
        (a.wrapping_mul(73_856_093) ^ b.wrapping_mul(19_349_663)).wrapping_mul(2_654_435_761);
    f64::from(mixed >> 8) / f64::from(1_u32 << 24)
}

/// One path of all of `rects`.
fn all(rects: impl IntoIterator<Item = Rect>) -> BezPath {
    let mut path = BezPath::new();
    for rect in rects {
        path.extend(rect.to_path(0.1));
    }
    path
}

/// The slice of a round about `centre`, `far` out, between two angles
/// clockwise from straight up, in turns.
fn slice(centre: Point, far: f64, from: f64, to: f64) -> BezPath {
    let turn = std::f64::consts::TAU;
    let mut path = BezPath::new();
    path.move_to(centre);
    let steps = ((to - from) * 72.0).ceil().clamp(1.0, 72.0);
    let mut step = 0.0;
    while step <= steps {
        let angle = (from + (to - from) * step / steps) * turn;
        path.line_to(centre + Vec2::new(angle.sin(), -angle.cos()) * far);
        step += 1.0;
    }
    path.close_path();
    path
}

/// What of the box `around` an effect of `kind` has uncovered when
/// `shown` of it (from 0 to 1) has played, and whether that has a hole.
/// `None` for an effect that uncovers nothing by parts.
#[allow(clippy::too_many_lines, reason = "one arm for each look")]
fn uncovered(kind: &EffectKind, shown: f64, around: Rect) -> Option<(BezPath, bool)> {
    let (wide, high) = (around.width(), around.height());
    let centre = around.center();
    let far = wide.hypot(high) / 2.0;
    // A box this share of `around`, about its middle.
    let inner = |share: f64| Rect::from_center_size(centre, (wide * share, high * share));
    let diamond = |share: f64| {
        let mut path = BezPath::new();
        path.move_to(centre + Vec2::new(0.0, -high * share));
        path.line_to(centre + Vec2::new(wide * share, 0.0));
        path.line_to(centre + Vec2::new(0.0, high * share));
        path.line_to(centre + Vec2::new(-wide * share, 0.0));
        path.close_path();
        path
    };
    // The whole box with `hole` left out of it.
    let around_hole = |hole: BezPath| {
        let mut path = around.to_path(0.1);
        path.extend(hole);
        (path, true)
    };
    // A strip of the box from `from` to `to` of the way across, or down.
    let strip = |upright: bool, from: f64, to: f64| {
        if upright {
            Rect::new(
                around.x0 + wide * from,
                around.y0,
                around.x0 + wide * to,
                around.y1,
            )
        } else {
            Rect::new(
                around.x0,
                around.y0 + high * from,
                around.x1,
                around.y0 + high * to,
            )
        }
    };
    let whole = |path: BezPath| Some((path, false));
    match *kind {
        EffectKind::Wipe(side) => whole(
            match side {
                Side::Left => strip(true, 0.0, shown),
                Side::Right => strip(true, 1.0 - shown, 1.0),
                Side::Top => strip(false, 0.0, shown),
                Side::Bottom => strip(false, 1.0 - shown, 1.0),
            }
            .to_path(0.1),
        ),
        EffectKind::Split { upright, out } => {
            // Each half's share of the way across (or down).
            let half = shown / 2.0;
            whole(if out {
                strip(upright, 0.5 - half, 0.5 + half).to_path(0.1)
            } else {
                all([strip(upright, 0.0, half), strip(upright, 1.0 - half, 1.0)])
            })
        }
        EffectKind::Blinds { upright } => whole(all((0..6_u8).map(|slat| {
            let from = f64::from(slat) / 6.0;
            strip(upright, from, from + shown / 6.0)
        }))),
        EffectKind::Box { out: true } => whole(inner(shown).to_path(0.1)),
        EffectKind::Box { out: false } => Some(around_hole(inner(1.0 - shown).to_path(0.1))),
        EffectKind::Circle { out: true } => whole(Circle::new(centre, far * shown).to_path(0.1)),
        EffectKind::Circle { out: false } => Some(around_hole(
            Circle::new(centre, far * (1.0 - shown)).to_path(0.1),
        )),
        EffectKind::Diamond { out: true } => whole(diamond(shown)),
        EffectKind::Diamond { out: false } => Some(around_hole(diamond(1.0 - shown))),
        EffectKind::Plus { out: true } => whole(all([
            Rect::from_center_size(centre, (wide, high * shown)),
            Rect::from_center_size(centre, (wide * shown, high)),
        ])),
        EffectKind::Plus { out: false } => {
            // The four corners, each growing towards the middle.
            let (across, down) = (wide * shown / 2.0, high * shown / 2.0);
            whole(all([
                Rect::new(around.x0, around.y0, around.x0 + across, around.y0 + down),
                Rect::new(around.x1 - across, around.y0, around.x1, around.y0 + down),
                Rect::new(around.x0, around.y1 - down, around.x0 + across, around.y1),
                Rect::new(around.x1 - across, around.y1 - down, around.x1, around.y1),
            ]))
        }
        EffectKind::Checkerboard { down } => {
            // Eight squares across; every other one, both ways, opens in
            // the second half.
            let rows = ((8.0 * high / wide.max(1.0)).round()).clamp(1.0, 32.0);
            let (cell_wide, cell_high) = (wide / 8.0, high / rows);
            let mut squares = Vec::new();
            let mut row = 0.0;
            while row < rows {
                for column in 0..8_u8 {
                    let late = (f64::from(column) + row) % 2.0;
                    let open = (shown * 2.0 - late).clamp(0.0, 1.0);
                    let corner = Point::new(
                        around.x0 + f64::from(column) * cell_wide,
                        around.y0 + row * cell_high,
                    );
                    squares.push(Rect::from_origin_size(
                        corner,
                        if down {
                            (cell_wide, cell_high * open)
                        } else {
                            (cell_wide * open, cell_high)
                        },
                    ));
                }
                row += 1.0;
            }
            whole(all(squares))
        }
        EffectKind::Dissolve => {
            let rows = ((32.0 * high / wide.max(1.0)).round()).clamp(1.0, 64.0);
            let (cell_wide, cell_high) = (wide / 32.0, high / rows);
            let mut specks = Vec::new();
            let (mut row, mut number) = (0.0, 0_u32);
            while row < rows {
                for column in 0..32_u32 {
                    if speck(column, number) < shown {
                        specks.push(Rect::from_origin_size(
                            (
                                around.x0 + f64::from(column) * cell_wide,
                                around.y0 + row * cell_high,
                            ),
                            (cell_wide, cell_high),
                        ));
                    }
                }
                row += 1.0;
                number += 1;
            }
            whole(all(specks))
        }
        EffectKind::Bars { upright } => whole(all((0..48_u32).filter_map(|bar| {
            let from = f64::from(bar) / 48.0;
            (speck(bar, 7) < shown).then(|| strip(upright, from, from + 1.0 / 48.0))
        }))),
        EffectKind::Strips { right, down } => whole(all((0..12_u8).map(|column| {
            // Each column opens a little after the one before it.
            let place = if right { column } else { 11 - column };
            let open = (shown * 2.0 - (f64::from(place) + 0.5) / 12.0).clamp(0.0, 1.0);
            let x = around.x0 + wide * f64::from(column) / 12.0;
            if down {
                Rect::new(x, around.y0, x + wide / 12.0, around.y0 + high * open)
            } else {
                Rect::new(x, around.y1 - high * open, x + wide / 12.0, around.y1)
            }
        }))),
        EffectKind::Wedge => whole(slice(centre, far, -shown / 2.0, shown / 2.0)),
        EffectKind::Wheel(spokes) => {
            let spokes = spokes.max(1);
            let mut path = BezPath::new();
            for spoke in 0..spokes {
                let from = f64::from(spoke) / f64::from(spokes);
                path.extend(slice(centre, far, from, from + shown / f64::from(spokes)));
            }
            whole(path)
        }
        _ => None,
    }
}

/// How a part in `state` is put on the slide: `around` is the box its
/// effect plays across and `page` the slide, both in pixels.
fn look(state: &PartState, around: Rect, page: Rect) -> Look {
    use std::f64::consts::PI;
    let centre = around.center().to_vec2();
    let about = |change: Affine| Affine::translate(centre) * change * Affine::translate(-centre);
    let mut look = Look {
        opacity: 1.0,
        place: Affine::IDENTITY,
        clip: page.to_path(0.1),
        holed: false,
    };
    if let Some((kind, shown)) = &state.coming {
        let shown = *shown;
        // Moving things slow into their place, and speed up out of it.
        let eased = 1.0 - (1.0 - shown).powi(3);
        let away = 1.0 - eased;
        match kind {
            EffectKind::Fade => look.opacity = shown,
            EffectKind::Fly(side) => {
                look.place = Affine::translate(match side {
                    Side::Left => ((page.x0 - around.x1) * away, 0.0),
                    Side::Right => ((page.x1 - around.x0) * away, 0.0),
                    Side::Top => (0.0, (page.y0 - around.y1) * away),
                    Side::Bottom => (0.0, (page.y1 - around.y0) * away),
                });
            }
            EffectKind::Zoom => look.place = about(Affine::scale(eased.max(0.001))),
            EffectKind::Float { up } => {
                look.opacity = shown;
                let drift = page.height() * 0.1 * away;
                look.place = Affine::translate((0.0, if *up { drift } else { -drift }));
            }
            kind => {
                if let Some((clip, holed)) = uncovered(kind, shown, around) {
                    look.clip = clip;
                    look.holed = holed;
                }
            }
        }
    }
    if let Some(changed) = &state.changed {
        look.opacity *= changed.solid;
        let moved = Affine::translate((
            changed.shift.0 * page.width(),
            changed.shift.1 * page.height(),
        ));
        let turned = Affine::rotate(changed.turn.to_radians())
            * Affine::scale_non_uniform(changed.scale.0, changed.scale.1);
        // What an effect uncovers moves and turns with its shape.
        let change = moved * about(turned);
        look.clip.apply_affine(change);
        look.place = change * look.place;
    }
    if let Some(played) = state.pulse {
        look.place *= about(Affine::scale(1.0 + 0.05 * (PI * played).sin()));
    }
    look
}

/// `shape` with those of its paragraphs that `which` marks showing only
/// their first `shown` letters, or words when `words`: the rest of each
/// is still to come. When they are `leaving`, those first ones have gone
/// and the rest show.
fn typed(
    shape: &opal_pptx::Shape,
    which: &[bool],
    (shown, words): (usize, bool),
    leaving: bool,
) -> Option<opal_pptx::Shape> {
    let mut typed = shape.clone();
    let ShapeKind::Geometry {
        text: Some(text), ..
    } = &mut typed.kind
    else {
        return None;
    };
    for (paragraph, _) in text
        .paragraphs
        .iter_mut()
        .zip(which)
        .filter(|(_, marked)| **marked)
    {
        *paragraph = if leaving {
            paragraph.untyped(shown, words)
        } else {
            paragraph.typed(shown, words)
        };
    }
    Some(typed)
}

/// How many lines rub out a soft edge.
const SOFT_STEPS: u8 = 16;

impl Painter<'_> {
    /// Draws one shape part-way through a click's effects: its parts that
    /// look alike together, each lot where its effect has it.
    fn moving(
        &mut self,
        shape: &opal_pptx::Shape,
        frame: Frame,
        onto: Affine,
        scale: f64,
        moving: &opal_pptx::Moving,
        page: Rect,
    ) {
        let parts: Vec<&PartState> = std::iter::once(&moving.body)
            .chain(&moving.paragraphs)
            .collect();
        let own = Rect::new(0.0, 0.0, frame.width, frame.height);
        let bounds = (onto * placed(frame, true)).transform_rect_bbox(own);
        for (first, state) in parts.iter().enumerate() {
            // Each lot is drawn once, where its first part comes.
            if !state.seen || parts[..first].contains(state) {
                continue;
            }
            let alike: Vec<bool> = parts.iter().map(|part| part == state).collect();
            let whole = alike[0];
            let seen = opal_pptx::Seen {
                body: whole,
                paragraphs: alike[1..].to_vec(),
            };
            if state.still() {
                self.seen = Some(seen).filter(|seen| !seen.all());
                self.shape(shape, frame, onto, scale);
                continue;
            }
            let mut part = Scene::new();
            let mut painter = Painter {
                scene: &mut part,
                text: &mut *self.text,
                pictures: self.pictures,
                fonts: self.fonts,
                seen: Some(seen),
                lines: None,
            };
            let tinted = state.changed.and_then(|changed| tinted(shape, &changed));
            let shape = tinted.as_ref().unwrap_or(shape);
            let typed = state
                .typed
                .and_then(|pieces| typed(shape, &alike[1..], pieces, state.leaving));
            painter.shape(typed.as_ref().unwrap_or(shape), frame, onto, scale);
            // Paragraphs by themselves play across their own lines; with
            // the shape, across its box and the room a shadow or glow
            // takes around it.
            let around = match painter.lines {
                Some(lines) if !whole => lines.inflate(2.0, 2.0),
                _ => {
                    let reach = [&shape.glow, &shape.shadow]
                        .into_iter()
                        .flatten()
                        .map(|shadow| (shadow.blur + shadow.x.abs() + shadow.y.abs()) / POINT)
                        .fold(0.0, f64::max);
                    let pad = reach * scale + 4.0;
                    bounds.inflate(pad, pad)
                }
            };
            let look = look(state, around, page);
            #[allow(clippy::cast_possible_truncation, reason = "from 0 to 1")]
            let opacity = look.opacity.clamp(0.0, 1.0) as f32;
            let fill = if look.holed {
                Fill::EvenOdd
            } else {
                Fill::NonZero
            };
            self.scene
                .push_layer(fill, Mix::Normal, opacity, Affine::IDENTITY, &look.clip);
            self.scene.append(&part, Some(look.place));
            self.scene.pop_layer();
        }
    }

    /// Draws one shape: `onto` places the slide on the output, and
    /// `scale` is how many pixels a point is.
    fn shape(&mut self, shape: &opal_pptx::Shape, frame: Frame, onto: Affine, scale: f64) {
        if let Some(solid) = shape.solid {
            self.solid(shape, &solid, frame, onto, scale);
            return;
        }
        let own = Rect::new(0.0, 0.0, frame.width, frame.height);
        if let Some(reflection) = &shape.reflection {
            // Itself upside down beneath it, fading away as it goes.
            let around = placed(frame, true).transform_rect_bbox(own);
            let from = around.y1 + reflection.gap / POINT;
            let reach = around.height() * reflection.reach;
            if reach > 0.0 {
                let spread = around.width();
                let shown = Rect::new(around.x0 - spread, from, around.x1 + spread, from + reach);
                let flipped = Affine::translate((0.0, around.y1 + from)) * Affine::FLIP_Y;
                let plain = opal_pptx::Shape {
                    reflection: None,
                    shadow: None,
                    glow: None,
                    ..shape.clone()
                };
                self.scene
                    .push_layer(Fill::NonZero, Mix::Normal, 1.0, onto, &shown);
                self.shape(&plain, frame, onto * flipped, scale);
                let fade = BlendMode::new(Mix::Normal, Compose::DestIn);
                self.scene
                    .push_layer(Fill::NonZero, fade, 1.0, onto, &shown);
                #[allow(clippy::cast_possible_truncation)]
                let solid = |much: f64| Color::BLACK.with_alpha(much as f32);
                let fading = Gradient::new_linear((0.0, from), (0.0, from + reach))
                    .with_stops([solid(reflection.start), solid(reflection.end)]);
                self.scene.fill(Fill::NonZero, onto, &fading, None, &shown);
                self.scene.pop_layer();
                self.scene.pop_layer();
            }
        }
        // A blur is a soft edge that leaves half at the edge itself;
        // one colour also spreads as far outside.
        let blur = shape.blur / POINT;
        let (soft, kept) = if blur > 0.0 {
            (blur, 0.5)
        } else {
            (shape.soft / POINT, 0.0)
        };
        if soft > 0.0 {
            // Drawn by itself, then rubbed out towards its edge: its
            // outline in ever narrower lines, each taking a little more.
            let at = onto * placed(frame, true);
            if let ShapeKind::Geometry {
                outlines,
                fill: Some(opal_pptx::Fill::Solid(fill)),
                ..
            } = &shape.kind
                && blur > 0.0
            {
                let edge = paths(outlines).0;
                let tint = colour(*fill);
                let tint = tint.with_alpha(tint.components[3] * 0.5);
                let mut outside = Rect::new(-1e5, -1e5, 1e5, 1e5).to_path(0.1);
                outside.extend(edge.iter());
                self.scene.push_clip_layer(Fill::EvenOdd, at, &outside);
                soften(self.scene, at, tint, (blur, 0.0), &edge, scale);
                self.scene.pop_layer();
            }
            let outlines = match &shape.kind {
                ShapeKind::Picture { outlines, .. } | ShapeKind::Geometry { outlines, .. } => {
                    paths(outlines).0
                }
                ShapeKind::Chart(_) => BezPath::new(),
            };
            let edge = if outlines.is_empty() {
                own.to_path(0.1)
            } else {
                outlines
            };
            let room = own.inflate(own.width(), own.height());
            self.scene
                .push_layer(Fill::NonZero, Mix::Normal, 1.0, at, &room);
            self.whole(shape, frame, onto, scale);
            let rub = BlendMode::new(Mix::Normal, Compose::DestOut);
            self.scene.push_layer(Fill::NonZero, rub, 1.0, at, &room);
            for step in (1..=SOFT_STEPS).rev() {
                let (step, steps) = (f64::from(step), f64::from(SOFT_STEPS));
                // What is left after this line and the wider ones.
                let left = |step: f64| kept + (1.0 - kept) * ((step - 0.5) / steps).min(1.0);
                let take = 1.0 - left(step) / left(step + 1.0);
                #[allow(clippy::cast_possible_truncation)]
                let brush = Color::BLACK.with_alpha(take as f32);
                let line = Stroke::new(2.0 * soft * step / steps).with_join(Join::Round);
                self.scene.stroke(&line, at, brush, None, &edge);
            }
            self.scene.pop_layer();
            self.scene.pop_layer();
            return;
        }
        self.whole(shape, frame, onto, scale);
    }

    /// Draws `shape` made solid: the sides of its depth, each as bright
    /// as it faces the light, then its face as its camera turns it, with
    /// nearer parts larger when the camera sees in perspective, and the
    /// raised edge of its face.
    fn solid(
        &mut self,
        shape: &opal_pptx::Shape,
        solid: &opal_pptx::Solid,
        frame: Frame,
        onto: Affine,
        scale: f64,
    ) {
        let flat = opal_pptx::Shape {
            solid: None,
            ..shape.clone()
        };
        let centre = Point::new(frame.x + frame.width / 2.0, frame.y + frame.height / 2.0);
        let own = Rect::new(0.0, 0.0, frame.width, frame.height);
        let (face, filled) = match &shape.kind {
            ShapeKind::Geometry { outlines, fill, .. } => (paths(outlines).0, fill.as_ref()),
            ShapeKind::Picture { outlines, .. } => (paths(outlines).0, None),
            ShapeKind::Chart(_) => (BezPath::new(), None),
        };
        let pictured = matches!(shape.kind, ShapeKind::Picture { .. });
        let face = if face.is_empty() && pictured {
            own.to_path(0.1)
        } else {
            face
        };
        let body = self.seen.as_ref().is_none_or(|seen| seen.body);
        let has_face = body && !face.is_empty() && (pictured || filled.is_some());
        // The camera stands back by the shape's whole reach, corner to
        // corner, so its near side grows without the shape bursting.
        let reach = frame.width.hypot(frame.height);
        // Where a point of the slide, `behind` the shape's face, is seen.
        let seen = |at: Point, behind: f64| {
            let (across, down) = solid.place((at.x - centre.x, at.y - centre.y, -behind), reach);
            Point::new(centre.x + across, centre.y + down)
        };
        let home = placed(frame, true);
        let deep = solid.depth / POINT;
        if has_face && deep * scale >= 0.5 {
            let side = match (solid.side, filled) {
                (Some(side), _) => (side, 1.0),
                (None, Some(SlideFill::Solid(fill))) => (*fill, 0.72),
                _ => ([150, 150, 150, 255], 0.72),
            };
            self.sides(&(home * &face), &seen, deep, side, solid.light, onto, scale);
        }
        let bevel = Some((solid.bevel / POINT).min(frame.width.min(frame.height) / 2.0))
            .filter(|wide| has_face && wide * scale >= 0.5);
        let light = Vec2::new(solid.light.0, solid.light.1);
        let light = light / light.hypot().max(1e-9);
        let far = light.x.abs() * frame.width / 2.0 + light.y.abs() * frame.height / 2.0;
        if solid.view <= 0.0 || solid.turn.is_none() {
            // Seen from far away, the whole face turns as one.
            let corner = seen(Point::ORIGIN, 0.0).to_vec2();
            let (across, down) = (
                seen(Point::new(1.0, 0.0), 0.0) - corner.to_point(),
                seen(Point::new(0.0, 1.0), 0.0) - corner.to_point(),
            );
            let turn = Affine::new([across.x, across.y, down.x, down.y, corner.x, corner.y]);
            self.shape(&flat, frame, onto * turn, scale);
            if let Some(wide) = bevel {
                let middle = Point::new(frame.width / 2.0, frame.height / 2.0);
                let lit = (middle + light * far, middle - light * far);
                self.bevel(&face, onto * turn * home, wide, lit);
            }
            return;
        }
        let all = home
            .transform_rect_bbox(own)
            .inflate(reach * 0.05, reach * 0.05);
        self.in_pieces(&flat, frame, all, &seen, onto, scale);
        if let Some(wide) = bevel {
            // The edge as it is seen, corner by corner.
            let mut edge = BezPath::new();
            vello::kurbo::flatten(home * &face, 0.1, |part| match part {
                vello::kurbo::PathEl::MoveTo(at) => edge.move_to(seen(at, 0.0)),
                vello::kurbo::PathEl::LineTo(at) => edge.line_to(seen(at, 0.0)),
                vello::kurbo::PathEl::ClosePath => edge.close_path(),
                _ => {}
            });
            self.bevel(
                &edge,
                onto,
                wide,
                (centre + light * far, centre - light * far),
            );
        }
    }

    /// Draws the flat shape `flat` as a camera close by sees it: `all` is
    /// the part of the slide it is on, and `seen` gives where a point of
    /// the slide is seen. No one turn fits the whole face, so it is drawn
    /// in small three-cornered pieces, each turned to its own place.
    fn in_pieces(
        &mut self,
        flat: &opal_pptx::Shape,
        frame: Frame,
        all: Rect,
        seen: &dyn Fn(Point, f64) -> Point,
        onto: Affine,
        scale: f64,
    ) {
        #[allow(clippy::cast_precision_loss)]
        let corner = |column: usize, row: usize| {
            Point::new(
                all.x0 + all.width() * column as f64 / FACE_PIECES as f64,
                all.y0 + all.height() * row as f64 / FACE_PIECES as f64,
            )
        };
        for piece in 0..FACE_PIECES * FACE_PIECES * 2 {
            let (column, row) = (piece / 2 % FACE_PIECES, piece / 2 / FACE_PIECES);
            let from = if piece % 2 == 1 {
                [
                    corner(column + 1, row + 1),
                    corner(column, row + 1),
                    corner(column + 1, row),
                ]
            } else {
                [
                    corner(column, row),
                    corner(column + 1, row),
                    corner(column, row + 1),
                ]
            };
            let to = from.map(|at| seen(at, 0.0));
            let Some(turn) = turn_between(from, to) else {
                continue;
            };
            // A little over its neighbours, so no gaps show.
            let middle = to[0].to_vec2() / 3.0 + to[1].to_vec2() / 3.0 + to[2].to_vec2() / 3.0;
            let mut within = BezPath::new();
            for (place, at) in to.iter().enumerate() {
                let out = at.to_vec2() - middle;
                let at = (middle + out * (1.0 + 0.75 / scale / out.hypot().max(1e-6))).to_point();
                if place == 0 {
                    within.move_to(at);
                } else {
                    within.line_to(at);
                }
            }
            within.close_path();
            self.scene.push_clip_layer(Fill::NonZero, onto, &within);
            self.shape(flat, frame, onto * turn, scale);
            self.scene.pop_layer();
        }
    }

    /// Draws the sides of a solid shape's depth: `edge` is its face's
    /// outline on the slide, `seen` gives where a point of the slide a
    /// distance behind the face is seen, and the depth is `deep`. Each
    /// side is `colour` at `shade` of its brightness, more where it faces
    /// the `light` and less where it faces away.
    #[allow(clippy::too_many_arguments)]
    fn sides(
        &mut self,
        edge: &BezPath,
        seen: &dyn Fn(Point, f64) -> Point,
        deep: f64,
        (colour_of, shade): (opal_pptx::Rgba, f64),
        light: (f64, f64),
        onto: Affine,
        scale: f64,
    ) {
        let mut rings: Vec<Vec<Point>> = Vec::new();
        vello::kurbo::flatten(edge, 0.1, |part| match part {
            vello::kurbo::PathEl::MoveTo(at) => rings.push(vec![at]),
            vello::kurbo::PathEl::LineTo(at) => {
                if let Some(ring) = rings.last_mut() {
                    ring.push(at);
                }
            }
            _ => {}
        });
        // Twice the area a ring goes round, and which way round.
        let round = |ring: &[Point]| -> f64 {
            let next = ring.iter().cycle().skip(1);
            ring.iter()
                .zip(next)
                .map(|(a, b)| a.x * b.y - b.x * a.y)
                .sum()
        };
        let way = rings
            .iter()
            .map(|ring| round(ring))
            .max_by(|a, b| a.abs().total_cmp(&b.abs()))
            .map_or(1.0, f64::signum);
        let long = light.0.hypot(light.1);
        let light = if long > 0.0 {
            Vec2::new(light.0 / long, light.1 / long)
        } else {
            Vec2::new(0.0, -1.0)
        };
        let hair = Stroke::new(0.5 / scale.max(1e-6));
        // Each side with how far along the depth's way it starts: a side
        // that starts further along is nearer, and is drawn over the rest.
        let mut walls: Vec<(f64, Color, BezPath)> = Vec::new();
        for ring in &rings {
            let next = ring.iter().cycle().skip(1);
            for (a, b) in ring.iter().zip(next) {
                let along = *b - *a;
                if along.hypot() < 1e-9 {
                    continue;
                }
                // Out of the shape, across this stretch of its edge.
                let out = Vec2::new(along.y, -along.x) * way / along.hypot();
                let middle = a.midpoint(*b);
                let faces = seen(middle + out, 0.0) - seen(middle, 0.0);
                let back = seen(middle, deep) - seen(middle, 0.0);
                // A side whose depth runs back under the face is hidden.
                if faces.dot(back) <= 0.0 || faces.hypot() < 1e-9 || back.hypot() < 1e-9 {
                    continue;
                }
                let lit = (shade * (1.0 + 0.28 * faces.dot(light) / faces.hypot())).clamp(0.0, 1.0);
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let part = |part: u8| (f64::from(part) * lit).round().clamp(0.0, 255.0) as u8;
                let [red, green, blue, alpha] = colour_of;
                let ink = colour([part(red), part(green), part(blue), alpha]);
                let mut side = BezPath::new();
                side.move_to(seen(*a, 0.0));
                side.line_to(seen(*b, 0.0));
                side.line_to(seen(*b, deep));
                side.line_to(seen(*a, deep));
                side.close_path();
                walls.push((
                    seen(middle, 0.0).to_vec2().dot(back) / back.hypot(),
                    ink,
                    side,
                ));
            }
        }
        walls.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, ink, side) in &walls {
            self.scene.fill(Fill::NonZero, onto, *ink, None, side);
            // A hair of the same colour closes the joins.
            self.scene.stroke(&hair, onto, *ink, None, side);
        }
    }

    /// Draws the raised edge of a solid shape's face: `face` is its
    /// outline, placed by `at`, the edge is `wide`, and it is lit at the
    /// first of the two `lit` points and dark at the second.
    fn bevel(&mut self, face: &BezPath, at: Affine, wide: f64, lit: (Point, Point)) {
        let lit = Gradient::new_linear(lit.0, lit.1).with_stops([
            (0.0, Color::WHITE.with_alpha(0.16)),
            (0.5, Color::WHITE.with_alpha(0.0)),
            (0.5, Color::BLACK.with_alpha(0.0)),
            (1.0, Color::BLACK.with_alpha(0.16)),
        ]);
        self.scene.push_clip_layer(Fill::NonZero, at, face);
        // More so towards the edge.
        for band in 1..=4 {
            let line = Stroke::new(2.0 * wide * f64::from(band) / 4.0).with_join(Join::Round);
            self.scene.stroke(&line, at, &lit, None, face);
        }
        self.scene.pop_layer();
    }

    /// Draws `shape` with a sharp edge and no reflection.
    fn whole(&mut self, shape: &opal_pptx::Shape, frame: Frame, onto: Affine, scale: f64) {
        let own = Rect::new(0.0, 0.0, frame.width, frame.height);
        let body = self.seen.as_ref().is_none_or(|seen| seen.body);
        match &shape.kind {
            ShapeKind::Picture { .. } | ShapeKind::Chart(_) if !body => {}
            ShapeKind::Picture {
                part,
                recolour,
                crop,
                outlines,
                line,
                opacity,
                ..
            } => {
                let at = onto * placed(frame, true);
                let (mut within, mut edge) = paths(outlines);
                if within.is_empty() {
                    within = own.to_path(0.1);
                    edge = own.to_path(0.1);
                }
                for shadow in [&shape.glow, &shape.shadow].into_iter().flatten() {
                    let places = (onto, placed(frame, true));
                    cast_shadow(self.scene, shadow, places, &within, None, scale);
                }
                let blur = recolour::blur_of(shape, *crop);
                let part = recolour::name(part, recolour.as_ref(), blur);
                self.picture(&part, *crop, at, own, Some(&within), *opacity);
                if let Some(inner) = &shape.inner {
                    inner_shadow(self.scene, inner, at, &within, scale);
                }
                if let Some(line) = line.filter(|line| line.width > 0.0) {
                    draw_line(self.scene, &line, at, edge);
                }
            }
            ShapeKind::Chart(chart) => self.chart(chart, own, onto * placed(frame, true)),
            ShapeKind::Geometry {
                outlines,
                fill,
                line,
                text,
            } => {
                let at = onto * placed(frame, true);
                let (filled, stroked) = paths(outlines);
                let line = line.filter(|line| line.width > 0.0);
                let effects = [&shape.glow, &shape.shadow];
                for shadow in effects.into_iter().flatten().filter(|_| body) {
                    // An unfilled shape's line casts the shadow.
                    let (behind, width) = match (fill, line) {
                        (Some(_), _) => (&filled, None),
                        (None, Some(line)) => (&stroked, Some(line.width / POINT)),
                        (None, None) => (&filled, Some(0.0)),
                    };
                    if width != Some(0.0) {
                        let places = (onto, placed(frame, true));
                        cast_shadow(self.scene, shadow, places, behind, width, scale);
                    }
                }
                if let Some(fill) = fill.as_ref().filter(|_| body) {
                    self.fill(fill, at, &filled, own);
                    // Inside what fills it, and under its line.
                    if let Some(inner) = &shape.inner {
                        inner_shadow(self.scene, inner, at, &filled, scale);
                    }
                }
                if let Some(line) = line.filter(|_| body) {
                    draw_line(self.scene, &line, at, stroked);
                }
                if let Some(text) = text {
                    // Text is never mirrored: a shape turned upside down
                    // by a flip turns its text with it, and that is all.
                    self.text(text, frame, onto * placed(frame, false));
                }
            }
        }
    }

    /// Fills `path` (in a box `bounds`, placed by `at`) with `fill`.
    fn fill(&mut self, fill: &SlideFill, at: Affine, path: &BezPath, bounds: Rect) {
        let brush = match fill {
            SlideFill::Solid(rgba) => Brush::Solid(colour(*rgba)),
            SlideFill::Gradient {
                stops,
                angle,
                radial,
            } => blended(stops, *angle, *radial, bounds),
            SlideFill::Picture { part, crop } => {
                self.picture(part, *crop, at, bounds, Some(path), 1.0);
                return;
            }
            SlideFill::Pattern { rows, fore, back } => {
                // One square of the pattern is a pixel of a screen at 96
                // to the inch, whatever size the slide is shown.
                let tile = ImageBrush::new(pattern_tile(*rows, *fore, *back))
                    .with_extend(Extend::Repeat)
                    .with_quality(ImageQuality::Medium);
                self.scene.fill(
                    Fill::NonZero,
                    at,
                    &tile,
                    Some(Affine::scale(PATTERN_SQUARE)),
                    path,
                );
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
        opacity: f64,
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
        #[allow(clippy::cast_possible_truncation)]
        let brush = ImageBrush::new(image.clone()).with_alpha(opacity as f32);
        self.scene.draw_image(&brush, stretch);
        self.scene.pop_layer();
    }

    /// Draws a shape's text. `at` places the shape's own box, unmirrored.
    #[allow(clippy::cast_possible_truncation)]
    fn text(&mut self, body: &TextBody, frame: Frame, at: Affine) {
        if let Some(warp) = body.warp {
            let (room, turned) = room_in(body, frame);
            self.warped(body, warp, room, at * turned);
            return;
        }
        let laid = self.laid(body, frame);
        for index in 0..laid.placed.len() {
            let hidden = self
                .seen
                .as_ref()
                .is_some_and(|seen| seen.paragraphs.get(index) == Some(&false));
            if hidden {
                continue;
            }
            let place = at * laid.place(index);
            let paragraph = &laid.placed[index];
            let row = place.transform_rect_bbox(paragraph.lines());
            self.lines = Some(self.lines.map_or(row, |lines| lines.union(row)));
            draw_layout(
                self.scene,
                &paragraph.layout,
                place,
                &paragraph.colours,
                None,
            );
            laid.bullet(self.scene, index, at);
        }
    }

    /// Lays out a shape's words in its box `frame`, each paragraph where
    /// it goes: not for words bent into a shape.
    #[allow(clippy::cast_possible_truncation)]
    fn laid(&mut self, body: &TextBody, frame: Frame) -> Laid {
        let (room, turned) = room_in(body, frame);
        let (left, top, inner) = (room.x0, room.y0, (room.width(), room.height()));
        let mut placed = Vec::with_capacity(body.paragraphs.len());
        let mut y = 0.0;
        for (index, paragraph) in body.paragraphs.iter().enumerate() {
            if index > 0 {
                y += paragraph.space_before * body.scale;
            }
            let margin = paragraph.margin / POINT;
            let room = (inner.0 - margin).max(1.0);
            let (mut layout, colours) =
                self.tabbed(paragraph, body, body.wrap.then_some(room as f32));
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
                (room - f64::from(layout.width())) * share(paragraph.align)
            };
            let bullet = paragraph.bullet.as_ref().map(|bullet| {
                let mark = match bullet {
                    Bullet::Mark(mark) => mark.clone(),
                    Bullet::Number(number) => format!("{number}."),
                };
                (
                    self.bullet(&mark, matches!(bullet, Bullet::Number(_)), paragraph, body),
                    -paragraph.indent / POINT,
                )
            });
            let height = f64::from(layout.height());
            placed.push(Placed {
                said: said(paragraph),
                layout,
                colours,
                x: margin + slack,
                y,
                bullet,
            });
            y += height;
            // The space below the last paragraph is below the text.
            if index + 1 < body.paragraphs.len() {
                y += paragraph.space_after * body.scale;
            }
        }
        let down = top
            + match body.anchor {
                Anchor::Top => 0.0,
                Anchor::Middle => (inner.1 - y) / 2.0,
                Anchor::Bottom => inner.1 - y,
            };
        Laid {
            placed,
            from: Vec2::new(left, down),
            turned,
        }
    }

    /// Draws a shape's words stretched to fill `room` and bent into
    /// `warp`'s shape, as word art is: each letter as its outline.
    fn warped(&mut self, body: &TextBody, warp: Warp, room: Rect, at: Affine) {
        // Each paragraph on its own lines, unwrapped, one under another.
        let mut placed = Vec::with_capacity(body.paragraphs.len());
        let mut height = 0.0;
        for paragraph in &body.paragraphs {
            let (layout, colours) = self.tabbed(paragraph, body, None);
            let top = height;
            height += f64::from(layout.height());
            placed.push((layout, colours, top, paragraph.align));
        }
        let width = placed
            .iter()
            .map(|(layout, ..)| f64::from(layout.width()))
            .fold(0.0, f64::max);
        // Every run's letters, where the lines put them.
        let mut runs = Vec::new();
        for (index, (layout, colours, top, align)) in placed.iter().enumerate() {
            let hidden = self
                .seen
                .as_ref()
                .is_some_and(|seen| seen.paragraphs.get(index) == Some(&false));
            let slack = (width - f64::from(layout.width())) * share(*align);
            for line in layout.lines() {
                for item in line.items() {
                    let PositionedLayoutItem::GlyphRun(run) = item else {
                        continue;
                    };
                    let ink = colours
                        .get(run.style().brush as usize)
                        .or(colours.first())
                        .cloned()
                        .unwrap_or(Ink::plain(Color::BLACK));
                    if let Some(letters) = opal_render::text::run_path(&run) {
                        let place = Affine::translate((slack, top - ink.rise));
                        runs.push((place * letters, ink, hidden));
                    }
                }
            }
        }
        // The letters themselves fill the room, not the lines they sit
        // on: hidden ones too, so that the rest don't move as they come.
        let Some(inked) = runs
            .iter()
            .map(|(letters, ..)| letters.bounding_box())
            .filter(|bounds| bounds.width() > 0.0 && bounds.height() > 0.0)
            .reduce(|all, bounds| all.union(bounds))
        else {
            return;
        };
        if room.width() <= 0.0 || room.height() <= 0.0 {
            return;
        }
        let warp = warp.fitted(inked.width(), inked.height(), room.width(), room.height());
        let bend = |point: Point| {
            let (across, down) = warp.bent(
                (point.x - inked.x0) / inked.width(),
                (point.y - inked.y0) / inked.height(),
            );
            Point::new(
                room.x0 + across * room.width(),
                room.y0 + down * room.height(),
            )
        };
        let whole = at.transform_rect_bbox(room);
        self.lines = Some(self.lines.map_or(whole, |lines| lines.union(whole)));
        for (letters, ink, hidden) in &runs {
            if *hidden {
                continue;
            }
            let shaped = bend_path(letters, &bend, inked.width() / BEND_STEPS);
            self.bent_ink(&shaped, ink, room, at);
        }
    }

    /// Inks one run of bent words, `shaped` already: its shadow, its
    /// fill and its line.
    fn bent_ink(&mut self, shaped: &BezPath, ink: &Ink, room: Rect, at: Affine) {
        if let Some((shade, blur, fall)) = ink.shadow {
            // As for straight words: a soft shadow is the letters
            // again a few times, each fainter and a little aside.
            // Hollow letters cast the shadow of their line.
            let edge = ink
                .outline
                .filter(|_| ink.blend.is_none() && ink.colour.components[3] <= 0.0)
                .map(|(_, width)| Stroke::new(width).with_join(Join::Round));
            let mut cast = |aside: Vec2, shade: Color| {
                let place = at * Affine::translate(aside);
                match &edge {
                    Some(edge) => self.scene.stroke(edge, place, shade, None, shaped),
                    None => self.scene.fill(Fill::NonZero, place, shade, None, shaped),
                }
            };
            let spread = blur * 0.35;
            if spread > 0.1 {
                for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                    let aside = fall + Vec2::new(x * spread, y * spread);
                    cast(aside, shade.multiply_alpha(0.2));
                }
            }
            cast(
                fall,
                shade.multiply_alpha(if spread > 0.1 { 0.6 } else { 1.0 }),
            );
        }
        if let Some(blend) = &ink.blend {
            // One blend across all the words, as across a shape.
            let brush = blended(&blend.stops, blend.angle, blend.radial, room);
            self.scene.fill(Fill::NonZero, at, &brush, None, shaped);
        } else if ink.colour.components[3] > 0.0 {
            self.scene.fill(Fill::NonZero, at, ink.colour, None, shaped);
        }
        if let Some((colour, width)) = ink.outline {
            let edge = Stroke::new(width).with_join(Join::Round);
            self.scene.stroke(&edge, at, colour, None, shaped);
        }
    }

    /// Lays out a paragraph and breaks its lines in `room`, the text
    /// after each tab at the tab stop it reaches.
    fn tabbed(
        &mut self,
        paragraph: &Paragraph,
        body: &TextBody,
        room: Option<f32>,
    ) -> (Layout<u32>, Vec<Ink>) {
        // A tab is a gap as wide as it takes to reach its stop, which is
        // known only once all before it is laid out: so one more is
        // settled each time round.
        let mut gaps = Vec::new();
        loop {
            let (mut layout, colours, tabs) = self.paragraph(paragraph, body, &gaps);
            layout.break_all_lines(room);
            if gaps.len() >= tabs.min(MOST_TABS) {
                return (layout, colours);
            }
            let gap = tab_gap(&layout, gaps.len(), paragraph);
            gaps.push(gap);
        }
    }

    /// Lays out one paragraph's runs, in points, before its lines are
    /// broken, each tab in it a gap as wide as `gaps` says (none, past
    /// those); with each run's colour and how many tabs it has.
    #[allow(clippy::cast_possible_truncation)]
    fn paragraph(
        &mut self,
        paragraph: &Paragraph,
        body: &TextBody,
        gaps: &[f32],
    ) -> (Layout<u32>, Vec<Ink>, usize) {
        let mut words = String::new();
        let mut ranges = Vec::with_capacity(paragraph.runs.len());
        let mut tabs = Vec::new();
        // The letters typed small that are shown as small capitals, and
        // the size of the text they are in.
        let mut small = Vec::new();
        for run in &paragraph.runs {
            let from = words.len();
            for letter in run.text.chars() {
                match letter {
                    // A vertical tab is how some files keep a line break.
                    '\u{b}' => words.push('\n'),
                    // A tab draws nothing itself: its gap goes before it.
                    '\t' => {
                        tabs.push(words.len());
                        words.push('\u{200b}');
                    }
                    letter if run.capitals == Capitals::None => words.push(letter),
                    letter => {
                        let start = words.len();
                        words.extend(letter.to_uppercase());
                        if run.capitals == Capitals::Small && letter.is_lowercase() {
                            small.push((start..words.len(), run.size));
                        }
                    }
                }
            }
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
        // The size of the paragraph's end is an empty paragraph's height
        // only: it never makes lines of words taller.
        let size = paragraph.runs.last().map_or(paragraph.size, |run| run.size);
        builder.push_default(StyleProperty::FontSize((size * body.scale) as f32));
        builder.push_default(StyleProperty::LineHeight(match paragraph.line_height {
            Some(points) => LineHeight::Absolute((points * body.scale) as f32),
            None => LineHeight::MetricsRelative(spacing),
        }));
        builder.push_default(StyleProperty::FontFamily(FontFamily::List(Cow::Owned(
            fonts.families("", None),
        ))));
        let mut colours = Vec::with_capacity(paragraph.runs.len().max(1));
        for (run, range) in paragraph.runs.iter().zip(ranges) {
            let range = || range.clone();
            let index = u32::try_from(colours.len()).unwrap_or(0);
            // Raised or lowered text is two thirds the size, as in
            // PowerPoint.
            let size = run.size * body.scale * if run.rise == 0.0 { 1.0 } else { RAISED };
            colours.push(Ink::of(run, body.scale));
            if run.letter_spacing != 0.0 {
                builder.push(
                    StyleProperty::LetterSpacing((run.letter_spacing * body.scale) as f32),
                    range(),
                );
            }
            builder.push(StyleProperty::Brush(index), range());
            builder.push(StyleProperty::FontSize(size as f32), range());
            if let Some(font) = &run.font {
                builder.push(
                    StyleProperty::FontFamily(FontFamily::List(Cow::Owned(
                        fonts.families(&self.fonts.list(font), Some(self.fonts.scope)),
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
            if run.strike {
                builder.push(StyleProperty::Strikethrough(true), range());
            }
        }
        for (range, size) in small {
            let size = size * body.scale * SMALL_CAPITAL;
            builder.push(StyleProperty::FontSize(size as f32), range);
        }
        if colours.is_empty() {
            colours.push(Ink::plain(Color::BLACK));
        }
        for (tab, index) in tabs.iter().enumerate() {
            builder.push_inline_box(InlineBox {
                id: tab as u64,
                kind: InlineBoxKind::InFlow,
                index: *index,
                width: gaps.get(tab).copied().unwrap_or(0.0),
                height: 0.0,
                baseline: None,
                vertical_align: VerticalAlign::default(),
            });
        }
        (builder.build(&words), colours, tabs.len())
    }

    /// Lays out a paragraph's bullet, in the look of its first run.
    #[allow(clippy::cast_possible_truncation)]
    /// A number is as bold and slanted as that run too.
    fn bullet(
        &mut self,
        mark: &str,
        number: bool,
        paragraph: &Paragraph,
        body: &TextBody,
    ) -> Layout<u32> {
        let first = paragraph.runs.first();
        let size = first.map_or(paragraph.size, |run| run.size) * body.scale;
        let (font_cx, layout_cx, fonts) = self.text.parts();
        let mut builder = layout_cx.ranged_builder(font_cx, mark, 1.0, false);
        builder.push_default(StyleProperty::Brush(0));
        builder.push_default(StyleProperty::FontSize(size as f32));
        builder.push_default(StyleProperty::LineHeight(LineHeight::MetricsRelative(1.0)));
        let font = first.and_then(|run| run.font.as_deref()).unwrap_or("");
        builder.push_default(StyleProperty::FontFamily(FontFamily::List(Cow::Owned(
            fonts.families(&self.fonts.list(font), Some(self.fonts.scope)),
        ))));
        if number && first.is_some_and(|run| run.bold) {
            builder.push_default(StyleProperty::FontWeight(FontWeight::BOLD));
        }
        if number && first.is_some_and(|run| run.italic) {
            builder.push_default(StyleProperty::FontStyle(FontStyle::Italic));
        }
        let mut layout = builder.build(mark);
        layout.break_all_lines(None);
        layout
    }
}

/// How far in from the left a layout's first line starts.
fn first_offset(layout: &Layout<u32>) -> f64 {
    layout
        .lines()
        .next()
        .map_or(0.0, |line| f64::from(line.metrics().offset))
}

/// How far down a layout its first line's baseline is.
fn first_baseline(layout: &Layout<u32>) -> f32 {
    layout
        .lines()
        .next()
        .map_or(0.0, |line| line.metrics().baseline)
}

/// Draws a layout's glyphs, each run in the colour its index names.
/// Draws `layout` at `at`. Each run's brush picks its colour and how far
/// it is raised above its line from `looks`. With `only`, that one word
/// or letter of it is drawn and nothing else.
fn draw_layout(
    scene: &mut Scene,
    layout: &Layout<u32>,
    at: Affine,
    looks: &[Ink],
    only: Option<&Piece>,
) {
    for (index, line) in layout.lines().enumerate() {
        if only.is_some_and(|piece| piece.line != index) {
            continue;
        }
        for item in line.items() {
            let PositionedLayoutItem::GlyphRun(run) = item else {
                continue;
            };
            let within = only.map(|piece| (piece.from, piece.to));
            if within.is_some_and(|(from, to)| {
                run.offset() >= to || run.offset() + run.advance() <= from
            }) {
                continue;
            }
            // The run's letters in `colour`, or those of the piece alone.
            let inked = |scene: &mut Scene, at: Affine, colour: Color| match within {
                Some(within) => {
                    opal_render::text::draw_run_between(scene, &run, at, colour, within);
                }
                None => opal_render::text::draw_run(scene, &run, at, colour),
            };
            let ink = looks
                .get(run.style().brush as usize)
                .or(looks.first())
                .cloned()
                .unwrap_or(Ink::plain(Color::BLACK));
            let metrics = line.metrics();
            if let Some(behind) = ink.behind {
                let left = f64::from(run.offset());
                let (from, to) = within.map_or((f64::MIN, f64::MAX), |(from, to)| {
                    (f64::from(from), f64::from(to))
                });
                let behind_it = Rect::new(
                    left.max(from),
                    f64::from(metrics.block_min_coord),
                    (left + f64::from(run.advance())).min(to),
                    f64::from(metrics.block_max_coord),
                );
                scene.fill(Fill::NonZero, at, behind, None, &behind_it);
            }
            let at = at * Affine::translate((0.0, -ink.rise));
            if let Some((shade, blur, fall)) = ink.shadow {
                // A soft shadow is the letters again a few times, each
                // fainter and a little to one side.
                let spread = blur * 0.35;
                if spread > 0.1 {
                    let faint = shade.multiply_alpha(0.2);
                    for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                        let aside = fall + Vec2::new(x * spread, y * spread);
                        inked(scene, at * Affine::translate(aside), faint);
                    }
                }
                let middle = shade.multiply_alpha(if spread > 0.1 { 0.6 } else { 1.0 });
                inked(scene, at * Affine::translate(fall), middle);
            }
            // A blend runs across the whole of each line, so that words
            // side by side share it; its letters are drawn as shapes.
            let letters = ink
                .blend
                .as_ref()
                .and_then(|blend| Some((blend, opal_render::text::run_path(&run)?)));
            if let Some((blend, letters)) = letters {
                let across = Rect::new(
                    f64::from(metrics.offset),
                    f64::from(metrics.block_min_coord),
                    f64::from(metrics.offset + metrics.advance),
                    f64::from(metrics.block_max_coord),
                );
                let brush = blended(&blend.stops, blend.angle, blend.radial, across);
                // One piece of letters drawn as shapes is cut from them.
                let cut = within.map(|(from, to)| {
                    Rect::new(f64::from(from), across.y0, f64::from(to), across.y1)
                });
                if let Some(cut) = cut {
                    scene.push_clip_layer(Fill::NonZero, at, &cut);
                }
                scene.fill(Fill::NonZero, at, &brush, None, &letters);
                if cut.is_some() {
                    scene.pop_layer();
                }
            } else {
                inked(scene, at, ink.colour);
            }
            if let Some((line, width)) = ink.outline {
                match within {
                    Some(within) => {
                        opal_render::text::outline_run_between(
                            scene, &run, at, line, width, within,
                        );
                    }
                    None => opal_render::text::outline_run(scene, &run, at, line, width),
                }
            }
        }
    }
}

/// A paragraph's text as [`Painter::paragraph`] lays it out, letter for
/// letter: a line break for a vertical tab, a gap's place for a tab, and
/// capitals where its runs are set in them.
fn said(paragraph: &Paragraph) -> String {
    let mut words = String::new();
    for run in &paragraph.runs {
        for letter in run.text.chars() {
            match letter {
                '\u{b}' => words.push('\n'),
                '\t' => words.push('\u{200b}'),
                letter if run.capitals == Capitals::None => words.push(letter),
                letter => words.extend(letter.to_uppercase()),
            }
        }
    }
    words
}

/// One word or letter of a paragraph that is laid out.
#[derive(Debug, Clone, PartialEq)]
struct Piece {
    /// What it says.
    text: String,
    /// Which of the paragraph's lines it is on.
    line: usize,
    /// Where along that line it starts and ends.
    from: f32,
    to: f32,
    /// The top of its line, and how high the line is.
    top: f32,
    high: f32,
}

/// The words of a paragraph laid out as `layout`, or with `letters` its
/// letters, each with where it is. `said` is the paragraph's text as it
/// was laid out. Spaces are no one's.
fn pieces(layout: &Layout<u32>, said: &str, letters: bool) -> Vec<Piece> {
    let mut found: Vec<Piece> = Vec::new();
    for (index, line) in layout.lines().enumerate() {
        let metrics = line.metrics();
        let (top, high) = (
            metrics.block_min_coord,
            metrics.block_max_coord - metrics.block_min_coord,
        );
        // Whether the piece before goes on into the next letter.
        let mut open = false;
        let mut done = None;
        for item in line.items() {
            let PositionedLayoutItem::GlyphRun(glyphs) = item else {
                open = false;
                continue;
            };
            // A run in more than one look comes round once for each.
            let run = glyphs.run();
            if done == Some(run.index()) {
                continue;
            }
            done = Some(run.index());
            let mut x = glyphs.offset();
            for cluster in run.visual_clusters() {
                let (from, to) = (x, x + cluster.advance());
                x = to;
                let text = said.get(cluster.text_range()).unwrap_or_default();
                if text.trim().is_empty() || text.contains('\u{200b}') {
                    open = false;
                    continue;
                }
                match found.last_mut().filter(|_| open && !letters) {
                    Some(word) => {
                        word.text.push_str(text);
                        word.from = word.from.min(from);
                        word.to = word.to.max(to);
                    }
                    None => found.push(Piece {
                        text: text.to_owned(),
                        line: index,
                        from,
                        to,
                        top,
                        high,
                    }),
                }
                open = true;
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_colour_is_shifted_by_hue_strength_and_lightness() {
        let red = [255, 0, 0, 200];
        // Nothing moved leaves it as it is, and keeps how solid it is.
        assert_eq!(shifted(red, ([0, 0, 0], 1.0)), red);
        assert_eq!(
            shifted([12, 200, 90, 255], ([40, -10, 5], 0.0)),
            [12, 200, 90, 255]
        );
        // A third of a turn makes red green, and two thirds blue.
        assert_eq!(shifted(red, ([120, 0, 0], 1.0)), [0, 255, 0, 200]);
        assert_eq!(shifted(red, ([240, 0, 0], 1.0)), [0, 0, 255, 200]);
        // Lighter by half is white; half-way there is pink.
        assert_eq!(shifted(red, ([0, 0, 50], 1.0)), [255, 255, 255, 200]);
        assert_eq!(shifted(red, ([0, 0, 50], 0.5)), [255, 128, 128, 200]);
        // With no strength left it is grey.
        assert_eq!(shifted(red, ([0, -100, 0], 1.0)), [128, 128, 128, 200]);
    }

    #[test]
    fn a_paths_reach_is_never_less_than_its_length() {
        let mut path = BezPath::new();
        path.move_to((0.0, 0.0));
        path.line_to((30.0, 0.0));
        path.quad_to((30.0, 40.0), (0.0, 40.0));
        path.close_path();
        // 30 along, 40 down and 30 back for the curve, and 40 to close.
        assert!((reach(&path) - 140.0).abs() < 1e-9);
        assert!(reach(&path) >= path.perimeter(0.01));
    }

    #[test]
    fn every_stand_in_font_ships_with_opal_in_four_faces() {
        let mut text = TextLayout::new();
        for (from, family) in SAME_WIDTHS {
            let faces = opal_render::fonts::BUNDLED
                .iter()
                .filter(|font| font.family == *family)
                .count();
            assert_eq!(faces, 4, "{family}, in place of {from}");
            assert!(text.has_family(family, None), "{family}");
            assert_eq!(stand_in(&from.to_uppercase()), Some(*family));
        }
        // Each bundled file names the family it is listed under.
        for font in opal_render::fonts::BUNDLED {
            let names = opal_render::fonts::family_names(font.data);
            assert!(
                names.iter().any(|name| name == font.family),
                "{}",
                font.file
            );
        }
    }
}
