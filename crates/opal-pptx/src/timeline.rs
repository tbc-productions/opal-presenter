//! A slide's animations: what plays at each click, on which shape, and
//! for how long.

use std::sync::Arc;

use roxmltree::Node;

use crate::colour::{Palette, Rgba};
use crate::drawing::child;

/// A slide's animations, in the order they play.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Timeline {
    /// What plays together, one build after the other.
    pub builds: Vec<Build>,
}

/// What one click starts.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Build {
    /// Whether it starts by itself, with the slide or after the build
    /// before it, without a click.
    pub automatic: bool,
    /// Its effects.
    pub effects: Vec<Effect>,
}

impl Build {
    /// How long it plays, in seconds.
    #[must_use]
    pub fn length(&self) -> f64 {
        self.effects
            .iter()
            .map(|effect| effect.start + effect.span())
            .fold(0.0, f64::max)
    }
}

/// One effect on one shape, or on some of its paragraphs.
#[derive(Debug, Clone, PartialEq)]
pub struct Effect {
    /// The id of the shape it plays on.
    pub shape: u32,
    /// How much of the shape it plays on.
    pub part: Part,
    /// Whether it brings its target in, takes it out, or draws the eye
    /// to it.
    pub class: EffectClass,
    /// What it looks like.
    pub kind: EffectKind,
    /// When it starts, in seconds after its build does.
    pub start: f64,
    /// How long it plays once through, in seconds.
    pub duration: f64,
    /// How many times it plays through; 1 unless the file repeats it.
    pub repeat: f64,
    /// Whether each time through it then plays back to its start.
    pub back: bool,
    /// For one that brings words in a piece at a time: how.
    pub each: Option<Each>,
}

/// How an effect plays on words a piece at a time.
#[derive(Debug, Clone, PartialEq)]
pub struct Each {
    /// Whether a piece is a word; a letter otherwise.
    pub words: bool,
    /// How many seconds after one piece starts the next does.
    pub gap: f64,
    /// How many pieces each paragraph it plays on has, in order. Empty
    /// until the slide's words are known.
    pub units: Arc<[usize]>,
}

/// How much of a shape an effect plays on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// All of it.
    Whole,
    /// The shape without its text.
    Background,
    /// Its paragraphs from the first to the last of these, counted
    /// from 0.
    Paragraphs(usize, usize),
}

/// What an effect does with its target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffectClass {
    /// Brings it in: it is not seen before.
    Entrance,
    /// Takes it out: it is not seen after.
    Exit,
    /// Draws the eye to it, or changes or moves it: it is seen before
    /// and after.
    Emphasis,
}

/// The side of the slide or of a shape an effect starts from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// The top.
    Top,
    /// The right.
    Right,
    /// The bottom.
    Bottom,
    /// The left.
    Left,
}

/// What an effect looks like. An entrance plays it forwards and an exit
/// backwards.
#[derive(Debug, Clone, PartialEq)]
pub enum EffectKind {
    /// All at once. Effects Opal has no drawing for play as this.
    Appear,
    /// Fading.
    Fade,
    /// Flying from off the slide's side.
    Fly(Side),
    /// Uncovered from one of its sides.
    Wipe(Side),
    /// Growing from nothing.
    Zoom,
    /// Fading while drifting `up` or down a little.
    Float {
        /// Drifting up into place, from below.
        up: bool,
    },
    /// Uncovered from its middle (`out`) or from two sides to its
    /// middle, with the join `upright` or lying flat.
    Split {
        /// Whether the join stands upright.
        upright: bool,
        /// Whether it opens from the middle.
        out: bool,
    },
    /// Uncovered slat by slat, the slats `upright` or lying flat.
    Blinds {
        /// Whether the slats stand upright.
        upright: bool,
    },
    /// Uncovered by a box that opens from its middle (`out`) or closes
    /// on it.
    Box {
        /// Whether it opens from the middle.
        out: bool,
    },
    /// Uncovered by a circle that opens from its middle (`out`) or
    /// closes on it.
    Circle {
        /// Whether it opens from the middle.
        out: bool,
    },
    /// Uncovered by a diamond that opens from its middle (`out`) or
    /// closes on it.
    Diamond {
        /// Whether it opens from the middle.
        out: bool,
    },
    /// Uncovered by a plus that opens from its middle (`out`) or closes
    /// on it.
    Plus {
        /// Whether it opens from the middle.
        out: bool,
    },
    /// Uncovered square by square, in two lots, each square opening
    /// across or `down`.
    Checkerboard {
        /// Whether the squares open downwards.
        down: bool,
    },
    /// Uncovered a few specks at a time.
    Dissolve,
    /// Uncovered a few thin bars at a time, `upright` or lying flat.
    Bars {
        /// Whether the bars stand upright.
        upright: bool,
    },
    /// Uncovered by a stepped edge that crosses towards one corner.
    Strips {
        /// Whether it crosses to the right, rather than the left.
        right: bool,
        /// Whether it crosses downwards, rather than upwards.
        down: bool,
    },
    /// Uncovered by two edges sweeping round from the top.
    Wedge,
    /// Uncovered by this many edges sweeping round like spokes.
    Wheel(u8),
    /// Emphasis: swelling a little and back.
    Pulse,
    /// Emphasis: growing or shrinking to this many times its size across
    /// and down, and staying so.
    Grow(f64, f64),
    /// Emphasis: turning this many degrees clockwise, and staying so.
    Spin(f64),
    /// Emphasis: fading to this much of itself, from 0 (clear) to 1, and
    /// staying so.
    Dim(f64),
    /// Moving along these points, and staying at the last: each is how
    /// far from its place the shape is, across and down, in slide widths
    /// and heights.
    Path(Arc<[(f64, f64)]>),
    /// Emphasis: changing to these colours, and staying so.
    Colour(Paint),
    /// Emphasis with nothing Opal draws: the target stays as it is.
    Nothing,
    /// Starting the video or sound its target stands for.
    Play,
    /// Pausing the video or sound its target stands for, or carrying on
    /// with one that is paused.
    Pause,
    /// Stopping the video or sound its target stands for.
    Stop,
}

/// The colours an emphasis changes a shape to: each only when it changes
/// that part.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Paint {
    /// What fills the shape.
    pub fill: Option<Rgba>,
    /// Its line.
    pub line: Option<Rgba>,
    /// Its words.
    pub text: Option<Rgba>,
    /// How far the fill's own colour is shifted instead: its hue in
    /// degrees, and how strong and how light it is, each in hundredths.
    pub fill_by: Option<[i32; 3]>,
    /// The same for its line.
    pub line_by: Option<[i32; 3]>,
    /// The same for its words.
    pub text_by: Option<[i32; 3]>,
}

/// A time in the file: thousandths of a second.
fn seconds(text: Option<&str>) -> Option<f64> {
    let value = crate::drawing::sound(text?)?;
    Some((value / 1000.0).max(0.0))
}

/// The delay before a time node starts, from its first start condition
/// that has one.
fn delay(node: Node<'_, '_>) -> f64 {
    child(node, "stCondLst")
        .into_iter()
        .flat_map(|list| list.children())
        .filter(|cond| cond.has_tag_name("cond") && cond.attribute("evt").is_none())
        .find_map(|cond| seconds(cond.attribute("delay")))
        .unwrap_or(0.0)
}

/// The time nodes a node holds: the `cTn` of each `par` in its list of
/// children.
fn nested<'a>(node: Node<'a, 'a>) -> impl Iterator<Item = Node<'a, 'a>> {
    child(node, "childTnLst")
        .into_iter()
        .flat_map(|list| list.children())
        .filter(|par| par.has_tag_name("par"))
        .filter_map(|par| child(par, "cTn"))
}

fn side(subtype: u32) -> Side {
    match subtype {
        1 => Side::Top,
        2 => Side::Right,
        8 => Side::Left,
        // From a corner counts as from below, like the usual choice.
        _ => Side::Bottom,
    }
}

/// What the effect in `node` looks like, from the number PowerPoint
/// gives each of its effects.
fn kind(node: Node<'_, '_>, class: EffectClass, palette: Option<&Palette>) -> EffectKind {
    let preset = |name: &str| {
        node.attribute(name)
            .and_then(|value| value.parse::<u32>().ok())
    };
    let (id, subtype) = (
        preset("presetID").unwrap_or(0),
        preset("presetSubtype").unwrap_or(0),
    );
    let behaviour = |name: &str| node.descendants().find(|found| found.has_tag_name(name));
    if class == EffectClass::Emphasis {
        if id == 26 {
            return EffectKind::Pulse;
        }
        if let Some(scale) = behaviour("animScale") {
            let by = child(scale, "by");
            let factor = |name: &str| {
                by.and_then(|by| crate::drawing::sound(by.attribute(name)?))
                    .map_or(1.5, |value| (value / 100_000.0).clamp(0.01, 100.0))
            };
            return EffectKind::Grow(factor("x"), factor("y"));
        }
        if let Some(turn) = behaviour("animRot") {
            let by = turn.attribute("by").and_then(crate::drawing::sound);
            return EffectKind::Spin(by.map_or(360.0, |by| by / 60_000.0));
        }
        if let Some(paint) = palette.and_then(|palette| painted(node, palette)) {
            return EffectKind::Colour(paint);
        }
        return match id {
            6 => EffectKind::Grow(1.5, 1.5),
            8 => EffectKind::Spin(360.0),
            _ => dimmed(node).map_or(EffectKind::Nothing, EffectKind::Dim),
        };
    }
    let filter = behaviour("animEffect").and_then(|effect| effect.attribute("filter"));
    match id {
        // These move, whatever else they do.
        2 => return EffectKind::Fly(side(subtype)),
        23 | 53 => return EffectKind::Zoom,
        42 => return EffectKind::Float { up: true },
        47 => return EffectKind::Float { up: false },
        _ => {}
    }
    if let Some(kind) = filter.and_then(filtered) {
        return kind;
    }
    match id {
        10 => EffectKind::Fade,
        16 => EffectKind::Split {
            upright: matches!(subtype, 21 | 37),
            out: matches!(subtype, 37 | 42),
        },
        22 => EffectKind::Wipe(side(subtype)),
        _ => EffectKind::Appear,
    }
}

/// The colours an emphasis changes its target to, when it changes any.
fn painted(node: Node<'_, '_>, palette: &Palette) -> Option<Paint> {
    let mut paint = Paint::default();
    for change in node
        .descendants()
        .filter(|found| found.has_tag_name("animClr"))
    {
        let to = child(change, "to").and_then(|to| palette.colour(to));
        // A colour that is shifted from what it is, not changed to
        // another: the file counts hue in 60,000ths of a degree and the
        // rest in thousandths of a hundredth.
        let by = crate::drawing::path(change, &["by", "hsl"]).map(|shift| {
            let part = |name: &str, unit: f64, most: f64| {
                let value = crate::drawing::number(shift, name).unwrap_or(0.0) / unit;
                #[allow(clippy::cast_possible_truncation)]
                {
                    value.clamp(-most, most).round() as i32
                }
            };
            [
                part("h", 60_000.0, 360.0),
                part("s", 1_000.0, 100.0),
                part("l", 1_000.0, 100.0),
            ]
        });
        // What it colours is named by its behaviour.
        let named = change
            .descendants()
            .find(|found| found.has_tag_name("attrName"))
            .and_then(|name| name.text())
            .map(str::trim);
        let (colour, shift) = match named {
            Some("fillcolor" | "fill.color") => (&mut paint.fill, &mut paint.fill_by),
            Some("stroke.color") => (&mut paint.line, &mut paint.line_by),
            Some("style.color") => (&mut paint.text, &mut paint.text_by),
            _ => continue,
        };
        if to.is_some() {
            *colour = to;
        } else if by.is_some_and(|by| by != [0; 3]) {
            *shift = by;
        }
    }
    (paint != Paint::default()).then_some(paint)
}

/// How much of itself an emphasis leaves its target, when it sets how
/// solid it is.
fn dimmed(node: Node<'_, '_>) -> Option<f64> {
    let named = node.descendants().find(|found| {
        found.has_tag_name("attrName") && found.text().map(str::trim) == Some("style.opacity")
    })?;
    // The behaviour that names it: its `cBhvr`'s parent.
    let behaviour = named
        .ancestors()
        .find(|found| found.has_tag_name("cBhvr"))?;
    let value = behaviour
        .parent()?
        .descendants()
        .find(|found| found.has_tag_name("strVal"))?
        .attribute("val")?;
    Some(crate::drawing::sound(value)?.clamp(0.0, 1.0))
}

/// The look an `animEffect`'s filter names, such as `blinds(horizontal)`.
fn filtered(filter: &str) -> Option<EffectKind> {
    let (name, way) = filter.split_once('(').unwrap_or((filter, ""));
    let way = way.trim_end_matches(')').trim().to_ascii_lowercase();
    let out = way.starts_with("out");
    Some(match name.trim().to_ascii_lowercase().as_str() {
        "fade" => EffectKind::Fade,
        "blinds" => EffectKind::Blinds {
            upright: way == "vertical",
        },
        "box" => EffectKind::Box { out },
        "circle" => EffectKind::Circle { out },
        "diamond" => EffectKind::Diamond { out },
        "plus" => EffectKind::Plus { out },
        "checkerboard" => EffectKind::Checkerboard {
            down: way == "down",
        },
        "dissolve" => EffectKind::Dissolve,
        "randombar" => EffectKind::Bars {
            upright: way == "vertical",
        },
        "barn" => EffectKind::Split {
            upright: way.contains("vertical"),
            out,
        },
        "strips" => EffectKind::Strips {
            right: way.contains("right"),
            down: way.starts_with("down"),
        },
        "wedge" => EffectKind::Wedge,
        "wheel" => EffectKind::Wheel(way.parse::<u8>().unwrap_or(4).clamp(1, 8)),
        // A wipe is named for the side it starts from, or the way it
        // goes up or down.
        "wipe" | "slide" => EffectKind::Wipe(match way.as_str() {
            "left" | "fromleft" => Side::Left,
            "right" | "fromright" => Side::Right,
            "up" | "fromtop" => Side::Top,
            _ => Side::Bottom,
        }),
        _ => return None,
    })
}

/// The most points a motion path is kept as.
const MOST_POINTS: usize = 4000;

/// The points along a motion path as the file writes it: moves (`M`),
/// lines (`L`) and curves (`C`), a small letter counting from the point
/// before, until it closes (`Z`) or ends (`E`).
fn path(text: &str) -> Option<Arc<[(f64, f64)]>> {
    let mut points: Vec<(f64, f64)> = Vec::new();
    let mut numbers: Vec<f64> = Vec::new();
    let mut command = 'M';
    let mut at = (0.0, 0.0);
    for token in text.split(|c: char| c.is_whitespace() || c == ',') {
        if token.is_empty() {
            continue;
        }
        if let Some(number) = crate::drawing::sound(token) {
            if !number.is_finite() {
                return None;
            }
            numbers.push(number.clamp(-100.0, 100.0));
        } else {
            let mut letters = token.chars();
            command = letters.next()?;
            if letters.next().is_some() {
                return None;
            }
            numbers.clear();
            match command {
                'Z' | 'z' => points.push(*points.first()?),
                'E' | 'e' => break,
                _ => {}
            }
            continue;
        }
        let from = if command.is_ascii_lowercase() {
            at
        } else {
            (0.0, 0.0)
        };
        let wanted = match command.to_ascii_uppercase() {
            'M' | 'L' => 2,
            'C' => 6,
            _ => return None,
        };
        if numbers.len() < wanted {
            continue;
        }
        let end = (from.0 + numbers[wanted - 2], from.1 + numbers[wanted - 1]);
        if wanted == 6 {
            let (one, two) = (
                (from.0 + numbers[0], from.1 + numbers[1]),
                (from.0 + numbers[2], from.1 + numbers[3]),
            );
            for step in 1..16_u8 {
                let t = f64::from(step) / 16.0;
                let u = 1.0 - t;
                let along = |a: f64, b: f64, c: f64, d: f64| {
                    u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d
                };
                points.push((
                    along(at.0, one.0, two.0, end.0),
                    along(at.1, one.1, two.1, end.1),
                ));
            }
        }
        points.push(end);
        at = end;
        numbers.clear();
        if points.len() > MOST_POINTS {
            return None;
        }
    }
    (points.len() > 1).then(|| points.into())
}

/// Where a shape is `played` of the way (from 0 to 1) along `points`.
fn along(points: &[(f64, f64)], played: f64) -> (f64, f64) {
    let length = |a: (f64, f64), b: (f64, f64)| (b.0 - a.0).hypot(b.1 - a.1);
    let whole: f64 = points.windows(2).map(|pair| length(pair[0], pair[1])).sum();
    let mut left = whole * played.clamp(0.0, 1.0);
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let piece = length(a, b);
        if left <= piece && piece > 0.0 {
            let t = left / piece;
            return (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
        }
        left -= piece;
    }
    points.last().copied().unwrap_or_default()
}

/// The effect in the time node `node`, starting `offset` seconds into
/// its build. `None` for what is no effect on a shape: a video's own
/// controls, a motion path with no path, or a target that isn't a shape.
fn effect(node: Node<'_, '_>, offset: f64, palette: Option<&Palette>) -> Option<Effect> {
    if node.attribute("presetClass") == Some("mediacall") {
        // What starts it, what pauses it and what stops it.
        let (call, kind) = node.descendants().find_map(|found| {
            let cmd = found
                .attribute("cmd")
                .filter(|_| found.has_tag_name("cmd"))?;
            if cmd.starts_with("playFrom") {
                Some((found, EffectKind::Play))
            } else if cmd == "togglePause" {
                Some((found, EffectKind::Pause))
            } else if cmd == "stop" {
                Some((found, EffectKind::Stop))
            } else {
                None
            }
        })?;
        let target = call
            .descendants()
            .find(|found| found.has_tag_name("spTgt"))?;
        return Some(Effect {
            shape: target.attribute("spid")?.parse().ok()?,
            part: Part::Whole,
            class: EffectClass::Emphasis,
            kind,
            start: (offset + delay(node)).min(MOST_SECONDS),
            duration: 0.0,
            repeat: 1.0,
            back: false,
            each: None,
        });
    }
    let (class, moves) = match node.attribute("presetClass")? {
        "entr" => (EffectClass::Entrance, false),
        "exit" => (EffectClass::Exit, false),
        "emph" => (EffectClass::Emphasis, false),
        "path" => (EffectClass::Emphasis, true),
        _ => return None,
    };
    let target = node
        .descendants()
        .find(|found| found.has_tag_name("spTgt"))?;
    let part = match target.children().find(Node::is_element) {
        Some(text) if text.has_tag_name("txEl") => {
            let range = child(text, "pRg")?;
            let at = |name: &str| range.attribute(name)?.parse::<usize>().ok();
            let (first, last) = (at("st")?, at("end")?);
            Part::Paragraphs(first, last.max(first))
        }
        Some(background) if background.has_tag_name("bg") => Part::Background,
        Some(_) => return None,
        None => Part::Whole,
    };
    let kind = if moves {
        let motion = node
            .descendants()
            .find(|found| found.has_tag_name("animMotion"))?;
        EffectKind::Path(path(motion.attribute("path")?)?)
    } else {
        kind(node, class, palette)
    };
    // As long as its longest behaviour, which may start late.
    let duration = node
        .descendants()
        .filter(|found| found.has_tag_name("cBhvr"))
        .filter_map(|behaviour| child(behaviour, "cTn"))
        .filter_map(|time| Some(seconds(time.attribute("dur"))? + delay(time)))
        .fold(None, |longest: Option<f64>, one| {
            Some(longest.map_or(one, |longest| longest.max(one)))
        });
    let duration = match kind {
        EffectKind::Appear | EffectKind::Nothing => 0.0,
        _ => duration.unwrap_or(0.5).min(MOST_SECONDS),
    };
    Some(Effect {
        shape: target.attribute("spid")?.parse().ok()?,
        part,
        class,
        kind,
        start: (offset + delay(node)).min(MOST_SECONDS),
        duration,
        repeat: repeats(node),
        back: matches!(node.attribute("autoRev"), Some("1" | "true")),
        each: each(node, duration),
    })
}

/// How `node`'s effect, which plays for `duration` seconds on one piece,
/// goes through words a piece at a time, if it does.
fn each(node: Node<'_, '_>, duration: f64) -> Option<Each> {
    let iterate = child(node, "iterate")?;
    let words = match iterate.attribute("type") {
        Some("lt") => false,
        Some("wd") => true,
        _ => return None,
    };
    let number = |name: &str| child(iterate, name)?.attribute("val")?.parse::<f64>().ok();
    // A set time in thousandths of a second, or a share of the effect's
    // own in thousandths of a hundredth.
    let gap = number("tmAbs")
        .map(|time| time / 1000.0)
        .or_else(|| number("tmPct").map(|share| share / 100_000.0 * duration))?;
    (gap.is_finite() && gap > 0.0).then(|| Each {
        words,
        gap: gap.min(MOST_SECONDS),
        units: Arc::from([]),
    })
}

/// How many times an effect plays through: the file counts in
/// thousandths, and one that goes on until the next click or the end of
/// its slide plays for as long as an effect may.
fn repeats(node: Node<'_, '_>) -> f64 {
    match node.attribute("repeatCount") {
        Some("indefinite") => f64::INFINITY,
        Some(count) => crate::drawing::sound(count)
            .map(|count| count / 1000.0)
            .filter(|count| *count > 0.0)
            .unwrap_or(1.0),
        None => 1.0,
    }
}

/// The longest an effect waits or plays: a file can ask for any time.
const MOST_SECONDS: f64 = 600.0;

/// The clicks of one sequence of a slide's animations: each click's node
/// holds groups that start together, and each group the effects
/// themselves.
fn sequence(of: Node<'_, '_>, palette: Option<&Palette>) -> Vec<Build> {
    let mut builds: Vec<Build> = Vec::new();
    for click in nested(of) {
        let begins = child(click, "stCondLst")
            .into_iter()
            .flat_map(|list| list.children())
            .any(|cond| cond.attribute("evt") == Some("onBegin"));
        let effects: Vec<Effect> = nested(click)
            .flat_map(|group| {
                let offset = delay(group);
                nested(group).filter_map(move |node| effect(node, offset, palette))
            })
            .collect();
        if effects.is_empty() {
            continue;
        }
        builds.push(Build {
            automatic: begins,
            effects,
        });
    }
    builds
}

/// Reads the animations of a slide from its `timing`. Its colours are
/// read with `palette`; with none, an effect that changes a colour is
/// taken to change nothing.
///
/// Effects the file starts when a shape is clicked follow the slide's own
/// clicks, a click for each, in the file's order: nothing is clicked on
/// an output. Those that only play or pause a video or sound (as clicking
/// a video does) are left out, but for the shapes in `media_clicked`: each of
/// those videos and sounds starts on one click of its own.
pub(crate) fn timeline(
    timing: Option<Node<'_, '_>>,
    palette: Option<&Palette>,
    media_clicked: &[u32],
) -> Timeline {
    let sequences = |kind: &'static str| {
        timing
            .into_iter()
            .flat_map(|timing| timing.descendants())
            .filter(move |node| {
                node.has_tag_name("cTn") && node.attribute("nodeType") == Some(kind)
            })
    };
    let mut builds: Vec<Build> = sequences("mainSeq")
        .next()
        .map_or_default(|main| sequence(main, palette));
    for clicked in sequences("interactiveSeq") {
        let mut more = sequence(clicked, palette);
        let media = |effect: &Effect| {
            matches!(
                effect.kind,
                EffectKind::Play | EffectKind::Pause | EffectKind::Stop | EffectKind::Nothing
            )
        };
        if more.iter().all(|build| build.effects.iter().all(media)) {
            // One click starts it, whether the file plays it or (as for a
            // click on a video) takes it off pause; pausing it by clicking
            // it again has no click to spend.
            let starts = |effect: &Effect| {
                matches!(effect.kind, EffectKind::Play | EffectKind::Pause)
                    && media_clicked.contains(&effect.shape)
            };
            let start = more.into_iter().find_map(|mut build| {
                build.effects.retain(|effect| starts(effect));
                build.effects.truncate(1);
                for effect in &mut build.effects {
                    effect.kind = EffectKind::Play;
                }
                (!build.effects.is_empty()).then_some(build)
            });
            if let Some(mut start) = start {
                start.automatic = false;
                builds.push(start);
            }
            continue;
        }
        // The click on its shape starts it, whatever the file says of
        // its first effect.
        if let Some(first) = more.first_mut() {
            first.automatic = false;
        }
        builds.append(&mut more);
    }
    Timeline { builds }
}

/// Which of a shape is seen at one step of its slide's animations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seen {
    /// The shape itself: its fill, its line, a picture, a graph.
    pub body: bool,
    /// Each of its paragraphs.
    pub paragraphs: Vec<bool>,
}

/// How one part of a shape looks part-way through a click's effects.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PartState {
    /// Whether it is seen at all.
    pub seen: bool,
    /// The effect bringing it in or taking it out, and how far in it is:
    /// from 0, out of sight, to 1, in its place.
    pub coming: Option<(EffectKind, f64)>,
    /// How far through a pulse it is, from 0 to 1.
    pub pulse: Option<f64>,
    /// How effects so far have left it, when they have changed it.
    pub changed: Option<Changed>,
    /// For a paragraph coming in a piece at a time: how many of its
    /// letters are seen so far, or of its words when the flag is set.
    pub typed: Option<(usize, bool)>,
    /// With `typed`, for a paragraph going out a piece at a time: that
    /// many have gone, and the rest are seen.
    pub leaving: bool,
}

/// How effects have changed a part of a shape from how the slide has it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Changed {
    /// How many times its size it is, across and down.
    pub scale: (f64, f64),
    /// How many degrees clockwise it is turned.
    pub turn: f64,
    /// How far from its place it is, across and down, in slide widths and
    /// heights.
    pub shift: (f64, f64),
    /// How much of itself it is, from 0 (clear) to 1.
    pub solid: f64,
    /// The colour its fill is changing to, and how far there it is, from
    /// 0 to 1.
    pub fill: Option<(Rgba, f64)>,
    /// The same for its line.
    pub line: Option<(Rgba, f64)>,
    /// The same for its words.
    pub text: Option<(Rgba, f64)>,
    /// How far the fill's own colour is being shifted (its hue in
    /// degrees, and how strong and how light it is in hundredths), and
    /// how far there it is, from 0 to 1.
    pub fill_by: Option<([i32; 3], f64)>,
    /// The same for its line.
    pub line_by: Option<([i32; 3], f64)>,
    /// The same for its words.
    pub text_by: Option<([i32; 3], f64)>,
}

impl Default for Changed {
    fn default() -> Self {
        Self {
            scale: (1.0, 1.0),
            turn: 0.0,
            shift: (0.0, 0.0),
            solid: 1.0,
            fill: None,
            line: None,
            text: None,
            fill_by: None,
            line_by: None,
            text_by: None,
        }
    }
}

impl PartState {
    /// Whether it is seen as it is drawn, with nothing playing on it and
    /// nothing having changed it.
    #[must_use]
    pub fn still(&self) -> bool {
        self.coming.is_none()
            && self.pulse.is_none()
            && self.changed.is_none()
            && self.typed.is_none()
    }

    /// Takes in `effect`, `played` of the way through (from 0 to 1).
    fn take(&mut self, effect: &Effect, played: f64) {
        // Things that move or change start and settle gently.
        let eased = played * played * (3.0 - 2.0 * played);
        match effect.class {
            EffectClass::Entrance => {
                self.seen = true;
                self.coming = (played < 1.0).then(|| (effect.kind.clone(), played));
            }
            EffectClass::Exit => {
                self.seen = played < 1.0;
                self.coming = self.seen.then(|| (effect.kind.clone(), 1.0 - played));
            }
            EffectClass::Emphasis => match &effect.kind {
                EffectKind::Pulse => self.pulse = (played < 1.0).then_some(played),
                EffectKind::Grow(across, down) => {
                    let changed = self.changed.get_or_insert_with(Changed::default);
                    changed.scale.0 *= 1.0 + (across - 1.0) * eased;
                    changed.scale.1 *= 1.0 + (down - 1.0) * eased;
                }
                EffectKind::Spin(degrees) => {
                    let changed = self.changed.get_or_insert_with(Changed::default);
                    changed.turn = (changed.turn + degrees * eased) % 360.0;
                }
                EffectKind::Dim(to) => {
                    let changed = self.changed.get_or_insert_with(Changed::default);
                    changed.solid = 1.0 + (to - 1.0) * eased;
                }
                EffectKind::Colour(paint) => {
                    let changed = self.changed.get_or_insert_with(Changed::default);
                    for (to, part) in [
                        (paint.fill, &mut changed.fill),
                        (paint.line, &mut changed.line),
                        (paint.text, &mut changed.text),
                    ] {
                        if let Some(to) = to {
                            *part = Some((to, eased));
                        }
                    }
                    for (by, part) in [
                        (paint.fill_by, &mut changed.fill_by),
                        (paint.line_by, &mut changed.line_by),
                        (paint.text_by, &mut changed.text_by),
                    ] {
                        if let Some(by) = by {
                            *part = Some((by, eased));
                        }
                    }
                }
                // Each path starts from the shape's own place.
                EffectKind::Path(points) => {
                    self.changed.get_or_insert_with(Changed::default).shift = along(points, eased);
                }
                _ => {}
            },
        }
    }
}

/// How a shape looks part-way through a click's effects.
#[derive(Debug, Clone, PartialEq)]
pub struct Moving {
    /// The shape itself.
    pub body: PartState,
    /// Each of its paragraphs.
    pub paragraphs: Vec<PartState>,
}

impl Seen {
    /// Whether nothing of the shape is left out.
    #[must_use]
    pub fn all(&self) -> bool {
        self.body && self.paragraphs.iter().all(|seen| *seen)
    }
}

impl Effect {
    /// How long it plays in all, in seconds: every time through, and the
    /// way back each time when it plays back.
    #[must_use]
    pub fn span(&self) -> f64 {
        let ways = if self.back { 2.0 } else { 1.0 };
        // The last piece of words that come a piece at a time starts
        // this long after the first.
        #[allow(clippy::cast_precision_loss, reason = "a count of letters")]
        let wait = self.each.as_ref().map_or(0.0, |each| {
            each.gap * each.units.iter().sum::<usize>().saturating_sub(1) as f64
        });
        let span = self.duration * self.repeat * ways + wait;
        if span.is_nan() {
            return 0.0;
        }
        span.clamp(0.0, MOST_SECONDS)
    }

    /// How far through it is `passed` seconds after it starts, from 0 to 1.
    /// `None` once an emphasis that plays back has ended where it began,
    /// leaving its target as it found it.
    fn played(&self, passed: f64) -> Option<f64> {
        if self.duration <= 0.0 {
            return Some(1.0);
        }
        let span = self.span();
        if passed >= span {
            if self.back {
                // What comes in stays in, and what goes out stays out.
                return (self.class != EffectClass::Emphasis).then_some(1.0);
            }
            // It may stop part of the way through its last time.
            let partial = (span / self.duration).fract();
            let stopped = partial > 1e-9 && span < MOST_SECONDS;
            return Some(if stopped { partial } else { 1.0 });
        }
        let times = passed.max(0.0) / self.duration;
        Some(if self.back {
            let there_and_back = times.rem_euclid(2.0);
            if there_and_back <= 1.0 {
                there_and_back
            } else {
                2.0 - there_and_back
            }
        } else {
            times.fract()
        })
    }

    /// Whether it brings words in or takes them out a piece at a time,
    /// their number known.
    fn types(&self) -> bool {
        self.class != EffectClass::Emphasis
            && self
                .each
                .as_ref()
                .is_some_and(|each| !each.units.is_empty())
    }

    /// For one that brings words in or takes them out a piece at a time:
    /// how many pieces of the paragraph at `place` have started `passed`
    /// seconds in, while not all of them have.
    fn typed(&self, place: Option<usize>, passed: f64) -> Option<usize> {
        let each = self.each.as_ref().filter(|_| self.types())?;
        let first = match self.part {
            Part::Paragraphs(first, _) => first,
            _ => 0,
        };
        let index = place?.checked_sub(first)?;
        let own = *each.units.get(index)?;
        let before: usize = each.units[..index].iter().sum();
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let begun = ((passed.max(0.0) / each.gap).floor() as usize).saturating_add(1);
        let here = begun.saturating_sub(before);
        (here < own).then_some(here)
    }

    /// Whether it changes what is seen once it has played: it brings its
    /// target in or takes it out.
    fn shows_or_hides(&self) -> bool {
        self.class != EffectClass::Emphasis
            || matches!(
                self.kind,
                EffectKind::Play | EffectKind::Pause | EffectKind::Stop
            )
    }

    /// Whether it plays on the body of its shape, and on the paragraph
    /// at `place`.
    fn covers(&self, place: Option<usize>) -> bool {
        match (self.part, place) {
            (Part::Whole, _) | (Part::Background, None) => true,
            (Part::Background, Some(_)) | (Part::Paragraphs(..), None) => false,
            (Part::Paragraphs(first, last), Some(place)) => (first..=last).contains(&place),
        }
    }
}

impl Timeline {
    /// The effects of each step: those that play with the slide, then
    /// those each click starts. A click that neither brings anything in
    /// nor takes anything out is no step of its own: its effects go with
    /// the step before, as do builds that start by themselves.
    /// Each effect's start counts from when its step starts: a build
    /// folded into a step plays once the builds before it have.
    #[must_use]
    pub fn steps(&self) -> Vec<Vec<Effect>> {
        let mut steps: Vec<Vec<Effect>> = vec![Vec::new()];
        // When the build being added starts, after its step does.
        let mut after = 0.0;
        for build in &self.builds {
            if !build.automatic && build.effects.iter().any(Effect::shows_or_hides) {
                steps.push(Vec::new());
                after = 0.0;
            }
            if let Some(step) = steps.last_mut() {
                step.extend(build.effects.iter().map(|effect| Effect {
                    start: effect.start + after,
                    ..effect.clone()
                }));
            }
            after += build.length();
        }
        steps
    }

    /// The step that starts the video or sound the shape known by `ids`
    /// stands for: 0 with the slide, 1 on its first click. `None` when
    /// none of them does.
    #[must_use]
    pub fn started(&self, ids: &[u32]) -> Option<usize> {
        self.steps().iter().position(|step| {
            step.iter()
                .any(|effect| effect.kind == EffectKind::Play && ids.contains(&effect.shape))
        })
    }

    /// The step that stops the video or sound the shape known by `ids`
    /// stands for: the first after the step that starts it. `None` when
    /// nothing starts it or nothing stops it.
    #[must_use]
    pub fn stopped(&self, ids: &[u32]) -> Option<usize> {
        let started = self.started(ids)?;
        let stops =
            |effect: &Effect| effect.kind == EffectKind::Stop && ids.contains(&effect.shape);
        self.steps()
            .iter()
            .enumerate()
            .skip(started + 1)
            .find_map(|(step, effects)| effects.iter().any(stops).then_some(step))
    }

    /// The steps that pause the video or sound the shape known by `ids`
    /// stands for, or carry on with it, in turn: the first pauses it, the
    /// next carries on, and so on. Only those after the step that starts
    /// it count, and none when nothing does.
    #[must_use]
    pub fn pauses(&self, ids: &[u32]) -> Vec<usize> {
        let Some(started) = self.started(ids) else {
            return Vec::new();
        };
        let pauses =
            |effect: &Effect| effect.kind == EffectKind::Pause && ids.contains(&effect.shape);
        self.steps()
            .iter()
            .enumerate()
            .skip(started + 1)
            .flat_map(|(step, effects)| {
                effects
                    .iter()
                    .filter(|effect| pauses(effect))
                    .map(move |_| step)
            })
            .collect()
    }

    /// How many clicks the slide takes before it is all shown.
    #[must_use]
    pub fn clicks(&self) -> usize {
        self.steps().len() - 1
    }

    /// Which of the shape known by `ids`, with this many `paragraphs`,
    /// is seen once the first `clicks` clicks have played out. `None`
    /// for `clicks` is the slide with every animation played.
    #[must_use]
    pub fn seen(&self, clicks: Option<usize>, ids: &[u32], paragraphs: usize) -> Seen {
        let state = self.at(clicks, f64::INFINITY, ids, paragraphs);
        Seen {
            body: state.body.seen,
            paragraphs: state.paragraphs.iter().map(|part| part.seen).collect(),
        }
    }

    /// How long each click's effects play, in seconds: one for each
    /// click.
    #[must_use]
    pub fn lengths(&self) -> Vec<f64> {
        self.times().into_iter().skip(1).collect()
    }

    /// How long the effects that start with the slide play, in seconds.
    #[must_use]
    pub fn opening(&self) -> f64 {
        self.times().first().copied().unwrap_or(0.0)
    }

    /// How long a slide the file times waits for the animations that
    /// start with it, in seconds. One that never ends is counted once
    /// through, so it doesn't hold the slide.
    #[must_use]
    pub fn settles(&self) -> f64 {
        self.steps().first().map_or(0.0, |step| {
            step.iter()
                .map(|effect| {
                    let once = Effect {
                        repeat: if effect.repeat.is_finite() {
                            effect.repeat
                        } else {
                            1.0
                        },
                        ..effect.clone()
                    };
                    effect.start + once.span()
                })
                .fold(0.0, f64::max)
        })
    }

    /// How long each step's effects play.
    fn times(&self) -> Vec<f64> {
        self.steps()
            .iter()
            .map(|step| {
                step.iter()
                    .map(|effect| effect.start + effect.span())
                    .fold(0.0, f64::max)
            })
            .collect()
    }

    /// How each part of the shape known by `ids`, with this many
    /// `paragraphs`, looks `seconds` into the click after the first
    /// `clicks` clicks.
    #[must_use]
    pub fn moving(&self, clicks: usize, seconds: f64, ids: &[u32], paragraphs: usize) -> Moving {
        self.at(Some(clicks + 1), seconds, ids, paragraphs)
    }

    /// How each part of the shape known by `ids`, with this many
    /// `paragraphs`, looks `seconds` into step `step` (0 is what starts
    /// with the slide, 1 its first click), every step before it having
    /// played. `None` for `step` is the last, and an endless `seconds` is
    /// the step played out.
    #[must_use]
    pub fn at(&self, step: Option<usize>, seconds: f64, ids: &[u32], paragraphs: usize) -> Moving {
        let steps = self.steps();
        let last = step.map_or(steps.len() - 1, |step| step.min(steps.len() - 1));
        let part = |place: Option<usize>| {
            let own = |effect: &&Effect| ids.contains(&effect.shape) && effect.covers(place);
            // What comes in first starts out of sight.
            let first = steps
                .iter()
                .flatten()
                .filter(own)
                .find(|effect| effect.shows_or_hides());
            let mut state = PartState {
                seen: first.is_none_or(|effect| effect.class != EffectClass::Entrance),
                ..PartState::default()
            };
            for (at, effects) in steps[..=last].iter().enumerate() {
                let now = if at < last { f64::INFINITY } else { seconds };
                for effect in effects.iter().filter(own) {
                    if now < effect.start {
                        continue;
                    }
                    if effect.types() {
                        // Its pieces come or go one at a time, each at
                        // once.
                        let leaving = effect.class == EffectClass::Exit;
                        match effect.typed(place, now - effect.start) {
                            Some(0) => {}
                            // Nothing is there to go.
                            Some(_) if leaving && !state.seen => {}
                            Some(pieces) => {
                                state.seen = true;
                                state.coming = None;
                                state.typed = effect.each.as_ref().map(|each| (pieces, each.words));
                                state.leaving = leaving;
                            }
                            None => {
                                state.typed = None;
                                state.leaving = false;
                                state.take(effect, 1.0);
                            }
                        }
                        continue;
                    }
                    if let Some(played) = effect.played(now - effect.start) {
                        if effect.shows_or_hides() {
                            state.typed = None;
                            state.leaving = false;
                        }
                        state.take(effect, played);
                    }
                }
            }
            state
        };
        Moving {
            body: part(None),
            paragraphs: (0..paragraphs).map(|place| part(Some(place))).collect(),
        }
    }

    /// Tells each effect that brings words in a piece at a time how many
    /// pieces each paragraph it plays on has, from the slide's `shapes`.
    pub(crate) fn count(&mut self, shapes: &[crate::Shape]) {
        let effects = self.builds.iter_mut().flat_map(|build| &mut build.effects);
        for effect in effects {
            let Some(each) = effect.each.as_mut() else {
                continue;
            };
            let paragraphs = shapes
                .iter()
                .filter(|shape| shape.ids.contains(&effect.shape))
                .find_map(|shape| match &shape.kind {
                    crate::ShapeKind::Geometry {
                        text: Some(text), ..
                    } => Some(&text.paragraphs),
                    _ => None,
                });
            let Some(paragraphs) = paragraphs else {
                continue;
            };
            let covered = match effect.part {
                Part::Paragraphs(first, last) => {
                    paragraphs.get(first..=last.min(paragraphs.len().saturating_sub(1)))
                }
                Part::Whole => Some(&paragraphs[..]),
                Part::Background => None,
            };
            each.units = covered
                .unwrap_or_default()
                .iter()
                .map(|paragraph| paragraph.units(each.words))
                .collect();
        }
    }

    /// Whether the slide has no animations.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.builds.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn effect(class: EffectClass, kind: EffectKind, start: f64, duration: f64) -> Effect {
        Effect {
            shape: 4,
            part: Part::Whole,
            class,
            kind,
            start,
            duration,
            repeat: 1.0,
            back: false,
            each: None,
        }
    }

    #[test]
    fn an_effect_repeats_and_plays_back() {
        let grow = |repeat: f64, back: bool| Effect {
            repeat,
            back,
            ..effect(EffectClass::Emphasis, EffectKind::Grow(2.0, 2.0), 0.0, 1.0)
        };
        // Three times through takes three times as long, and each time
        // starts again from the start.
        let thrice = grow(3.0, false);
        assert!((thrice.span() - 3.0).abs() < 1e-9);
        assert_eq!(thrice.played(0.5), Some(0.5));
        assert_eq!(thrice.played(1.25), Some(0.25));
        assert_eq!(thrice.played(3.0), Some(1.0));
        // Two and a half times stops half-way.
        assert_eq!(grow(2.5, false).played(9.0), Some(0.5));
        // There and back takes twice as long, and ends where it began:
        // the shape is left as it was.
        let back = grow(1.0, true);
        assert!((back.span() - 2.0).abs() < 1e-9);
        assert_eq!(back.played(0.75), Some(0.75));
        assert_eq!(back.played(1.5), Some(0.5));
        assert_eq!(back.played(2.0), None);
        // What comes in there and back stays in.
        let fade = Effect {
            back: true,
            ..effect(EffectClass::Entrance, EffectKind::Fade, 0.0, 1.0)
        };
        assert_eq!(fade.played(1.5), Some(0.5));
        assert_eq!(fade.played(2.0), Some(1.0));
        // One that never ends plays for as long as an effect may.
        let endless = grow(f64::INFINITY, false);
        assert!((endless.span() - MOST_SECONDS).abs() < 1e-9);
        assert_eq!(endless.played(100.25), Some(0.25));
        // A build is as long as its effects, repeats included, and a
        // shape that grew there and back is as it was afterwards.
        let timeline = Timeline {
            builds: vec![Build {
                automatic: false,
                effects: vec![grow(2.0, true)],
            }],
        };
        assert!((timeline.builds[0].length() - 4.0).abs() < 1e-9);
        // An endless effect that starts with the slide doesn't hold a
        // timed slide past its first time through.
        let opening = Timeline {
            builds: vec![Build {
                automatic: true,
                effects: vec![grow(f64::INFINITY, true)],
            }],
        };
        assert!((opening.opening() - MOST_SECONDS).abs() < 1e-9);
        assert!((opening.settles() - 2.0).abs() < 1e-9);
        let during = timeline.at(Some(1), 0.5, &[4], 0).body.changed.unwrap();
        assert!(during.scale.0 > 1.0);
        assert_eq!(timeline.at(None, f64::INFINITY, &[4], 0).body.changed, None);
    }

    #[test]
    fn words_come_in_a_letter_at_a_time() {
        // Two paragraphs of three and two letters, a letter every tenth
        // of a second, each taking a twentieth to come.
        let typing = Effect {
            each: Some(Each {
                words: false,
                gap: 0.1,
                units: Arc::from([3, 2]),
            }),
            ..effect(EffectClass::Entrance, EffectKind::Fade, 1.0, 0.05)
        };
        // The last letter starts four gaps in.
        assert!((typing.span() - 0.45).abs() < 1e-9);
        let timeline = Timeline {
            builds: vec![Build {
                automatic: true,
                effects: vec![typing],
            }],
        };
        let at = |seconds: f64| {
            let moving = timeline.at(Some(0), seconds, &[4], 2);
            (
                moving.body.seen,
                [&moving.paragraphs[0], &moving.paragraphs[1]]
                    .map(|part| (part.seen, part.typed.map(|(shown, _)| shown))),
            )
        };
        // Nothing before it starts; then the box, and a letter at a time.
        assert_eq!(at(0.5), (false, [(false, None), (false, None)]));
        assert_eq!(at(1.0), (true, [(true, Some(1)), (false, None)]));
        assert_eq!(at(1.15), (true, [(true, Some(2)), (false, None)]));
        // The first paragraph is all in, and the second not started.
        assert_eq!(at(1.25), (true, [(true, None), (false, None)]));
        assert_eq!(at(1.35), (true, [(true, None), (true, Some(1))]));
        assert_eq!(at(1.45), (true, [(true, None), (true, None)]));
        assert_eq!(at(f64::INFINITY), (true, [(true, None), (true, None)]));
        assert!((timeline.settles() - 1.45).abs() < 1e-9);
    }

    #[test]
    fn words_go_out_a_letter_at_a_time() {
        // A paragraph of three letters and one of two, a letter going
        // every tenth of a second.
        let leaving = Effect {
            each: Some(Each {
                words: false,
                gap: 0.1,
                units: Arc::from([3, 2]),
            }),
            ..effect(EffectClass::Exit, EffectKind::Fade, 1.0, 0.05)
        };
        let timeline = Timeline {
            builds: vec![Build {
                automatic: true,
                effects: vec![leaving],
            }],
        };
        let at = |seconds: f64| {
            let moving = timeline.at(Some(0), seconds, &[4], 2);
            [&moving.paragraphs[0], &moving.paragraphs[1]]
                .map(|part| (part.seen, part.typed.map(|(gone, _)| gone), part.leaving))
        };
        // All there before it starts; then a letter gone at a time.
        assert_eq!(at(0.5), [(true, None, false), (true, None, false)]);
        assert_eq!(at(1.0), [(true, Some(1), true), (true, None, false)]);
        assert_eq!(at(1.15), [(true, Some(2), true), (true, None, false)]);
        // The first paragraph has gone, and the second is going.
        assert_eq!(at(1.25), [(false, None, false), (true, None, false)]);
        assert_eq!(at(1.35), [(false, None, false), (true, Some(1), true)]);
        assert_eq!(at(1.45), [(false, None, false), (false, None, false)]);
    }

    #[test]
    fn a_letter_at_a_time_is_read_with_how_many_letters_there_are() {
        let shape = |effect: &str, iterate: &str| {
            format!(
                r#"<p:par><p:cTn {effect}><p:stCondLst><p:cond delay="0"/></p:stCondLst>{iterate}<p:childTnLst><p:animEffect transition="in" filter="fade"><p:cBhvr><p:cTn dur="200"/><p:tgtEl><p:spTgt spid="4"/></p:tgtEl></p:cBhvr></p:animEffect></p:childTnLst></p:cTn></p:par>"#
            )
        };
        let enter = r#"presetID="10" presetClass="entr" nodeType="clickEffect""#;
        let read = |iterate: &str| {
            let timeline = read(&click("", &[(0, &shape(enter, iterate))]));
            timeline.builds[0].effects[0].each.clone()
        };
        // A set time between letters.
        let set = read(r#"<p:iterate type="lt"><p:tmAbs val="75"/></p:iterate>"#).unwrap();
        assert!(!set.words && (set.gap - 0.075).abs() < 1e-9 && set.units.is_empty());
        // A share of the effect's own time, between words.
        let part = read(r#"<p:iterate type="wd"><p:tmPct val="50000"/></p:iterate>"#).unwrap();
        assert!(part.words && (part.gap - 0.1).abs() < 1e-9);
        // All at once is no letter at a time.
        assert_eq!(
            read(r#"<p:iterate type="el"><p:tmPct val="0"/></p:iterate>"#),
            None
        );
        assert_eq!(
            read(r#"<p:iterate type="lt"><p:tmPct val="0"/></p:iterate>"#),
            None
        );
        assert_eq!(read(""), None);
    }

    #[test]
    fn repeats_and_playing_back_are_read() {
        let emphasis = |more: &str| {
            format!(r#"presetID="6" presetClass="emph" nodeType="clickEffect" {more}"#)
        };
        let scale = r#"<p:animScale><p:cBhvr><p:cTn dur="1000"/></p:cBhvr><p:by x="150000" y="150000"/></p:animScale>"#;
        let read_one = |more: &str| {
            let timeline = read(&click(WAITS, &[(0, &node(&emphasis(more), 0, "", scale))]));
            let effect = timeline.builds[0].effects[0].clone();
            (effect.repeat, effect.back)
        };
        assert_eq!(read_one(""), (1.0, false));
        assert_eq!(read_one(r#"repeatCount="3000" autoRev="1""#), (3.0, true));
        assert_eq!(read_one(r#"repeatCount="2500""#), (2.5, false));
        assert_eq!(
            read_one(r#"repeatCount="indefinite""#),
            (f64::INFINITY, false)
        );
        // A count that makes no sense plays once.
        assert_eq!(read_one(r#"repeatCount="0""#), (1.0, false));
        assert_eq!(read_one(r#"repeatCount="lots""#), (1.0, false));
    }

    #[test]
    fn a_shape_is_part_way_in_while_its_effect_plays() {
        let timeline = Timeline {
            builds: vec![
                Build {
                    automatic: false,
                    effects: vec![effect(EffectClass::Entrance, EffectKind::Fade, 0.5, 1.0)],
                },
                // A click that only draws the eye plays after the build
                // before it, in the same step.
                Build {
                    automatic: false,
                    effects: vec![effect(EffectClass::Emphasis, EffectKind::Pulse, 0.0, 1.0)],
                },
                Build {
                    automatic: false,
                    effects: vec![effect(EffectClass::Exit, EffectKind::Fade, 0.0, 2.0)],
                },
            ],
        };
        assert_eq!(timeline.lengths(), [2.5, 2.0]);
        let body = |clicks, seconds| timeline.moving(clicks, seconds, &[4], 0).body;
        // Not yet started, half-way in, in place, then the emphasis.
        assert!(!body(0, 0.25).seen);
        assert_eq!(body(0, 1.0).coming, Some((EffectKind::Fade, 0.5)));
        assert!(body(0, 1.5).seen && body(0, 1.5).coming.is_none());
        assert_eq!(body(0, 2.0).pulse, Some(0.5));
        assert!(body(0, 2.5).still());
        // Going out: a quarter gone, then gone.
        assert_eq!(body(1, 0.5).coming, Some((EffectKind::Fade, 0.75)));
        assert!(!body(1, 2.0).seen);
        // Another shape is left as it is.
        assert!(timeline.moving(0, 1.0, &[9], 0).body.still());
    }

    /// One effect's node, as PowerPoint writes it.
    fn node(preset: &str, delay: u32, target: &str, behaviours: &str) -> String {
        format!(
            r#"<p:par><p:cTn {preset} fill="hold"><p:stCondLst><p:cond delay="{delay}"/></p:stCondLst><p:childTnLst><p:set><p:cBhvr><p:cTn dur="1" fill="hold"/><p:tgtEl><p:spTgt spid="4">{target}</p:spTgt></p:tgtEl></p:cBhvr></p:set>{behaviours}</p:childTnLst></p:cTn></p:par>"#
        )
    }

    #[test]
    fn a_video_starts_on_the_click_that_calls_it() {
        let call = |cmd: &str, id: u32| {
            format!(
                r#"<p:par><p:cTn presetID="1" presetClass="mediacall" fill="hold" nodeType="clickEffect"><p:stCondLst><p:cond delay="0"/></p:stCondLst><p:childTnLst><p:cmd type="call" cmd="{cmd}"><p:cBhvr><p:cTn dur="1" fill="hold"/><p:tgtEl><p:spTgt spid="{id}"/></p:tgtEl></p:cBhvr></p:cmd></p:childTnLst></p:cTn></p:par>"#
            )
        };
        let begins = r#"<p:cond delay="indefinite"/><p:cond evt="onBegin" delay="0"/>"#;
        let waits = r#"<p:cond delay="indefinite"/>"#;
        // A sound with the slide, a video on the first click, and a click
        // that only pauses it.
        let timeline = read(&format!(
            "{}{}{}",
            click(begins, &[(0, &call("playFrom(0.0)", 7))]),
            click(waits, &[(0, &call("playFrom(0.0)", 8))]),
            click(waits, &[(0, &call("togglePause", 8))]),
        ));
        assert_eq!(timeline.started(&[7]), Some(0));
        assert_eq!(timeline.started(&[8]), Some(1));
        assert_eq!(timeline.started(&[9]), None);
        // Pausing it is a click of its own, after the one that starts it.
        assert_eq!(timeline.clicks(), 2);
        assert_eq!(timeline.pauses(&[8]), [2]);
        // Nothing pauses the sound, or a video nothing starts.
        assert_eq!(timeline.pauses(&[7]), [] as [usize; 0]);
        assert_eq!(timeline.pauses(&[9]), [] as [usize; 0]);
    }

    #[test]
    fn a_click_that_stops_a_video_is_read() {
        let waits = r#"<p:cond delay="indefinite"/>"#;
        let call = |cmd: &str, id: u32| {
            format!(
                r#"<p:par><p:cTn presetClass="mediacall"><p:stCondLst><p:cond delay="0"/></p:stCondLst><p:childTnLst><p:cmd type="call" cmd="{cmd}"><p:cBhvr><p:cTn dur="1"/><p:tgtEl><p:spTgt spid="{id}"/></p:tgtEl></p:cBhvr></p:cmd></p:childTnLst></p:cTn></p:par>"#
            )
        };
        let timeline = read(&format!(
            "{}{}",
            click(waits, &[(0, &call("playFrom(0.0)", 8))]),
            click(waits, &[(0, &call("stop", 8))]),
        ));
        assert_eq!(timeline.started(&[8]), Some(1));
        assert_eq!(timeline.clicks(), 2);
        assert_eq!(timeline.stopped(&[8]), Some(2));
        // Nothing stops one nothing starts.
        assert_eq!(timeline.stopped(&[9]), None);
    }

    #[test]
    fn effects_started_by_clicking_a_shape_follow_the_slides_own_clicks() {
        let fade = |shape: u32| {
            node(
                r#"presetID="10" presetClass="entr" nodeType="clickEffect""#,
                0,
                "",
                r#"<p:animEffect transition="in" filter="fade"><p:cBhvr><p:cTn dur="500"/></p:cBhvr></p:animEffect>"#,
            )
            .replace(r#"spid="4""#, &format!(r#"spid="{shape}""#))
        };
        let toggle = r#"<p:par><p:cTn presetClass="mediacall"><p:stCondLst><p:cond delay="0"/></p:stCondLst><p:childTnLst><p:cmd type="call" cmd="togglePause"><p:cBhvr><p:cTn dur="1"/><p:tgtEl><p:spTgt spid="8"/></p:tgtEl></p:cBhvr></p:cmd></p:childTnLst></p:cTn></p:par>"#;
        // Clicking shape 6 brings in shape 5, twice over; clicking the
        // video (shape 8) pauses it.
        let clicked = |shape: u32, clicks: &str| {
            format!(
                r#"<p:seq concurrent="1" nextAc="seek"><p:cTn restart="whenNotActive" fill="hold" evtFilter="cancelBubble" nodeType="interactiveSeq"><p:stCondLst><p:cond evt="onClick" delay="0"><p:tgtEl><p:spTgt spid="{shape}"/></p:tgtEl></p:cond></p:stCondLst><p:childTnLst>{clicks}</p:childTnLst></p:cTn></p:seq>"#
            )
        };
        let own = click(WAITS, &[(0, &fade(4))]);
        let shapes = format!(
            "{}{}",
            clicked(8, &click(WAITS, &[(0, toggle)])),
            clicked(
                6,
                &format!(
                    "{}{}",
                    click(r#"<p:cond evt="onBegin" delay="0"/>"#, &[(0, &fade(5))]),
                    click(WAITS, &[(0, &fade(7))]),
                ),
            ),
        );
        let text = format!(
            r#"<p:timing xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:tnLst><p:par><p:cTn id="1" dur="indefinite" restart="never" nodeType="tmRoot"><p:childTnLst><p:seq concurrent="1" nextAc="seek"><p:cTn id="2" dur="indefinite" nodeType="mainSeq"><p:childTnLst>{own}</p:childTnLst></p:cTn></p:seq>{shapes}</p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>"#
        );
        let xml = roxmltree::Document::parse(&text).unwrap();
        let timeline = timeline(Some(xml.root_element()), Some(&Palette::default()), &[]);
        // The slide's own click, then the shape's two; the video's is left
        // to the video.
        assert_eq!(timeline.clicks(), 3);
        // Unless it is one that gets a click of its own, in the file's
        // order: here before the shape's two.
        let clicked = super::timeline(Some(xml.root_element()), Some(&Palette::default()), &[8]);
        assert_eq!((clicked.clicks(), clicked.started(&[8])), (4, Some(2)));
        let shapes: Vec<u32> = timeline
            .builds
            .iter()
            .map(|build| build.effects[0].shape)
            .collect();
        assert_eq!(shapes, [4, 5, 7]);
        assert!(timeline.builds.iter().all(|build| !build.automatic));
        // What a shape's click brings in is out of sight until then.
        assert!(!timeline.seen(Some(1), &[5], 0).body);
        assert!(timeline.seen(Some(2), &[5], 0).body);
        assert_eq!(timeline.pauses(&[8]), Vec::<usize>::new());

        // With no clicks of the slide's own, the shapes' are all it has.
        let text = text.replace(&own, "");
        let xml = roxmltree::Document::parse(&text).unwrap();
        let alone = super::timeline(Some(xml.root_element()), Some(&Palette::default()), &[]);
        assert_eq!(alone.clicks(), 2);
    }

    fn click(conditions: &str, groups: &[(u32, &str)]) -> String {
        use std::fmt::Write as _;
        let mut all = String::new();
        for (delay, nodes) in groups {
            let _ = write!(
                all,
                r#"<p:par><p:cTn fill="hold"><p:stCondLst><p:cond delay="{delay}"/></p:stCondLst><p:childTnLst>{nodes}</p:childTnLst></p:cTn></p:par>"#
            );
        }
        let groups = all;
        format!(
            r#"<p:par><p:cTn fill="hold"><p:stCondLst>{conditions}</p:stCondLst><p:childTnLst>{groups}</p:childTnLst></p:cTn></p:par>"#
        )
    }

    fn read(clicks: &str) -> Timeline {
        let text = format!(
            r#"<p:timing xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:tnLst><p:par><p:cTn id="1" dur="indefinite" restart="never" nodeType="tmRoot"><p:childTnLst><p:seq concurrent="1" nextAc="seek"><p:cTn id="2" dur="indefinite" nodeType="mainSeq"><p:childTnLst>{clicks}</p:childTnLst></p:cTn></p:seq></p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>"#
        );
        let xml = roxmltree::Document::parse(&text).unwrap();
        timeline(Some(xml.root_element()), Some(&Palette::default()), &[])
    }

    const WAITS: &str = r#"<p:cond delay="indefinite"/>"#;

    #[test]
    fn each_click_is_a_build_with_its_effects_and_when_they_start() {
        let fade = node(
            r#"presetID="10" presetClass="entr" presetSubtype="0" nodeType="clickEffect""#,
            0,
            "",
            r#"<p:animEffect transition="in" filter="fade"><p:cBhvr><p:cTn dur="750"/></p:cBhvr></p:animEffect>"#,
        );
        let fly = node(
            r#"presetID="2" presetClass="exit" presetSubtype="8" nodeType="afterEffect""#,
            250,
            r#"<p:txEl><p:pRg st="1" end="2"/></p:txEl>"#,
            r#"<p:anim><p:cBhvr additive="base"><p:cTn dur="500"/></p:cBhvr></p:anim>"#,
        );
        let timeline = read(&click(WAITS, &[(0, &fade), (750, &fly)]));
        assert_eq!(timeline.clicks(), 1);
        let [build] = &timeline.builds[..] else {
            panic!("one build")
        };
        assert!(!build.automatic);
        assert_eq!(
            build.effects,
            [
                Effect {
                    shape: 4,
                    part: Part::Whole,
                    class: EffectClass::Entrance,
                    kind: EffectKind::Fade,
                    start: 0.0,
                    duration: 0.75,
                    repeat: 1.0,
                    back: false,
                    each: None,
                },
                // After the fade, and a quarter of a second more.
                Effect {
                    shape: 4,
                    part: Part::Paragraphs(1, 2),
                    class: EffectClass::Exit,
                    kind: EffectKind::Fly(Side::Left),
                    start: 1.0,
                    duration: 0.5,
                    repeat: 1.0,
                    back: false,
                    each: None,
                },
            ]
        );
        assert!((build.length() - 1.5).abs() < 1e-9);
    }

    #[test]
    fn a_build_that_starts_with_the_slide_takes_no_click() {
        let begins = format!(r#"{WAITS}<p:cond evt="onBegin" delay="0"><p:tn val="2"/></p:cond>"#);
        let spin = node(
            r#"presetID="8" presetClass="emph" nodeType="withEffect""#,
            0,
            "",
            r#"<p:animRot by="10800000"><p:cBhvr><p:cTn dur="2000"/></p:cBhvr></p:animRot>"#,
        );
        // An effect Opal has no drawing for comes in all at once.
        let other = node(
            r#"presetID="31" presetClass="entr" nodeType="clickEffect""#,
            0,
            "",
            "",
        );
        let path = node(
            r#"presetID="1" presetClass="path" nodeType="clickEffect""#,
            0,
            "",
            "",
        );
        let timeline = read(&format!(
            "{}{}{}",
            click(&begins, &[(0, &spin)]),
            click(WAITS, &[(0, &other)]),
            click(WAITS, &[(0, &path)]),
        ));
        // A motion path with no path is no build: its shape stays where
        // it is.
        assert_eq!(timeline.builds.len(), 2);
        assert_eq!(timeline.clicks(), 1);
        assert!(timeline.builds[0].automatic);
        assert_eq!(timeline.builds[0].effects[0].kind, EffectKind::Spin(180.0));
        let appear = timeline.builds[1].effects[0].clone();
        assert_eq!((appear.kind, appear.duration), (EffectKind::Appear, 0.0));
    }

    #[test]
    fn what_comes_in_is_out_of_sight_until_its_click() {
        let enter = r#"presetID="1" presetClass="entr" nodeType="clickEffect""#;
        let first = node(enter, 0, r#"<p:txEl><p:pRg st="0" end="0"/></p:txEl>"#, "");
        let second = node(enter, 0, r#"<p:txEl><p:pRg st="1" end="1"/></p:txEl>"#, "");
        let pulse = node(
            r#"presetID="26" presetClass="emph" nodeType="clickEffect""#,
            0,
            "",
            "",
        );
        let leave = node(
            r#"presetID="1" presetClass="exit" nodeType="clickEffect""#,
            0,
            "",
            "",
        );
        let timeline = read(&format!(
            "{}{}{}{}",
            click(WAITS, &[(0, &first)]),
            click(WAITS, &[(0, &second)]),
            click(WAITS, &[(0, &pulse)]),
            click(WAITS, &[(0, &leave)]),
        ));
        // The pulse shows and hides nothing, so it is no click of its own.
        assert_eq!(timeline.clicks(), 3);
        let seen = |clicks| timeline.seen(clicks, &[4], 3);
        // The shape and its third paragraph are there from the start.
        assert_eq!(
            (seen(Some(0)).body, seen(Some(0)).paragraphs),
            (true, vec![false, false, true])
        );
        assert_eq!(seen(Some(1)).paragraphs, [true, false, true]);
        assert_eq!(seen(Some(2)).paragraphs, [true, true, true]);
        assert!(seen(Some(2)).all());
        // Then the whole shape goes, and stays gone.
        assert_eq!(
            (seen(Some(3)).body, seen(Some(3)).paragraphs),
            (false, vec![false; 3])
        );
        assert_eq!(seen(None), seen(Some(3)));
        // Another shape is not touched.
        assert!(timeline.seen(Some(0), &[9], 2).all());
    }

    #[test]
    fn an_emphasis_that_changes_colours_leaves_them_changed() {
        let to = |what: &str, colour: &str| {
            format!(
                r#"<p:animClr xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><p:cBhvr><p:cTn dur="1000"/><p:attrNameLst><p:attrName>{what}</p:attrName></p:attrNameLst></p:cBhvr><p:to><a:srgbClr val="{colour}"/></p:to></p:animClr>"#
            )
        };
        let emphasis = r#"presetID="1" presetClass="emph" nodeType="clickEffect""#;
        let both = to("fillcolor", "FF0000") + &to("style.color", "00FF00");
        let timeline = read(&click(WAITS, &[(0, &node(emphasis, 0, "", &both))]));
        let paint = Paint {
            fill: Some([255, 0, 0, 255]),
            line: None,
            text: Some([0, 255, 0, 255]),
            ..Paint::default()
        };
        assert_eq!(
            timeline.builds[0].effects[0].kind,
            EffectKind::Colour(paint)
        );
        // Half-way through it is half-way there, and it stays changed.
        let shape = timeline.builds[0].effects[0].shape;
        let half = timeline.at(Some(1), 0.5, &[shape], 0).body.changed.unwrap();
        assert_eq!(half.fill, Some(([255, 0, 0, 255], 0.5)));
        assert_eq!(half.line, None);
        let after = timeline
            .at(None, f64::INFINITY, &[shape], 0)
            .body
            .changed
            .unwrap();
        assert_eq!(after.text, Some(([0, 255, 0, 255], 1.0)));
        // A colour that is only shifted is shifted from what it is: here
        // a fifth lighter.
        let shifted = r#"<p:animClr><p:cBhvr><p:cTn dur="1000"/><p:attrNameLst><p:attrName>fillcolor</p:attrName></p:attrNameLst></p:cBhvr><p:by><p:hsl h="0" s="0" l="20000"/></p:by></p:animClr>"#;
        let timeline = read(&click(WAITS, &[(0, &node(emphasis, 0, "", shifted))]));
        assert_eq!(
            timeline.builds[0].effects[0].kind,
            EffectKind::Colour(Paint {
                fill_by: Some([0, 0, 20]),
                ..Paint::default()
            })
        );
        let shape = timeline.builds[0].effects[0].shape;
        let half = timeline.at(Some(1), 0.5, &[shape], 0).body.changed.unwrap();
        assert_eq!(half.fill_by, Some(([0, 0, 20], 0.5)));
        // One shifted by nothing is left alone.
        let still = shifted.replace(r#"l="20000""#, r#"l="0""#);
        let timeline = read(&click(WAITS, &[(0, &node(emphasis, 0, "", &still))]));
        assert_eq!(timeline.builds[0].effects[0].kind, EffectKind::Nothing);
    }

    #[test]
    fn effects_are_read_from_what_they_do() {
        let kind = |preset: &str, behaviours: &str| {
            let timeline = read(&click(WAITS, &[(0, &node(preset, 0, "", behaviours))]));
            timeline.builds[0].effects[0].kind.clone()
        };
        let enter = r#"presetID="3" presetClass="entr" nodeType="clickEffect""#;
        let filter = |filter: &str| {
            format!(
                r#"<p:animEffect transition="in" filter="{filter}"><p:cBhvr><p:cTn dur="500"/></p:cBhvr></p:animEffect>"#
            )
        };
        assert_eq!(
            kind(enter, &filter("blinds(vertical)")),
            EffectKind::Blinds { upright: true }
        );
        assert_eq!(
            kind(enter, &filter("box(out)")),
            EffectKind::Box { out: true }
        );
        assert_eq!(kind(enter, &filter("wheel(8)")), EffectKind::Wheel(8));
        assert_eq!(
            kind(enter, &filter("strips(downRight)")),
            EffectKind::Strips {
                right: true,
                down: true
            }
        );
        assert_eq!(
            kind(enter, &filter("barn(outVertical)")),
            EffectKind::Split {
                upright: true,
                out: true
            }
        );
        assert_eq!(
            kind(enter, &filter("wipe(left)")),
            EffectKind::Wipe(Side::Left)
        );
        // One with a look Opal doesn't know still comes in at once.
        assert_eq!(kind(enter, &filter("image")), EffectKind::Appear);
        let emphasis = r#"presetID="9" presetClass="emph" nodeType="clickEffect""#;
        assert_eq!(
            kind(
                emphasis,
                r#"<p:set><p:cBhvr><p:cTn dur="1"/><p:attrNameLst><p:attrName>style.opacity</p:attrName></p:attrNameLst></p:cBhvr><p:to><p:strVal val="0.25"/></p:to></p:set>"#
            ),
            EffectKind::Dim(0.25)
        );
        let moved = kind(
            r#"presetID="35" presetClass="path" nodeType="clickEffect""#,
            r#"<p:animMotion origin="layout" path="M 0 0 L 0.25 0 l 0 0.5 E" pathEditMode="relative"><p:cBhvr><p:cTn dur="2000"/></p:cBhvr></p:animMotion>"#,
        );
        assert_eq!(
            moved,
            EffectKind::Path([(0.0, 0.0), (0.25, 0.0), (0.25, 0.5)].into())
        );
    }

    #[test]
    fn what_changes_a_shape_leaves_it_changed() {
        let timeline = Timeline {
            builds: vec![
                // With the slide: it comes in.
                Build {
                    automatic: true,
                    effects: vec![effect(EffectClass::Entrance, EffectKind::Fade, 0.0, 1.0)],
                },
                // A click that moves it is no step of its own, so it
                // follows: along a path three times as long down as across.
                Build {
                    automatic: false,
                    effects: vec![effect(
                        EffectClass::Emphasis,
                        EffectKind::Path([(0.0, 0.0), (0.1, 0.0), (0.1, 0.3)].into()),
                        0.0,
                        2.0,
                    )],
                },
                Build {
                    automatic: false,
                    effects: vec![
                        effect(EffectClass::Exit, EffectKind::Fade, 0.0, 1.0),
                        effect(EffectClass::Emphasis, EffectKind::Spin(450.0), 0.0, 1.0),
                        effect(EffectClass::Emphasis, EffectKind::Grow(2.0, 0.5), 0.0, 1.0),
                    ],
                },
            ],
        };
        assert!((timeline.opening() - 3.0).abs() < 1e-9);
        assert_eq!(timeline.lengths(), [1.0]);
        let body = |step, seconds| timeline.at(Some(step), seconds, &[4], 0).body;
        // As the slide comes up it is yet to show, then half-way in.
        assert_eq!(body(0, 0.0).coming, Some((EffectKind::Fade, 0.0)));
        assert_eq!(body(0, 0.5).coming, Some((EffectKind::Fade, 0.5)));
        // Half its time along the path is half its length: the corner
        // and a third of the way down.
        let shift = body(0, 2.0).changed.unwrap().shift;
        assert!((shift.0 - 0.1).abs() < 1e-9 && (shift.1 - 0.1).abs() < 1e-9);
        // Played out, it stays at the path's end, as it does before the
        // click.
        let settled = body(0, f64::INFINITY);
        assert_eq!(settled.changed.unwrap().shift, (0.1, 0.3));
        assert_eq!(body(1, 0.0).changed.unwrap().shift, (0.1, 0.3));
        // Turned once and a quarter, it rests a quarter turned.
        let turned = body(1, 0.999_999).changed.unwrap();
        assert!((turned.turn - 90.0).abs() < 0.01);
        assert!((turned.scale.0 - 2.0).abs() < 0.01 && (turned.scale.1 - 0.5).abs() < 0.01);
        assert!(!timeline.at(None, f64::INFINITY, &[4], 0).body.seen);
    }

    #[test]
    fn a_slide_with_no_timing_has_no_builds() {
        assert!(timeline(None, None, &[]).is_empty());
    }
}
