//! A shape's text, with each run's font, size and colour worked out: from
//! the run itself, then its paragraph's level in the shape, the matching
//! placeholder of the layout and of the master, the master's text styles,
//! and the presentation's defaults.

use roxmltree::Node;

use crate::colour::{Palette, Rgba};
use crate::drawing::{Context, Shadow, child, number, path, shadow};

/// A shape's text and how it sits in the shape.
#[derive(Debug, Clone, PartialEq)]
pub struct TextBody {
    /// Where the text sits top to bottom.
    pub anchor: Anchor,
    /// The space kept clear inside the shape's left, top, right and bottom.
    pub insets: [f64; 4],
    /// Whether lines wrap at the shape's edge.
    pub wrap: bool,
    /// What the file's author's app shrank the text by to fit: 1 for
    /// none.
    pub scale: f64,
    /// How much of the space between lines that app took away to fit, as
    /// a fraction of the line height: 0 for none.
    pub line_reduction: f64,
    /// Which way the text is turned in its shape.
    pub turn: Turn,
    /// The shape the words are bent into to fill their box, if any.
    pub warp: Option<Warp>,
    /// The paragraphs.
    pub paragraphs: Vec<Paragraph>,
}

/// A shape words are stretched and bent into, as word art is. A point of
/// the words is `across` and `down` them, each from 0 to 1; [`Warp::bent`]
/// says where in their box, measured the same way, it is drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Warp {
    /// Which shape.
    pub kind: WarpKind,
    /// How far it bends, as a fraction of the box; for words round a
    /// ring, the angle they start at, in degrees clockwise from the
    /// right.
    pub by: f64,
    /// For words round a ring, how deep they are, as a fraction of the
    /// ring's radius.
    pub deep: f64,
    /// For words round a ring, how much of their arc they take up, about
    /// its middle.
    pub span: f64,
}

/// The shapes words can be bent into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WarpKind {
    /// Stretched to fill the box, and no more.
    Plain,
    /// Narrower towards the top.
    FadeUp,
    /// Narrower towards the bottom.
    FadeDown,
    /// Shorter towards the left.
    FadeLeft,
    /// Shorter towards the right.
    FadeRight,
    /// Climbing to the right.
    SlantUp,
    /// Falling to the right.
    SlantDown,
    /// Tallest in the middle, its top coming to a point.
    Triangle,
    /// Tallest in the middle, its bottom coming to a point.
    TriangleInverted,
    /// Bent upwards in the middle.
    Chevron,
    /// Bent downwards in the middle.
    ChevronInverted,
    /// Its corners cut off, as a stop sign's are.
    Stop,
    /// Swelling in the middle, above and below.
    Inflate,
    /// Pinched in the middle, above and below.
    Deflate,
    /// Swelling in the middle, below only.
    InflateBottom,
    /// Pinched in the middle, below only.
    DeflateBottom,
    /// Swelling in the middle, above only.
    InflateTop,
    /// Pinched in the middle, above only.
    DeflateTop,
    /// As round the front of a can seen from below.
    CanUp,
    /// As round the front of a can seen from above.
    CanDown,
    /// One wave, rising first.
    Wave,
    /// One wave, falling first.
    WaveInverted,
    /// Two waves, rising first.
    DoubleWave,
    /// Two waves, falling first.
    DoubleWaveInverted,
    /// Climbing to the right in a curve.
    CurveUp,
    /// Falling to the right in a curve.
    CurveDown,
    /// Climbing to the right, a little smaller as it goes.
    CascadeUp,
    /// Falling to the right, a little larger as it goes.
    CascadeDown,
    /// Pinched in the middle above and swollen there below.
    DeflateInflate,
    /// Pinched in the middle above and below, and swollen between.
    DeflateInflateDeflate,
    /// Along the top of a ring, at the size the words have.
    ArchUp,
    /// Along the bottom of a ring, at the size the words have.
    ArchDown,
    /// All the way round a ring, at the size the words have.
    Circle,
    /// Filling the top of a ring.
    ArchUpPour,
    /// Filling the bottom of a ring.
    ArchDownPour,
    /// Filling a ring all the way round.
    CirclePour,
    /// Three lines: over the top of a ring, straight across its middle
    /// and along its bottom, at the size the words have.
    Button,
    /// The same, filling the ring.
    ButtonPour,
    /// Round the inside of a hoop seen from a little above: the far side
    /// reads from the left, and the near side is seen from behind.
    RingInside,
    /// Round the outside of a hoop: the near side reads from the left,
    /// and the far side is seen from behind.
    RingOutside,
}

impl WarpKind {
    /// Whether the words go round a ring.
    fn ring(self) -> bool {
        matches!(
            self,
            Self::ArchUp
                | Self::ArchDown
                | Self::Circle
                | Self::ArchUpPour
                | Self::ArchDownPour
                | Self::CirclePour
                | Self::Button
                | Self::ButtonPour
        )
    }
}

impl Warp {
    /// The warp a body names, if it is one Opal bends words into.
    fn read(node: Node<'_, '_>) -> Option<Self> {
        use WarpKind as Kind;
        // Each with its usual first amount and the most that can be.
        let (kind, usual, most) = match node.attribute("prst")? {
            "textPlain" => (Kind::Plain, 0.0, 1.0),
            // A fade stops short of a point, as PowerPoint's does.
            "textFadeUp" => (Kind::FadeUp, 33_333.0, 0.49),
            "textFadeDown" => (Kind::FadeDown, 33_333.0, 0.49),
            "textFadeLeft" => (Kind::FadeLeft, 33_333.0, 0.49),
            "textFadeRight" => (Kind::FadeRight, 33_333.0, 0.49),
            "textSlantUp" => (Kind::SlantUp, 55_556.0, 1.0),
            "textSlantDown" => (Kind::SlantDown, 44_444.0, 1.0),
            "textTriangle" => (Kind::Triangle, 50_000.0, 1.0),
            "textTriangleInverted" => (Kind::TriangleInverted, 50_000.0, 1.0),
            "textChevron" => (Kind::Chevron, 25_000.0, 1.0),
            "textChevronInverted" => (Kind::ChevronInverted, 75_000.0, 1.0),
            "textStop" => (Kind::Stop, 25_000.0, 0.45),
            "textInflate" => (Kind::Inflate, 18_750.0, 0.45),
            "textDeflate" => (Kind::Deflate, 18_750.0, 0.45),
            "textInflateBottom" => (Kind::InflateBottom, 60_000.0, 1.0),
            "textDeflateBottom" => (Kind::DeflateBottom, 50_000.0, 1.0),
            "textInflateTop" => (Kind::InflateTop, 40_000.0, 1.0),
            "textDeflateTop" => (Kind::DeflateTop, 50_000.0, 1.0),
            "textCanUp" => (Kind::CanUp, 85_714.0, 1.0),
            "textCanDown" => (Kind::CanDown, 14_286.0, 1.0),
            "textWave1" => (Kind::Wave, 12_500.0, 0.2),
            "textWave2" => (Kind::WaveInverted, 12_500.0, 0.2),
            "textDoubleWave1" => (Kind::DoubleWave, 6_250.0, 0.125),
            "textWave4" => (Kind::DoubleWaveInverted, 6_250.0, 0.125),
            "textCurveUp" => (Kind::CurveUp, 45_977.0, 0.9),
            "textCurveDown" => (Kind::CurveDown, 45_977.0, 0.9),
            "textCascadeUp" => (Kind::CascadeUp, 44_444.0, 1.0),
            "textCascadeDown" => (Kind::CascadeDown, 44_444.0, 1.0),
            "textDeflateInflate" => (Kind::DeflateInflate, 35_000.0, 0.5),
            "textDeflateInflateDeflate" => (Kind::DeflateInflateDeflate, 25_000.0, 0.33),
            "textArchUp" => (Kind::ArchUp, 10_800_000.0, 0.0),
            "textArchDown" => (Kind::ArchDown, 0.0, 0.0),
            "textCircle" => (Kind::Circle, 10_800_000.0, 0.0),
            "textArchUpPour" => (Kind::ArchUpPour, 10_800_000.0, 0.0),
            "textArchDownPour" => (Kind::ArchDownPour, 0.0, 0.0),
            "textCirclePour" => (Kind::CirclePour, 10_800_000.0, 0.0),
            "textButton" => (Kind::Button, 10_800_000.0, 0.0),
            "textButtonPour" => (Kind::ButtonPour, 10_800_000.0, 0.0),
            "textRingInside" => (Kind::RingInside, 60_000.0, 0.9),
            "textRingOutside" => (Kind::RingOutside, 60_000.0, 0.9),
            _ => return None,
        };
        // The amounts the file gives in place of the usual ones, in the
        // order it names them.
        let mut given = child(node, "avLst")
            .into_iter()
            .flat_map(|list| list.children())
            .filter(|guide| guide.has_tag_name("gd"))
            .filter_map(|guide| {
                crate::drawing::sound(guide.attribute("fmla")?.strip_prefix("val ")?)
            });
        let first = given.next().unwrap_or(usual);
        if kind.ring() {
            // The second amount is how far in the words reach: half way,
            // unless the file says.
            let inner = given.next().unwrap_or(50_000.0) / 100_000.0;
            return Some(Self {
                kind,
                // Sixty-thousandths of a degree.
                by: (first / 60_000.0).rem_euclid(360.0),
                deep: (1.0 - inner).clamp(0.05, 0.95),
                span: 1.0,
            });
        }
        Some(Self {
            kind,
            by: (first / 100_000.0).clamp(0.0, most),
            deep: 0.0,
            span: 1.0,
        })
    }

    /// This warp for words `wide` by `tall` in a box `room_wide` by
    /// `room_tall`: words along a ring keep their own size there, so how
    /// much of it they take up depends on how large they are.
    #[must_use]
    pub fn fitted(mut self, wide: f64, tall: f64, room_wide: f64, room_tall: f64) -> Self {
        if !matches!(
            self.kind,
            WarpKind::ArchUp | WarpKind::ArchDown | WarpKind::Circle | WarpKind::Button
        ) {
            return self;
        }
        // A button's three lines are each a third as tall.
        let tall = if self.kind == WarpKind::Button {
            tall / 3.0
        } else {
            tall
        };
        let radius = (room_wide + room_tall) / 4.0;
        let arc = self.sweep().to_radians() * radius;
        if !(wide > 0.0 && tall > 0.0 && arc > 0.0) {
            return self;
        }
        // Words too long for the ring are drawn smaller, to fit round it.
        let shrunk = (arc / wide).min(1.0);
        self.span = (wide / arc).min(1.0);
        self.deep = (tall * shrunk / radius).clamp(0.01, 0.9);
        self
    }

    /// How far round a ring the words can go, in degrees.
    fn sweep(self) -> f64 {
        let swept = match self.kind {
            WarpKind::Circle | WarpKind::CirclePour => 360.0,
            // As far past the top as they start before it.
            WarpKind::ArchUp | WarpKind::ArchUpPour | WarpKind::Button | WarpKind::ButtonPour => {
                (540.0 - 2.0 * self.by).rem_euclid(360.0)
            }
            // As far past the bottom as they end before it.
            _ => (180.0 - 2.0 * self.by).rem_euclid(360.0),
        };
        if swept == 0.0 { 360.0 } else { swept }
    }

    /// Where in the box the point `across` and `down` the words is drawn,
    /// for words that go round a ring.
    fn round(self, across: f64, down: f64) -> (f64, f64) {
        // Words all the way round start where the ring does; along an
        // arch they sit about its middle.
        let along = if self.kind == WarpKind::Circle {
            across * self.span
        } else {
            0.5 + (across - 0.5) * self.span
        };
        let sweep = self.sweep();
        // Words along the bottom read the other way round, their feet
        // outwards.
        let (angle, out) = if matches!(self.kind, WarpKind::ArchDown | WarpKind::ArchDownPour) {
            (
                180.0 - self.by - sweep * along,
                1.0 - self.deep * (1.0 - down),
            )
        } else {
            (self.by + sweep * along, 1.0 - self.deep * down)
        };
        let (sin, cos) = angle.to_radians().sin_cos();
        (0.5 + 0.5 * out * cos, 0.5 + 0.5 * out * sin)
    }

    /// Where in the box the point `across` and `down` a button's words is
    /// drawn: the top third of them over the top of the ring, the middle
    /// third straight across it and the last third along its bottom.
    fn button(self, across: f64, down: f64) -> (f64, f64) {
        let third = 1.0 / 3.0;
        if down < third {
            let over = Self {
                kind: WarpKind::ArchUpPour,
                ..self
            };
            return over.round(across, down * 3.0);
        }
        if down > 2.0 * third {
            // As far short of each side as the top is.
            let under = Self {
                kind: WarpKind::ArchDownPour,
                by: (self.by - 180.0).rem_euclid(360.0),
                ..self
            };
            return under.round(across, (down - 2.0 * third) * 3.0);
        }
        // As tall as the lines round the ring, and inside it.
        let tall = 0.5 * self.deep;
        let room = (1.0 - self.deep).max(0.0) * 0.9;
        let reach = if self.kind == WarpKind::Button {
            // At the size the words have round the ring, where the box
            // is two of the ring's radius wide.
            room.min(self.span * self.sweep().to_radians() / 2.0)
        } else {
            room
        };
        (
            0.5 + (across - 0.5) * reach,
            0.5 + (down * 3.0 - 1.5) * tall,
        )
    }

    /// Where in the box the point `across` and `down` the words is drawn.
    #[must_use]
    pub fn bent(self, across: f64, down: f64) -> (f64, f64) {
        use std::f64::consts::TAU;
        if matches!(self.kind, WarpKind::Button | WarpKind::ButtonPour) {
            return self.button(across, down);
        }
        if self.kind.ring() {
            return self.round(across, down);
        }
        let by = self.by;
        // 0 at each side and 1 in the middle: to a point, as a curve, and
        // as half a circle.
        let peak = 1.0 - (2.0 * across - 1.0).abs();
        let bulge = 4.0 * across * (1.0 - across);
        let arc = (1.0 - (2.0 * across - 1.0).powi(2)).max(0.0).sqrt();
        // 0 at the left and 1 at the right, slowing as it gets there.
        let eased = 1.0 - (1.0 - across).powi(2);
        let between = |top: f64, bottom: f64| (across, top + (bottom - top) * down);
        let waved = |rise: f64| between(by - by * rise, 1.0 - by - by * rise);
        let narrowed = by + across * (1.0 - 2.0 * by);
        match self.kind {
            WarpKind::Plain => (across, down),
            WarpKind::FadeUp => (narrowed + (across - narrowed) * down, down),
            WarpKind::FadeDown => (across + (narrowed - across) * down, down),
            WarpKind::FadeLeft => between(by * (1.0 - across), 1.0 - by * (1.0 - across)),
            WarpKind::FadeRight => between(by * across, 1.0 - by * across),
            WarpKind::SlantUp => between(by * (1.0 - across), 1.0 - by * across),
            WarpKind::SlantDown => between(by * across, 1.0 - by * (1.0 - across)),
            WarpKind::Triangle => between(by * (1.0 - peak), 1.0),
            WarpKind::TriangleInverted => between(0.0, by + (1.0 - by) * peak),
            WarpKind::Chevron => between(by * (1.0 - peak), 1.0 - by * peak),
            WarpKind::ChevronInverted => between((1.0 - by) * peak, by + (1.0 - by) * peak),
            WarpKind::Stop => {
                // Cut across the first and last third.
                let cut = by * (1.0 - (1.5 * peak).min(1.0));
                between(cut, 1.0 - cut)
            }
            WarpKind::Inflate => between(by * (1.0 - bulge), 1.0 - by * (1.0 - bulge)),
            WarpKind::Deflate => between(by * bulge, 1.0 - by * bulge),
            WarpKind::InflateBottom => between(0.0, by + (1.0 - by) * bulge),
            WarpKind::DeflateBottom => between(0.0, 1.0 - (1.0 - by) * bulge),
            WarpKind::InflateTop => between(by * (1.0 - bulge), 1.0),
            WarpKind::DeflateTop => between(by * bulge, 1.0),
            WarpKind::CanUp => between((1.0 - by) * (1.0 - arc), by + (1.0 - by) * arc),
            WarpKind::CanDown => between(by * arc, 1.0 - by + by * arc),
            WarpKind::Wave => waved((TAU * across).sin()),
            WarpKind::WaveInverted => waved(-(TAU * across).sin()),
            WarpKind::DoubleWave => waved((2.0 * TAU * across).sin()),
            WarpKind::DoubleWaveInverted => waved(-(2.0 * TAU * across).sin()),
            WarpKind::CurveUp => between(by * (1.0 - eased), 1.0 - by * eased),
            WarpKind::CurveDown => {
                let eased = 1.0 - across.powi(2);
                between(by * (1.0 - eased), 1.0 - by * eased)
            }
            WarpKind::CascadeUp => between(by * (1.0 - across), 1.0 - (1.0 - by) * across),
            WarpKind::CascadeDown => between(by * across, by + (1.0 - by) * across),
            // The line between the two halves rises in the middle.
            WarpKind::DeflateInflate => {
                let line = 0.5 - (0.5 - by).max(0.0) * bulge;
                (across, banded(down, &[line]))
            }
            // The lines between the three bands part in the middle.
            WarpKind::DeflateInflateDeflate => {
                let third = 1.0 / 3.0;
                let part = (third - by).max(0.0) * bulge;
                (across, banded(down, &[third - part, 2.0 * third + part]))
            }
            // Round a hoop: the words' top follows one oval and their
            // feet another below it, each `by` of the box tall.
            WarpKind::RingInside | WarpKind::RingOutside => {
                let way = if self.kind == WarpKind::RingInside {
                    1.0
                } else {
                    -1.0
                };
                let (sin, cos) = (TAU * (0.5 + way * across)).sin_cos();
                let half = by.clamp(0.05, 0.95) / 2.0;
                (
                    0.5 + 0.5 * cos,
                    half + (1.0 - 2.0 * half) * down + half * sin,
                )
            }
            // Those round a ring are placed above.
            WarpKind::Button | WarpKind::ButtonPour => self.button(across, down),
            WarpKind::ArchUp
            | WarpKind::ArchDown
            | WarpKind::Circle
            | WarpKind::ArchUpPour
            | WarpKind::ArchDownPour
            | WarpKind::CirclePour => self.round(across, down),
        }
    }
}

/// How far down a box the point `down` words in even bands is drawn, when
/// the lines between the bands are drawn at `lines` instead.
fn banded(down: f64, lines: &[f64]) -> f64 {
    #[allow(clippy::cast_precision_loss)]
    let bands = (lines.len() + 1) as f64;
    let place = (down.clamp(0.0, 1.0) * bands).min(bands - 1e-12);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let band = place.floor() as usize;
    let top = band.checked_sub(1).map_or(0.0, |above| lines[above]);
    let bottom = lines.get(band).copied().unwrap_or(1.0);
    top + (bottom - top) * (place - place.floor())
}

/// Which way text is turned in its shape.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Turn {
    /// Not turned: it reads across.
    #[default]
    None,
    /// A quarter turn clockwise: it reads down the shape.
    Down,
    /// A quarter turn the other way: it reads up the shape.
    Up,
}

/// Where text sits in its shape, top to bottom.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Anchor {
    /// At the top.
    #[default]
    Top,
    /// In the middle.
    Middle,
    /// At the bottom.
    Bottom,
}

/// How a paragraph's lines are set across.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Align {
    /// From the left.
    #[default]
    Left,
    /// Centred.
    Centre,
    /// From the right.
    Right,
    /// To both edges.
    Justify,
}

/// What starts a paragraph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Bullet {
    /// A mark, such as "•".
    Mark(String),
    /// Its number in the list, from 1.
    Number(u32),
}

/// One paragraph.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Paragraph {
    /// How its lines are set across.
    pub align: Align,
    /// How deep it is in an outline, from 0.
    pub level: u8,
    /// What starts it, if anything.
    pub bullet: Option<Bullet>,
    /// How far its lines start from the text's left edge.
    pub margin: f64,
    /// How far its first line starts from `margin`; negative hangs the
    /// bullet to the left.
    pub indent: f64,
    /// Its line height as a multiple of the font's own.
    pub line_spacing: f64,
    /// The height of each of its lines in points, when the file fixes
    /// it; `line_spacing` is then not used.
    pub line_height: Option<f64>,
    /// The space above it, in points.
    pub space_before: f64,
    /// The space below it, in points.
    pub space_after: f64,
    /// Its own tab stops, each how far from the text's left edge, in
    /// order.
    pub tabs: Vec<(f64, TabAlign)>,
    /// How far apart the tab stops past its own are.
    pub tab_size: f64,
    /// The text size at its end, in points: how tall it is when empty.
    pub size: f64,
    /// Its text, in runs of one look each. A line break is a run of "\n".
    pub runs: Vec<Run>,
}

impl Paragraph {
    /// How many letters it has, or how many words when `words`: what an
    /// effect that brings it in a piece at a time counts.
    #[must_use]
    pub fn units(&self, words: bool) -> usize {
        let text = self.runs.iter().flat_map(|run| run.text.chars());
        if words {
            let mut inside = false;
            text.filter(|letter| {
                let starts = !letter.is_whitespace() && !inside;
                inside = !letter.is_whitespace();
                starts
            })
            .count()
        } else {
            text.count()
        }
    }

    /// The paragraph with only its first `shown` letters (or words, when
    /// `words`) to be seen: the rest keep their room, in no colour.
    #[must_use]
    pub fn typed(&self, shown: usize, words: bool) -> Self {
        self.cut(shown, words, true)
    }

    /// The paragraph with its first `gone` letters (or words, when
    /// `words`) no longer seen: they keep their room, in no colour.
    #[must_use]
    pub fn untyped(&self, gone: usize, words: bool) -> Self {
        self.cut(gone, words, false)
    }

    /// The paragraph with its first `shown` letters (or words, when
    /// `words`) seen and the rest not when `first`, or the other way
    /// about.
    fn cut(&self, shown: usize, words: bool, first: bool) -> Self {
        // How many letters are in the first part.
        let mut letters = shown;
        if words {
            let (mut inside, mut begun) = (false, 0);
            letters = 0;
            for letter in self.runs.iter().flat_map(|run| run.text.chars()) {
                if !letter.is_whitespace() && !inside {
                    begun += 1;
                    if begun > shown {
                        break;
                    }
                }
                inside = !letter.is_whitespace();
                letters += 1;
            }
        }
        let hidden = |run: &Run, text: &str| Run {
            text: text.to_owned(),
            colour: [run.colour[0], run.colour[1], run.colour[2], 0],
            underline: false,
            strike: false,
            highlight: None,
            shadow: None,
            outline: None,
            blend: None,
            ..run.clone()
        };
        let mut runs = Vec::with_capacity(self.runs.len() + 1);
        for run in &self.runs {
            let own = run.text.chars().count();
            if letters >= own || letters == 0 {
                // All in one part.
                if (letters >= own) == first {
                    runs.push(run.clone());
                } else {
                    runs.push(hidden(run, &run.text));
                }
            } else {
                let cut = run
                    .text
                    .char_indices()
                    .nth(letters)
                    .map_or(run.text.len(), |(at, _)| at);
                let seen = |text: &str| Run {
                    text: text.to_owned(),
                    ..run.clone()
                };
                let (start, end) = (&run.text[..cut], &run.text[cut..]);
                if first {
                    runs.extend([seen(start), hidden(run, end)]);
                } else {
                    runs.extend([hidden(run, start), seen(end)]);
                }
            }
            letters = letters.saturating_sub(own);
        }
        Self {
            runs,
            ..self.clone()
        }
    }
}

/// Which part of the text after a tab sits at the tab stop.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TabAlign {
    /// Its start.
    #[default]
    Left,
    /// Its middle.
    Centre,
    /// Its end.
    Right,
}

/// Text in one look.
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is a look a run of text has or has not"
)]
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    /// The words.
    pub text: String,
    /// The font's family name, when the file names one.
    pub font: Option<String>,
    /// The size in points.
    pub size: f64,
    /// The colour.
    pub colour: Rgba,
    /// Bold.
    pub bold: bool,
    /// Italic.
    pub italic: bool,
    /// Underlined.
    pub underline: bool,
    /// Struck through.
    pub strike: bool,
    /// How far it is raised above the line, as a fraction of its size:
    /// above 0 for superscript, below for subscript. Such text is drawn
    /// smaller.
    pub rise: f64,
    /// Whether it is shown in capitals whatever was typed.
    pub capitals: Capitals,
    /// The space added after each letter, in points; below 0 is tighter.
    pub letter_spacing: f64,
    /// The colour behind it, when it is highlighted.
    pub highlight: Option<Rgba>,
    /// The shadow it casts, if any.
    pub shadow: Option<Shadow>,
    /// The line round its letters, if any: its colour, and its width in
    /// points.
    pub outline: Option<(Rgba, f64)>,
    /// The colours that run through its letters in place of `colour`, if
    /// any.
    pub blend: Option<Blend>,
}

/// Colours that run into each other through letters.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Blend {
    /// Each colour and how far along it sits, from 0 to 1.
    pub stops: Vec<(f64, Rgba)>,
    /// The way the colours run, in degrees clockwise from left to right.
    /// Unused when `radial`.
    pub angle: f64,
    /// Whether the colours run out from the middle instead.
    pub radial: bool,
}

/// How text is shown in capitals whatever was typed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Capitals {
    /// As typed.
    #[default]
    None,
    /// All in capitals.
    All,
    /// All in capitals, those typed as small letters a little smaller.
    Small,
}

/// A space above or below a paragraph, as the file gives it.
#[derive(Clone, Copy)]
enum Space {
    Points(f64),
    /// A share of a line of the paragraph's text.
    Lines(f64),
}

impl Space {
    fn read(node: Node<'_, '_>, name: &str) -> Option<Self> {
        let space = child(node, name)?;
        // Hundredths of a point, or a percentage in thousandths.
        child(space, "spcPts")
            .and_then(|points| number(points, "val"))
            .map(|points| Self::Points((points / 100.0).clamp(0.0, LARGEST)))
            .or_else(|| {
                child(space, "spcPct")
                    .and_then(|share| number(share, "val"))
                    .map(|share| Self::Lines((share / 100_000.0).clamp(0.0, MOST_LINES)))
            })
    }

    /// In points, for text of `size`.
    fn points(self, size: f64) -> f64 {
        match self {
            Self::Points(points) => points,
            Self::Lines(lines) => lines * size * 1.2,
        }
    }
}

/// The text size when nothing sets one.
const DEFAULT_SIZE: f64 = 18.0;

/// The largest text PowerPoint sets, in points. Spacing between letters
/// and lines is held to it too.
const LARGEST: f64 = 4_000.0;

/// The most lines apart a paragraph's lines, or the space around it, can
/// be set as a share of a line.
const MOST_LINES: f64 = 100.0;

/// What a place that lists a run's effects says it casts.
#[derive(Clone, Copy)]
pub(crate) enum Cast {
    Nothing,
    Shadow(Shadow),
}

impl Cast {
    fn shadow(self) -> Option<Shadow> {
        match self {
            Self::Nothing => None,
            Self::Shadow(shadow) => Some(shadow),
        }
    }
}

/// A run's look, as far as one place sets it.
#[derive(Default, Clone)]
pub(crate) struct Look {
    pub(crate) size: Option<f64>,
    pub(crate) bold: Option<bool>,
    pub(crate) italic: Option<bool>,
    pub(crate) underline: Option<bool>,
    pub(crate) strike: Option<bool>,
    pub(crate) rise: Option<f64>,
    pub(crate) capitals: Option<Capitals>,
    pub(crate) letter_spacing: Option<f64>,
    pub(crate) highlight: Option<Rgba>,
    /// Set when the place lists its effects, even as none.
    pub(crate) shadow: Option<Cast>,
    /// Set when the place says what line its letters have: its colour
    /// and width, which is 0 for none.
    pub(crate) outline: Option<(Rgba, f64)>,
    pub(crate) colour: Option<Rgba>,
    /// Set when the place says what fills its letters: the colours that
    /// run through them, with no stops when it is one colour or none.
    pub(crate) blend: Option<Blend>,
    pub(crate) font: Option<String>,
}

impl Look {
    fn read(node: Option<Node<'_, '_>>, palette: &Palette) -> Self {
        let Some(node) = node else {
            return Self::default();
        };
        let flag = |name: &str| {
            node.attribute(name)
                .map(|value| matches!(value, "1" | "true"))
        };
        Self {
            // Hundredths of a point.
            size: number(node, "sz").map(|size| (size / 100.0).clamp(1.0, LARGEST)),
            bold: flag("b"),
            italic: flag("i"),
            underline: node.attribute("u").map(|line| line != "none"),
            strike: node.attribute("strike").map(|line| line != "noStrike"),
            // Thousandths of a percent of the size.
            rise: number(node, "baseline").map(|rise| (rise / 100_000.0).clamp(-1.0, 1.0)),
            capitals: node.attribute("cap").map(|capitals| match capitals {
                "all" => Capitals::All,
                "small" => Capitals::Small,
                _ => Capitals::None,
            }),
            // Hundredths of a point.
            letter_spacing: number(node, "spc")
                .map(|space| (space / 100.0).clamp(-LARGEST, LARGEST)),
            highlight: child(node, "highlight").and_then(|fill| palette.colour(fill)),
            shadow: child(node, "effectLst")
                .map(|effects| shadow(effects, palette).map_or(Cast::Nothing, Cast::Shadow)),
            outline: child(node, "ln").and_then(|line| {
                if child(line, "noFill").is_some() {
                    return Some(([0; 4], 0.0));
                }
                let colour = child(line, "solidFill").and_then(|fill| palette.colour(fill))?;
                // The file's units to points; a line with no width is the
                // thinnest.
                let width = crate::drawing::line_width(line).unwrap_or(9_525.0) / 12_700.0;
                Some((colour, width))
            }),
            colour: child(node, "solidFill")
                .and_then(|fill| palette.colour(fill))
                // Letters filled with a blend have its first colour where
                // only one can be shown, and hollow ones are clear.
                .or_else(|| {
                    let stops = child(child(node, "gradFill")?, "gsLst")?;
                    palette.colour(stops.children().find(Node::is_element)?)
                })
                .or_else(|| child(node, "noFill").map(|_| [0, 0, 0, 0])),
            blend: node
                .children()
                .find(|fill| {
                    matches!(
                        fill.tag_name().name(),
                        "solidFill" | "gradFill" | "noFill" | "pattFill" | "blipFill"
                    )
                })
                .map(|fill| {
                    Some(fill)
                        .filter(|fill| fill.has_tag_name("gradFill"))
                        .and_then(|fill| crate::drawing::blend(fill, palette))
                        .unwrap_or_default()
                }),
            font: child(node, "latin")
                .and_then(|face| face.attribute("typeface"))
                .and_then(|name| palette.font(name)),
        }
    }

    /// This look, with what it leaves unset taken from `other`.
    pub(crate) fn or(self, other: Self) -> Self {
        Self {
            size: self.size.or(other.size),
            bold: self.bold.or(other.bold),
            italic: self.italic.or(other.italic),
            underline: self.underline.or(other.underline),
            strike: self.strike.or(other.strike),
            rise: self.rise.or(other.rise),
            capitals: self.capitals.or(other.capitals),
            letter_spacing: self.letter_spacing.or(other.letter_spacing),
            highlight: self.highlight.or(other.highlight),
            shadow: self.shadow.or(other.shadow),
            outline: self.outline.or(other.outline),
            colour: self.colour.or(other.colour),
            blend: self.blend.or(other.blend),
            font: self.font.or(other.font),
        }
    }
}

/// What a place says starts a paragraph: nothing, said outright, or a
/// bullet.
#[derive(Clone)]
enum Start {
    Nothing,
    With(Bullet),
}

/// A paragraph's settings, as far as one place sets them.
#[derive(Default, Clone)]
struct Setting {
    align: Option<Align>,
    bullet: Option<Start>,
    margin: Option<f64>,
    indent: Option<f64>,
    line_spacing: Option<f64>,
    line_height: Option<f64>,
    space_before: Option<Space>,
    space_after: Option<Space>,
    tabs: Option<Vec<(f64, TabAlign)>>,
    tab_size: Option<f64>,
}

impl Setting {
    fn read(node: Option<Node<'_, '_>>) -> Self {
        let Some(node) = node else {
            return Self::default();
        };
        let bullet = if child(node, "buNone").is_some() {
            Some(Start::Nothing)
        } else if let Some(mark) = child(node, "buChar").and_then(|mark| mark.attribute("char")) {
            Some(Start::With(Bullet::Mark(mark.to_owned())))
        } else {
            child(node, "buAutoNum").map(|list| {
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let start = number(list, "startAt").map_or(1, |start| start.max(1.0) as u32);
                Start::With(Bullet::Number(start))
            })
        };
        Self {
            align: node.attribute("algn").map(|align| match align {
                "ctr" => Align::Centre,
                "r" => Align::Right,
                "just" | "dist" => Align::Justify,
                _ => Align::Left,
            }),
            bullet,
            margin: number(node, "marL"),
            indent: number(node, "indent"),
            tabs: child(node, "tabLst").map(|list| {
                let mut tabs: Vec<(f64, TabAlign)> = list
                    .children()
                    .filter(|tab| tab.tag_name().name() == "tab")
                    .filter_map(|tab| {
                        let align = match tab.attribute("algn") {
                            Some("ctr") => TabAlign::Centre,
                            // A decimal stop lines numbers up on their
                            // point: whole numbers sit as at a right one.
                            Some("r" | "dec") => TabAlign::Right,
                            _ => TabAlign::Left,
                        };
                        Some((number(tab, "pos")?, align))
                    })
                    .collect();
                tabs.sort_by(|a, b| a.0.total_cmp(&b.0));
                tabs
            }),
            tab_size: number(node, "defTabSz"),
            // A percentage in thousandths.
            line_spacing: path(node, &["lnSpc", "spcPct"])
                .and_then(|spacing| number(spacing, "val"))
                .map(|spacing| (spacing / 100_000.0).clamp(0.0, MOST_LINES)),
            // Hundredths of a point.
            line_height: path(node, &["lnSpc", "spcPts"])
                .and_then(|spacing| number(spacing, "val"))
                .map(|spacing| (spacing / 100.0).clamp(0.0, LARGEST)),
            space_before: Space::read(node, "spcBef"),
            space_after: Space::read(node, "spcAft"),
        }
    }

    fn or(self, other: Self) -> Self {
        Self {
            align: self.align.or(other.align),
            bullet: self.bullet.or(other.bullet),
            margin: self.margin.or(other.margin),
            indent: self.indent.or(other.indent),
            line_spacing: self.line_spacing.or(other.line_spacing),
            line_height: self.line_height.or(other.line_height),
            space_before: self.space_before.or(other.space_before),
            space_after: self.space_after.or(other.space_after),
            tabs: self.tabs.or(other.tabs),
            tab_size: self.tab_size.or(other.tab_size),
        }
    }
}

/// The layout's and the master's placeholder that the slide's `placeholder`
/// stands in for, each if there is one.
pub(crate) fn patterns<'a>(
    placeholder: Node<'a, 'a>,
    context: &Context<'a>,
) -> [Option<Node<'a, 'a>>; 2] {
    let find = |root: Node<'a, 'a>, kind: Option<&str>, index: Option<&str>| {
        let all = || {
            path(root, &["cSld", "spTree"])
                .into_iter()
                .flat_map(|tree| tree.children())
                .filter_map(|shape| Some((shape, path(shape, &["nvSpPr", "nvPr", "ph"])?)))
        };
        let by_index =
            index.and_then(|index| all().find(|(_, found)| found.attribute("idx") == Some(index)));
        by_index
            .or_else(|| {
                all().find(|(_, found)| {
                    kind.is_some() && family(found.attribute("type")) == family(kind)
                })
            })
            .map(|(shape, _)| shape)
    };
    let (kind, index) = (placeholder.attribute("type"), placeholder.attribute("idx"));
    let layout = context
        .layout
        .and_then(|layout| find(layout.xml, kind, index));
    // The layout's placeholder says what kind it is when the slide's
    // doesn't; the master's are matched by kind alone.
    let kind = kind.or_else(|| {
        path(layout?, &["nvSpPr", "nvPr", "ph"]).and_then(|found| found.attribute("type"))
    });
    let master = context
        .master
        .and_then(|master| find(master.xml, Some(kind.unwrap_or("body")), None));
    [layout, master]
}

/// The kind of placeholder a kind behaves as: a centred title is a title,
/// and a subtitle or content is body text.
fn family(kind: Option<&str>) -> &str {
    match kind {
        Some("title" | "ctrTitle") => "title",
        Some("body" | "subTitle" | "obj") | None => "body",
        Some(other) => other,
    }
}

/// Where a shape's text looks for what it doesn't set itself, nearest
/// first.
pub(crate) struct Chain<'a> {
    /// Elements that hold a style for each level (`lvl1pPr` and so on).
    styles: Vec<Node<'a, 'a>>,
    /// The shape's own text settings, then its patterns'.
    bodies: Vec<Node<'a, 'a>>,
}

impl<'a> Chain<'a> {
    pub(crate) fn new(
        shape: Node<'a, 'a>,
        placeholder: Option<Node<'a, 'a>>,
        patterns: [Option<Node<'a, 'a>>; 2],
        context: &Context<'a>,
    ) -> Self {
        let shapes = std::iter::once(shape).chain(patterns.into_iter().flatten());
        let mut styles = Vec::new();
        let mut bodies = Vec::new();
        for shape in shapes {
            styles.extend(path(shape, &["txBody", "lstStyle"]));
            bodies.extend(path(shape, &["txBody", "bodyPr"]));
        }
        if let Some(placeholder) = placeholder {
            let kind = placeholder
                .attribute("type")
                .or_else(|| path(patterns[0]?, &["nvSpPr", "nvPr", "ph"])?.attribute("type"));
            let style = match family(kind) {
                "title" => "titleStyle",
                "body" => "bodyStyle",
                _ => "otherStyle",
            };
            styles.extend(
                context
                    .master
                    .and_then(|master| path(master.xml, &["txStyles", style])),
            );
        }
        styles.extend(context.defaults);
        Self { styles, bodies }
    }

    /// Each place's settings for paragraphs at `level`, nearest first.
    fn levels(&self, level: u8) -> impl Iterator<Item = Node<'a, 'a>> + '_ {
        let name = format!("lvl{}pPr", level + 1);
        self.styles
            .iter()
            .filter_map(move |style| child(*style, &name))
    }

    /// A text setting's value from the nearest place that has it.
    fn body(&self, name: &str) -> Option<&'a str> {
        self.bodies.iter().find_map(|body| body.attribute(name))
    }
}

/// Reads the text in `body`.
pub(crate) fn body(
    body: Node<'_, '_>,
    chain: &Chain<'_>,
    style: Option<Node<'_, '_>>,
    context: &Context<'_>,
) -> TextBody {
    let palette = context.palette;
    // The shape's style can colour its text; then the theme's text colour.
    let fallback = Look {
        colour: style
            .and_then(|style| child(style, "fontRef"))
            .and_then(|font| palette.colour(font))
            .or_else(|| palette.text()),
        ..Look::default()
    };
    body_with(body, chain, &fallback, context)
}

/// Reads the text in `body`, with `fallback` for what nothing else sets.
pub(crate) fn body_with(
    body: Node<'_, '_>,
    chain: &Chain<'_>,
    fallback: &Look,
    context: &Context<'_>,
) -> TextBody {
    let inset = |name: &str, usual: f64| {
        chain
            .body(name)
            .and_then(crate::drawing::length)
            .unwrap_or(usual)
    };
    let mut counts: Vec<(u8, u32)> = Vec::new();
    let mut paragraphs: Vec<Paragraph> = body
        .children()
        .filter(|node| node.has_tag_name("p"))
        .map(|paragraph| self::paragraph(paragraph, chain, fallback, context, &mut counts))
        .collect();
    // Text that is all empty paragraphs is no text: a placeholder nobody
    // typed in shows nothing in a show.
    if paragraphs
        .iter()
        .all(|paragraph| paragraph.runs.iter().all(|run| run.text.trim().is_empty()))
    {
        paragraphs.clear();
    }
    TextBody {
        anchor: match chain.body("anchor") {
            Some("ctr") => Anchor::Middle,
            Some("b") => Anchor::Bottom,
            _ => Anchor::Top,
        },
        insets: [
            inset("lIns", 91_440.0),
            inset("tIns", 45_720.0),
            inset("rIns", 91_440.0),
            inset("bIns", 45_720.0),
        ],
        wrap: chain.body("wrap") != Some("none"),
        turn: match chain.body("vert") {
            Some("vert" | "eaVert" | "mongolianVert") => Turn::Down,
            Some("vert270") => Turn::Up,
            _ => Turn::None,
        },
        // A percentage in thousandths, on the shape's own settings only.
        scale: path(body, &["bodyPr", "normAutofit"])
            .and_then(|fit| number(fit, "fontScale"))
            .map_or(1.0, |scale| scale / 100_000.0),
        line_reduction: path(body, &["bodyPr", "normAutofit"])
            .and_then(|fit| number(fit, "lnSpcReduction"))
            .map_or(0.0, |less| less / 100_000.0),
        // On the shape's own settings only.
        warp: path(body, &["bodyPr", "prstTxWarp"]).and_then(Warp::read),
        paragraphs,
    }
}

/// Reads one paragraph. `counts` is how far each level's numbered list
/// has got.
fn paragraph(
    paragraph: Node<'_, '_>,
    chain: &Chain<'_>,
    fallback: &Look,
    context: &Context<'_>,
    counts: &mut Vec<(u8, u32)>,
) -> Paragraph {
    let palette = context.palette;
    {
        let own = child(paragraph, "pPr");
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let level = own
            .and_then(|own| number(own, "lvl"))
            .map_or(0, |level| level.clamp(0.0, 8.0) as u8);
        let setting = chain
            .levels(level)
            .fold(Setting::read(own), |setting, level| {
                setting.or(Setting::read(Some(level)))
            });
        let base = chain.levels(level).fold(Look::default(), |look, level| {
            look.or(Look::read(child(level, "defRPr"), palette))
        });
        let runs: Vec<Run> = paragraph
            .children()
            .filter_map(|node| {
                let text = match node.tag_name().name() {
                    "br" => "\n".to_owned(),
                    "fld" if node.attribute("type") == Some("slidenum") => {
                        context.number.to_string()
                    }
                    "r" | "fld" => child(node, "t")?.text().unwrap_or_default().to_owned(),
                    _ => return None,
                };
                let look = Look::read(child(node, "rPr"), palette)
                    .or(base.clone())
                    .or(fallback.clone());
                Some(Run {
                    text,
                    font: look.font.or_else(|| palette.minor.clone()),
                    size: look.size.unwrap_or(DEFAULT_SIZE),
                    colour: look.colour.unwrap_or([0, 0, 0, 255]),
                    bold: look.bold.unwrap_or(false),
                    italic: look.italic.unwrap_or(false),
                    underline: look.underline.unwrap_or(false),
                    strike: look.strike.unwrap_or(false),
                    rise: look.rise.unwrap_or(0.0),
                    capitals: look.capitals.unwrap_or_default(),
                    letter_spacing: look.letter_spacing.unwrap_or(0.0),
                    highlight: look.highlight,
                    shadow: look.shadow.and_then(Cast::shadow),
                    outline: look.outline.filter(|(_, width)| *width > 0.0),
                    blend: look.blend.filter(|blend| blend.stops.len() > 1),
                })
            })
            .collect();
        // A numbered paragraph counts on from the one before it at its
        // level; anything else at that level, or shallower, starts again.
        counts.retain(|(depth, _)| *depth <= level);
        let start = match setting.bullet {
            Some(Start::With(bullet)) if !runs.is_empty() => Some(bullet),
            _ => None,
        };
        let bullet = match start {
            Some(Bullet::Number(start)) => {
                let number = match counts.last_mut() {
                    Some((depth, count)) if *depth == level => {
                        *count += 1;
                        *count
                    }
                    _ => {
                        counts.push((level, start));
                        start
                    }
                };
                Some(Bullet::Number(number))
            }
            other => {
                counts.retain(|(depth, _)| *depth < level);
                other
            }
        };
        // A space given in lines is of the paragraph's largest text.
        let tallest = runs
            .iter()
            .map(|run| run.size)
            .fold(0.0, f64::max)
            .max(if runs.is_empty() { DEFAULT_SIZE } else { 0.0 });
        Paragraph {
            align: setting.align.unwrap_or_default(),
            level,
            bullet,
            margin: setting.margin.unwrap_or(0.0),
            indent: setting.indent.unwrap_or(0.0),
            line_spacing: setting.line_spacing.unwrap_or(1.0),
            line_height: setting.line_height,
            space_before: setting
                .space_before
                .map_or(0.0, |space| space.points(tallest)),
            space_after: setting
                .space_after
                .map_or(0.0, |space| space.points(tallest)),
            tabs: setting.tabs.unwrap_or_default(),
            // An inch, unless the file says.
            tab_size: setting.tab_size.unwrap_or(914_400.0),
            size: Look::read(child(paragraph, "endParaRPr"), palette)
                .or(base)
                .size
                .unwrap_or(DEFAULT_SIZE),
            runs,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_bent_into_the_shape_their_body_names() {
        let read = |inner: &str| {
            let xml = format!(r#"<w xmlns:a="a">{inner}</w>"#);
            let doc = roxmltree::Document::parse(&xml).unwrap();
            Warp::read(doc.root_element().first_element_child().unwrap())
        };
        let near = |(x, y): (f64, f64), (to_x, to_y): (f64, f64)| {
            assert!(
                (x - to_x).abs() < 1e-9 && (y - to_y).abs() < 1e-9,
                "{x}, {y}"
            );
        };
        // A fade is narrower at the top by its usual third each side.
        let fade = read(r#"<a:prstTxWarp prst="textFadeUp"/>"#).unwrap();
        assert_eq!(fade.kind, WarpKind::FadeUp);
        near(fade.bent(0.0, 0.0), (33_333.0 / 100_000.0, 0.0));
        near(fade.bent(1.0, 0.0), (1.0 - 33_333.0 / 100_000.0, 0.0));
        near(fade.bent(0.0, 1.0), (0.0, 1.0));
        near(fade.bent(0.5, 0.5), (0.5, 0.5));
        // An inverted chevron, by what the file says: its middle hangs.
        let chevron = read(
            r#"<a:prstTxWarp prst="textChevronInverted"><a:avLst><a:gd name="adj" fmla="val 60000"/></a:avLst></a:prstTxWarp>"#,
        )
        .unwrap();
        near(chevron.bent(0.0, 0.0), (0.0, 0.0));
        near(chevron.bent(0.5, 0.0), (0.5, 0.4));
        near(chevron.bent(0.0, 1.0), (0.0, 0.6));
        near(chevron.bent(0.5, 1.0), (0.5, 1.0));
        // A slant climbs: its left end is lower than its right.
        let slant = read(r#"<a:prstTxWarp prst="textSlantUp"/>"#).unwrap();
        assert!(slant.bent(0.0, 0.0).1 > slant.bent(1.0, 0.0).1);
        // A fade never comes to a point, whatever the file says.
        let most = read(
            r#"<a:prstTxWarp prst="textFadeDown"><a:avLst><a:gd name="adj" fmla="val 99999999"/></a:avLst></a:prstTxWarp>"#,
        )
        .unwrap();
        assert!(most.bent(0.0, 1.0).0 < most.bent(1.0, 1.0).0);
        // No shape, and a shape that isn't bent yet, leave the words be.
        assert_eq!(read(r#"<a:prstTxWarp prst="textNoShape"/>"#), None);
        assert_eq!(read(r#"<a:prstTxWarp prst="textSomethingNew"/>"#), None);
    }

    #[test]
    fn words_are_bent_into_curves_and_round_rings() {
        let read = |inner: &str| {
            let xml = format!(r#"<w xmlns:a="a">{inner}</w>"#);
            let doc = roxmltree::Document::parse(&xml).unwrap();
            Warp::read(doc.root_element().first_element_child().unwrap()).unwrap()
        };
        let near = |(x, y): (f64, f64), (to_x, to_y): (f64, f64)| {
            assert!(
                (x - to_x).abs() < 1e-9 && (y - to_y).abs() < 1e-9,
                "{x}, {y}"
            );
        };
        // Swollen words reach the top and bottom only in the middle.
        let swollen = read(r#"<a:prstTxWarp prst="textInflate"/>"#);
        near(swollen.bent(0.5, 0.0), (0.5, 0.0));
        near(swollen.bent(0.0, 0.0), (0.0, 0.1875));
        near(swollen.bent(1.0, 1.0), (1.0, 0.8125));
        // A wave keeps its height all the way along, rising first.
        let wave = read(r#"<a:prstTxWarp prst="textWave1"/>"#);
        near(wave.bent(0.25, 0.0), (0.25, 0.0));
        near(wave.bent(0.75, 1.0), (0.75, 1.0));
        near(wave.bent(0.0, 1.0), (0.0, 0.875));
        // Words filling the top of a ring: from the left, over the top,
        // to the right, reaching half way in.
        let over = read(r#"<a:prstTxWarp prst="textArchUpPour"/>"#);
        near(over.bent(0.0, 0.0), (0.0, 0.5));
        near(over.bent(0.5, 0.0), (0.5, 0.0));
        near(over.bent(1.0, 0.0), (1.0, 0.5));
        near(over.bent(0.5, 1.0), (0.5, 0.25));
        // Along the bottom they still read from the left, feet outwards.
        let under = read(r#"<a:prstTxWarp prst="textArchDownPour"/>"#);
        near(under.bent(0.0, 1.0), (0.0, 0.5));
        near(under.bent(0.5, 1.0), (0.5, 1.0));
        near(under.bent(0.5, 0.0), (0.5, 0.75));
        // A button's three lines: over the top, straight across the
        // middle and along the bottom.
        let button = read(r#"<a:prstTxWarp prst="textButtonPour"/>"#);
        near(button.bent(0.5, 0.0), (0.5, 0.0));
        near(button.bent(0.0, 0.0), (0.0, 0.5));
        near(button.bent(0.5, 0.5), (0.5, 0.5));
        near(button.bent(0.5, 1.0), (0.5, 1.0));
        near(button.bent(1.0, 1.0), (1.0, 0.5));
        assert!(button.bent(0.0, 0.5).0 > 0.25 && button.bent(1.0, 0.5).0 < 0.75);
        // Round the inside of a hoop the far side reads from the left,
        // over the top; round the outside the near side does, below.
        let inside = read(r#"<a:prstTxWarp prst="textRingInside"/>"#);
        near(inside.bent(0.0, 0.0), (0.0, 0.3));
        near(inside.bent(0.25, 0.0), (0.5, 0.0));
        near(inside.bent(0.25, 1.0), (0.5, 0.4));
        near(inside.bent(0.75, 1.0), (0.5, 1.0));
        let outside = read(r#"<a:prstTxWarp prst="textRingOutside"/>"#);
        near(outside.bent(0.25, 1.0), (0.5, 1.0));
        near(outside.bent(0.75, 0.0), (0.5, 0.0));
        // Words along an arch keep their size: short ones take up only
        // its middle, and long ones are no deeper than fits.
        let arch = read(r#"<a:prstTxWarp prst="textArchUp"/>"#);
        let short = arch.fitted(50.0, 10.0, 200.0, 200.0);
        assert!(short.span < 0.2 && (short.deep - 0.1).abs() < 1e-9);
        near(short.bent(0.5, 0.0), (0.5, 0.0));
        let long = arch.fitted(10_000.0, 100.0, 200.0, 200.0);
        assert!((long.span - 1.0).abs() < 1e-9 && long.deep < 0.05);
        // A warp that isn't along a ring is fitted as it is.
        assert_eq!(swollen.fitted(50.0, 10.0, 200.0, 200.0), swollen);
        // A cascade climbs to the right, a little smaller as it goes.
        let cascade = read(
            r#"<a:prstTxWarp prst="textCascadeUp"><a:avLst><a:gd name="adj" fmla="val 40000"/></a:avLst></a:prstTxWarp>"#,
        );
        near(cascade.bent(0.0, 0.0), (0.0, 0.4));
        near(cascade.bent(0.0, 1.0), (0.0, 1.0));
        near(cascade.bent(1.0, 0.0), (1.0, 0.0));
        near(cascade.bent(1.0, 1.0), (1.0, 0.4));
        let falling = read(
            r#"<a:prstTxWarp prst="textCascadeDown"><a:avLst><a:gd name="adj" fmla="val 40000"/></a:avLst></a:prstTxWarp>"#,
        );
        near(falling.bent(0.0, 1.0), (0.0, 0.4));
        near(falling.bent(1.0, 0.0), (1.0, 0.4));
        near(falling.bent(1.0, 1.0), (1.0, 1.0));
        // Pinched above and swollen below: the line between the halves
        // rises in the middle, and the edges stay where they are.
        let both = read(r#"<a:prstTxWarp prst="textDeflateInflate"/>"#);
        near(both.bent(0.0, 0.5), (0.0, 0.5));
        near(both.bent(0.5, 0.5), (0.5, 0.35));
        near(both.bent(0.5, 0.25), (0.5, 0.175));
        near(both.bent(0.5, 0.0), (0.5, 0.0));
        near(both.bent(0.5, 1.0), (0.5, 1.0));
        // In three bands, the lines between them part in the middle.
        let three = read(r#"<a:prstTxWarp prst="textDeflateInflateDeflate"/>"#);
        near(three.bent(0.5, 1.0 / 3.0), (0.5, 0.25));
        near(three.bent(0.5, 2.0 / 3.0), (0.5, 0.75));
        near(three.bent(0.0, 2.0 / 3.0), (0.0, 2.0 / 3.0));
        near(three.bent(0.5, 0.5), (0.5, 0.5));
        near(three.bent(0.5, 1.0), (0.5, 1.0));
    }

    #[test]
    fn a_paragraph_shows_only_the_letters_or_words_typed_so_far() {
        let run = |text: &str, underline: bool| Run {
            text: text.to_owned(),
            font: None,
            size: 18.0,
            colour: [10, 20, 30, 255],
            bold: false,
            italic: false,
            underline,
            strike: false,
            rise: 0.0,
            capitals: Capitals::default(),
            letter_spacing: 0.0,
            highlight: Some([255, 255, 0, 255]),
            shadow: None,
            outline: None,
            blend: None,
        };
        let paragraph = Paragraph {
            runs: vec![run("So far", false), run(" so good", true)],
            ..Paragraph::default()
        };
        assert_eq!((paragraph.units(false), paragraph.units(true)), (14, 4));
        // The words stay as they are, whatever is seen, so nothing moves.
        let words = |paragraph: &Paragraph| {
            paragraph
                .runs
                .iter()
                .map(|run| (run.text.clone(), run.colour[3], run.underline))
                .collect::<Vec<_>>()
        };
        let own = |text: &str, alpha: u8, underline: bool| (text.to_owned(), alpha, underline);
        // Two letters: the first run is cut, and the rest has no colour,
        // underline or highlight.
        let two = paragraph.typed(2, false);
        assert_eq!(
            words(&two),
            [
                own("So", 255, false),
                own(" far", 0, false),
                own(" so good", 0, false)
            ]
        );
        assert_eq!(two.runs[0].highlight, Some([255, 255, 0, 255]));
        assert_eq!(two.runs[1].highlight, None);
        // Three words run into the second run, with the space after.
        assert_eq!(
            words(&paragraph.typed(3, true)),
            [
                own("So far", 255, false),
                own(" so ", 255, true),
                own("good", 0, false)
            ]
        );
        // Going out, the same letters are the ones gone.
        assert_eq!(
            words(&paragraph.untyped(2, false)),
            [
                own("So", 0, false),
                own(" far", 255, false),
                own(" so good", 255, true)
            ]
        );
        assert_eq!(
            words(&paragraph.untyped(3, true)),
            [
                own("So far", 0, false),
                own(" so ", 0, false),
                own("good", 255, true)
            ]
        );
        assert_eq!(paragraph.untyped(0, false), paragraph);
        // All of them, and more, is the paragraph itself.
        assert_eq!(paragraph.typed(14, false), paragraph);
        assert_eq!(paragraph.typed(9, true), paragraph);
        assert_eq!(
            words(&paragraph.typed(0, false))[0],
            own("So far", 0, false)
        );
    }

    #[test]
    fn letters_keep_a_blend_until_a_nearer_place_fills_them_otherwise() {
        let palette = Palette::default();
        let look = |inner: &str| {
            let xml = format!(r#"<a:rPr xmlns:a="a">{inner}</a:rPr>"#);
            let doc = roxmltree::Document::parse(&xml).unwrap();
            Look::read(Some(doc.root_element()), &palette)
        };
        let blend = r#"<a:gradFill><a:gsLst><a:gs pos="100000"><a:srgbClr val="0000FF"/></a:gs><a:gs pos="0"><a:srgbClr val="FF0000"/></a:gs></a:gsLst><a:lin ang="5400000"/></a:gradFill>"#;
        // The colours in order, and a quarter turn from left to right.
        let read = look(blend).blend.unwrap();
        assert_eq!(
            read.stops,
            vec![(0.0, [255, 0, 0, 255]), (1.0, [0, 0, 255, 255])]
        );
        assert!((read.angle - 90.0).abs() < 1e-9 && !read.radial);
        // A place that says nothing of the fill leaves the blend be.
        let kept = look(r#"<a:latin typeface="Inter"/>"#).or(look(blend));
        assert_eq!(kept.blend.unwrap().stops.len(), 2);
        // One colour nearer the words takes its place.
        let one = look(r#"<a:solidFill><a:srgbClr val="00FF00"/></a:solidFill>"#).or(look(blend));
        assert_eq!(one.blend, Some(Blend::default()));
        assert_eq!(one.colour, Some([0, 255, 0, 255]));
    }
}
