//! A slide as something to draw: its shapes with where they finally sit,
//! their fills and outlines, and their text with every property worked
//! out through the slide, its layout, its master and the theme.
//!
//! Lengths are in EMUs (914,400 to the inch), as the file has them, and
//! text sizes in points. Whatever isn't understood is named in
//! [`Drawing::unknown`] and left out; one odd shape never costs the slide.

use std::collections::BTreeSet;
use std::io::{Read, Seek};

use roxmltree::Node;

use crate::colour::{Palette, Rgba};
use crate::geometry::{self, Outline};
use crate::text::{self, Chain, TextBody};
use crate::timeline::Timeline;
use crate::{Links, Parts, RELATIONSHIPS};

/// Every slide a show shows, ready to draw.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Deck {
    /// The slides' width and height.
    pub size: (f64, f64),
    /// The slides, in order, without the hidden ones.
    pub slides: Vec<Drawing>,
    /// The font files the presentation carries, as TrueType or OpenType
    /// files; one it carries compressed is left out.
    pub fonts: Vec<Vec<u8>>,
}

/// One slide to draw.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Drawing {
    /// What fills the slide behind everything; `None` is white.
    pub background: Option<Fill>,
    /// Its shapes, from the back to the front: the master's, the layout's,
    /// then its own.
    pub shapes: Vec<Shape>,
    /// What the slide has that isn't drawn, such as "chart", each once.
    pub unknown: BTreeSet<String>,
    /// Its animations.
    pub timeline: Timeline,
    /// How many seconds it takes to come in, when it comes in by Morph.
    pub morph: Option<f64>,
    /// What Morph takes from the slide before, piece by piece.
    pub morph_by: MorphBy,
}

/// What a slide coming in by Morph matches with the slide before it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum MorphBy {
    /// Whole shapes.
    #[default]
    Shape,
    /// Shapes, and the words in them one by one.
    Word,
    /// Shapes, and the letters in them one by one.
    Letter,
}

impl Drawing {
    /// The fonts the slide's text names, each once.
    #[must_use]
    pub fn fonts(&self) -> BTreeSet<String> {
        let bodies = self.shapes.iter().filter_map(|shape| match &shape.kind {
            ShapeKind::Geometry { text, .. } => text.as_ref(),
            ShapeKind::Picture { .. } | ShapeKind::Chart(_) => None,
        });
        // A graph's words are all in one font.
        let graphs = self.shapes.iter().filter_map(|shape| match &shape.kind {
            ShapeKind::Chart(chart) => chart.font.as_deref(),
            _ => None,
        });
        bodies
            .flat_map(|body| &body.paragraphs)
            .flat_map(|paragraph| &paragraph.runs)
            .filter(|run| !run.text.trim().is_empty())
            .filter_map(|run| run.font.as_deref())
            .chain(graphs)
            .map(str::trim)
            .filter(|font| !font.is_empty())
            .map(str::to_owned)
            .collect()
    }
}

/// One shape, placed.
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    /// Where it is on the slide.
    pub frame: Frame,
    /// What it is.
    pub kind: ShapeKind,
    /// The shadow it casts, if any.
    pub shadow: Option<Shadow>,
    /// The glow round it, if any: a shadow that falls nowhere.
    pub glow: Option<Shadow>,
    /// The shadow that falls inside it from its own edge, if any.
    pub inner: Option<Shadow>,
    /// The ids an animation can name it by: its own, then those of the
    /// groups it is in. Empty for a master's or a layout's shape.
    pub ids: Vec<u32>,
    /// The name the file gives it; empty for a master's or a layout's
    /// shape.
    pub name: String,
    /// How far in from its edge it fades away: 0 for a sharp edge.
    pub soft: f64,
    /// How far it is blurred: 0 when it isn't.
    pub blur: f64,
    /// Its reflection beneath it, if it has one.
    pub reflection: Option<Reflection>,
    /// How it is made solid, when it is: turned, deep or bevelled.
    pub solid: Option<crate::Solid>,
}

/// A shape's reflection: itself upside down beneath it, fading away.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reflection {
    /// How far beneath the shape it starts.
    pub gap: f64,
    /// How solid it is where it starts, from 0 to 1.
    pub start: f64,
    /// How solid it is where it ends.
    pub end: f64,
    /// How far down the shape's height it reaches, from 0 to 1.
    pub reach: f64,
}

/// How a picture's colours are changed from the file's.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Recolour {
    /// Whether it is shown in greys.
    pub grey: bool,
    /// The two colours it is shown in, from its darks to its lights.
    pub duotone: Option<(Rgba, Rgba)>,
    /// How bright a part has to be to show white, from 0 to 1, where it
    /// is shown in black and white only.
    pub threshold: Option<f64>,
    /// How much brighter it is, from -1 to 1: at 1 black is mid grey.
    pub bright: f64,
    /// How much more contrast it has, from -1 (flat grey) to 1.
    pub contrast: f64,
    /// A colour it has, and the colour shown in its place.
    pub swap: Option<(Rgba, Rgba)>,
}

impl Recolour {
    /// What a `blip` says of its picture's colours, if anything.
    fn read(blip: Node<'_, '_>, palette: &Palette) -> Option<Self> {
        let part = |node: Node<'_, '_>, name: &str| {
            number(node, name).map_or(0.0, |value| (value / 100_000.0).clamp(-1.0, 1.0))
        };
        let light = child(blip, "lum");
        let read = Self {
            grey: child(blip, "grayscl").is_some(),
            duotone: child(blip, "duotone").and_then(|two| {
                let mut two = palette.colours(two);
                Some((two.next()?, two.next()?))
            }),
            threshold: child(blip, "biLevel")
                .map(|level| number(level, "thresh").map_or(0.5, |at| at / 100_000.0)),
            bright: light.map_or(0.0, |light| part(light, "bright")),
            contrast: light.map_or(0.0, |light| part(light, "contrast")),
            swap: child(blip, "clrChange").and_then(|change| {
                let from = palette.colour(child(change, "clrFrom")?)?;
                let to = palette.colour(child(change, "clrTo")?)?;
                Some((from, to))
            }),
        };
        (read != Self::default()).then_some(read)
    }
}

/// A shadow cast behind a shape, a picture or text.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shadow {
    /// Its colour.
    pub colour: Rgba,
    /// How far its edge is softened.
    pub blur: f64,
    /// How far across it falls from what casts it.
    pub x: f64,
    /// How far down.
    pub y: f64,
    /// Whether the way it falls turns with a shape that is turned.
    pub turns: bool,
}

/// The shadow among `effects` (an `effectLst`), if there is one.
pub(crate) fn shadow(effects: Node<'_, '_>, palette: &Palette) -> Option<Shadow> {
    // One of the ready-made shadows falls the same way, with a hard edge.
    let cast = child(effects, "outerShdw").or_else(|| child(effects, "prstShdw"))?;
    Some(cast_by(cast, palette))
}

/// The shadow `cast` describes: how far it falls and which way, how soft
/// it is, and its colour.
fn cast_by(cast: Node<'_, '_>, palette: &Palette) -> Shadow {
    let far = number(cast, "dist").unwrap_or(0.0);
    // Sixty-thousandths of a degree, clockwise from the right.
    let (sin, cos) = (number(cast, "dir").unwrap_or(0.0) / 60_000.0)
        .to_radians()
        .sin_cos();
    Shadow {
        colour: palette.colour(cast).unwrap_or([0, 0, 0, 255]),
        blur: number(cast, "blurRad").unwrap_or(0.0),
        x: far * cos,
        y: far * sin,
        turns: cast.attribute("rotWithShape") != Some("0"),
    }
}

/// How far in a shape's edge fades, how far it is blurred, and its
/// reflection, from its properties.
fn edges(properties: Option<Node<'_, '_>>) -> (f64, f64, Option<Reflection>) {
    let Some(effects) = properties.and_then(|properties| child(properties, "effectLst")) else {
        return (0.0, 0.0, None);
    };
    let far = |name: &str| {
        child(effects, name)
            .and_then(|edge| number(edge, "rad"))
            .map_or(0.0, |far| far.max(0.0))
    };
    let (soft, blur) = (far("softEdge"), far("blur"));
    let reflection = child(effects, "reflection").map(|mirrored| {
        let part = |name: &str, otherwise: f64| {
            number(mirrored, name).map_or(otherwise, |value| (value / 100_000.0).clamp(0.0, 1.0))
        };
        Reflection {
            gap: number(mirrored, "dist").unwrap_or(0.0).max(0.0),
            start: part("stA", 1.0),
            end: part("endA", 0.0),
            reach: part("endPos", 1.0),
        }
    });
    (soft, blur, reflection)
}

/// A shape's shadow and glow, from its properties; the other effects
/// there that Opal doesn't draw are noted.
fn effects(
    properties: Option<Node<'_, '_>>,
    palette: &Palette,
    unknown: &mut BTreeSet<String>,
) -> (Option<Shadow>, Option<Shadow>, Option<Shadow>) {
    let Some(effects) = properties.and_then(|properties| child(properties, "effectLst")) else {
        return (None, None, None);
    };
    if effects.children().filter(Node::is_element).any(|effect| {
        !matches!(
            effect.tag_name().name(),
            "outerShdw" | "prstShdw" | "innerShdw" | "glow" | "softEdge" | "reflection" | "blur"
        )
    }) {
        unknown.insert("effects".to_owned());
    }
    let glow = child(effects, "glow").map(|glow| Shadow {
        colour: palette.colour(glow).unwrap_or([255, 255, 255, 255]),
        blur: number(glow, "rad").unwrap_or(0.0),
        x: 0.0,
        y: 0.0,
        turns: true,
    });
    // An inner shadow always turns with its shape.
    let inner = child(effects, "innerShdw").map(|cast| Shadow {
        turns: true,
        ..cast_by(cast, palette)
    });
    (shadow(effects, palette), glow, inner)
}

/// A shape's box before it is turned: its left, top, width and height,
/// then its turn clockwise about its centre in degrees, and its flips.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Frame {
    /// Left edge.
    pub x: f64,
    /// Top edge.
    pub y: f64,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
    /// Degrees clockwise.
    pub rotation: f64,
    /// Mirrored left to right.
    pub flip_h: bool,
    /// Mirrored top to bottom.
    pub flip_v: bool,
}

/// What a shape is.
#[derive(Debug, Clone, PartialEq)]
pub enum ShapeKind {
    /// A drawn shape, with any text in it.
    Geometry {
        /// Its outlines, in its own box with the top left at the origin.
        outlines: Vec<Outline>,
        /// Its fill, if it has one.
        fill: Option<Fill>,
        /// Its line, if it has one.
        line: Option<Line>,
        /// Its text, if it has any.
        text: Option<TextBody>,
    },
    /// A picture.
    Picture {
        /// The part of the file that holds it, such as
        /// `ppt/media/image1.png`.
        part: String,
        /// How its colours are changed, when they are.
        recolour: Option<Recolour>,
        /// How much is cut from its left, top, right and bottom, each as a
        /// fraction of its size.
        crop: [f64; 4],
        /// The video or sound it stands for, when it is one's poster or
        /// icon.
        media: Option<Media>,
        /// The outlines it shows inside, in its own box with the top
        /// left at the origin.
        outlines: Vec<Outline>,
        /// The line round it, if it has one.
        line: Option<Line>,
        /// How solid it is, from 0 (not seen) to 1.
        opacity: f64,
    },
    /// A graph.
    Chart(Box<crate::chart::Chart>),
}

/// A video or sound on a slide, played where its picture is.
#[derive(Debug, Clone, PartialEq)]
pub struct Media {
    /// The part of the file that holds it, such as `ppt/media/media1.mp4`;
    /// empty for one the file only links to.
    pub part: String,
    /// For one the file only links to, the link as the file writes it.
    pub link: Option<String>,
    /// How many slides a sound plays for, counting this one.
    pub slides: usize,
    /// Whether it has pictures: a video, not a sound.
    pub video: bool,
    /// The seconds left off its start.
    pub trim_start: f64,
    /// The seconds left off its end.
    pub trim_end: f64,
    /// Whether it starts again when it ends.
    pub looped: bool,
    /// How loud it plays, from 0 to 1.
    pub volume: f64,
    /// Whether it waits to be clicked itself, where the slide's own
    /// animations never start it.
    pub waits: bool,
}

/// Whether the shape with this `id` is only ever started by a click on a
/// shape: something starts it, and nothing in the slide's main sequence.
fn waits(document: &roxmltree::Document<'_>, id: &str) -> bool {
    let starts = |within: Node<'_, '_>| {
        within.descendants().any(|node| {
            node.has_tag_name("cmd")
                && node.descendants().any(|target| {
                    target.has_tag_name("spTgt") && target.attribute("spid") == Some(id)
                })
        })
    };
    let root = document.root_element();
    let main = root
        .descendants()
        .find(|node| node.has_tag_name("cTn") && node.attribute("nodeType") == Some("mainSeq"));
    starts(root) && !main.is_some_and(starts)
}

/// The ids of the videos and sounds that get a click of their own after
/// the slide's: those that wait for a click on themselves, apart from the
/// one that plays with the slide for want of anything else, and the
/// first sound beside a video.
pub(crate) fn clicked_media(document: &roxmltree::Document<'_>) -> Vec<u32> {
    // Each video or sound: its id, whether it is a video, whether it waits.
    let all: Vec<(u32, bool, bool)> = document
        .root_element()
        .descendants()
        .filter(|node| node.has_tag_name("pic"))
        .filter_map(|node| {
            let about = path(node, &["nvPicPr", "nvPr"])?;
            let video = child(about, "videoFile").is_some();
            if !video && child(about, "audioFile").is_none() {
                return None;
            }
            let id = path(node, &["nvPicPr", "cNvPr"])?.attribute("id")?;
            Some((id.parse().ok()?, video, waits(document, id)))
        })
        .collect();
    let Some(main) = all.iter().min_by_key(|(_, video, waits)| (*waits, !video)) else {
        return Vec::new();
    };
    let sound = Some(main).filter(|main| main.1).and_then(|_| {
        all.iter()
            .filter(|(_, video, _)| !video)
            .min_by_key(|(.., waits)| *waits)
    });
    all.iter()
        .filter(|media| media.2 && media.0 != main.0 && sound.is_none_or(|s| s.0 != media.0))
        .map(|media| media.0)
        .collect()
}

/// The video or sound a picture stands for: kept in the file, or linked
/// to.
fn media(node: Node<'_, '_>, links: &Links) -> Option<Media> {
    let about = path(node, &["nvPicPr", "nvPr"])?;
    let video = child(about, "videoFile").is_some();
    if !video && child(about, "audioFile").is_none() {
        return None;
    }
    let kept = about
        .descendants()
        .find(|found| found.tag_name().name() == "media");
    let embedded = kept
        .and_then(|kept| kept.attribute((RELATIONSHIPS, "embed")))
        .and_then(|id| links.target(id));
    let (part, link) = if let Some(part) = embedded {
        (part, None)
    } else {
        // The newer link first: it is the one PowerPoint keeps up to date.
        let named = child(about, "videoFile").or_else(|| child(about, "audioFile"));
        let link = [kept, named]
            .into_iter()
            .flatten()
            .filter_map(|node| node.attribute((RELATIONSHIPS, "link")))
            .find_map(|id| links.outside(id))?;
        (String::new(), Some(link.to_owned()))
    };
    let trim = kept.and_then(|kept| child(kept, "trim"));
    let seconds = |name| {
        trim.and_then(|trim| number(trim, name))
            .filter(|ms| ms.is_finite() && *ms > 0.0)
            .map_or(0.0, |ms| ms / 1000.0)
    };
    // How it plays is with the slide's timings, under the shape's id.
    let id = path(node, &["nvPicPr", "cNvPr"]).and_then(|named| named.attribute("id"));
    let playing = id.and_then(|id| {
        node.document().root_element().descendants().find(|found| {
            found.tag_name().name() == "cMediaNode"
                && found.descendants().any(|target| {
                    target.tag_name().name() == "spTgt" && target.attribute("spid") == Some(id)
                })
        })
    });
    let muted =
        playing.is_some_and(|playing| matches!(playing.attribute("mute"), Some("1" | "true")));
    // A sound may carry on over the slides that follow.
    let slides = playing
        .filter(|_| !video)
        .and_then(|playing| playing.attribute("numSld")?.parse::<usize>().ok())
        .map_or(1, |slides| slides.max(1));
    Some(Media {
        part,
        link,
        slides,
        video,
        trim_start: seconds("st"),
        trim_end: seconds("end"),
        looped: playing
            .and_then(|playing| child(playing, "cTn"))
            .is_some_and(|times| times.attribute("repeatCount") == Some("indefinite")),
        volume: if muted {
            0.0
        } else {
            playing
                .and_then(|playing| number(playing, "vol"))
                .map_or(1.0, |volume| (volume / 100_000.0).clamp(0.0, 1.0))
        },
        waits: id.is_some_and(|id| waits(node.document(), id)),
    })
}

/// What fills a shape or a slide.
#[derive(Debug, Clone, PartialEq)]
pub enum Fill {
    /// One colour.
    Solid(Rgba),
    /// Colours that run into each other.
    Gradient {
        /// Each colour and how far along it sits, from 0 to 1.
        stops: Vec<(f64, Rgba)>,
        /// The way the colours run, in degrees clockwise from left to
        /// right. Unused when `radial`.
        angle: f64,
        /// Whether the colours run out from the middle instead.
        radial: bool,
    },
    /// Two colours in a small pattern that repeats.
    Pattern {
        /// The pattern's eight rows from the top, each a row of eight
        /// squares from the left: a set bit is a square of `fore`.
        rows: [u8; 8],
        /// The pattern's own colour.
        fore: Rgba,
        /// The colour behind it.
        back: Rgba,
    },
    /// A picture, stretched to the box.
    Picture {
        /// The part of the file that holds it.
        part: String,
        /// How much is cut from its left, top, right and bottom, each as a
        /// fraction of its size.
        crop: [f64; 4],
    },
}

/// What a part says of a fill.
pub(crate) enum Said {
    /// Nothing: it comes from somewhere else.
    Nothing,
    /// That there is none.
    Unfilled,
    /// That it is the fill of the group it is in.
    Group,
    /// This one.
    Fill(Fill),
}

/// Reads the fill among `properties`' children. One this doesn't draw
/// (a pattern) is named in `unknown` and taken as no fill.
pub(crate) fn fill(
    properties: Node<'_, '_>,
    palette: &Palette,
    links: &Links,
    unknown: &mut BTreeSet<String>,
) -> Said {
    for node in properties.children().filter(Node::is_element) {
        match node.tag_name().name() {
            "noFill" => return Said::Unfilled,
            "solidFill" => {
                return palette
                    .colour(node)
                    .map_or(Said::Unfilled, |c| Said::Fill(Fill::Solid(c)));
            }
            "gradFill" => {
                return blend(node, palette).map_or(Said::Unfilled, |blend| {
                    Said::Fill(Fill::Gradient {
                        stops: blend.stops,
                        angle: blend.angle,
                        radial: blend.radial,
                    })
                });
            }
            "blipFill" => {
                let Some(part) = picture_part(node, links) else {
                    return Said::Unfilled;
                };
                return Said::Fill(Fill::Picture {
                    part,
                    crop: crop(node),
                });
            }
            "pattFill" => {
                let Some(rows) = node.attribute("prst").and_then(pattern) else {
                    unknown.insert("pattern fill".to_owned());
                    return Said::Unfilled;
                };
                let colour = |name: &str| child(node, name).and_then(|of| palette.colour(of));
                return Said::Fill(Fill::Pattern {
                    rows,
                    fore: colour("fgClr").unwrap_or([0, 0, 0, 255]),
                    back: colour("bgClr").unwrap_or([255, 255, 255, 255]),
                });
            }
            "grpFill" => return Said::Group,
            _ => {}
        }
    }
    Said::Nothing
}

/// What a `gradFill` says of the colours that run into each other.
/// `None` if it names no colour.
pub(crate) fn blend(node: Node<'_, '_>, palette: &Palette) -> Option<crate::text::Blend> {
    let mut stops: Vec<(f64, Rgba)> = child(node, "gsLst")
        .into_iter()
        .flat_map(|list| list.children())
        .filter(|stop| stop.has_tag_name("gs"))
        .filter_map(|stop| {
            Some((
                (number(stop, "pos")? / 100_000.0).clamp(0.0, 1.0),
                palette.colour(stop)?,
            ))
        })
        .collect();
    stops.sort_by(|a, b| a.0.total_cmp(&b.0));
    if stops.is_empty() {
        return None;
    }
    Some(crate::text::Blend {
        stops,
        angle: child(node, "lin")
            .and_then(|line| number(line, "ang"))
            .unwrap_or(0.0)
            / 60_000.0,
        radial: child(node, "path").is_some(),
    })
}

/// The eight rows of the pattern PowerPoint names `name`, each a row of
/// eight squares from the left, a set bit in the first colour. `None` for
/// the patterns Opal doesn't draw.
fn pattern(name: &str) -> Option<[u8; 8]> {
    // The patterns that are so much of one colour sprinkled on the other.
    const SPRINKLED: [(&str, [u8; 8]); 6] = [
        ("pct5", [0x80, 0, 0, 0, 0x08, 0, 0, 0]),
        ("pct10", [0x80, 0, 0x08, 0, 0x80, 0, 0x08, 0]),
        ("pct20", [0x88, 0, 0x22, 0, 0x88, 0, 0x22, 0]),
        ("pct25", [0x88, 0x22, 0x88, 0x22, 0x88, 0x22, 0x88, 0x22]),
        ("pct30", [0xAA, 0x44, 0xAA, 0x11, 0xAA, 0x44, 0xAA, 0x11]),
        ("pct40", [0xAA, 0x55, 0xAA, 0x45, 0xAA, 0x55, 0xAA, 0x54]),
    ];
    // The denser ones are the sparser ones with the colours changed over.
    const DENSE: [(&str, &str); 6] = [
        ("pct60", "pct40"),
        ("pct70", "pct30"),
        ("pct75", "pct25"),
        ("pct80", "pct20"),
        ("pct90", "pct10"),
        ("pct95", "pct5"),
    ];
    if let Some((_, rows)) = SPRINKLED.iter().find(|(known, _)| *known == name) {
        return Some(*rows);
    }
    if let Some((_, sparse)) = DENSE.iter().find(|(known, _)| *known == name) {
        return pattern(sparse).map(|rows| rows.map(|row| !row));
    }
    // A line up the slide is the line down it, seen in a mirror.
    let mirrored = |down: &str| pattern(down).map(|rows| rows.map(u8::reverse_bits));
    Some(match name {
        "pct50" => [0xAA, 0x55, 0xAA, 0x55, 0xAA, 0x55, 0xAA, 0x55],
        "horz" => [0xFF, 0, 0, 0, 0, 0, 0, 0],
        "ltHorz" => [0xFF, 0, 0, 0, 0xFF, 0, 0, 0],
        "narHorz" => [0xFF, 0, 0xFF, 0, 0xFF, 0, 0xFF, 0],
        "dkHorz" => [0xFF, 0xFF, 0, 0, 0xFF, 0xFF, 0, 0],
        "vert" => [0x80; 8],
        "ltVert" => [0x88; 8],
        "narVert" => [0xAA; 8],
        "dkVert" => [0xCC; 8],
        "dnDiag" => [0x80, 0x40, 0x20, 0x10, 0x08, 0x04, 0x02, 0x01],
        "ltDnDiag" => [0x88, 0x44, 0x22, 0x11, 0x88, 0x44, 0x22, 0x11],
        "dkDnDiag" => [0xCC, 0x66, 0x33, 0x99, 0xCC, 0x66, 0x33, 0x99],
        "wdDnDiag" => [0xC1, 0xE0, 0x70, 0x38, 0x1C, 0x0E, 0x07, 0x83],
        "upDiag" => return mirrored("dnDiag"),
        "ltUpDiag" => return mirrored("ltDnDiag"),
        "dkUpDiag" => return mirrored("dkDnDiag"),
        "wdUpDiag" => return mirrored("wdDnDiag"),
        "cross" | "lgGrid" => [0xFF, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80],
        "smGrid" => [0xFF, 0x88, 0x88, 0x88, 0xFF, 0x88, 0x88, 0x88],
        "diagCross" => [0x81, 0x42, 0x24, 0x18, 0x18, 0x24, 0x42, 0x81],
        "openDmnd" => [0x82, 0x44, 0x28, 0x10, 0x28, 0x44, 0x82, 0x01],
        "solidDmnd" => [0x10, 0x38, 0x7C, 0xFE, 0x7C, 0x38, 0x10, 0],
        "smCheck" => [0xCC, 0xCC, 0x33, 0x33, 0xCC, 0xCC, 0x33, 0x33],
        "lgCheck" => [0xF0, 0xF0, 0xF0, 0xF0, 0x0F, 0x0F, 0x0F, 0x0F],
        "dotGrid" => [0xAA, 0, 0x80, 0, 0x80, 0, 0x80, 0],
        "dotDmnd" => [0x80, 0, 0x22, 0, 0x08, 0, 0x22, 0],
        "dashHorz" => [0xF0, 0, 0, 0, 0x0F, 0, 0, 0],
        "dashVert" => [0x80, 0x80, 0x80, 0x80, 0x08, 0x08, 0x08, 0x08],
        "dashDnDiag" => [0x88, 0x44, 0x22, 0x11, 0, 0, 0, 0],
        "dashUpDiag" => return mirrored("dashDnDiag"),
        "smConfetti" => [0x80, 0x08, 0x02, 0x20, 0x04, 0x40, 0x01, 0x10],
        "lgConfetti" => [0xB1, 0x30, 0x03, 0x1B, 0xD8, 0xC0, 0x0C, 0x8D],
        "horzBrick" => [0xFF, 0x80, 0x80, 0x80, 0xFF, 0x08, 0x08, 0x08],
        "diagBrick" => [0x01, 0x02, 0x04, 0x08, 0x18, 0x24, 0x42, 0x81],
        "plaid" => [0xAA, 0x55, 0xAA, 0x55, 0xF0, 0xF0, 0xF0, 0xF0],
        "sphere" => [0x77, 0x89, 0x8F, 0x8F, 0x77, 0x98, 0xF8, 0xF8],
        "weave" => [0x88, 0x54, 0x22, 0x45, 0x88, 0x15, 0x22, 0x51],
        "divot" => [0, 0x10, 0x08, 0x10, 0, 0x01, 0x80, 0x01],
        "shingle" => [0x03, 0x84, 0x48, 0x30, 0x0C, 0x02, 0x01, 0x01],
        "wave" => [0, 0x18, 0x25, 0xC0, 0, 0x18, 0x25, 0xC0],
        "trellis" => [0xFF, 0x66, 0xFF, 0x99, 0xFF, 0x66, 0xFF, 0x99],
        "zigZag" => [0x81, 0x42, 0x24, 0x18, 0x81, 0x42, 0x24, 0x18],
        _ => return None,
    })
}

/// The part holding the picture a `blipFill` names.
fn picture_part(fill: Node<'_, '_>, links: &Links) -> Option<String> {
    links.target(child(fill, "blip")?.attribute((RELATIONSHIPS, "embed"))?)
}

/// How much of its picture a `blipFill` cuts away.
fn crop(fill: Node<'_, '_>) -> [f64; 4] {
    child(fill, "srcRect").map_or([0.0; 4], |crop| {
        ["l", "t", "r", "b"].map(|side| number(crop, side).unwrap_or(0.0) / 100_000.0)
    })
}

/// A shape's line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Line {
    /// Its colour.
    pub colour: Rgba,
    /// Its width.
    pub width: f64,
    /// Its dashes.
    pub dash: Dash,
    /// What its start and its end carry.
    pub ends: [Option<LineEnd>; 2],
}

/// How a line is broken into dashes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Dash {
    /// Unbroken.
    #[default]
    Solid,
    /// Square dots.
    Dot,
    /// Dashes.
    Dash,
    /// Long dashes.
    LongDash,
    /// A dash, then a dot.
    DashDot,
    /// A long dash, then a dot.
    LongDashDot,
    /// A long dash, then two dots.
    LongDashDotDot,
    /// Short dashes, close together.
    ShortDash,
    /// Dots, close together.
    ShortDot,
    /// A short dash, then a dot, close together.
    ShortDashDot,
    /// A short dash, then two dots, close together.
    ShortDashDotDot,
}

impl Dash {
    /// The lengths drawn and left out in turn, in line widths; empty for
    /// an unbroken line.
    #[must_use]
    pub fn pattern(self) -> &'static [f64] {
        match self {
            Self::Solid => &[],
            Self::Dot => &[1.0, 3.0],
            Self::Dash => &[4.0, 3.0],
            Self::LongDash => &[8.0, 3.0],
            Self::DashDot => &[4.0, 3.0, 1.0, 3.0],
            Self::LongDashDot => &[8.0, 3.0, 1.0, 3.0],
            Self::LongDashDotDot => &[8.0, 3.0, 1.0, 3.0, 1.0, 3.0],
            Self::ShortDash => &[3.0, 1.0],
            Self::ShortDot => &[1.0, 1.0],
            Self::ShortDashDot => &[3.0, 1.0, 1.0, 1.0],
            Self::ShortDashDotDot => &[3.0, 1.0, 1.0, 1.0, 1.0, 1.0],
        }
    }

    /// What a `ln` says of its dashes.
    pub(crate) fn read(outline: Node<'_, '_>) -> Self {
        match child(outline, "prstDash").and_then(|dash| dash.attribute("val")) {
            Some("dot") => Self::Dot,
            Some("dash") => Self::Dash,
            Some("lgDash") => Self::LongDash,
            Some("dashDot") => Self::DashDot,
            Some("lgDashDot") => Self::LongDashDot,
            Some("lgDashDotDot") => Self::LongDashDotDot,
            Some("sysDash") => Self::ShortDash,
            Some("sysDot") => Self::ShortDot,
            Some("sysDashDot") => Self::ShortDashDot,
            Some("sysDashDotDot") => Self::ShortDashDotDot,
            _ => Self::Solid,
        }
    }
}

/// What the end of a line carries: an arrowhead or another mark.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LineEnd {
    /// Its shape.
    pub kind: EndKind,
    /// How wide it is across the line, in line widths.
    pub width: f64,
    /// How long it is along the line, in line widths.
    pub length: f64,
}

/// The shape at the end of a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndKind {
    /// A filled triangle.
    Triangle,
    /// A filled arrowhead with a notch at its back.
    Stealth,
    /// Two strokes, open at the back.
    Arrow,
    /// A filled diamond, centred on the end.
    Diamond,
    /// A filled oval, centred on the end.
    Oval,
}

impl LineEnd {
    /// What the `headEnd` or `tailEnd` named `name` of a `ln` says.
    fn read(outline: Node<'_, '_>, name: &str) -> Option<Self> {
        let end = child(outline, name)?;
        let kind = match end.attribute("type")? {
            "triangle" => EndKind::Triangle,
            "stealth" => EndKind::Stealth,
            "arrow" => EndKind::Arrow,
            "diamond" => EndKind::Diamond,
            "oval" => EndKind::Oval,
            _ => return None,
        };
        let size = |name: &str| match end.attribute(name) {
            Some("sm") => 2.0,
            Some("lg") => 5.0,
            _ => 3.0,
        };
        Some(Self {
            kind,
            width: size("w"),
            length: size("len"),
        })
    }
}

/// A line's width when the file gives none: three quarters of a point.
const HAIRLINE: f64 = 9525.0;

/// One part of the file with its XML read and the parts it names.
pub(crate) struct Source<'a> {
    pub(crate) xml: Node<'a, 'a>,
    pub(crate) links: &'a Links,
}

/// What every shape of a slide is worked out against.
pub(crate) struct Context<'a> {
    pub(crate) palette: &'a Palette,
    pub(crate) layout: Option<&'a Source<'a>>,
    pub(crate) master: Option<&'a Source<'a>>,
    /// The presentation's own text defaults.
    pub(crate) defaults: Option<Node<'a, 'a>>,
    /// The slide's number among the shown slides, from 1.
    pub(crate) number: usize,
    /// The presentation's table styles.
    pub(crate) tables: Option<Node<'a, 'a>>,
    /// The slide's graphs: each one's part, as text, by the id the
    /// slide knows it by.
    pub(crate) charts: &'a [(String, String)],
    /// The slide's diagrams: the ready-drawn shapes of each, as text
    /// with that part's links, by the id the slide knows its data by.
    pub(crate) diagrams: &'a [(String, String, Links)],
}

pub(crate) fn child<'a>(node: Node<'a, 'a>, name: &str) -> Option<Node<'a, 'a>> {
    node.children().find(|child| child.has_tag_name(name))
}

pub(crate) fn path<'a>(node: Node<'a, 'a>, names: &[&str]) -> Option<Node<'a, 'a>> {
    names.iter().try_fold(node, |node, name| child(node, name))
}

/// The largest number taken from a file, either way from 0. A damaged
/// file can say anything, and a graph's values can be large.
const MOST: f64 = 1e15;

/// The largest place, size, angle or time taken from a file, either way
/// from 0: a slide is about ten million units wide, so this is far off it
/// and still small enough to draw.
const FURTHEST: f64 = 1e9;

/// `text` as a number a drawing can use: none that isn't one, and none
/// beyond [`MOST`].
pub(crate) fn sound(text: &str) -> Option<f64> {
    let value: f64 = text.trim().parse().ok()?;
    value.is_finite().then(|| value.clamp(-MOST, MOST))
}

/// The widest line PowerPoint draws: 1,584 points, in the file's units.
const WIDEST: f64 = 1_584.0 * 12_700.0;

/// How wide the line `outline` describes is, if it says: no wider than
/// PowerPoint's widest.
pub(crate) fn line_width(outline: Node<'_, '_>) -> Option<f64> {
    Some(number(outline, "w")?.clamp(0.0, WIDEST))
}

/// The number an attribute of `node` gives, none beyond [`FURTHEST`].
pub(crate) fn number(node: Node<'_, '_>, name: &str) -> Option<f64> {
    length(node.attribute(name)?)
}

/// `text` as a place, size, angle or time: none beyond [`FURTHEST`].
pub(crate) fn length(text: &str) -> Option<f64> {
    Some(sound(text)?.clamp(-FURTHEST, FURTHEST))
}

pub(crate) fn flag(node: Node<'_, '_>, name: &str) -> bool {
    matches!(node.attribute(name), Some("1" | "true"))
}

/// Reads every shown slide of the presentation in `file`. `None` when it
/// isn't a `.pptx` file.
pub(crate) fn deck(file: impl Read + Seek) -> Option<Deck> {
    let mut parts = Parts(zip::ZipArchive::new(file).ok()?);
    let name = "ppt/presentation.xml";
    let text = parts.text(name)?;
    let presentation = roxmltree::Document::parse(&text).ok()?;
    let root = presentation.root_element();
    let links = Links::of(&mut parts, name);
    let size = child(root, "sldSz").map_or((12_192_000.0, 6_858_000.0), |size| {
        (
            number(size, "cx").unwrap_or(12_192_000.0),
            number(size, "cy").unwrap_or(6_858_000.0),
        )
    });
    let defaults = child(root, "defaultTextStyle");
    let tables = links
        .of_kind("/tableStyles")
        .and_then(|name| parts.text(&name));
    let tables = tables
        .as_ref()
        .and_then(|text| roxmltree::Document::parse(text).ok());
    let tables = tables.as_ref().map(roxmltree::Document::root_element);
    let names: Vec<String> = root
        .descendants()
        .filter(|node| node.has_tag_name("sldId"))
        .filter_map(|node| links.target(node.attribute((RELATIONSHIPS, "id"))?))
        .collect();
    let mut slides = Vec::new();
    for name in names {
        let Some(text) = parts.text(&name) else {
            continue;
        };
        let Ok(xml) = roxmltree::Document::parse(&text) else {
            continue;
        };
        if matches!(xml.root_element().attribute("show"), Some("0" | "false")) {
            continue;
        }
        let number = slides.len() + 1;
        slides.push(slide(
            &mut parts,
            &name,
            xml.root_element(),
            (defaults, tables),
            number,
        ));
    }
    let fonts = crate::fonts::embedded(&mut parts, root, &links);
    Some(Deck {
        size,
        slides,
        fonts,
    })
}

/// A part's text and links, for parsing where it is used.
fn part<R: Read + Seek>(parts: &mut Parts<R>, name: Option<String>) -> Option<(String, Links)> {
    let name = name?;
    let text = parts.text(&name)?;
    Some((text, Links::of(parts, &name)))
}

fn slide<'a, R: Read + Seek>(
    parts: &mut Parts<R>,
    name: &str,
    xml: Node<'a, 'a>,
    (defaults, tables): (Option<Node<'a, 'a>>, Option<Node<'a, 'a>>),
    number: usize,
) -> Drawing {
    let links = Links::of(parts, name);
    let charts: Vec<(String, String)> = links
        .all_of_kind("/chart")
        .into_iter()
        .filter_map(|(id, part)| Some((id, parts.text(&part)?)))
        .collect();
    let diagrams = diagrams(parts, &links);
    let layout = part(parts, links.of_kind("/slideLayout"));
    let master = layout
        .as_ref()
        .and_then(|(_, links)| part(parts, links.of_kind("/slideMaster")));
    let theme = master
        .as_ref()
        .and_then(|(_, links)| links.of_kind("/theme"))
        .and_then(|name| parts.text(&name));
    let layout_xml = layout
        .as_ref()
        .and_then(|(text, _)| roxmltree::Document::parse(text).ok());
    let master_xml = master
        .as_ref()
        .and_then(|(text, _)| roxmltree::Document::parse(text).ok());
    let theme_xml = theme
        .as_ref()
        .and_then(|text| roxmltree::Document::parse(text).ok());
    let layout = layout_xml
        .as_ref()
        .zip(layout.as_ref())
        .map(|(xml, part)| Source {
            xml: xml.root_element(),
            links: &part.1,
        });
    let master = master_xml
        .as_ref()
        .zip(master.as_ref())
        .map(|(xml, part)| Source {
            xml: xml.root_element(),
            links: &part.1,
        });
    let palette = Palette::new(
        theme_xml.as_ref().map(roxmltree::Document::root_element),
        master.as_ref().map(|master| master.xml),
    );
    let context = Context {
        palette: &palette,
        layout: layout.as_ref(),
        master: master.as_ref(),
        defaults,
        number,
        tables,
        charts: &charts,
        diagrams: &diagrams,
    };
    let own = Source { xml, links: &links };
    let mut drawing = Drawing::default();
    drawing.background = [Some(&own), context.layout, context.master]
        .into_iter()
        .flatten()
        .find_map(|source| background(source, &palette, &mut drawing.unknown));
    // The master's and layout's own shapes sit behind the slide's, unless
    // the slide or its layout turns them off.
    let shows = |node: Node<'_, '_>| !matches!(node.attribute("showMasterSp"), Some("0" | "false"));
    let layout_shows = context.layout.is_none_or(|layout| shows(layout.xml));
    if shows(xml)
        && layout_shows
        && let Some(master) = context.master
    {
        tree(master, &context, false, &mut drawing);
    }
    if shows(xml)
        && let Some(layout) = context.layout
    {
        tree(layout, &context, false, &mut drawing);
    }
    tree(&own, &context, true, &mut drawing);
    drawing.timeline = crate::timeline::timeline(
        child(xml, "timing"),
        Some(context.palette),
        &clicked_media(xml.document()),
    );
    drawing.timeline.count(&drawing.shapes);
    drawing.morph = crate::transition::read(xml.document())
        .transition
        .filter(|coming| coming.kind == crate::TransitionKind::Morph)
        .map(|coming| coming.seconds);
    drawing.morph_by = xml
        .document()
        .descendants()
        .find(|node| node.tag_name().name() == "morph")
        .and_then(|morph| morph.attribute("option"))
        .map_or(MorphBy::Shape, |by| match by {
            "byWord" => MorphBy::Word,
            "byChar" => MorphBy::Letter,
            _ => MorphBy::Shape,
        });
    drawing
}

/// The fill a part's background sets, if it sets one.
fn background(
    source: &Source<'_>,
    palette: &Palette,
    unknown: &mut BTreeSet<String>,
) -> Option<Fill> {
    let background = path(source.xml, &["cSld", "bg"])?;
    if let Some(properties) = child(background, "bgPr") {
        return match fill(properties, palette, source.links, unknown) {
            Said::Fill(fill) => Some(fill),
            Said::Nothing | Said::Unfilled | Said::Group => None,
        };
    }
    // A reference to one of the theme's backgrounds, in this colour.
    palette.colour(child(background, "bgRef")?).map(Fill::Solid)
}

/// Where a group puts its children: their own coordinates scaled and moved
/// into the group's box.
#[derive(Clone, Copy)]
pub(crate) struct Placement {
    scale: (f64, f64),
    offset: (f64, f64),
    /// How the groups it is in turn and flip what they hold: a point
    /// goes through these four numbers (across from across and down,
    /// then down from across and down), and `shift` is added.
    turn: [f64; 4],
    shift: (f64, f64),
}

/// A point through the four numbers of a turn.
fn turned(turn: [f64; 4], point: (f64, f64)) -> (f64, f64) {
    (
        turn[0] * point.0 + turn[1] * point.1,
        turn[2] * point.0 + turn[3] * point.1,
    )
}

impl Placement {
    const NONE: Self = Self {
        scale: (1.0, 1.0),
        offset: (0.0, 0.0),
        turn: [1.0, 0.0, 0.0, 1.0],
        shift: (0.0, 0.0),
    };

    pub(crate) fn frame(self, frame: Frame) -> Frame {
        let sized = Frame {
            x: frame.x * self.scale.0 + self.offset.0,
            y: frame.y * self.scale.1 + self.offset.1,
            width: frame.width * self.scale.0,
            height: frame.height * self.scale.1,
            ..frame
        };
        if self.turn == Self::NONE.turn && self.shift == Self::NONE.shift {
            return sized;
        }
        // Its middle goes where its groups' turns and flips take it, and
        // it turns and flips with them.
        let middle = turned(
            self.turn,
            (sized.x + sized.width / 2.0, sized.y + sized.height / 2.0),
        );
        let [across, _, down, _] = self.turn;
        let mirrored = self.turn[0] * self.turn[3] - self.turn[1] * self.turn[2] < 0.0;
        let (rotation, flip_h) = if mirrored {
            // A flip turns the other way what is turned inside it.
            (
                (-down).atan2(-across).to_degrees() - sized.rotation,
                !sized.flip_h,
            )
        } else {
            (
                down.atan2(across).to_degrees() + sized.rotation,
                sized.flip_h,
            )
        };
        Frame {
            x: middle.0 + self.shift.0 - sized.width / 2.0,
            y: middle.1 + self.shift.1 - sized.height / 2.0,
            rotation: rotation.rem_euclid(360.0),
            flip_h,
            ..sized
        }
    }

    /// The placement of a group's children, from its `xfrm`.
    fn within(self, transform: Node<'_, '_>) -> Self {
        let pair = |name: &str, x: &str, y: &str, or: f64| {
            child(transform, name).map_or((or, or), |node| {
                (number(node, x).unwrap_or(or), number(node, y).unwrap_or(or))
            })
        };
        let (off, ext) = (pair("off", "x", "y", 0.0), pair("ext", "cx", "cy", 0.0));
        let child_off = pair("chOff", "x", "y", 0.0);
        let child_ext = child(transform, "chExt").map_or(ext, |_| pair("chExt", "cx", "cy", 0.0));
        let ratio = |outer: f64, inner: f64| if inner > 0.0 { outer / inner } else { 1.0 };
        let scale = (ratio(ext.0, child_ext.0), ratio(ext.1, child_ext.1));
        // The group's own turn and flips, about its middle, come before
        // those of the groups it is in.
        let degrees = number(transform, "rot").unwrap_or(0.0) / 60_000.0;
        let (flip_h, flip_v) = (flag(transform, "flipH"), flag(transform, "flipV"));
        let (mut turn, mut shift) = (self.turn, self.shift);
        if degrees != 0.0 || flip_h || flip_v {
            let middle = (
                (off.0 + ext.0 / 2.0) * self.scale.0 + self.offset.0,
                (off.1 + ext.1 / 2.0) * self.scale.1 + self.offset.1,
            );
            let (sin, cos) = degrees.to_radians().sin_cos();
            let across = if flip_h { -1.0 } else { 1.0 };
            let down = if flip_v { -1.0 } else { 1.0 };
            let own = [cos * across, -sin * down, sin * across, cos * down];
            let about = turned(own, middle);
            let moved = turned(self.turn, (middle.0 - about.0, middle.1 - about.1));
            shift = (moved.0 + self.shift.0, moved.1 + self.shift.1);
            turn = [
                self.turn[0] * own[0] + self.turn[1] * own[2],
                self.turn[0] * own[1] + self.turn[1] * own[3],
                self.turn[2] * own[0] + self.turn[3] * own[2],
                self.turn[2] * own[1] + self.turn[3] * own[3],
            ];
        }
        Self {
            scale: (self.scale.0 * scale.0, self.scale.1 * scale.1),
            offset: (
                (off.0 - child_off.0 * scale.0) * self.scale.0 + self.offset.0,
                (off.1 - child_off.1 * scale.1) * self.scale.1 + self.offset.1,
            ),
            turn,
            shift,
        }
    }
}

/// A shape's own box, from its `xfrm`.
fn frame(transform: Node<'_, '_>) -> Option<Frame> {
    let (off, ext) = (child(transform, "off")?, child(transform, "ext")?);
    Some(Frame {
        x: number(off, "x")?,
        y: number(off, "y")?,
        width: number(ext, "cx")?.max(0.0),
        height: number(ext, "cy")?.max(0.0),
        // Sixty-thousandths of a degree.
        rotation: number(transform, "rot").unwrap_or(0.0) / 60_000.0,
        flip_h: flag(transform, "flipH"),
        flip_v: flag(transform, "flipV"),
    })
}

/// Adds the shapes of `source`'s shape tree to `drawing`. Placeholders are
/// drawn only from the slide itself (`own`): a layout's and a master's are
/// patterns for the slide's.
fn tree(source: &Source<'_>, context: &Context<'_>, own: bool, drawing: &mut Drawing) {
    if let Some(tree) = path(source.xml, &["cSld", "spTree"]) {
        group(tree, source, context, own, Placement::NONE, None, drawing);
    }
}

fn group(
    tree: Node<'_, '_>,
    source: &Source<'_>,
    context: &Context<'_>,
    own: bool,
    placement: Placement,
    filled: Option<&Fill>,
    drawing: &mut Drawing,
) {
    for node in tree.children().filter(Node::is_element) {
        let before = drawing.shapes.len();
        member(node, source, context, own, placement, filled, drawing);
        // Animations name the slide's own shapes by their ids.
        let named = node
            .children()
            .find(|names| names.tag_name().name().starts_with("nv"))
            .and_then(|names| child(names, "cNvPr"));
        let id = named.and_then(|names| names.attribute("id")?.parse::<u32>().ok());
        let (Some(id), true) = (id, own) else {
            continue;
        };
        let name = named
            .and_then(|names| names.attribute("name"))
            .unwrap_or("");
        for shape in &mut drawing.shapes[before..] {
            // A shape in a group keeps its own name.
            if shape.name.is_empty() {
                name.clone_into(&mut shape.name);
            }
            // What a frame holds is known by the frame's id alone.
            if node.has_tag_name("graphicFrame") {
                shape.ids.clear();
            }
            shape.ids.push(id);
        }
    }
}

/// Reads one member of a group or of the slide into `drawing`. `filled`
/// is the fill of the group it is in, for a shape that takes it.
fn member(
    node: Node<'_, '_>,
    source: &Source<'_>,
    context: &Context<'_>,
    own: bool,
    placement: Placement,
    filled: Option<&Fill>,
    drawing: &mut Drawing,
) {
    match node.tag_name().name() {
        "sp" | "cxnSp" => {
            let placeholder = path(node, &["nvSpPr", "nvPr", "ph"]);
            if placeholder.is_some() && !own {
                return;
            }
            if let Some(shape) = shape(
                node,
                placeholder,
                source,
                context,
                (placement, filled),
                drawing,
            ) {
                drawing.shapes.push(shape);
            }
        }
        "pic" => {
            if let Some(shape) = picture(node, source, context, placement, drawing) {
                drawing.shapes.push(shape);
            }
        }
        "grpSp" => {
            let Some(transform) = path(node, &["grpSpPr", "xfrm"]) else {
                return;
            };
            let inner = placement.within(transform);
            // The group's own fill, for the shapes in it that take it; a
            // group can take the fill of the group it is in, in turn.
            let own_fill = child(node, "grpSpPr").and_then(|properties| {
                match fill(
                    properties,
                    context.palette,
                    source.links,
                    &mut drawing.unknown,
                ) {
                    Said::Fill(fill) => Some(fill),
                    Said::Group => filled.cloned(),
                    Said::Nothing | Said::Unfilled => None,
                }
            });
            group(
                node,
                source,
                context,
                own,
                inner,
                own_fill.as_ref(),
                drawing,
            );
        }
        "graphicFrame" => {
            if let Some(table) = node.descendants().find(|node| node.has_tag_name("tbl")) {
                crate::table::table(node, table, source, context, placement, drawing);
                return;
            }
            if let Some(shape) = graph(node, context, placement) {
                drawing.shapes.push(shape);
                return;
            }
            if diagram(node, context, placement, drawing).is_some() {
                return;
            }
            let what = node
                .descendants()
                .find(|node| node.has_tag_name("graphicData"))
                .and_then(|data| data.attribute("uri"))
                .map_or("object", |uri| match uri.rsplit('/').next() {
                    Some("chart") => "chart",
                    Some("diagram") => "diagram",
                    _ => "object",
                });
            drawing.unknown.insert(what.to_owned());
        }
        "AlternateContent" => {
            // Newer content with an older stand-in: the stand-in is
            // what can be drawn.
            if let Some(fallback) = child(node, "Fallback") {
                group(fallback, source, context, own, placement, filled, drawing);
            }
        }
        _ => {}
    }
}

/// Each diagram of a slide with the shapes an app drew it as: the id of
/// its data, and the part of those shapes with its links.
fn diagrams<R: Read + Seek>(parts: &mut Parts<R>, links: &Links) -> Vec<(String, String, Links)> {
    let drawn = links.all_of_kind("/diagramDrawing");
    let data = links.all_of_kind("/diagramData");
    let alone = data.len() == 1 && drawn.len() == 1;
    data.into_iter()
        .filter_map(|(id, part)| {
            // The data names its drawing by the slide's id for it.
            let named = parts.text(&part).and_then(|text| {
                let xml = roxmltree::Document::parse(&text).ok()?;
                let named = xml
                    .descendants()
                    .find(|node| node.has_tag_name("dataModelExt"))?
                    .attribute("relId")?;
                links.target(named)
            });
            let part = named.or_else(|| alone.then(|| drawn[0].1.clone()))?;
            let text = parts.text(&part)?;
            Some((id, text, Links::of(parts, &part)))
        })
        .collect()
}

/// Reads the diagram in a `graphicFrame` as the shapes an app drew it
/// as. `None` when it holds no diagram, or the file keeps no such shapes.
fn diagram(
    node: Node<'_, '_>,
    context: &Context<'_>,
    placement: Placement,
    drawing: &mut Drawing,
) -> Option<()> {
    let id = node
        .descendants()
        .find(|node| node.has_tag_name("relIds"))?
        .attribute((RELATIONSHIPS, "dm"))?;
    let (_, text, links) = context.diagrams.iter().find(|(found, ..)| found == id)?;
    let xml = roxmltree::Document::parse(text).ok()?;
    let tree = child(xml.root_element(), "spTree")?;
    // The shapes are placed from the frame's corner, and turn with the
    // groups the frame is in.
    let corner = frame(child(node, "xfrm")?)?;
    let within = Placement {
        offset: (
            corner.x * placement.scale.0 + placement.offset.0,
            corner.y * placement.scale.1 + placement.offset.1,
        ),
        ..placement
    };
    let source = Source {
        xml: xml.root_element(),
        links,
    };
    group(tree, &source, context, true, within, None, drawing);
    Some(())
}

/// The graph in a `graphicFrame`, when it holds one that is drawn.
fn graph(node: Node<'_, '_>, context: &Context<'_>, placement: Placement) -> Option<Shape> {
    let id = node
        .descendants()
        .find(|node| node.has_tag_name("chart"))?
        .attribute((RELATIONSHIPS, "id"))?;
    let (_, text) = context.charts.iter().find(|(found, _)| found == id)?;
    let xml = roxmltree::Document::parse(text).ok()?;
    let chart = crate::chart::chart(xml.root_element(), context.palette)?;
    Some(Shape {
        frame: placement.frame(frame(child(node, "xfrm")?)?),
        shadow: None,
        glow: None,
        inner: None,
        ids: Vec::new(),
        name: String::new(),
        soft: 0.0,
        blur: 0.0,
        reflection: None,
        solid: None,
        kind: ShapeKind::Chart(Box::new(chart)),
    })
}

fn picture(
    node: Node<'_, '_>,
    source: &Source<'_>,
    context: &Context<'_>,
    placement: Placement,
    drawing: &mut Drawing,
) -> Option<Shape> {
    let frame = frame(path(node, &["spPr", "xfrm"])?)?;
    let fill = child(node, "blipFill")?;
    let properties = child(node, "spPr");
    let palette = context.palette;
    let (shadow, glow, inner) = effects(properties, palette, &mut drawing.unknown);
    let line = properties
        .and_then(|properties| child(properties, "ln"))
        .filter(|outline| child(*outline, "noFill").is_none())
        .and_then(|outline| {
            Some(Line {
                colour: palette.colour(child(outline, "solidFill")?)?,
                width: line_width(outline).unwrap_or(HAIRLINE),
                dash: Dash::read(outline),
                ends: [None; 2],
            })
        });
    // A hundred-thousandth is not seen at all.
    let opacity = path(fill, &["blip", "alphaModFix"])
        .and_then(|solid| number(solid, "amt"))
        .map_or(1.0, |solid| (solid / 100_000.0).clamp(0.0, 1.0));
    let frame = placement.frame(frame);
    let (soft, blur, reflection) = edges(properties);
    Some(Shape {
        shadow,
        glow,
        inner,
        frame,
        ids: Vec::new(),
        name: String::new(),
        soft,
        blur,
        reflection,
        solid: properties.and_then(|properties| crate::Solid::read(properties, palette)),
        kind: ShapeKind::Picture {
            part: picture_part(fill, source.links)?,
            recolour: child(fill, "blip").and_then(|blip| Recolour::read(blip, palette)),
            crop: crop(fill),
            media: media(node, source.links),
            outlines: outlines(node, properties, frame, &mut drawing.unknown),
            line,
            opacity,
        },
    })
}

fn shape(
    node: Node<'_, '_>,
    placeholder: Option<Node<'_, '_>>,
    source: &Source<'_>,
    context: &Context<'_>,
    (placement, grouped): (Placement, Option<&Fill>),
    drawing: &mut Drawing,
) -> Option<Shape> {
    let properties = child(node, "spPr");
    // A placeholder with no box of its own sits where its layout's does,
    // or its master's.
    let patterns = placeholder.map_or([None, None], |placeholder| {
        text::patterns(placeholder, context)
    });
    let frame = properties
        .and_then(|properties| child(properties, "xfrm"))
        .into_iter()
        .chain(
            patterns
                .iter()
                .flatten()
                .filter_map(|pattern| path(*pattern, &["spPr", "xfrm"])),
        )
        .find_map(frame)?;
    let palette = context.palette;
    let style = child(node, "style");
    // With nothing said, the shape's style gives the fill and the line.
    let styled = |name: &str| {
        let reference = child(style?, name)?;
        (number(reference, "idx")? > 0.0)
            .then(|| palette.colour(reference))
            .flatten()
    };
    let mut said = Said::Nothing;
    let (shadow, glow, inner) = effects(properties, palette, &mut drawing.unknown);
    if let Some(properties) = properties {
        said = fill(properties, palette, source.links, &mut drawing.unknown);
    }
    let fill = match said {
        Said::Fill(fill) => Some(fill),
        Said::Unfilled => None,
        Said::Group => grouped.cloned(),
        Said::Nothing => styled("fillRef").map(Fill::Solid),
    };
    let line = match properties.and_then(|properties| child(properties, "ln")) {
        Some(outline) if child(outline, "noFill").is_some() => None,
        Some(outline) => child(outline, "solidFill")
            .and_then(|fill| palette.colour(fill))
            .or_else(|| styled("lnRef"))
            .map(|colour| Line {
                colour,
                width: line_width(outline).unwrap_or(HAIRLINE),
                dash: Dash::read(outline),
                ends: [
                    LineEnd::read(outline, "headEnd"),
                    LineEnd::read(outline, "tailEnd"),
                ],
            }),
        None => styled("lnRef").map(|colour| Line {
            colour,
            width: HAIRLINE,
            dash: Dash::Solid,
            ends: [None; 2],
        }),
    };
    let chain = Chain::new(node, placeholder, patterns, context);
    let text = child(node, "txBody").map(|body| text::body(body, &chain, style, context));
    // A shape in a group is drawn at the size the group gives it.
    let frame = placement.frame(frame);
    let (soft, blur, reflection) = edges(properties);
    Some(Shape {
        frame,
        shadow,
        glow,
        inner,
        ids: Vec::new(),
        name: String::new(),
        soft,
        blur,
        reflection,
        solid: properties.and_then(|properties| crate::Solid::read(properties, palette)),
        kind: ShapeKind::Geometry {
            outlines: outlines(node, properties, frame, &mut drawing.unknown),
            fill,
            line,
            text: text.filter(|text| !text.paragraphs.is_empty()),
        },
    })
}

/// A shape's outlines, in its own box. One this doesn't draw is named in
/// `unknown` and drawn as its box.
fn outlines(
    node: Node<'_, '_>,
    properties: Option<Node<'_, '_>>,
    frame: Frame,
    unknown: &mut BTreeSet<String>,
) -> Vec<Outline> {
    let (width, height) = (frame.width, frame.height);
    let found = if let Some(custom) = properties.and_then(|found| child(found, "custGeom")) {
        geometry::custom(custom, width, height).ok_or_else(|| "freeform shape".to_owned())
    } else {
        let preset = properties.and_then(|found| child(found, "prstGeom"));
        let name = preset
            .and_then(|preset| preset.attribute("prst"))
            .unwrap_or(if node.has_tag_name("cxnSp") {
                "line"
            } else {
                "rect"
            });
        let adjust: Vec<(String, f64)> = preset
            .and_then(|preset| child(preset, "avLst"))
            .into_iter()
            .flat_map(|list| list.children())
            .filter(|guide| guide.has_tag_name("gd"))
            .filter_map(|guide| {
                let value = guide.attribute("fmla")?.strip_prefix("val ")?;
                Some((guide.attribute("name")?.to_owned(), sound(value)?))
            })
            .collect();
        geometry::preset(name, width, height, &adjust).ok_or_else(|| format!("shape: {name}"))
    };
    found.unwrap_or_else(|what| {
        unknown.insert(what);
        geometry::preset("rect", width, height, &[]).unwrap_or_default()
    })
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;
    use std::io::{Cursor, Write as _};

    use super::*;

    #[test]
    fn a_number_from_a_file_is_one_a_drawing_can_use() {
        // Not a number, or not a finite one.
        for text in ["", "abc", "NaN", "inf", "-inf", "1e999"] {
            assert_eq!(sound(text), None, "{text:?}");
        }
        assert_eq!(sound(" 12.5 "), Some(12.5));
        // Far too large either way is held to the largest there is.
        assert_eq!(sound("1e308"), Some(MOST));
        assert_eq!(length("99999999999999999999"), Some(FURTHEST));
        assert_eq!(length("-99999999999999999999"), Some(-FURTHEST));
        let doc = roxmltree::Document::parse(r#"<ln w="99999999999999999999" h="-5"/>"#).unwrap();
        assert_eq!(line_width(doc.root_element()), Some(WIDEST));
        assert_eq!(number(doc.root_element(), "h"), Some(-5.0));
    }
    use crate::text::{Align, Anchor, Bullet};

    const NS: &str = r#"xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
    const KIND: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

    fn links(all: &[(&str, &str, &str)]) -> String {
        let mut list = String::new();
        for (id, kind, target) in all {
            let _ = write!(
                list,
                r#"<Relationship Id="{id}" Type="{KIND}/{kind}" Target="{target}"/>"#
            );
        }
        format!(
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{list}</Relationships>"#
        )
    }

    fn placeholder(kind: &str, frame: &str, body: &str) -> String {
        format!(
            "<p:sp><p:nvSpPr><p:nvPr><p:ph {kind}/></p:nvPr></p:nvSpPr><p:spPr>{frame}</p:spPr><p:txBody>{body}</p:txBody></p:sp>"
        )
    }

    fn frame(x: u32, y: u32, width: u32, height: u32) -> String {
        format!(r#"<a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{width}" cy="{height}"/></a:xfrm>"#)
    }

    /// A presentation with a theme, a master with a bar of its own and
    /// styles for titles and body text, a layout that places both, and
    /// the slides given (each its shape tree's contents).
    fn presentation(slides: &[(&str, &str)]) -> Cursor<Vec<u8>> {
        let mut parts = vec![
            (
                "ppt/theme/theme1.xml".to_owned(),
                r#"<a:theme xmlns:a="a"><a:themeElements><a:clrScheme><a:dk1><a:srgbClr val="000000"/></a:dk1><a:lt1><a:srgbClr val="FFFFFF"/></a:lt1><a:dk2><a:srgbClr val="102030"/></a:dk2><a:accent1><a:srgbClr val="2060C0"/></a:accent1></a:clrScheme><a:fontScheme><a:majorFont><a:latin typeface="Heading Font"/></a:majorFont><a:minorFont><a:latin typeface="Body Font"/></a:minorFont></a:fontScheme></a:themeElements></a:theme>"#.to_owned(),
            ),
            (
                "ppt/slideMasters/slideMaster1.xml".to_owned(),
                format!(
                    r#"<p:sldMaster {NS}><p:cSld><p:bg><p:bgRef idx="1001"><a:schemeClr val="bg1"/></p:bgRef></p:bg><p:spTree>{}{}<p:sp><p:spPr>{}<a:prstGeom prst="rect"/><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></p:spPr></p:sp></p:spTree></p:cSld><p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2"/><p:txStyles><p:titleStyle><a:lvl1pPr algn="ctr"><a:defRPr sz="4400" b="1"><a:solidFill><a:schemeClr val="tx2"/></a:solidFill><a:latin typeface="+mj-lt"/></a:defRPr></a:lvl1pPr></p:titleStyle><p:bodyStyle><a:lvl1pPr marL="342900" indent="-342900"><a:spcBef><a:spcPts val="1000"/></a:spcBef><a:buChar char="•"/><a:defRPr sz="2800"/></a:lvl1pPr><a:lvl2pPr marL="800100" indent="-342900"><a:buChar char="–"/><a:defRPr sz="2400"/></a:lvl2pPr></p:bodyStyle></p:txStyles></p:sldMaster>"#,
                    placeholder(r#"type="title""#, &frame(100, 200, 9000, 1000), r#"<a:bodyPr anchor="ctr"/>"#),
                    placeholder(r#"type="body" idx="1""#, &frame(100, 1500, 9000, 4000), "<a:bodyPr/>"),
                    frame(0, 6700, 9144, 100),
                ),
            ),
            (
                "ppt/slideMasters/_rels/slideMaster1.xml.rels".to_owned(),
                links(&[("rId1", "theme", "../theme/theme1.xml")]),
            ),
            (
                "ppt/slideLayouts/slideLayout1.xml".to_owned(),
                format!(
                    "<p:sldLayout {NS}><p:cSld><p:spTree>{}{}</p:spTree></p:cSld></p:sldLayout>",
                    placeholder(r#"type="title""#, &frame(500, 300, 8000, 1200), "<a:bodyPr/><a:p><a:r><a:t>Click to add a title</a:t></a:r></a:p>"),
                    placeholder(r#"idx="1""#, "", "<a:bodyPr/>"),
                ),
            ),
            (
                "ppt/slideLayouts/_rels/slideLayout1.xml.rels".to_owned(),
                links(&[("rId1", "slideMaster", "../slideMasters/slideMaster1.xml")]),
            ),
        ];
        let mut ids = String::new();
        let mut rels = Vec::new();
        for (index, (attributes, shapes)) in slides.iter().enumerate() {
            let number = index + 1;
            let _ = write!(
                ids,
                r#"<p:sldId id="{}" r:id="rId{number}"/>"#,
                255 + number
            );
            rels.push((format!("rId{number}"), format!("slides/slide{number}.xml")));
            parts.push((
                format!("ppt/slides/slide{number}.xml"),
                format!("<p:sld {NS} {attributes}><p:cSld><p:spTree>{shapes}</p:spTree></p:cSld></p:sld>"),
            ));
            parts.push((
                format!("ppt/slides/_rels/slide{number}.xml.rels"),
                links(&[
                    ("rId1", "slideLayout", "../slideLayouts/slideLayout1.xml"),
                    ("rId2", "image", "../media/image1.png"),
                    ("rId3", "media", "../media/media1.mp4"),
                ]),
            ));
        }
        parts.push((
            "ppt/presentation.xml".to_owned(),
            format!(r#"<p:presentation {NS}><p:sldIdLst>{ids}</p:sldIdLst><p:sldSz cx="9144" cy="6858"/></p:presentation>"#),
        ));
        let rels: Vec<(&str, &str, &str)> = rels
            .iter()
            .map(|(id, target)| (id.as_str(), "slide", target.as_str()))
            .collect();
        parts.push(("ppt/_rels/presentation.xml.rels".to_owned(), links(&rels)));
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, text) in parts {
            zip.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap()
    }

    fn text_of(shape: &Shape) -> &crate::text::TextBody {
        match &shape.kind {
            ShapeKind::Geometry {
                text: Some(text), ..
            } => text,
            other => panic!("no text in {other:?}"),
        }
    }

    #[test]
    fn a_placeholder_takes_its_box_and_its_look_from_its_layout_and_master() {
        let title = placeholder(
            r#"type="title""#,
            "",
            "<a:bodyPr/><a:p><a:r><a:t>Hello</a:t></a:r></a:p>",
        );
        let body = placeholder(
            r#"idx="1""#,
            "",
            r#"<a:bodyPr/><a:p><a:r><a:t>One</a:t></a:r></a:p><a:p><a:pPr lvl="1"/><a:r><a:rPr i="1"/><a:t>Two</a:t></a:r></a:p>"#,
        );
        let deck = deck(presentation(&[("", &format!("{title}{body}"))])).unwrap();
        assert_eq!(deck.size, (9144.0, 6858.0));
        let slide = &deck.slides[0];
        assert_eq!(slide.background, Some(Fill::Solid([255, 255, 255, 255])));
        assert!(slide.unknown.is_empty());
        // The master's own bar, behind; then the slide's two placeholders.
        // The layout's and master's placeholders are patterns, not drawn.
        assert_eq!(slide.shapes.len(), 3);
        assert!(matches!(
            &slide.shapes[0].kind,
            ShapeKind::Geometry {
                fill: Some(Fill::Solid([0x20, 0x60, 0xC0, 255])),
                text: None,
                ..
            }
        ));
        // The title sits where the layout puts it, anchored as the master
        // says, in the master's title style and the theme's heading font.
        let frame = slide.shapes[1].frame;
        assert_eq!(
            (frame.x, frame.y, frame.width, frame.height),
            (500.0, 300.0, 8000.0, 1200.0)
        );
        let text = text_of(&slide.shapes[1]);
        assert_eq!(text.anchor, Anchor::Middle);
        assert_eq!(text.paragraphs.len(), 1);
        let paragraph = &text.paragraphs[0];
        assert_eq!((paragraph.align, &paragraph.bullet), (Align::Centre, &None));
        let run = &paragraph.runs[0];
        assert_eq!(run.text, "Hello");
        assert_eq!((run.size, run.bold, run.italic), (44.0, true, false));
        assert_eq!(run.colour, [0x10, 0x20, 0x30, 255]);
        assert_eq!(run.font.as_deref(), Some("Heading Font"));
        // The body has no box in the layout either: the master's. Each
        // level has its own size, bullet and indent.
        let frame = slide.shapes[2].frame;
        assert_eq!(
            (frame.x, frame.y, frame.width, frame.height),
            (100.0, 1500.0, 9000.0, 4000.0)
        );
        let text = text_of(&slide.shapes[2]);
        let [one, two] = text.paragraphs.as_slice() else {
            panic!("two paragraphs");
        };
        assert_eq!(
            (one.level, one.margin, one.indent),
            (0, 342_900.0, -342_900.0)
        );
        assert_eq!(one.bullet, Some(Bullet::Mark("•".into())));
        assert_eq!((one.runs[0].size, one.space_before), (28.0, 10.0));
        assert_eq!(one.runs[0].font.as_deref(), Some("Body Font"));
        assert_eq!(one.runs[0].colour, [0, 0, 0, 255]);
        assert_eq!((two.level, two.margin), (1, 800_100.0));
        assert_eq!(two.bullet, Some(Bullet::Mark("–".into())));
        assert_eq!((two.runs[0].size, two.runs[0].italic), (24.0, true));
    }

    #[test]
    fn a_sound_only_its_own_click_starts_waits() {
        let call = |id: u32| {
            format!(
                r#"<p:cmd type="call" cmd="playFrom(0.0)"><p:cBhvr><p:tgtEl><p:spTgt spid="{id}"/></p:tgtEl></p:cBhvr></p:cmd>"#
            )
        };
        let timing = format!(
            r#"<p:timing xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:seq><p:cTn nodeType="mainSeq">{}</p:cTn></p:seq><p:seq><p:cTn nodeType="interactiveSeq">{}</p:cTn></p:seq></p:timing>"#,
            call(4),
            call(5),
        );
        let document = roxmltree::Document::parse(&timing).unwrap();
        // The slide starts one; the other waits for a click on it; and
        // nothing says how the last starts.
        assert!(!waits(&document, "4"));
        assert!(waits(&document, "5"));
        assert!(!waits(&document, "6"));
    }

    #[test]
    fn media_that_wait_get_clicks_but_for_the_one_that_plays_with_the_slide() {
        let media = |id: u32, kind: &str| {
            format!(
                r#"<p:pic><p:nvPicPr><p:cNvPr id="{id}" name="m"/><p:nvPr><a:{kind}File/></p:nvPr></p:nvPicPr></p:pic>"#
            )
        };
        let call = |id: u32| {
            format!(
                r#"<p:seq><p:cTn nodeType="interactiveSeq"><p:cmd type="call" cmd="playFrom(0.0)"><p:cBhvr><p:tgtEl><p:spTgt spid="{id}"/></p:tgtEl></p:cBhvr></p:cmd></p:cTn></p:seq>"#
            )
        };
        let slide = |pictures: String, calls: String| {
            format!(
                r#"<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">{pictures}<p:timing>{calls}</p:timing></p:sld>"#
            )
        };
        // Two videos and two sounds, all waiting: the first video and the
        // first sound play with the slide, and the others get clicks.
        let pictures = [(4, "video"), (5, "video"), (6, "audio"), (7, "audio")];
        let text = slide(
            pictures.iter().map(|(id, kind)| media(*id, kind)).collect(),
            (4..8).map(call).collect(),
        );
        let document = roxmltree::Document::parse(&text).unwrap();
        assert_eq!(clicked_media(&document), [5, 7]);
        // Beside a video the slide starts itself, one that waits is clicked.
        let text = slide(
            format!("{}{}", media(4, "video"), media(5, "video")),
            call(5),
        );
        let document = roxmltree::Document::parse(&text).unwrap();
        assert_eq!(clicked_media(&document), [5]);
    }

    #[test]
    fn a_video_kept_in_the_file_comes_with_its_poster() {
        let video = format!(
            r#"<p:pic><p:nvPicPr><p:cNvPr id="4" name="clip"/><p:cNvPicPr/><p:nvPr><a:videoFile r:link="rId9"/><p:extLst><p:ext uri="x"><p14:media xmlns:p14="http://schemas.microsoft.com/office/powerpoint/2010/main" r:embed="rId3"><p14:trim st="1500" end="250"/></p14:media></p:ext></p:extLst></p:nvPr></p:nvPicPr><p:blipFill><a:blip r:embed="rId2"/></p:blipFill><p:spPr>{}</p:spPr></p:pic><p:video><p:cMediaNode vol="80000"><p:cTn id="7" repeatCount="indefinite"/><p:tgtEl><p:spTgt spid="4"/></p:tgtEl></p:cMediaNode></p:video>"#,
            frame(100, 100, 400, 300),
        );
        // A sound that is linked to nothing stays a picture.
        let linked = format!(
            r#"<p:pic><p:nvPicPr><p:cNvPr id="5" name="song"/><p:cNvPicPr/><p:nvPr><a:audioFile r:link="rId9"/></p:nvPr></p:nvPicPr><p:blipFill><a:blip r:embed="rId2"/></p:blipFill><p:spPr>{}</p:spPr></p:pic>"#,
            frame(0, 0, 50, 50),
        );
        let deck = deck(presentation(&[("", &format!("{video}{linked}"))])).unwrap();
        let media = |shape: &Shape| match &shape.kind {
            ShapeKind::Picture { media, .. } => media.clone(),
            _ => None,
        };
        let pictures: Vec<&Shape> = deck.slides[0]
            .shapes
            .iter()
            .filter(|shape| matches!(shape.kind, ShapeKind::Picture { .. }))
            .collect();
        assert_eq!(
            media(pictures[0]),
            Some(Media {
                part: "ppt/media/media1.mp4".into(),
                link: None,
                slides: 1,
                video: true,
                trim_start: 1.5,
                trim_end: 0.25,
                looped: true,
                volume: 0.8,
                waits: false,
            })
        );
        assert_eq!(media(pictures[1]), None);
    }

    #[test]
    fn a_group_turns_and_flips_what_it_holds() {
        let group = |attributes: &str| {
            format!(
                r#"<a:xfrm xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"{attributes}><a:off x="100" y="100"/><a:ext cx="200" cy="100"/><a:chOff x="0" y="0"/><a:chExt cx="200" cy="100"/></a:xfrm>"#
            )
        };
        // A shape at the group's left end, turned a little itself.
        let held = Frame {
            x: 0.0,
            y: 40.0,
            width: 20.0,
            height: 20.0,
            rotation: 10.0,
            ..Frame::default()
        };
        let placed = |attributes: &str| {
            let text = group(attributes);
            let xml = roxmltree::Document::parse(&text).unwrap();
            let frame = Placement::NONE.within(xml.root_element()).frame(held);
            (
                (frame.x.round(), frame.y.round()),
                frame.rotation.round(),
                frame.flip_h,
            )
        };
        assert_eq!(placed(""), ((100.0, 140.0), 10.0, false));
        // A quarter turn clockwise takes the left end to the top.
        assert_eq!(placed(r#" rot="5400000""#), ((190.0, 50.0), 100.0, false));
        // Flipped across, it is at the right end, turned the other way.
        assert_eq!(placed(r#" flipH="1""#), ((280.0, 140.0), 350.0, true));
        // A group inside a turned group turns with it.
        let outer = group(r#" rot="10800000""#);
        let outer = roxmltree::Document::parse(&outer).unwrap();
        let inner = group("").replace(r#"<a:off x="100" y="100"/>"#, r#"<a:off x="0" y="0"/>"#);
        let inner = roxmltree::Document::parse(&inner).unwrap();
        let frame = Placement::NONE
            .within(outer.root_element())
            .within(inner.root_element())
            .frame(held);
        assert_eq!((frame.x.round(), frame.y.round()), (280.0, 140.0));
        assert!((frame.rotation - 190.0).abs() < 1e-6);
    }

    #[test]
    fn shadows_inside_a_shape_and_ready_made_ones_are_read() {
        let shaped = |effects: &str| {
            let shape = format!(
                r#"<p:sp><p:spPr>{}<a:prstGeom prst="rect"/><a:effectLst>{effects}</a:effectLst></p:spPr></p:sp>"#,
                frame(0, 0, 100, 100)
            );
            let deck = deck(presentation(&[(r#"showMasterSp="0""#, &shape)])).unwrap();
            (
                deck.slides[0].shapes[0].clone(),
                deck.slides[0].unknown.clone(),
            )
        };
        // Straight down, softened, half black: inside the shape.
        let (shape, unknown) = shaped(
            r#"<a:innerShdw blurRad="50800" dist="25400" dir="5400000"><a:srgbClr val="000000"><a:alpha val="50000"/></a:srgbClr></a:innerShdw>"#,
        );
        let inner = shape.inner.unwrap();
        assert_eq!((inner.colour, inner.turns), ([0, 0, 0, 128], true));
        assert!(inner.x.abs() < 1e-6 && (inner.y - 25_400.0).abs() < 1e-6);
        assert!((inner.blur - 50_800.0).abs() < 1e-9);
        assert_eq!(shape.shadow, None);
        assert!(unknown.is_empty());
        // A ready-made shadow falls behind the shape, with a hard edge.
        let (shape, unknown) = shaped(
            r#"<a:prstShdw prst="shdw1" dist="12700" dir="0"><a:srgbClr val="FF0000"/></a:prstShdw>"#,
        );
        let cast = shape.shadow.unwrap();
        assert_eq!(cast.colour, [255, 0, 0, 255]);
        assert!((cast.x - 12_700.0).abs() < 1e-6 && cast.y.abs() < 1e-6 && cast.blur == 0.0);
        assert_eq!(shape.inner, None);
        assert!(unknown.is_empty());
        // A blur is kept, and an effect Opal doesn't draw is noted.
        let (shape, unknown) = shaped(r#"<a:blur rad="63500"/>"#);
        assert!((shape.blur - 63_500.0).abs() < 1e-9 && unknown.is_empty());
        let (shape, unknown) = shaped(r#"<a:fillOverlay blend="mult"/>"#);
        assert!(shape.blur == 0.0 && unknown.contains("effects"));
    }

    #[test]
    fn a_shape_takes_the_fill_of_the_group_it_is_in() {
        let member = |fill: &str| {
            format!(
                r#"<p:sp><p:spPr>{}<a:prstGeom prst="rect"/>{fill}</p:spPr></p:sp>"#,
                frame(0, 0, 100, 100)
            )
        };
        let group = |fill: &str, inside: &str| {
            format!(
                r#"<p:grpSp><p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="100" cy="100"/><a:chOff x="0" y="0"/><a:chExt cx="100" cy="100"/></a:xfrm>{fill}</p:grpSpPr>{inside}</p:grpSp>"#
            )
        };
        let red = r#"<a:solidFill><a:srgbClr val="FF0000"/></a:solidFill>"#;
        let blue = r#"<a:solidFill><a:srgbClr val="0000FF"/></a:solidFill>"#;
        // A shape that takes the group's fill, one with its own, one in
        // a group inside that passes the fill on, and one in a group
        // with none to give.
        let shapes = format!(
            "{}{}",
            group(
                red,
                &format!(
                    "{}{}{}",
                    member("<a:grpFill/>"),
                    member(blue),
                    group("<a:grpFill/>", &member("<a:grpFill/>"))
                )
            ),
            group("", &member("<a:grpFill/>"))
        );
        let deck = deck(presentation(&[(r#"showMasterSp="0""#, &shapes)])).unwrap();
        let fills: Vec<Option<Fill>> = deck.slides[0]
            .shapes
            .iter()
            .map(|shape| match &shape.kind {
                ShapeKind::Geometry { fill, .. } => fill.clone(),
                _ => None,
            })
            .collect();
        let (red, blue) = (Fill::Solid([255, 0, 0, 255]), Fill::Solid([0, 0, 255, 255]));
        assert_eq!(fills, [Some(red.clone()), Some(blue), Some(red), None]);
        assert!(deck.slides[0].unknown.is_empty());
    }

    #[test]
    fn groups_place_their_shapes_and_hidden_slides_and_empty_placeholders_are_left_out() {
        let group = format!(
            r#"<p:grpSp><p:grpSpPr><a:xfrm><a:off x="1000" y="2000"/><a:ext cx="400" cy="200"/><a:chOff x="100" y="100"/><a:chExt cx="800" cy="400"/></a:xfrm></p:grpSpPr><p:sp><p:spPr>{}<a:prstGeom prst="ellipse"/><a:noFill/><a:ln w="12700"><a:solidFill><a:srgbClr val="FF0000"><a:alpha val="50000"/></a:srgbClr></a:solidFill></a:ln></p:spPr></p:sp><p:pic><p:blipFill><a:blip r:embed="rId2"/><a:srcRect l="25000" b="10000"/></p:blipFill><p:spPr>{}</p:spPr></p:pic></p:grpSp>"#,
            frame(100, 100, 400, 400),
            frame(500, 100, 400, 400),
        );
        let number = r#"<p:sp><p:spPr><a:xfrm rot="5400000" flipH="1"><a:off x="0" y="0"/><a:ext cx="100" cy="100"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:p><a:fld type="slidenum"><a:t>9</a:t></a:fld></a:p></p:txBody></p:sp>"#;
        let empty = placeholder(r#"type="title""#, "", "<a:bodyPr/><a:p/>");
        let deck = deck(presentation(&[
            ("", ""),
            (r#"show="0""#, number),
            (r#"showMasterSp="0""#, &format!("{group}{number}{empty}")),
        ]))
        .unwrap();
        // The hidden slide is not one of the show's.
        assert_eq!(deck.slides.len(), 2);
        let slide = &deck.slides[1];
        // Without the master's bar: the two in the group, the number and
        // the title nobody typed in, which is drawn with no text.
        assert_eq!(slide.shapes.len(), 4);
        // Half size, and moved to where the group is.
        let ellipse = &slide.shapes[0];
        assert_eq!(
            (
                ellipse.frame.x,
                ellipse.frame.y,
                ellipse.frame.width,
                ellipse.frame.height
            ),
            (1000.0, 2000.0, 200.0, 200.0)
        );
        assert!(matches!(
            &ellipse.kind,
            ShapeKind::Geometry { fill: None, line: Some(Line { colour: [255, 0, 0, 128], width, .. }), .. } if (*width - 12_700.0).abs() < 1e-9
        ));
        let picture = &slide.shapes[1];
        assert_eq!(
            picture.frame,
            Frame {
                x: 1200.0,
                y: 2000.0,
                width: 200.0,
                height: 200.0,
                ..Frame::default()
            }
        );
        assert!(matches!(
            &picture.kind,
            ShapeKind::Picture { part, crop, media: None, line: None, opacity, .. }
                if part == "ppt/media/image1.png"
                    && crop.iter().zip([0.25, 0.0, 0.0, 0.1]).all(|(cut, usual)| (cut - usual).abs() < 1e-9)
                    && (*opacity - 1.0).abs() < 1e-9
        ));
        let number = &slide.shapes[2];
        assert!((number.frame.rotation - 90.0).abs() < 1e-9 && number.frame.flip_h);
        // The second slide the show shows, whatever the file last wrote.
        assert_eq!(text_of(number).paragraphs[0].runs[0].text, "2");
        assert!(matches!(
            &slide.shapes[3].kind,
            ShapeKind::Geometry { text: None, .. }
        ));
    }
}
