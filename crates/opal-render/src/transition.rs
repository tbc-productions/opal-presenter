//! What an output shows over time: the current slide and background, the
//! ones being transitioned away from, and fading to black. Pure state with
//! no GPU work, so it is easy to test.
//!
//! A change runs a [`Transition`] (cut, fade, through black, blur in, drop
//! in, fade and scale, slide, wipe, zoom, rise, film dissolve, cover,
//! uncover or split) over a
//! duration with an [`Easing`] curve.
//! Progress is a function of time, never of frames drawn, so it looks the
//! same at any refresh rate; outputs ask for the picture at the moment the
//! frame is expected to reach the screen. Slide-to-slide and item-to-item
//! changes are the same mechanism: when only the slide changes, the
//! background is shared and stays put (a looping video carries on
//! underneath); when the background changes too, the whole picture
//! transitions.

use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::alert::Overlay;
use crate::filter::FilterChain;
use crate::renderer::Layer;
use crate::slide::{AnimatedGradient, Rgba, Slide};
use crate::video::VideoFrames;

/// The default cross-fade and blank duration.
pub const DEFAULT_FADE: Duration = Duration::from_millis(500);

/// How progress speeds up and slows down over a transition.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Easing {
    /// Constant speed.
    Linear,
    /// Starts slowly (cubic).
    EaseIn,
    /// Ends slowly (cubic).
    EaseOut,
    /// Starts and ends slowly (cubic).
    EaseInOut,
    /// Starts and ends gently (smoothstep); the default.
    #[default]
    Smooth,
}

impl Easing {
    /// The eased value of `t` (0 to 1).
    #[must_use]
    pub fn apply(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Self::Linear => t,
            Self::EaseIn => t * t * t,
            Self::EaseOut => 1.0 - (1.0 - t).powi(3),
            Self::EaseInOut => {
                if t < 0.5 {
                    4.0 * t * t * t
                } else {
                    1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
                }
            }
            Self::Smooth => t * t * (3.0 - 2.0 * t),
        }
    }
}

/// The way the pictures move in a slide, or the edge in a wipe.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Direction {
    /// Towards the left: the new picture comes in from the right.
    #[default]
    Left,
    /// Towards the right.
    Right,
    /// Upwards: the new picture comes in from the bottom.
    Up,
    /// Downwards.
    Down,
}

impl Direction {
    /// The direction as a vector in texture coordinates (y down).
    #[must_use]
    pub fn vector(self) -> [f32; 2] {
        match self {
            Self::Left => [-1.0, 0.0],
            Self::Right => [1.0, 0.0],
            Self::Up => [0.0, -1.0],
            Self::Down => [0.0, 1.0],
        }
    }
}

/// The kinds of transition. Each is one small shader in the compositor's
/// registry ([`crate::compositor`]); adding one is a variant here and a
/// shader there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TransitionKind {
    /// Changes at once.
    Cut,
    /// Cross-fades.
    #[default]
    Fade,
    /// The old picture fades to black, then the new one fades in.
    ThroughBlack,
    /// The new picture comes into focus as it fades in over the old one,
    /// which fades out.
    BlurIn,
    /// The new picture drops a little way into place as it fades in.
    DropIn,
    /// The new picture moves in as the old one moves out ahead of it: the
    /// two never overlap.
    Slide(Direction),
    /// The new picture grows into place from a little smaller as it fades
    /// in.
    FadeAndScale,
    /// A soft edge sweeps across the way it points, uncovering the new
    /// picture.
    Wipe(Direction),
    /// The old picture grows and fades as the new one settles in.
    ZoomIn,
    /// The old picture shrinks and fades as the new one settles in.
    ZoomOut,
    /// Both pictures drift upwards as they cross-fade: the old one rises
    /// out of its place as the new one rises into it.
    Rise,
    /// Both pictures drift the way it points as they cross-fade: the
    /// old one drifts away as the new one drifts into place behind it.
    Reveal(Direction),
    /// A cross-fade in linear light, as film dissolves: bright parts stay
    /// bright through it rather than dimming half-way.
    FilmDissolve,
    /// The new picture moves in over the old one, which stays still.
    Cover(Direction),
    /// The old picture moves away, uncovering the new one behind it.
    Uncover(Direction),
    /// Two soft edges part from the middle, uncovering the new picture.
    SplitOut,
    /// Two soft edges meet in the middle, uncovering the new picture.
    SplitIn,
    /// A shape opens from the middle (or, `closing`, closes on it),
    /// uncovering the new picture.
    Shape {
        /// Which shape.
        shape: RevealShape,
        /// Whether it closes on the middle rather than opening from it.
        closing: bool,
    },
    /// An edge sweeps round from the top like a clock's hand.
    Clock,
    /// Slats open: horizontal ones stacked down the screen, or vertical
    /// ones ranged across it.
    Blinds(Axis),
    /// Squares open in two lots, one after the other, each across
    /// (horizontal) or downwards.
    Checkerboard(Axis),
    /// Thin bars, horizontal or vertical, show a few at a time.
    Bars(Axis),
    /// Two edges sweep round from the top, one each way.
    Wedge,
    /// Four edges sweep round like a wheel's spokes.
    Wheel,
    /// A stepped edge crosses towards a corner.
    Strips(Corner),
    /// The new picture comes in as strips from both sides, moving across
    /// (horizontal) or up and down.
    Comb(Axis),
    /// The new picture spins in from the middle as it grows.
    Newsflash,
    /// The new picture shows through a few specks at a time.
    Dissolve,
    /// The old picture flashes to white, and the new one comes out of
    /// it.
    Flash,
    /// A ripple spreads from the middle, leaving the new picture.
    Ripple,
    /// The new picture shows through six-sided cells, a few at a time.
    Honeycomb,
    /// Small diamonds turn to the new picture in a wave crossing the way
    /// it points.
    Glitter(Direction),
    /// The new picture's strips come in from above and below; or,
    /// `leaving`, the old one's go.
    Shred {
        /// Whether the old picture's strips leave.
        leaving: bool,
    },
    /// The old picture parts in the middle and its halves move away:
    /// along a horizontal line, up and down, or along a vertical one,
    /// sideways.
    Window(Axis),
    /// The two pictures are faces of a cube that turns the way it points.
    Cube(Direction),
    /// The old picture turns over like a card, the way it points, and the
    /// new one is on its back.
    Flip(Direction),
    /// The old picture's halves swing away like doors, and the new one
    /// comes forward between them: side by side, where they meet along a
    /// vertical line, or one above the other, along a horizontal one.
    Doors(Axis),
    /// The old picture moves out as the new one moves in behind it, the
    /// way it points, with a soft join between them rather than an edge.
    Pan(Direction),
    /// The two pictures ride a great wheel the way it points: the old one
    /// swings away round it as the new one swings in.
    FerrisWheel(Direction),
    /// The pictures step back and travel along the way it points, as on a
    /// conveyor belt, and the new one comes forward.
    Conveyor(Direction),
    /// The pictures hang side by side on a wall that is walked along, the
    /// way it points.
    Gallery(Direction),
    /// The old picture flies out past the viewer as the new one comes up
    /// from far away.
    FlyThroughIn,
    /// The old picture flies off into the distance as the new one comes in
    /// from behind the viewer.
    FlyThroughOut,
}

/// The shape a [`TransitionKind::Shape`] opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RevealShape {
    /// A circle.
    Circle,
    /// A diamond.
    Diamond,
    /// A box the screen's own shape.
    Box,
    /// A plus.
    Plus,
}

/// Whether slats, squares, bars and strips lie or move across the screen
/// or up and down it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Axis {
    /// Across.
    Horizontal,
    /// Up and down.
    Vertical,
}

/// The corner a [`TransitionKind::Strips`] edge moves towards.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Corner {
    /// The top left.
    UpLeft,
    /// The top right.
    UpRight,
    /// The bottom left.
    DownLeft,
    /// The bottom right.
    DownRight,
}

impl Corner {
    /// The way to the corner as a vector in texture coordinates (y
    /// down).
    #[must_use]
    pub fn vector(self) -> [f32; 2] {
        match self {
            Self::UpLeft => [-1.0, -1.0],
            Self::UpRight => [1.0, -1.0],
            Self::DownLeft => [-1.0, 1.0],
            Self::DownRight => [1.0, 1.0],
        }
    }
}

impl TransitionKind {
    /// Every kind, for tests, tools and pickers.
    pub const ALL: [Self; 96] = [
        Self::Cut,
        Self::Fade,
        Self::ThroughBlack,
        Self::BlurIn,
        Self::DropIn,
        Self::FadeAndScale,
        Self::Slide(Direction::Left),
        Self::Slide(Direction::Right),
        Self::Slide(Direction::Up),
        Self::Slide(Direction::Down),
        Self::Wipe(Direction::Left),
        Self::Wipe(Direction::Right),
        Self::Wipe(Direction::Up),
        Self::Wipe(Direction::Down),
        Self::ZoomIn,
        Self::ZoomOut,
        Self::Rise,
        Self::Reveal(Direction::Left),
        Self::Reveal(Direction::Right),
        Self::Reveal(Direction::Up),
        Self::Reveal(Direction::Down),
        Self::FilmDissolve,
        Self::Cover(Direction::Left),
        Self::Cover(Direction::Right),
        Self::Cover(Direction::Up),
        Self::Cover(Direction::Down),
        Self::Uncover(Direction::Left),
        Self::Uncover(Direction::Right),
        Self::Uncover(Direction::Up),
        Self::Uncover(Direction::Down),
        Self::SplitOut,
        Self::SplitIn,
        Self::Shape {
            shape: RevealShape::Circle,
            closing: false,
        },
        Self::Shape {
            shape: RevealShape::Circle,
            closing: true,
        },
        Self::Shape {
            shape: RevealShape::Diamond,
            closing: false,
        },
        Self::Shape {
            shape: RevealShape::Diamond,
            closing: true,
        },
        Self::Shape {
            shape: RevealShape::Box,
            closing: false,
        },
        Self::Shape {
            shape: RevealShape::Box,
            closing: true,
        },
        Self::Clock,
        Self::Blinds(Axis::Horizontal),
        Self::Blinds(Axis::Vertical),
        Self::Checkerboard(Axis::Horizontal),
        Self::Checkerboard(Axis::Vertical),
        Self::Bars(Axis::Horizontal),
        Self::Bars(Axis::Vertical),
        Self::Shape {
            shape: RevealShape::Plus,
            closing: false,
        },
        Self::Shape {
            shape: RevealShape::Plus,
            closing: true,
        },
        Self::Wedge,
        Self::Wheel,
        Self::Strips(Corner::DownRight),
        Self::Strips(Corner::DownLeft),
        Self::Strips(Corner::UpRight),
        Self::Strips(Corner::UpLeft),
        Self::Comb(Axis::Horizontal),
        Self::Comb(Axis::Vertical),
        Self::Newsflash,
        Self::Dissolve,
        Self::Flash,
        Self::Ripple,
        Self::Honeycomb,
        Self::Glitter(Direction::Left),
        Self::Glitter(Direction::Right),
        Self::Glitter(Direction::Up),
        Self::Glitter(Direction::Down),
        Self::Shred { leaving: false },
        Self::Shred { leaving: true },
        Self::Window(Axis::Horizontal),
        Self::Window(Axis::Vertical),
        Self::Cube(Direction::Left),
        Self::Cube(Direction::Right),
        Self::Cube(Direction::Up),
        Self::Cube(Direction::Down),
        Self::Flip(Direction::Left),
        Self::Flip(Direction::Right),
        Self::Flip(Direction::Up),
        Self::Flip(Direction::Down),
        Self::Doors(Axis::Horizontal),
        Self::Doors(Axis::Vertical),
        Self::Pan(Direction::Left),
        Self::Pan(Direction::Right),
        Self::Pan(Direction::Up),
        Self::Pan(Direction::Down),
        Self::FerrisWheel(Direction::Left),
        Self::FerrisWheel(Direction::Right),
        Self::FerrisWheel(Direction::Up),
        Self::FerrisWheel(Direction::Down),
        Self::Conveyor(Direction::Left),
        Self::Conveyor(Direction::Right),
        Self::Conveyor(Direction::Up),
        Self::Conveyor(Direction::Down),
        Self::Gallery(Direction::Left),
        Self::Gallery(Direction::Right),
        Self::Gallery(Direction::Up),
        Self::Gallery(Direction::Down),
        Self::FlyThroughIn,
        Self::FlyThroughOut,
    ];

    /// A short name such as `push-left`, for files and command lines.
    #[must_use]
    pub fn name(self) -> String {
        let direction = |d: Direction| match d {
            Direction::Left => "left",
            Direction::Right => "right",
            Direction::Up => "up",
            Direction::Down => "down",
        };
        let axis = |a: Axis| match a {
            Axis::Horizontal => "horizontal",
            Axis::Vertical => "vertical",
        };
        match self {
            Self::Cut => "cut".into(),
            Self::Fade => "fade".into(),
            Self::ThroughBlack => "through-black".into(),
            Self::BlurIn => "blur-in".into(),
            Self::DropIn => "drop-in".into(),
            Self::Slide(d) => format!("slide-{}", direction(d)),
            Self::FadeAndScale => "fade-and-scale".into(),
            Self::Wipe(d) => format!("wipe-{}", direction(d)),
            Self::ZoomIn => "zoom-in".into(),
            Self::ZoomOut => "zoom-out".into(),
            Self::Rise => "rise".into(),
            Self::Reveal(d) => format!("reveal-{}", direction(d)),
            Self::FilmDissolve => "film-dissolve".into(),
            Self::Cover(d) => format!("cover-{}", direction(d)),
            Self::Uncover(d) => format!("uncover-{}", direction(d)),
            Self::SplitOut => "split-out".into(),
            Self::SplitIn => "split-in".into(),
            Self::Shape { shape, closing } => {
                let shape = match shape {
                    RevealShape::Circle => "circle",
                    RevealShape::Diamond => "diamond",
                    RevealShape::Box => "box",
                    RevealShape::Plus => "plus",
                };
                format!("{shape}-{}", if closing { "in" } else { "out" })
            }
            Self::Clock => "clock".into(),
            Self::Blinds(a) => format!("blinds-{}", axis(a)),
            Self::Checkerboard(a) => format!("checkerboard-{}", axis(a)),
            Self::Bars(a) => format!("bars-{}", axis(a)),
            Self::Wedge => "wedge".into(),
            Self::Wheel => "wheel".into(),
            Self::Strips(corner) => format!(
                "strips-{}",
                match corner {
                    Corner::UpLeft => "up-left",
                    Corner::UpRight => "up-right",
                    Corner::DownLeft => "down-left",
                    Corner::DownRight => "down-right",
                }
            ),
            Self::Comb(a) => format!("comb-{}", axis(a)),
            Self::Newsflash => "newsflash".into(),
            Self::Dissolve => "dissolve".into(),
            Self::Flash => "flash".into(),
            Self::Ripple => "ripple".into(),
            Self::Honeycomb => "honeycomb".into(),
            Self::Glitter(d) => format!("glitter-{}", direction(d)),
            Self::Shred { leaving } => {
                format!("shred-{}", if leaving { "out" } else { "in" })
            }
            Self::Window(a) => format!("window-{}", axis(a)),
            Self::Cube(d) => format!("cube-{}", direction(d)),
            Self::Flip(d) => format!("flip-{}", direction(d)),
            Self::Doors(a) => format!("doors-{}", axis(a)),
            Self::Pan(d) => format!("pan-{}", direction(d)),
            Self::FerrisWheel(d) => format!("ferris-wheel-{}", direction(d)),
            Self::Conveyor(d) => format!("conveyor-{}", direction(d)),
            Self::Gallery(d) => format!("gallery-{}", direction(d)),
            Self::FlyThroughIn => "fly-through-in".into(),
            Self::FlyThroughOut => "fly-through-out".into(),
        }
    }

    /// The kind with this [`TransitionKind::name`].
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }
}

/// How one change of picture happens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Transition {
    /// What it looks like.
    pub kind: TransitionKind,
    /// How long it takes. Zero cuts.
    pub duration: Duration,
    /// How progress is paced.
    pub easing: Easing,
}

impl Default for Transition {
    /// A half-second smooth cross-fade.
    fn default() -> Self {
        Self::fade(DEFAULT_FADE)
    }
}

impl Transition {
    /// An instant change.
    pub const CUT: Self = Self {
        kind: TransitionKind::Cut,
        duration: Duration::ZERO,
        easing: Easing::Linear,
    };

    /// A smooth cross-fade taking `duration`.
    #[must_use]
    pub fn fade(duration: Duration) -> Self {
        Self::new(TransitionKind::Fade, duration)
    }

    /// A transition of `kind` taking `duration`, smoothly eased.
    #[must_use]
    pub fn new(kind: TransitionKind, duration: Duration) -> Self {
        Self {
            kind,
            duration,
            easing: Easing::Smooth,
        }
    }
}

/// What fills an output behind its slides. Backgrounds are compared by
/// identity (the same video or image), so the compositor can tell when two
/// pictures share one and keep it still through a transition.
#[derive(Clone, Debug)]
pub enum Background {
    /// A flat colour.
    Colour(Rgba),
    /// Video, cropped to fill the output. The filters' cheap colour steps
    /// are applied every frame; blur is not (see [`crate::filter`]).
    Video(Arc<VideoFrames>, FilterChain),
    /// A still image drawn at the output's size, filters already applied.
    Image(Arc<Layer>),
    /// A GPU-animated gradient evaluated every frame by the compositor.
    Gradient(Arc<AnimatedGradient>),
}

impl PartialEq for Background {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Colour(a), Self::Colour(b)) => a == b,
            (Self::Video(a, fa), Self::Video(b, fb)) => Arc::ptr_eq(a, b) && fa == fb,
            (Self::Image(a), Self::Image(b)) => Arc::ptr_eq(a, b),
            (Self::Gradient(a), Self::Gradient(b)) => a == b,
            _ => false,
        }
    }
}

/// Progress through a transition.
#[derive(Clone, Copy, Debug)]
struct Ramp {
    start: Instant,
    transition: Transition,
}

impl Ramp {
    fn settled(now: Instant) -> Self {
        Self {
            start: now,
            transition: Transition::CUT,
        }
    }

    fn raw(&self, at: Instant) -> f32 {
        if self.transition.duration.is_zero() {
            return 1.0;
        }
        (at.saturating_duration_since(self.start).as_secs_f32()
            / self.transition.duration.as_secs_f32())
        .clamp(0.0, 1.0)
    }

    fn value(&self, at: Instant) -> f32 {
        self.transition.easing.apply(self.raw(at))
    }

    fn done(&self, at: Instant) -> bool {
        self.raw(at) >= 1.0
    }
}

/// Fading to black and back, which can reverse half-way.
#[derive(Clone, Copy, Debug)]
struct BlackRamp {
    from: f32,
    to: f32,
    start: Instant,
    duration: Duration,
}

impl BlackRamp {
    fn progress(&self, at: Instant) -> f32 {
        if self.duration.is_zero() {
            return 1.0;
        }
        (at.saturating_duration_since(self.start).as_secs_f32() / self.duration.as_secs_f32())
            .clamp(0.0, 1.0)
    }

    fn value(&self, at: Instant) -> f32 {
        let t = Easing::Smooth.apply(self.progress(at));
        self.from + (self.to - self.from) * t
    }

    fn retarget(&mut self, to: f32, duration: Duration, now: Instant) {
        self.from = self.value(now);
        self.to = to;
        self.start = now;
        self.duration = duration;
    }
}

/// The state of one output's picture.
#[derive(Clone, Debug)]
pub struct ScreenState {
    from: Option<Arc<Slide>>,
    from_background: Option<Background>,
    current: Option<Arc<Slide>>,
    background: Option<Background>,
    ramp: Ramp,
    black: BlackRamp,
    blanked: bool,
    transition: Transition,
    generation: u64,
    /// The alert shown over everything (kept while it fades out), whether
    /// it is meant to show, its fade, and when it first showed (scrolling
    /// words move from then).
    overlay: Option<Arc<Overlay>>,
    overlay_on: bool,
    overlay_ramp: BlackRamp,
    overlay_since: Instant,
}

/// How long an alert takes to come in or go: its band slides in, then its
/// words fade in (out, then the band slides away, as it goes).
pub const OVERLAY_FADE: Duration = Duration::from_millis(700);

/// The picture at one instant, ready for the compositor.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    /// The slide transitioning out.
    pub from: Option<Arc<Slide>>,
    /// The slide transitioning in (or shown).
    pub to: Option<Arc<Slide>>,
    /// Transition progress, 0 to 1, already eased.
    pub mix: f32,
    /// Fade-to-black amount, 0 to 1.
    pub black: f32,
    /// The background of the picture transitioning out. When it equals
    /// [`Picture::to_background`] it is shared and stays still.
    pub from_background: Option<Background>,
    /// The background of the picture transitioning in (or shown).
    pub to_background: Option<Background>,
    /// The transition running (or the last one, once settled).
    pub transition: Transition,
    /// An alert over everything, black included.
    pub overlay: Option<Arc<Overlay>>,
    /// How much of the overlay shows, 0 to 1, already eased.
    pub overlay_mix: f32,
    /// How long ago the overlay first showed, for scrolling words.
    pub overlay_age: Duration,
}

impl Picture {
    /// Just `slide`, settled, with no background.
    #[must_use]
    pub fn still(slide: Option<Arc<Slide>>) -> Self {
        Self {
            from: None,
            to: slide,
            mix: 1.0,
            black: 0.0,
            from_background: None,
            to_background: None,
            transition: Transition::CUT,
            overlay: None,
            overlay_mix: 0.0,
            overlay_age: Duration::ZERO,
        }
    }
}

impl ScreenState {
    /// An output showing nothing (black, but not blanked), with the default
    /// transition.
    #[must_use]
    pub fn new(now: Instant) -> Self {
        Self {
            from: None,
            from_background: None,
            current: None,
            background: None,
            ramp: Ramp::settled(now),
            black: BlackRamp {
                from: 0.0,
                to: 0.0,
                start: now,
                duration: Duration::ZERO,
            },
            blanked: false,
            transition: Transition::default(),
            generation: 0,
            overlay: None,
            overlay_on: false,
            overlay_ramp: BlackRamp {
                from: 0.0,
                to: 0.0,
                start: now,
                duration: Duration::ZERO,
            },
            overlay_since: now,
        }
    }

    /// Shows `overlay` over everything, black included (an alert), fading
    /// in; `None` fades the one showing out. A different overlay replaces
    /// the one showing at once.
    pub fn set_overlay(&mut self, overlay: Option<Arc<Overlay>>, now: Instant) {
        if let Some(overlay) = overlay {
            if self.overlay_on && self.overlay.as_ref() == Some(&overlay) {
                return;
            }
            // A new alert's words start again; the same alert restyled (or
            // on a resized output) carries on where it was.
            let same_alert = self.overlay_on
                && self
                    .overlay
                    .as_ref()
                    .is_some_and(|shown| shown.number == overlay.number);
            if !same_alert {
                self.overlay_since = now;
            }
            self.overlay = Some(overlay);
            if !self.overlay_on {
                self.overlay_on = true;
                self.overlay_ramp.retarget(1.0, OVERLAY_FADE, now);
            }
        } else {
            if !self.overlay_on {
                return;
            }
            self.overlay_on = false;
            self.overlay_ramp.retarget(0.0, OVERLAY_FADE, now);
        }
        self.generation += 1;
    }

    /// Transitions to `slide` (or to nothing), keeping the background. A
    /// change that arrives while a transition is still running starts a new
    /// one from whatever was coming in.
    pub fn show(&mut self, slide: Option<Arc<Slide>>, now: Instant) {
        let background = self.background.clone();
        self.show_with_background(slide, background, now);
    }

    /// Transitions to `slide` over `background`, as when moving to another
    /// item. If the background is the same as now, only the slide changes.
    pub fn show_with_background(
        &mut self,
        slide: Option<Arc<Slide>>,
        background: Option<Background>,
        now: Instant,
    ) {
        if slide == self.current && background == self.background {
            return;
        }
        self.from = self.current.take();
        self.from_background = self.background.take();
        self.current = slide;
        self.background = background;
        self.ramp = Ramp {
            start: now,
            transition: self.transition,
        };
        self.generation += 1;
    }

    /// Fades to black (`true`) or back to the picture (`false`), over the
    /// transition's duration.
    pub fn set_blank(&mut self, blank: bool, now: Instant) {
        if blank == self.blanked {
            return;
        }
        self.blanked = blank;
        self.black
            .retarget(if blank { 1.0 } else { 0.0 }, self.transition.duration, now);
        self.generation += 1;
    }

    /// Sets how the next changes happen. Applies to the next change.
    pub fn set_transition(&mut self, transition: Transition) {
        self.transition = transition;
    }

    /// The transition the next change will use.
    #[must_use]
    pub fn transition(&self) -> Transition {
        self.transition
    }

    /// Sets how long transitions and blanking take, keeping their kind.
    /// Zero cuts. Applies to the next change.
    pub fn set_fade(&mut self, fade: Duration) {
        self.transition.duration = fade;
    }

    /// The transition and blanking duration.
    #[must_use]
    pub fn fade(&self) -> Duration {
        self.transition.duration
    }

    /// The slide being shown or transitioned in.
    #[must_use]
    pub fn current(&self) -> Option<&Arc<Slide>> {
        self.current.as_ref()
    }

    /// True if blanked (or fading to black).
    #[must_use]
    pub fn is_blanked(&self) -> bool {
        self.blanked
    }

    /// Increases on every change, so renderers can tell when to note the
    /// latency of a change.
    #[must_use]
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// True while a transition or blank is still running at `at`.
    #[must_use]
    pub fn is_animating(&self, at: Instant) -> bool {
        !self.ramp.done(at)
            || self.black.progress(at) < 1.0
            || self.overlay_ramp.progress(at) < 1.0
            || (self.overlay_on
                && self
                    .overlay
                    .as_ref()
                    .is_some_and(|overlay| overlay.ticker.is_some()))
    }

    /// The picture at `at`. Pass the time the frame is expected to reach the
    /// screen, not the time it is drawn.
    #[must_use]
    pub fn picture(&self, at: Instant) -> Picture {
        let done = self.ramp.done(at);
        Picture {
            from: if done { None } else { self.from.clone() },
            to: self.current.clone(),
            mix: self.ramp.value(at),
            black: self.black.value(at),
            from_background: if done {
                self.background.clone()
            } else {
                self.from_background.clone()
            },
            to_background: self.background.clone(),
            transition: self.ramp.transition,
            overlay_mix: self.overlay_ramp.value(at),
            overlay_age: at.saturating_duration_since(self.overlay_since),
            overlay: if self.overlay_ramp.value(at) > 0.0 {
                self.overlay.clone()
            } else {
                None
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[allow(clippy::unnecessary_wraps, reason = "matches what `show` takes")]
    fn slide(text: &str) -> Option<Arc<Slide>> {
        Some(Arc::new(Slide::from_text(text)))
    }

    #[test]
    fn cross_fades_between_slides() {
        let t0 = Instant::now();
        let mut state = ScreenState::new(t0);
        state.set_fade(Duration::from_millis(400));
        state.show(slide("one"), t0);
        let start = state.picture(t0);
        assert_eq!(start.to, slide("one"));
        assert!(start.mix.abs() < 1e-6);
        let middle = state.picture(t0 + Duration::from_millis(200));
        assert!((middle.mix - 0.5).abs() < 1e-6);
        let end = state.picture(t0 + Duration::from_millis(400));
        assert!((end.mix - 1.0).abs() < 1e-6);
        assert!(end.from.is_none());
        assert!(!state.is_animating(t0 + Duration::from_millis(400)));
    }

    #[test]
    fn showing_the_same_slide_does_nothing() {
        let t0 = Instant::now();
        let mut state = ScreenState::new(t0);
        state.show(slide("one"), t0);
        let generation = state.generation();
        state.show(slide("one"), t0 + Duration::from_secs(1));
        assert_eq!(state.generation(), generation);
    }

    #[test]
    fn blanking_fades_to_black_and_back_from_where_it_was() {
        let t0 = Instant::now();
        let mut state = ScreenState::new(t0);
        state.set_fade(Duration::from_millis(100));
        state.show(slide("one"), t0);
        state.set_blank(true, t0);
        let t1 = t0 + Duration::from_millis(50);
        let halfway = state.picture(t1).black;
        assert!((halfway - 0.5).abs() < 1e-6);
        // Unblanking halfway reverses from the current level, not from 1.
        state.set_blank(false, t1);
        assert!((state.picture(t1).black - halfway).abs() < 1e-6);
        assert!(state.picture(t1 + Duration::from_millis(100)).black.abs() < 1e-6);
    }

    #[test]
    fn zero_fade_cuts() {
        let t0 = Instant::now();
        let mut state = ScreenState::new(t0);
        state.set_fade(Duration::ZERO);
        state.show(slide("one"), t0);
        state.set_blank(true, t0);
        let picture = state.picture(t0);
        assert!((picture.mix - 1.0).abs() < 1e-6);
        assert!((picture.black - 1.0).abs() < 1e-6);
        assert!(!state.is_animating(t0));
    }

    /// Progress depends only on time: sampling at 24, 60 or 120 frames a
    /// second sees the same value at the same instant.
    #[test]
    fn progress_is_frame_rate_independent() {
        let t0 = Instant::now();
        let mut state = ScreenState::new(t0);
        state.set_transition(Transition {
            easing: Easing::EaseInOut,
            ..Transition::new(
                TransitionKind::Slide(Direction::Left),
                Duration::from_millis(700),
            )
        });
        state.show(slide("one"), t0);
        let at = t0 + Duration::from_millis(350);
        for fps in [24.0_f64, 60.0, 120.0, 144.0] {
            let fresh = state.clone();
            // Drawing frames in between changes nothing.
            let mut t = t0;
            while t < at {
                let _ = fresh.picture(t);
                t += Duration::from_secs_f64(1.0 / fps);
            }
            assert!((fresh.picture(at).mix - 0.5).abs() < 1e-6, "{fps} fps");
        }
    }

    #[test]
    fn easing_curves_start_at_zero_and_end_at_one() {
        for easing in [
            Easing::Linear,
            Easing::EaseIn,
            Easing::EaseOut,
            Easing::EaseInOut,
            Easing::Smooth,
        ] {
            assert!(easing.apply(0.0).abs() < 1e-6, "{easing:?}");
            assert!((easing.apply(1.0) - 1.0).abs() < 1e-6, "{easing:?}");
            let mut last = 0.0;
            for i in 1..=100 {
                let v = easing.apply(i as f32 / 100.0);
                assert!(v >= last, "{easing:?} is monotonic");
                last = v;
            }
        }
        assert!(Easing::EaseIn.apply(0.25) < 0.25);
        assert!(Easing::EaseOut.apply(0.25) > 0.25);
    }

    #[test]
    fn a_new_slide_keeps_the_background_and_a_new_item_changes_it() {
        let t0 = Instant::now();
        let mut state = ScreenState::new(t0);
        let blue = Some(Background::Colour(Rgba([0, 0, 200, 255])));
        let red = Some(Background::Colour(Rgba([200, 0, 0, 255])));
        state.show_with_background(slide("one"), blue.clone(), t0);
        let t1 = t0 + Duration::from_secs(1);
        state.show(slide("two"), t1);
        let mid = state.picture(t1 + Duration::from_millis(250));
        assert_eq!(mid.from_background, blue);
        assert_eq!(mid.to_background, blue, "shared: only the slide changes");
        let t2 = t1 + Duration::from_secs(1);
        state.show_with_background(slide("three"), red.clone(), t2);
        let mid = state.picture(t2 + Duration::from_millis(250));
        assert_eq!(
            (mid.from_background, mid.to_background),
            (blue, red.clone())
        );
        let end = state.picture(t2 + Duration::from_secs(1));
        assert_eq!((end.from_background, end.to_background), (red.clone(), red));
    }

    #[test]
    fn names_round_trip() {
        for kind in TransitionKind::ALL {
            assert_eq!(TransitionKind::from_name(&kind.name()), Some(kind));
        }
        assert_eq!(TransitionKind::from_name("sideways"), None);
    }

    #[allow(clippy::unnecessary_wraps, reason = "matches what `set_overlay` takes")]
    fn overlay(text: &str, number: u64) -> Option<Arc<Overlay>> {
        Some(Arc::new(Overlay {
            slide: Arc::new(Slide::from_text(text)),
            words: None,
            shift: 0.0,
            ticker: None,
            number,
        }))
    }

    #[test]
    fn an_overlay_fades_in_and_out_over_everything() {
        let t0 = Instant::now();
        let mut state = ScreenState::new(t0);
        state.show(slide("one"), t0);
        state.set_blank(true, t0);
        state.set_overlay(overlay("alert", 1), t0);
        assert!(state.picture(t0).overlay_mix.abs() < 1e-6);
        let shown = state.picture(t0 + OVERLAY_FADE);
        assert_eq!(shown.overlay, overlay("alert", 1));
        assert!((shown.overlay_mix - 1.0).abs() < 1e-6);
        assert_eq!(shown.overlay_age, OVERLAY_FADE);
        // Another alert replaces it at once, and its age starts again.
        let t1 = t0 + Duration::from_secs(1);
        state.set_overlay(overlay("another", 2), t1);
        assert_eq!(state.picture(t1).overlay, overlay("another", 2));
        assert!((state.picture(t1).overlay_mix - 1.0).abs() < 1e-6);
        assert_eq!(state.picture(t1).overlay_age, Duration::ZERO);
        // The same alert drawn again (a resized output) keeps its age.
        let t2 = t1 + Duration::from_secs(1);
        state.set_overlay(overlay("another, restyled", 2), t2);
        assert_eq!(state.picture(t2).overlay_age, Duration::from_secs(1));
        // Hiding fades it out, then it is gone.
        state.set_overlay(None, t2);
        assert_eq!(state.picture(t2).overlay, overlay("another, restyled", 2));
        assert!(state.is_animating(t2));
        let gone = state.picture(t2 + OVERLAY_FADE);
        assert!(gone.overlay.is_none());
    }
}
