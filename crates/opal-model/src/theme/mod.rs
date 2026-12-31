//! Themes: layered, resolution-independent slide layouts (`kind: theme`).
//!
//! The format is specified in `docs/format/theme.md`. In short:
//!
//! - A theme ([`ThemeContent`]) has shared [`Layer`]s and [`Master`]s
//!   (Lyrics, Title, Blank…), each with layers of its own. Layers are text
//!   placeholders, shapes, images, video and groups.
//! - Layers are placed by constraints ([`Frame`]): per-axis anchors,
//!   margins and sizes as fractions of the canvas, its shorter side or the
//!   output's safe area ([`Length`]). Font sizes are fractions of the canvas
//!   height; outlines and shadows are fractions of the font size. Nothing is
//!   in pixels.
//! - Every level can change what the one below set: the master changes the
//!   theme's shared layers, and an item's [`ThemeOverrides`] change the
//!   item, a section or one slide. A theme has one layout, which adapts to
//!   every shape of screen.
//!   [`patch`] says how changes merge, and records which level set each
//!   property.
//! - [`layout::lay_out`] is the pure function from a theme, an item's
//!   changes, a canvas size and a safe area to layer boxes in output pixels
//!   and the effective properties of every layer.

mod builtin;
pub mod choice;
pub mod edit;
mod embedding;
pub mod footer;
pub mod format;
pub mod geometry;
pub mod item_edit;
pub mod layer;
pub mod layout;
pub mod master;
pub mod media;
pub mod overrides;
pub mod palette;
pub mod passage;
pub mod patch;
pub mod placement;
pub mod starters;
pub(crate) mod validate;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::Extra;
use crate::ids::{AssetRef, ItemId, StyleId};
use crate::item::{Body, Item};
use crate::names::named_enum;
use crate::style::MarkSet;
use crate::text::Marks;

pub use choice::{LibraryThemes, ThemeChoice, ThemeLevel, ThemeRule, ThemeSource};
pub use embedding::font_embeddable;
pub use footer::{CLOCK_FLUENT, Footer, FooterText, LOOP_PLACE_FLUENT, SLIDE_NUMBER_FLUENT};
pub use format::{Align, FitMode, Fitting, Outline, Shadow, TextFormat, VerticalAlign};
pub use geometry::{Colour, Point, Rect, SafeArea, Size};
pub use layer::{
    Anchor, Area, Axis, Blend, DEFAULT_GRADIENT_DURATION, Filter, FilterType, Focus, Frame,
    Gradient, GradientAnimation, GradientMotion, GradientStop, GradientType, Layer, LayerId,
    LayerPatch, LayerPatches, LayerProps, LayerType, Length, LengthTerms, MediaFit, Paint,
    Placeholder, ShapeKind, Stroke,
};
pub use layout::{Canvas, ResolvedLayer, ResolvedTheme, ResolvedTransition, Target, lay_out};
pub use master::{Master, MasterId};
pub use overrides::{BackgroundChange, SectionOverrides, SlideOverrides, ThemeOverrides};
pub use palette::{DEFAULT_PALETTE, Palette, PaletteKey, is_theme_colour};
pub use passage::{BibleLook, PartLook, SongLook};
pub use patch::{Level, Sources};
pub use starters::{bible_starter, default_starter, starters};

/// What a theme is for: the items that can choose it. The theme editor and
/// the theme's thumbnail show a sample of it (a passage for a Bible theme).
/// An item that chose a theme before it was given another use keeps it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ThemeUse {
    /// Everything.
    #[default]
    All,
    /// Bible passages.
    Bible,
    /// Countdowns.
    Countdown,
    /// Songs.
    Songs,
    /// Songs and custom slides.
    SongsAndPresentations,
    /// Custom slides.
    Presentations,
}

impl ThemeUse {
    /// Every use, in the order they are offered.
    pub const ALL: [Self; 6] = [
        Self::All,
        Self::Bible,
        Self::Countdown,
        Self::Songs,
        Self::SongsAndPresentations,
        Self::Presentations,
    ];

    /// Its name in files and commands.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Bible => "bible",
            Self::Countdown => "countdown",
            Self::Songs => "songs",
            Self::SongsAndPresentations => "songsAndPresentations",
            Self::Presentations => "presentations",
        }
    }

    /// The use named `name`, as [`Self::name`] gives it.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|use_| use_.name() == name)
    }

    /// Whether `self` is [`Self::All`], for leaving it out of files.
    #[must_use]
    pub fn is_all(&self) -> bool {
        *self == Self::All
    }

    /// Whether an item of `kind` may choose a theme for this use: a song,
    /// custom slides (presentations), a Bible passage (slides marked as a
    /// passage: `passage`) or a countdown.
    #[must_use]
    pub fn fits(self, kind: &crate::item::Kind, passage: bool) -> bool {
        use crate::item::Kind;
        let kind = kind.clone();
        match self {
            Self::All => true,
            Self::Bible => passage,
            Self::Countdown => kind == Kind::Countdown,
            Self::Songs => kind == Kind::Song,
            Self::SongsAndPresentations => kind == Kind::Song || (kind == Kind::Slides && !passage),
            Self::Presentations => kind == Kind::Slides && !passage,
        }
    }
}

/// The `content` of a `theme` item.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeContent {
    /// What the theme is for: the items that may choose it.
    #[serde(default, rename = "for", skip_serializing_if = "ThemeUse::is_all")]
    pub use_for: ThemeUse,
    /// The theme's six named colours, which its other colours may name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub palette: Option<Palette>,
    /// The canvas colour under every layer. Default black.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// Formatting for every text layer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<TextFormat>,
    /// Fitting for every text layer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fitting: Option<Fitting>,
    /// The transition into each slide. Default a 0.5 second fade.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transition: Option<Transition>,
    /// The theme's changes to reusable styles, by style id. They win over
    /// the style itself; a run's own marks win over them.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub style_overrides: BTreeMap<StyleId, MarkSet>,
    /// The font families the theme uses, with their files.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fonts: Vec<FontFamily>,
    /// Layers on every master's slides, bottom first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layers: Vec<Layer>,
    /// The theme's layouts. A theme with none shows only its shared
    /// layers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub masters: Vec<Master>,
    /// How Bible passages' parts look: Jesus' words, section headings and
    /// footnotes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bible: Option<BibleLook>,
    /// How songs' parts look: section labels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub song: Option<SongLook>,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

/// A font family a theme uses. Its files travel with the theme as
/// assets, so the text looks the same on every computer.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct FontFamily {
    /// The family name text formatting uses (`"Source Serif 4"`).
    pub family: String,
    /// Its files, one per face.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub faces: Vec<FontFace>,
    /// Families to try, in order, when this one cannot be used (a missing
    /// file, or a letter it does not have), before Opal's bundled fonts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fallbacks: Vec<String>,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

/// One font file of a family.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FontFace {
    /// The file, from the library's assets.
    pub asset: AssetRef,
    /// Its weight, 1 to 1000, as the file says. Default 400.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weight: Option<f64>,
    /// Whether it is an italic face. Default `false`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub italic: Option<bool>,
    /// Whether the font's licence allows embedding it in documents, as the
    /// file said when it was added; unset when unknown. Exporting warns
    /// when it is `false`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub embeddable: Option<bool>,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

/// How one slide replaces another.
///
/// The transition into a slide comes from, highest first: the slide's
/// changes, the section's, the item's, the master, the theme, then Opal's
/// default (a 0.5 second fade). A level's transition replaces the one
/// below whole.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Transition {
    /// Which transition. Types this version does not know are shown as a
    /// fade.
    #[serde(rename = "type")]
    pub transition_type: TransitionType,
    /// How long it takes, in seconds. Default 0.5 (0 for a cut).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<f64>,
    /// Which way `slide`, `wipe`, `cover` and `uncover` move (default
    /// `left`: the new slide comes in from the right), whether `zoom` goes
    /// `in` (the default) or `out`, or whether `split` opens `out` (the
    /// default) or closes `in`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<Direction>,
    /// Whether the footer takes part in the transition as the rest of the
    /// slide does. By default (absent or false) it doesn't: the new slide's
    /// footer shows at once and stays still.
    #[serde(
        default,
        rename = "animateFooter",
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub animate_footer: bool,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

named_enum! {
    /// A kind of [`Transition`].
    pub enum TransitionType {
        /// Straight to the next slide.
        Cut = "cut",
        /// The new slide fades in over the old.
        Fade = "fade",
        /// The old slide fades to black, then the new one fades in.
        ThroughBlack = "through-black",
        /// The new slide comes into focus as it fades in.
        BlurIn = "blur-in",
        /// The new slide drops gently into place as it fades in.
        DropIn = "drop-in",
        /// The new slide moves in as the old one moves out ahead of it.
        Slide = "slide",
        /// The new slide grows into place as it fades in.
        FadeAndScale = "fade-and-scale",
        /// A soft edge sweeps across the screen, uncovering the new slide.
        Wipe = "wipe",
        /// The old slide grows (`in`) or shrinks (`out`) as it fades, and
        /// the new one settles into place.
        Zoom = "zoom",
        /// The old slide rises out of its place as the new one rises into
        /// it.
        Rise = "rise",
        /// The old slide drifts away as it fades, and the new one drifts
        /// into place behind it, the way it points (`left` by default).
        Reveal = "reveal",
        /// A cross-fade in which bright parts stay bright, as on film.
        FilmDissolve = "film-dissolve",
        /// The new slide moves in over the old one, which stays still.
        Cover = "cover",
        /// The old slide moves away, uncovering the new one behind it.
        Uncover = "uncover",
        /// Two soft edges part from the middle (`out`, the default) or
        /// meet there (`in`), uncovering the new slide.
        Split = "split",
        /// A soft-edged circle opens from the middle (`out`, the default)
        /// or closes on it (`in`), uncovering the new slide.
        Circle = "circle",
        /// A soft-edged diamond opens from the middle (`out`, the
        /// default) or closes on it (`in`).
        Diamond = "diamond",
        /// A soft-edged box opens from the middle (`out`, the default) or
        /// closes on it (`in`).
        Box = "box",
        /// An edge sweeps round from the top like a clock's hand.
        Clock = "clock",
        /// Slats open: `horizontal` ones stacked down the screen (the
        /// default), or `vertical` ones ranged across it.
        Blinds = "blinds",
        /// Squares open in two lots, one after the other, each across
        /// (`horizontal`, the default) or downwards (`vertical`).
        Checkerboard = "checkerboard",
        /// Thin bars show a few at a time until all have: `horizontal`
        /// ones (the default) or `vertical`.
        Bars = "bars",
        /// A soft-edged plus opens from the middle (`out`, the default)
        /// or closes on it (`in`).
        Plus = "plus",
        /// Two edges sweep round from the top, one each way, and meet at
        /// the bottom.
        Wedge = "wedge",
        /// Four edges sweep round like a wheel's spokes.
        Wheel = "wheel",
        /// A stepped edge crosses from one corner to the one opposite:
        /// towards `down-right` (the default), `down-left`, `up-right`
        /// or `up-left`.
        Strips = "strips",
        /// The new slide comes in as strips from both sides, like two
        /// combs meeting: moving across (`horizontal`, the default) or up
        /// and down (`vertical`).
        Comb = "comb",
        /// The new slide spins in from the middle as it grows.
        Newsflash = "newsflash",
        /// The new slide shows through a few specks at a time.
        Dissolve = "dissolve",
        /// The old slide flashes to white, and the new one comes out of
        /// it.
        Flash = "flash",
        /// A ripple spreads from the middle, leaving the new slide.
        Ripple = "ripple",
        /// The new slide shows through six-sided cells, a few at a time.
        Honeycomb = "honeycomb",
        /// Small diamonds turn to the new slide in a wave that crosses
        /// the way it points (`left` by default).
        Glitter = "glitter",
        /// The new slide's strips come in from above and below (`in`,
        /// the default), or the old one's leave (`out`).
        Shred = "shred",
        /// The old slide parts in the middle and its halves move away:
        /// along a `horizontal` line (the default), up and down; or
        /// along a `vertical` one, sideways.
        Window = "window",
        /// The two slides are faces of a cube that turns the way it
        /// points (`left` by default).
        Cube = "cube",
        /// The old slide turns over like a card, the way it points
        /// (`left` by default), and the new one is on its back.
        Flip = "flip",
        /// The old slide's halves swing away like doors and the new one
        /// comes forward between them: side by side, meeting along a
        /// `vertical` line (the default), or one above the other, along a
        /// `horizontal` one.
        Doors = "doors",
        /// The old slide moves out as the new one moves in behind it, the
        /// way it points (`left` by default), with a soft join between
        /// them rather than an edge.
        Pan = "pan",
        /// The two slides ride a great wheel, the way it points (`left`
        /// by default): the old one swings away round it as the new one
        /// swings in.
        FerrisWheel = "ferris-wheel",
        /// The slides step back and travel along, the way it points
        /// (`left` by default), as on a conveyor belt, and the new one
        /// comes forward.
        Conveyor = "conveyor",
        /// The slides hang side by side on a gallery wall that is walked
        /// along, the way it points (`left` by default).
        Gallery = "gallery",
        /// The old slide flies out past the viewer as the new one comes
        /// up from far away (`in`, the default); or the old one flies
        /// off into the distance as the new one comes in from behind
        /// the viewer (`out`).
        FlyThrough = "fly-through",
    }
}

named_enum! {
    /// Which way a transition moves.
    pub enum Direction {
        /// Towards the left.
        Left = "left",
        /// Towards the right.
        Right = "right",
        /// Upwards.
        Up = "up",
        /// Downwards.
        Down = "down",
        /// Zooming in.
        In = "in",
        /// Zooming out.
        Out = "out",
        /// Towards the top left corner.
        UpLeft = "up-left",
        /// Towards the top right corner.
        UpRight = "up-right",
        /// Towards the bottom left corner.
        DownLeft = "down-left",
        /// Towards the bottom right corner.
        DownRight = "down-right",
        /// Lying or moving across.
        Horizontal = "horizontal",
        /// Standing or moving up and down.
        Vertical = "vertical",
    }
}

impl TransitionType {
    /// The ways this kind can go, the one it takes when it is given none
    /// first. Empty for a kind that goes no way.
    #[must_use]
    pub fn ways(&self) -> &'static [Direction] {
        use Direction as D;
        const ACROSS: [D; 4] = [D::Left, D::Right, D::Up, D::Down];
        const INWARDS: [D; 2] = [D::In, D::Out];
        const OUTWARDS: [D; 2] = [D::Out, D::In];
        const LYING: [D; 2] = [D::Horizontal, D::Vertical];
        const STANDING: [D; 2] = [D::Vertical, D::Horizontal];
        const CORNERS: [D; 4] = [D::DownRight, D::DownLeft, D::UpRight, D::UpLeft];
        match self {
            Self::Slide
            | Self::Reveal
            | Self::Wipe
            | Self::Cover
            | Self::Uncover
            | Self::Glitter
            | Self::Cube
            | Self::Flip
            | Self::Pan
            | Self::FerrisWheel
            | Self::Conveyor
            | Self::Gallery => &ACROSS,
            Self::Zoom | Self::Shred | Self::FlyThrough => &INWARDS,
            Self::Split | Self::Circle | Self::Diamond | Self::Box | Self::Plus => &OUTWARDS,
            Self::Blinds | Self::Checkerboard | Self::Bars | Self::Comb | Self::Window => &LYING,
            Self::Doors => &STANDING,
            Self::Strips => &CORNERS,
            _ => &[],
        }
    }
}

impl Transition {
    /// A transition of `transition_type` lasting `seconds`.
    #[must_use]
    pub fn new(transition_type: TransitionType, seconds: f64) -> Self {
        Self {
            transition_type,
            duration: Some(seconds),
            direction: None,
            animate_footer: false,
            extra: Extra::new(),
        }
    }
}

impl ThemeContent {
    /// The master with this id.
    #[must_use]
    pub fn master(&self, id: &MasterId) -> Option<&Master> {
        self.masters.iter().find(|m| &m.id == id)
    }

    /// Every layer of the theme: shared ones, then each master's, each
    /// followed by the layers inside it.
    pub fn all_layers(&self) -> impl Iterator<Item = &Layer> {
        self.layers
            .iter()
            .chain(self.masters.iter().flat_map(|m| m.layers.iter()))
            .flat_map(Layer::walk)
    }

    /// The layer with this id, wherever it is.
    #[must_use]
    pub fn layer(&self, id: &LayerId) -> Option<&Layer> {
        self.all_layers().find(|l| &l.id == id)
    }

    /// The theme's style overrides as plain marks, for
    /// [`crate::style::resolve_marks`].
    #[must_use]
    pub fn style_override_marks(&self) -> BTreeMap<StyleId, Marks> {
        self.style_overrides
            .iter()
            .map(|(id, set)| (*id, set.marks.clone()))
            .collect()
    }

    /// The font family entry for `family` (compared ignoring case).
    #[must_use]
    pub fn font(&self, family: &str) -> Option<&FontFamily> {
        self.fonts
            .iter()
            .find(|f| f.family.eq_ignore_ascii_case(family))
    }

    /// Every asset the theme uses: font files and media, each once, in the
    /// order first used.
    #[must_use]
    pub fn assets_used(&self) -> Vec<AssetRef> {
        let mut seen = Vec::new();
        let fonts = self
            .fonts
            .iter()
            .flat_map(|f| f.faces.iter().map(|face| &face.asset));
        let layers = self.all_layers().filter_map(|l| l.props.asset.as_ref());
        let patches = self
            .masters
            .iter()
            .flat_map(|m| m.layer_overrides.values())
            .filter_map(|p| p.props.asset.as_ref());
        for asset in fonts.chain(layers).chain(patches) {
            if !seen.contains(asset) {
                seen.push(asset.clone());
            }
        }
        seen
    }

    /// A plain theme with Opal's default look: white lyrics in the middle
    /// of the safe area on black, the second language under them, and
    /// nothing else. The renderer uses it for items with no theme.
    #[must_use]
    pub fn basic() -> Self {
        builtin::basic()
    }

    /// Opal's built-in stage display theme: the live slide with its chords,
    /// the next slide and a clock, for the people on stage.
    #[must_use]
    pub fn stage() -> Self {
        builtin::stage()
    }

    /// The church logo, as outputs show it when blanked to the logo:
    /// filling the screen as `fit` says, with `background` wherever the
    /// picture doesn't cover it.
    #[must_use]
    pub fn logo(asset: AssetRef, fit: MediaFit, background: &str) -> Self {
        builtin::logo(asset, fit, background)
    }

    /// A picture item on its own: the picture on black, filling the screen
    /// as `fit` says (the whole picture, by default), kept around `focus`
    /// when cropped.
    #[must_use]
    pub fn picture(asset: AssetRef, fit: Option<MediaFit>, focus: Option<Focus>) -> Self {
        builtin::picture(asset, fit, focus)
    }

    /// A presentation's slide for the people on stage: its picture, the
    /// next slide's smaller under it, the slide's speaker `notes` beside
    /// them (shrunk to fit), `position` (such as "2 / 12"), and the stage
    /// theme's title and clock.
    #[must_use]
    pub fn stage_notes(
        live: AssetRef,
        next: Option<AssetRef>,
        notes: &str,
        position: &str,
    ) -> Self {
        builtin::stage_notes(Some(live), next, notes, position)
    }

    /// [`Self::stage_notes`] without the slide's own picture or anything
    /// behind: for drawing over the slide itself, inside
    /// [`Self::stage_notes_room`], while its video plays.
    #[must_use]
    pub fn stage_notes_around(next: Option<AssetRef>, notes: &str, position: &str) -> Self {
        builtin::stage_notes(None, next, notes, position)
    }

    /// Where [`Self::stage_notes`] has the slide's picture on a screen
    /// that keeps `safe` clear, as the insets from the screen's edges.
    #[must_use]
    pub fn stage_notes_room(safe: SafeArea) -> SafeArea {
        let ((x, width), (y, height)) = builtin::STAGE_NOTES_LIVE;
        let across = (1.0 - safe.left - safe.right).max(0.0);
        let down = (1.0 - safe.top - safe.bottom).max(0.0);
        let left = safe.left + x * across;
        let top = safe.top + y * down;
        SafeArea {
            top,
            right: 1.0 - left - width * across,
            bottom: 1.0 - top - height * down,
            left,
        }
    }

    /// A video or sound playing: nothing drawn, so the output's video (or
    /// black) shows.
    #[must_use]
    pub fn playing() -> Self {
        builtin::playing()
    }

    /// A screen's number, large in a dark square in the middle, for telling
    /// screens apart (`output.identify`). Nothing else, so what the screen
    /// shows stays around it. `whole` fills the picture with the square,
    /// for a window that is only as large as the square.
    #[must_use]
    pub fn screen_number(number: &str, whole: bool) -> Self {
        builtin::screen_number(number, whole)
    }

    /// The square [`Self::screen_number`] draws, as fractions of the
    /// screen's width and height.
    pub const SCREEN_NUMBER_SIZE: (f64, f64) = builtin::SCREEN_NUMBER_SIZE;

    /// An alert over the live slide: `text` in white on a dark band across
    /// the bottom of the safe area, shrunk to fit. Nothing else, so the
    /// slide shows around it.
    #[must_use]
    pub fn alert(text: &str) -> Self {
        builtin::alert(text)
    }
}

/// A theme to lay out, with its title and the rule that picked it.
#[derive(Debug, Clone, Copy)]
pub struct Theme<'a> {
    /// The theme item's id; `None` for Opal's built-in theme.
    pub id: Option<ItemId>,
    /// Its title.
    pub title: &'a str,
    /// Its content.
    pub content: &'a ThemeContent,
    /// Which rule picked it ([`ThemeRule::choose`]).
    pub source: ThemeSource,
}

impl<'a> Theme<'a> {
    /// The theme a `theme` item holds.
    #[must_use]
    pub fn from_item(item: &'a Item) -> Option<Self> {
        match &item.body {
            Body::Theme { content, .. } => Some(Self {
                id: Some(item.id),
                title: &item.title,
                content,
                source: ThemeSource::Direct,
            }),
            _ => None,
        }
    }

    /// A theme that is not a library item (Opal's built-in one, or one
    /// being edited).
    #[must_use]
    pub const fn unsaved(title: &'a str, content: &'a ThemeContent) -> Self {
        Self {
            id: None,
            title,
            content,
            source: ThemeSource::Direct,
        }
    }

    /// The same theme, picked by `source`.
    #[must_use]
    pub const fn picked_by(mut self, source: ThemeSource) -> Self {
        self.source = source;
        self
    }
}
