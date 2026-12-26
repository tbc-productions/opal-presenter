//! A slide's animations: what plays at each click, on which shape, and
//! for how long.

use roxmltree::Node;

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
            .map(|effect| effect.start + effect.duration)
            .fold(0.0, f64::max)
    }
}

/// One effect on one shape, or on some of its paragraphs.
#[derive(Debug, Clone, Copy, PartialEq)]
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
    /// How long it plays, in seconds.
    pub duration: f64,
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
    /// Draws the eye to it, and leaves it as it was.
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
#[derive(Debug, Clone, Copy, PartialEq)]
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
    /// Emphasis: swelling a little and back.
    Pulse,
    /// Emphasis: growing or shrinking to this many times its size across
    /// and down, and staying so.
    Grow(f64, f64),
    /// Emphasis: turning this many degrees clockwise.
    Spin(f64),
    /// Emphasis with nothing Opal draws: the target stays as it is.
    Nothing,
}

/// A time in the file: thousandths of a second.
fn seconds(text: Option<&str>) -> Option<f64> {
    let value: f64 = text?.parse().ok()?;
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
fn kind(node: Node<'_, '_>, class: EffectClass) -> EffectKind {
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
        return match id {
            6 => {
                let by = behaviour("animScale").and_then(|scale| child(scale, "by"));
                let factor = |name: &str| {
                    by.and_then(|by| by.attribute(name)?.parse::<f64>().ok())
                        .map_or(1.5, |value| (value / 100_000.0).clamp(0.01, 100.0))
                };
                EffectKind::Grow(factor("x"), factor("y"))
            }
            8 => EffectKind::Spin(
                behaviour("animRot")
                    .and_then(|turn| turn.attribute("by")?.parse::<f64>().ok())
                    .map_or(360.0, |by| by / 60_000.0),
            ),
            26 => EffectKind::Pulse,
            _ => EffectKind::Nothing,
        };
    }
    match id {
        2 => EffectKind::Fly(side(subtype)),
        10 => EffectKind::Fade,
        16 => {
            let named = behaviour("animEffect").and_then(|effect| effect.attribute("filter"));
            match named {
                Some(filter) => EffectKind::Split {
                    upright: filter.contains("Vertical"),
                    out: filter.contains("(out"),
                },
                None => EffectKind::Split {
                    upright: matches!(subtype, 21 | 37),
                    out: matches!(subtype, 37 | 42),
                },
            }
        }
        22 => EffectKind::Wipe(side(subtype)),
        23 | 53 => EffectKind::Zoom,
        42 => EffectKind::Float { up: true },
        47 => EffectKind::Float { up: false },
        _ => EffectKind::Appear,
    }
}

/// The effect in the time node `node`, starting `offset` seconds into
/// its build. `None` for what is no effect on a shape: a motion path, a
/// video's own controls, or a target that isn't a shape.
fn effect(node: Node<'_, '_>, offset: f64) -> Option<Effect> {
    let class = match node.attribute("presetClass")? {
        "entr" => EffectClass::Entrance,
        "exit" => EffectClass::Exit,
        "emph" => EffectClass::Emphasis,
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
    let kind = kind(node, class);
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
    })
}

/// The longest an effect waits or plays: a file can ask for any time.
const MOST_SECONDS: f64 = 600.0;

/// Reads the animations of a slide from its `timing`.
pub(crate) fn timeline(timing: Option<Node<'_, '_>>) -> Timeline {
    let Some(main) = timing.and_then(|timing| {
        timing
            .descendants()
            .find(|node| node.has_tag_name("cTn") && node.attribute("nodeType") == Some("mainSeq"))
    }) else {
        return Timeline::default();
    };
    let mut builds: Vec<Build> = Vec::new();
    // Each click's node holds groups that start together, and each group
    // the effects themselves.
    for click in nested(main) {
        let begins = child(click, "stCondLst")
            .into_iter()
            .flat_map(|list| list.children())
            .any(|cond| cond.attribute("evt") == Some("onBegin"));
        let effects: Vec<Effect> = nested(click)
            .flat_map(|group| {
                let offset = delay(group);
                nested(group).filter_map(move |node| effect(node, offset))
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
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PartState {
    /// Whether it is seen at all.
    pub seen: bool,
    /// The effect bringing it in or taking it out, and how far in it is:
    /// from 0, out of sight, to 1, in its place.
    pub coming: Option<(EffectKind, f64)>,
    /// The emphasis playing on it, and how far through it is, from 0
    /// to 1.
    pub emphasis: Option<(EffectKind, f64)>,
}

impl PartState {
    /// Whether it is seen as it is drawn, with nothing playing on it.
    #[must_use]
    pub fn still(&self) -> bool {
        self.coming.is_none() && self.emphasis.is_none()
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
    /// Whether it changes what is seen once it has played: it brings its
    /// target in or takes it out.
    fn shows_or_hides(&self) -> bool {
        self.class != EffectClass::Emphasis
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
                    ..*effect
                }));
            }
            after += build.length();
        }
        steps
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
        let steps = self.steps();
        let played = clicks.map_or(steps.len(), |clicks| (clicks + 1).min(steps.len()));
        let own = |effect: &&Effect| ids.contains(&effect.shape) && effect.shows_or_hides();
        let part = |place: Option<usize>| {
            // What comes in first starts out of sight.
            let first = steps
                .iter()
                .flatten()
                .filter(own)
                .find(|effect| effect.covers(place));
            let starts = first.is_none_or(|effect| effect.class != EffectClass::Entrance);
            steps[..played]
                .iter()
                .flatten()
                .filter(own)
                .filter(|effect| effect.covers(place))
                .fold(starts, |_, effect| effect.class == EffectClass::Entrance)
        };
        Seen {
            body: part(None),
            paragraphs: (0..paragraphs).map(|place| part(Some(place))).collect(),
        }
    }

    /// How long each click's effects play, in seconds: one for each
    /// click.
    #[must_use]
    pub fn lengths(&self) -> Vec<f64> {
        self.steps()
            .iter()
            .skip(1)
            .map(|step| {
                step.iter()
                    .map(|effect| effect.start + effect.duration)
                    .fold(0.0, f64::max)
            })
            .collect()
    }

    /// How each part of the shape known by `ids`, with this many
    /// `paragraphs`, looks `seconds` into the click after the first
    /// `clicks` clicks.
    #[must_use]
    pub fn moving(&self, clicks: usize, seconds: f64, ids: &[u32], paragraphs: usize) -> Moving {
        let steps = self.steps();
        let before = self.seen(Some(clicks), ids, paragraphs);
        let playing = steps.get(clicks + 1).map_or(&[][..], Vec::as_slice);
        let part = |place: Option<usize>, seen: bool| {
            let mut state = PartState {
                seen,
                ..PartState::default()
            };
            for effect in playing {
                if !ids.contains(&effect.shape) || !effect.covers(place) || seconds < effect.start {
                    continue;
                }
                let played = if effect.duration > 0.0 {
                    ((seconds - effect.start) / effect.duration).min(1.0)
                } else {
                    1.0
                };
                match effect.class {
                    EffectClass::Entrance => {
                        state.seen = true;
                        state.coming = (played < 1.0).then_some((effect.kind, played));
                    }
                    EffectClass::Exit => {
                        state.seen = played < 1.0;
                        state.coming = state.seen.then_some((effect.kind, 1.0 - played));
                    }
                    EffectClass::Emphasis => {
                        state.emphasis = (played < 1.0).then_some((effect.kind, played));
                    }
                }
            }
            state
        };
        Moving {
            body: part(None, before.body),
            paragraphs: before
                .paragraphs
                .iter()
                .enumerate()
                .map(|(place, seen)| part(Some(place), *seen))
                .collect(),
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
        }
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
        assert_eq!(body(0, 2.0).emphasis, Some((EffectKind::Pulse, 0.5)));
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
        timeline(Some(xml.root_element()))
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
                },
                // After the fade, and a quarter of a second more.
                Effect {
                    shape: 4,
                    part: Part::Paragraphs(1, 2),
                    class: EffectClass::Exit,
                    kind: EffectKind::Fly(Side::Left),
                    start: 1.0,
                    duration: 0.5,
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
        // The motion path is no build: its shape stays where it is.
        assert_eq!(timeline.builds.len(), 2);
        assert_eq!(timeline.clicks(), 1);
        assert!(timeline.builds[0].automatic);
        assert_eq!(timeline.builds[0].effects[0].kind, EffectKind::Spin(180.0));
        let appear = timeline.builds[1].effects[0];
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
    fn a_slide_with_no_timing_has_no_builds() {
        assert!(timeline(None).is_empty());
    }
}
