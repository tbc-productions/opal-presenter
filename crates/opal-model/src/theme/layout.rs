//! Laying out a theme on a canvas: from relative constraints to boxes in
//! output pixels, with every layer's effective properties.
//!
//! [`lay_out`] is pure: the same theme, changes, canvas and safe area
//! always give the same result, and the same theme on two canvases of the
//! same shape gives the same boxes in proportion.

use std::collections::BTreeMap;

use crate::ids::{AssetRef, ItemId, SectionId, StyleId};
use crate::item::{Item, Kind};
use crate::text::Marks;

use super::choice::ThemeSource;
use super::footer::{Footer, FooterText};
use super::format::{Align, FitMode, VerticalAlign};
use super::geometry::{Colour, Point, Rect, SafeArea, Size};
use super::layer::{
    Anchor, Area, Axis, Blend, FilterType, Focus, Frame, GradientType, Layer, LayerId, LayerPatch,
    LayerProps, LayerType, Length, MediaFit, Paint, Placeholder, ShapeKind,
};
use super::master::{Master, MasterId};
use super::media::{self, Placement};
use super::overrides::{BackgroundChange, OverrideSet, ThemeOverrides};
use super::patch::{Level, Patch, Sources};
use super::{Direction, Theme, ThemeContent, Transition, TransitionType};
use crate::text::{Caps, TextPosition};

/// Opal's defaults for properties no level sets.
pub mod defaults {
    /// Font size, as a fraction of the canvas height.
    pub const FONT_SIZE: f64 = 0.075;
    /// Weight.
    pub const WEIGHT: f64 = 400.0;
    /// Weight of bold runs (at least).
    pub const BOLD: f64 = 700.0;
    /// Line height, as a multiple of the font size.
    pub const LINE_HEIGHT: f64 = 1.2;
    /// Shadow offset across and down, as fractions of the font size.
    pub const SHADOW_OFFSET: f64 = 0.04;
    /// Shadow blur, as a fraction of the font size.
    pub const SHADOW_BLUR: f64 = 0.06;
    /// Shadow colour.
    pub const SHADOW_COLOUR: &str = "#000000B3";
    /// The smallest fitted font, as a fraction of the canvas height.
    pub const FIT_MIN: f64 = 0.025;
    /// Stroke width, as a fraction of the canvas's shorter side.
    pub const STROKE_WIDTH: f64 = 0.005;
    /// Blur radius, as a fraction of the canvas's shorter side.
    pub const BLUR_RADIUS: f64 = 0.01;
    /// How much of a vignetted layer is left clear.
    pub const VIGNETTE_SIZE: f64 = 0.5;
    /// Transition length in seconds.
    pub const TRANSITION_SECONDS: f64 = 0.5;
}

/// The output being drawn: its size in pixels and its safe area.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Canvas {
    /// Width and height in pixels.
    pub size: Size,
    /// The output's safe area.
    pub safe: SafeArea,
}

impl Canvas {
    /// A canvas of `width` by `height` pixels with no safe-area insets.
    #[must_use]
    pub const fn new(width: f64, height: f64) -> Self {
        Self {
            size: Size::new(width, height),
            safe: SafeArea::NONE,
        }
    }

    /// The same canvas with a safe area.
    #[must_use]
    pub const fn with_safe_area(mut self, safe: SafeArea) -> Self {
        self.safe = safe;
        self
    }
}

/// What is shown with the theme: the item's kind and changes, and which
/// slide.
#[derive(Debug, Clone, Default)]
pub struct Target<'a> {
    /// The item's kind, for choosing a master.
    pub kind: Option<Kind>,
    /// The item's changes to the theme.
    pub overrides: Option<&'a ThemeOverrides>,
    /// The section the slide comes from.
    pub section: Option<&'a SectionId>,
    /// The slide's index within the section, from 0.
    pub slide: Option<usize>,
    /// What `copyright` placeholders show; `None` leaves them empty (the
    /// theme editor's own preview).
    pub footer: Option<Footer>,
    /// A song's cover slide ([`crate::cover`]): drawn with the theme's
    /// `cover` master when it has one.
    pub cover: bool,
}

impl<'a> Target<'a> {
    /// No item: the theme as it is (the theme editor's own preview).
    #[must_use]
    pub const fn theme_only() -> Self {
        Self {
            kind: None,
            overrides: None,
            section: None,
            slide: None,
            footer: None,
            cover: false,
        }
    }

    /// An item as a whole, with its kind and changes.
    #[must_use]
    pub fn item(item: &'a Item) -> Self {
        Self {
            kind: Some(item.kind()),
            overrides: item.theme.as_ref().map(|d| &d.overrides),
            section: None,
            slide: None,
            // A countdown never has a footer: only its time and words.
            footer: (item.kind() != crate::item::Kind::Countdown)
                .then(|| Footer::of_item(item, None)),
            cover: false,
        }
    }

    /// The church's CCLI licence number, for the copyright footer (a
    /// preference on this computer; see [`super::footer`]).
    #[must_use]
    pub fn with_ccli_licence(mut self, licence: Option<&str>) -> Self {
        if let Some(footer) = &mut self.footer {
            footer.licence = licence
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(str::to_owned);
        }
        self
    }

    /// One slide of the item: its section and index within the section.
    /// A cover slide's section ([`crate::cover::SECTION`]) makes it the
    /// cover.
    #[must_use]
    pub fn slide(mut self, section: &'a SectionId, index: usize) -> Self {
        self.section = Some(section);
        self.slide = Some(index);
        self.cover = crate::cover::is_cover(section);
        self
    }

    /// The item's changes that apply, lowest first, with their levels.
    fn levels(&self) -> Vec<(Level, OverrideSet<'a>)> {
        let Some(overrides) = self.overrides else {
            return Vec::new();
        };
        let mut levels = vec![(Level::Item, overrides.set())];
        if let Some(section) = self.section
            && let Some(changes) = overrides.sections.get(section)
        {
            levels.push((Level::Section(section.clone()), changes.set()));
            if let Some(index) = self.slide
                && let Some(slide) = changes.slides.get(&index.to_string())
            {
                levels.push((
                    Level::Slide {
                        section: section.clone(),
                        index,
                    },
                    slide.set(),
                ));
            }
        }
        levels
    }
}

/// A theme laid out on a canvas.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedTheme {
    /// The theme item's id; `None` for an unsaved or built-in theme.
    pub theme: Option<ItemId>,
    /// Its title.
    pub title: String,
    /// Which rule picked the theme.
    pub source: ThemeSource,
    /// The canvas size in pixels.
    pub canvas: Size,
    /// The safe area in pixels.
    pub safe: Rect,

    /// The master used, if the theme has any.
    pub master: Option<ResolvedMaster>,
    /// The canvas colour under every layer.
    pub background: Colour,
    /// Which level set the background.
    pub background_source: Level,
    /// The transition into this slide.
    pub transition: ResolvedTransition,
    /// The layers, bottom first: the theme's shared layers then the
    /// master's, ordered by `z`. Hidden layers are included (the theme editor
    /// shows them); [`ResolvedTheme::visible`] skips them.
    pub layers: Vec<ResolvedLayer>,
    /// The theme's style overrides, for resolving runs.
    pub style_overrides: BTreeMap<StyleId, Marks>,
}

impl ResolvedTheme {
    /// The layers to draw, bottom first (hidden ones skipped; a group's
    /// children are in [`ResolvedLayer::children`]).
    pub fn visible(&self) -> impl Iterator<Item = &ResolvedLayer> {
        self.layers.iter().filter(|l| !l.hidden)
    }

    /// The layer with this id, wherever it is (including inside groups).
    #[must_use]
    pub fn layer(&self, id: &LayerId) -> Option<&ResolvedLayer> {
        fn find<'a>(layers: &'a [ResolvedLayer], id: &LayerId) -> Option<&'a ResolvedLayer> {
            layers.iter().find_map(|l| {
                if &l.id == id {
                    Some(l)
                } else {
                    find(&l.children, id)
                }
            })
        }
        find(&self.layers, id)
    }

    /// The first visible text layer showing `placeholder`, wherever it is.
    #[must_use]
    pub fn placeholder(&self, placeholder: &Placeholder) -> Option<&ResolvedLayer> {
        fn find<'a>(
            layers: &'a [ResolvedLayer],
            placeholder: &Placeholder,
        ) -> Option<&'a ResolvedLayer> {
            layers
                .iter()
                .filter(|l| !l.hidden)
                .find_map(|l| match &l.content {
                    LayerContent::Text(text) if &text.placeholder == placeholder => Some(l),
                    LayerContent::Group => find(&l.children, placeholder),
                    _ => None,
                })
        }
        find(&self.layers, placeholder)
    }
}

/// The master a slide uses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedMaster {
    /// Its id.
    pub id: MasterId,
    /// Its name.
    pub name: String,
    /// Which level chose it: an item's change, or [`Level::Theme`] when
    /// the theme's own rule (the master for the item's kind, or the first)
    /// did.
    pub source: Level,
}

/// The transition into a slide.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedTransition {
    /// Which transition. Unknown types come out as `fade`.
    pub transition_type: TransitionType,
    /// How long, in seconds (0 for a cut).
    pub duration: f64,
    /// Which way it moves.
    pub direction: Direction,
    /// The footer takes part in it; otherwise it shows the new slide's at
    /// once and stays still.
    pub animate_footer: bool,
    /// Which level set it.
    pub source: Level,
}

/// One layer laid out.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedLayer {
    /// Its id.
    pub id: LayerId,
    /// Its type.
    pub layer_type: LayerType,
    /// Its name.
    pub name: Option<String>,
    /// Whether it is one of the master's own layers (rather than one of the
    /// theme's shared layers).
    pub from_master: bool,
    /// Its box in output pixels.
    pub rect: Rect,
    /// Stacking order (already applied to the order of the list).
    pub z: f64,
    /// Not to be drawn.
    pub hidden: bool,
    /// 0 to 1.
    pub opacity: f64,
    /// Turned about the middle of its box, in degrees clockwise.
    pub rotation: f64,
    /// How it combines with what is under it. Unknown modes come out as
    /// `normal`.
    pub blend: Blend,
    /// Its effects, in order, with lengths in pixels. Unknown effects are
    /// left out.
    pub filters: Vec<ResolvedFilter>,
    /// What it draws.
    pub content: LayerContent,
    /// A group's layers, bottom first.
    pub children: Vec<ResolvedLayer>,
    /// The effective properties as written (relative units), after every
    /// level's changes.
    pub props: LayerProps,
    /// Which level set each of `props`.
    pub sources: Sources,
}

/// What a layer draws, with everything in pixels.
#[derive(Debug, Clone, PartialEq)]
pub enum LayerContent {
    /// Text.
    Text(Box<ResolvedText>),
    /// A shape.
    Shape(ResolvedShape),
    /// A still image.
    Image(ResolvedMedia),
    /// A video.
    Video(ResolvedMedia),
    /// A group: see [`ResolvedLayer::children`].
    Group,
    /// A type this version does not know; nothing is drawn.
    Unknown,
}

/// A text layer laid out.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedText {
    /// What fills it. Unknown placeholders come out as `custom`.
    pub placeholder: Placeholder,
    /// A `custom` placeholder's words (for `copyright`, the template).
    pub text: Option<String>,
    /// What a `copyright` placeholder shows, when the target has a footer.
    pub footer: Option<FooterText>,
    /// The placeholder's formatting, the base for its runs.
    pub format: ResolvedFormat,
    /// How it fits its box.
    pub fitting: ResolvedFitting,
}

/// Text formatting with every property known. `size` is in pixels; the
/// em-relative values (letter spacing, outline and shadow) are multiplied by
/// the final font size, after fitting and any run's relative size.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedFormat {
    /// Font families to try, in order; Opal's bundled fonts follow. Empty
    /// for Opal's default font.
    pub families: Vec<String>,
    /// Weight, 1 to 1000.
    pub weight: f64,
    /// Italic.
    pub italic: bool,
    /// Font size in pixels, before fitting.
    pub size: f64,
    /// Text colour.
    pub color: Colour,
    /// A colour behind the text.
    pub highlight: Option<Colour>,
    /// Underlined.
    pub underline: bool,
    /// Struck through.
    pub strikethrough: bool,
    /// Line height as a multiple of the font size.
    pub line_height: f64,
    /// Letter spacing in ems.
    pub letter_spacing: f64,
    /// Horizontal alignment.
    pub align: Align,
    /// Vertical alignment.
    pub vertical_align: VerticalAlign,
    /// All capitals or small capitals.
    pub caps: Caps,
    /// Superscript or subscript for the whole placeholder.
    pub position: TextPosition,
    /// The outline, if any (width above 0).
    pub outline: Option<ResolvedOutline>,
    /// The shadow, if any (a colour that is not transparent).
    pub shadow: Option<ResolvedShadow>,
}

/// An outline, relative to the font size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResolvedOutline {
    /// Width as a fraction of the font size.
    pub width: f64,
    /// Colour.
    pub color: Colour,
}

/// A shadow, relative to the font size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResolvedShadow {
    /// Colour.
    pub color: Colour,
    /// Offset across, as a fraction of the font size.
    pub x: f64,
    /// Offset down, as a fraction of the font size.
    pub y: f64,
    /// Blur radius, as a fraction of the font size.
    pub blur: f64,
}

/// Text fitting settings, in pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedFitting {
    /// How the text is sized. Unknown modes come out as `shrink`.
    pub mode: FitMode,
    /// The smallest font size in pixels.
    pub min: f64,
    /// The largest font size `fill` may use, in pixels.
    pub max: Option<f64>,
    /// One size for every slide of the item.
    pub consistent: bool,
    /// Balanced line breaks.
    pub balance: bool,
    /// Placeholders fitted together.
    pub group: Option<String>,
}

/// A shape laid out.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedShape {
    /// Which shape. Unknown shapes come out as `rectangle`.
    pub shape: ShapeKind,
    /// Corner radius in pixels (0 unless rounded; at most half the shorter
    /// side of the box).
    pub radius: f64,
    /// What fills it.
    pub fill: Option<ResolvedPaint>,
    /// Its outline.
    pub stroke: Option<ResolvedStroke>,
}

/// A shape's outline, in pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedStroke {
    /// Width in pixels.
    pub width: f64,
    /// Colour or gradient.
    pub paint: ResolvedPaint,
}

/// Paint in pixels.
#[derive(Debug, Clone, PartialEq)]
pub enum ResolvedPaint {
    /// A colour.
    Solid(Colour),
    /// A linear gradient from `start` to `end`.
    Linear {
        /// Where the first stop is.
        start: Point,
        /// Where the last stop is.
        end: Point,
        /// Positions (0 to 1) and colours, in order.
        stops: Vec<(f64, Colour)>,
    },
    /// A radial gradient.
    Radial {
        /// The centre.
        centre: Point,
        /// The radius in pixels.
        radius: f64,
        /// Positions (0 to 1) and colours, in order.
        stops: Vec<(f64, Colour)>,
    },
}

/// An image or video laid out.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedMedia {
    /// The file; `None` if no level gave one (nothing is drawn).
    pub asset: Option<AssetRef>,
    /// How it fills the box. Unknown fits come out as `cover`.
    pub fit: MediaFit,
    /// The point kept in view when cropping.
    pub focus: Focus,
    /// Video: loops.
    pub looped: bool,
    /// Video: no sound.
    pub muted: bool,
}

impl ResolvedMedia {
    /// Where to draw a `source`-sized picture into `rect` (the layer's box).
    #[must_use]
    pub fn placement(&self, rect: Rect, source: Size) -> Placement {
        media::place(&self.fit, source, rect, &self.focus)
    }
}

/// An effect with its lengths in pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedFilter {
    /// Which effect (never unknown).
    pub filter_type: FilterType,
    /// How strong (the type's default when unset).
    pub amount: f64,
    /// `blur`: the radius in pixels.
    pub radius: f64,
    /// `tint`: the colour.
    pub color: Option<Colour>,
    /// `vignette`: how much is left clear.
    pub size: f64,
}

/// Lays out `theme` for `target` on `canvas`.
///
/// 1. The master is the one the slide's, section's or item's changes name
///    (highest first, ignoring names the theme does not have), or else the
///    first master for the item's kind, or else the first master.
/// 2. Each layer's properties are merged, lowest first: Opal's defaults,
///    the theme's and the master's text defaults (text layers only), the
///    layer itself, the master's change to it (shared layers only), then
///    the item's, section's and slide's.
/// 3. Frames are placed in their area (canvas or safe area, or the group's
///    box for a group's children) and every relative unit becomes pixels.
#[must_use]
pub fn lay_out(theme: Theme<'_>, target: &Target<'_>, canvas: &Canvas) -> ResolvedTheme {
    let size = canvas.size;
    let full = Rect::of_size(size);
    let safe = canvas.safe.rect(size);
    let levels = target.levels();

    // Kept off the stack: layout runs deep inside the core's work.
    let changed_background = merged_background(&levels).map(Box::new);
    // Palette keys become the colours they name.
    let applied = theme.content.with_palette_applied();
    let changed_content = changed_background
        .as_ref()
        .map(|merged| with_background(&applied, &merged.0));
    let content = changed_content.as_deref().unwrap_or(applied.as_ref());
    let master = choose_master(content, target, &levels);

    let mut background = (Colour::BLACK, Level::Default);
    let mut transition = (None, Level::Default);
    let master_ref = master.as_ref().map(|(m, _)| *m);
    let fixed_levels = [
        (
            Level::Theme,
            content.background.as_ref(),
            content.transition.as_ref(),
        ),
        (
            Level::Master,
            master_ref.and_then(|m| m.background.as_ref()),
            master_ref.and_then(|m| m.transition.as_ref()),
        ),
    ];
    for (level, colour, change) in fixed_levels {
        if let Some(colour) = colour.and_then(|c| Colour::parse(c)) {
            background = (colour, level.clone());
        }
        if let Some(change) = change {
            transition = (Some(change), level);
        }
    }
    for (level, set) in &levels {
        if let Some(change) = set.transition {
            transition = (Some(change), level.clone());
        }
    }
    // A colour the item set wins over the master's.
    if let Some((change, level)) = changed_background.as_deref()
        && let Some(colour) = change
            .color
            .as_deref()
            .or_else(|| {
                content
                    .background
                    .as_deref()
                    .filter(|_| change.kind.is_some())
            })
            .and_then(Colour::parse)
    {
        background = (colour, level.clone());
    }
    // Whether the footer shows: the highest level that says.
    let footer_shown = levels
        .iter()
        .rev()
        .find_map(|(_, set)| set.footer)
        .unwrap_or(true);

    let ctx = Context {
        content,
        master: master_ref,
        levels: &levels,
        canvas: size,
        // A cover slide already says what the footer would, unless the
        // theme's cover master places the footer itself.
        footer: target
            .footer
            .as_ref()
            .filter(|_| !target.cover || master_ref.is_some_and(is_cover_master)),
        footer_shown,
    };
    let area = Container { full, safe };
    let mut layers: Vec<ResolvedLayer> = content
        .layers
        .iter()
        .map(|layer| ctx.layer(layer, &area, false))
        .chain(
            master_ref
                .into_iter()
                .flat_map(|m| m.layers.iter())
                .map(|layer| ctx.layer(layer, &area, true)),
        )
        .collect();
    sort_by_z(&mut layers);

    ResolvedTheme {
        theme: theme.id,
        title: theme.title.to_owned(),
        source: theme.source,
        canvas: size,
        safe,
        master: master.map(|(m, source)| ResolvedMaster {
            id: m.id.clone(),
            name: m.name.clone(),
            source,
        }),
        background: background.0,
        background_source: background.1,
        transition: resolve_transition(transition.0, transition.1),
        layers,
        style_overrides: content.style_override_marks(),
    }
}

/// The item's changes to the background, each member from the highest
/// level that sets it, with the highest level that set any.
/// A copy of `content` with a level's background change applied, kept off
/// the stack.
fn with_background(content: &ThemeContent, change: &BackgroundChange) -> Box<ThemeContent> {
    let mut content = Box::new(content.clone());
    super::edit::apply_background_change(&mut content, change);
    content
}

fn merged_background(levels: &[(Level, OverrideSet<'_>)]) -> Option<(BackgroundChange, Level)> {
    let mut merged: Option<(BackgroundChange, Level)> = None;
    for (level, set) in levels {
        if let Some(change) = set.background {
            let entry = merged.get_or_insert_with(|| (BackgroundChange::default(), level.clone()));
            entry.0.merge(change);
            entry.1 = level.clone();
        }
    }
    merged
}

fn is_cover_master(master: &Master) -> bool {
    master.id.as_str() == crate::cover::MASTER
}

fn choose_master<'a>(
    content: &'a ThemeContent,
    target: &Target<'_>,
    levels: &[(Level, OverrideSet<'_>)],
) -> Option<(&'a Master, Level)> {
    // A cover slide uses the theme's cover master, whatever the item's
    // changes name.
    if target.cover
        && let Some(master) = content.masters.iter().find(|m| is_cover_master(m))
    {
        return Some((master, Level::Theme));
    }
    let named = levels
        .iter()
        .rev()
        .find_map(|(level, set)| Some((content.master(set.master?)?, level.clone())));
    named.or_else(|| {
        let for_kind = target
            .kind
            .as_ref()
            .and_then(|kind| content.masters.iter().find(|m| m.for_kinds.contains(kind)));
        // The cover master is for cover slides, so it is the fallback only
        // when it is the theme's only master.
        for_kind
            .or_else(|| content.masters.iter().find(|m| !is_cover_master(m)))
            .or_else(|| content.masters.first())
            .map(|m| (m, Level::Theme))
    })
}

impl ResolvedTransition {
    /// `transition` with Opal's defaults filled in (a half-second fade when
    /// there is none), as set by `source`.
    #[must_use]
    pub fn of(transition: Option<&Transition>, source: Level) -> Self {
        resolve_transition(transition, source)
    }
}

fn resolve_transition(transition: Option<&Transition>, source: Level) -> ResolvedTransition {
    let transition_type = transition.map_or(TransitionType::Fade, |t| {
        if t.transition_type.is_known() {
            t.transition_type.clone()
        } else {
            TransitionType::Fade
        }
    });
    let duration = if transition_type == TransitionType::Cut {
        0.0
    } else {
        transition
            .and_then(|t| t.duration)
            .filter(|d| d.is_finite() && *d >= 0.0)
            .unwrap_or(defaults::TRANSITION_SECONDS)
    };
    // Each kind goes its own ways (a zoom in or out, a wipe across), and
    // the first of them when it is given none, or one that isn't its
    // own. A kind that goes no way keeps one of a wipe's.
    let ways = match transition_type.ways() {
        [] => TransitionType::Wipe.ways(),
        ways => ways,
    };
    let direction = transition
        .and_then(|t| t.direction.clone())
        .filter(|d| ways.contains(d))
        .unwrap_or_else(|| ways[0].clone());
    ResolvedTransition {
        transition_type,
        duration,
        direction,
        animate_footer: transition.is_some_and(|t| t.animate_footer),
        source,
    }
}

fn sort_by_z(layers: &mut [ResolvedLayer]) {
    layers.sort_by(|a, b| a.z.total_cmp(&b.z));
}

/// Where a layer is placed: the whole area and its safe part.
struct Container {
    full: Rect,
    safe: Rect,
}

struct Context<'a> {
    content: &'a ThemeContent,
    master: Option<&'a Master>,
    levels: &'a [(Level, OverrideSet<'a>)],
    canvas: Size,
    footer: Option<&'a Footer>,
    /// Whether `copyright` placeholders show (the item's changes can hide
    /// them).
    footer_shown: bool,
}

impl Context<'_> {
    /// The changes to a layer that apply, lowest first, after the layer
    /// itself.
    fn patches(&self, id: &LayerId, from_master: bool) -> Vec<(Level, &LayerPatch)> {
        let mut patches = Vec::new();
        if !from_master && let Some(patch) = self.master.and_then(|m| m.layer_overrides.get(id)) {
            patches.push((Level::Master, patch));
        }

        for (level, set) in self.levels {
            if let Some(patch) = set.layers.get(id) {
                patches.push((level.clone(), patch));
            }
        }
        patches
    }

    fn props(&self, layer: &Layer, from_master: bool) -> (LayerProps, Sources) {
        let mut props = LayerProps::default();
        let mut sources = Sources::default();
        if layer.layer_type == LayerType::Text {
            let theme = LayerProps {
                format: self.content.format.clone(),
                fitting: self.content.fitting.clone(),
                ..LayerProps::default()
            };
            props.patch(&theme, &Level::Theme, "", &mut sources);
            if let Some(master) = self.master {
                let defaults = LayerProps {
                    format: master.format.clone(),
                    fitting: master.fitting.clone(),
                    ..LayerProps::default()
                };
                props.patch(&defaults, &Level::Master, "", &mut sources);
            }
        }
        props.patch(&layer.props, &Level::Layer, "", &mut sources);
        for (level, patch) in self.patches(&layer.id, from_master) {
            props.patch(&patch.props, &level, "", &mut sources);
        }
        (props, sources)
    }

    fn layer(&self, layer: &Layer, area: &Container, from_master: bool) -> ResolvedLayer {
        let (props, sources) = self.props(layer, from_master);
        let rect = frame_rect(props.frame.as_ref(), area, self.canvas);
        let content = match &layer.layer_type {
            LayerType::Text => LayerContent::Text(Box::new(self.text(&props))),
            LayerType::Shape => LayerContent::Shape(self.shape(&props, rect)),
            LayerType::Image => LayerContent::Image(media_of(&props)),
            LayerType::Video => LayerContent::Video(media_of(&props)),
            LayerType::Group => LayerContent::Group,
            LayerType::Unknown(_) => LayerContent::Unknown,
        };
        let mut children = Vec::new();
        if layer.layer_type == LayerType::Group {
            let inner = Container {
                full: rect,
                safe: rect.intersect(area.safe),
            };
            children = layer
                .layers
                .iter()
                .map(|child| self.layer(child, &inner, from_master))
                .collect();
            sort_by_z(&mut children);
        }
        ResolvedLayer {
            id: layer.id.clone(),
            layer_type: layer.layer_type.clone(),
            name: layer.name.clone(),
            from_master,
            rect,
            z: props.z.filter(|z| z.is_finite()).unwrap_or(0.0),
            hidden: props.hidden.unwrap_or(false)
                || (!self.footer_shown && props.placeholder == Some(Placeholder::Copyright)),
            opacity: props
                .opacity
                .filter(|o| !o.is_nan())
                .map_or(1.0, |o| o.clamp(0.0, 1.0)),
            rotation: props
                .rotation
                .filter(|r| r.is_finite())
                .map_or(0.0, |r| r % 360.0),
            blend: props
                .blend
                .clone()
                .filter(Blend::is_known)
                .unwrap_or(Blend::Normal),
            filters: self.filters(&props),
            content,
            children,
            props,
            sources,
        }
    }

    fn text(&self, props: &LayerProps) -> ResolvedText {
        let format = props.format.clone().unwrap_or_default();
        let fitting = props.fitting.clone().unwrap_or_default();
        let canvas = self.canvas;
        let font_size = |length: Option<&Length>, default: f64| {
            length.map_or(default * canvas.height, |l| {
                l.resolve(canvas.height, canvas).max(0.0)
            })
        };
        let families = format.font.as_ref().map_or_else(Vec::new, |font| {
            std::iter::once(font.clone())
                .chain(
                    self.content
                        .font(font)
                        .into_iter()
                        .flat_map(|f| f.fallbacks.iter().cloned()),
                )
                .collect()
        });
        let parse_or = |text: Option<&String>, default: Colour| {
            text.and_then(|t| Colour::parse(t)).unwrap_or(default)
        };
        let number =
            |value: Option<f64>, default: f64| value.filter(|v| v.is_finite()).unwrap_or(default);
        let outline = format.outline.as_ref().and_then(|o| {
            let width = number(o.width, 0.0);
            (width > 0.0).then(|| ResolvedOutline {
                width,
                color: parse_or(o.color.as_ref(), Colour::BLACK),
            })
        });
        let shadow = format.shadow.as_ref().and_then(|s| {
            let color = parse_or(
                s.color.as_ref(),
                Colour::parse(defaults::SHADOW_COLOUR).unwrap_or(Colour::BLACK),
            );
            (color.a > 0).then(|| ResolvedShadow {
                color,
                x: number(s.x, defaults::SHADOW_OFFSET),
                y: number(s.y, defaults::SHADOW_OFFSET),
                blur: number(s.blur, defaults::SHADOW_BLUR).max(0.0),
            })
        });
        let placeholder = props
            .placeholder
            .clone()
            .filter(Placeholder::is_known)
            .unwrap_or(Placeholder::Custom);
        let footer = (placeholder == Placeholder::Copyright)
            .then_some(self.footer)
            .flatten()
            .map(|f| f.text(props.text.as_deref()));
        ResolvedText {
            placeholder,
            text: props.text.clone(),
            footer,
            format: ResolvedFormat {
                families,
                weight: number(format.weight, defaults::WEIGHT).clamp(1.0, 1000.0),
                italic: format.italic.unwrap_or(false),
                size: font_size(format.size.as_ref(), defaults::FONT_SIZE),
                color: parse_or(format.color.as_ref(), Colour::WHITE),
                highlight: format.highlight.as_ref().and_then(|h| Colour::parse(h)),
                underline: format.underline.unwrap_or(false),
                strikethrough: format.strikethrough.unwrap_or(false),
                line_height: number(format.line_height, defaults::LINE_HEIGHT),
                letter_spacing: number(format.letter_spacing, 0.0),
                align: format
                    .align
                    .filter(Align::is_known)
                    .unwrap_or(Align::Centre),
                vertical_align: format
                    .vertical_align
                    .filter(VerticalAlign::is_known)
                    .unwrap_or(VerticalAlign::Centre),
                caps: format.caps.filter(Caps::is_known).unwrap_or(Caps::None),
                position: format
                    .position
                    .filter(TextPosition::is_known)
                    .unwrap_or(TextPosition::Normal),
                outline,
                shadow,
            },
            fitting: ResolvedFitting {
                mode: fitting
                    .mode
                    .filter(FitMode::is_known)
                    .unwrap_or(FitMode::Shrink),
                min: font_size(fitting.min.as_ref(), defaults::FIT_MIN),
                max: fitting
                    .max
                    .as_ref()
                    .map(|l| l.resolve(canvas.height, canvas).max(0.0)),
                consistent: fitting.consistent.unwrap_or(false),
                balance: fitting.balance.unwrap_or(false),
                group: fitting.group,
            },
        }
    }

    fn shape(&self, props: &LayerProps, rect: Rect) -> ResolvedShape {
        let shape = props
            .shape
            .clone()
            .filter(ShapeKind::is_known)
            .unwrap_or(ShapeKind::Rectangle);
        let shorter = self.canvas.shorter();
        let radius = if shape == ShapeKind::RoundedRectangle {
            props
                .radius
                .as_ref()
                .map_or(0.0, |r| r.resolve(shorter, self.canvas))
                .clamp(0.0, rect.size().shorter() / 2.0)
        } else {
            0.0
        };
        let stroke = props.stroke.as_ref().and_then(|s| {
            let width = s
                .width
                .as_ref()
                .map_or(defaults::STROKE_WIDTH * shorter, |w| {
                    w.resolve(shorter, self.canvas)
                });
            let paint = s
                .paint
                .as_ref()
                .map_or(Some(ResolvedPaint::Solid(Colour::WHITE)), |p| {
                    resolve_paint(p, rect)
                })?;
            (width > 0.0).then_some(ResolvedStroke { width, paint })
        });
        ResolvedShape {
            shape,
            radius,
            fill: props.fill.as_ref().and_then(|p| resolve_paint(p, rect)),
            stroke,
        }
    }

    fn filters(&self, props: &LayerProps) -> Vec<ResolvedFilter> {
        let shorter = self.canvas.shorter();
        props
            .filters
            .iter()
            .flatten()
            .filter(|f| f.filter_type.is_known())
            .filter_map(|f| {
                let color = f.color.as_ref().and_then(|c| Colour::parse(c));
                if f.filter_type == FilterType::Tint && color.is_none() {
                    return None;
                }
                Some(ResolvedFilter {
                    filter_type: f.filter_type.clone(),
                    amount: f
                        .amount
                        .filter(|a| a.is_finite())
                        .unwrap_or_else(|| f.filter_type.default_amount())
                        .max(0.0),
                    radius: f
                        .radius
                        .as_ref()
                        .map_or(defaults::BLUR_RADIUS * shorter, |r| {
                            r.resolve(shorter, self.canvas).max(0.0)
                        }),
                    color,
                    size: f
                        .size
                        .filter(|s| s.is_finite())
                        .map_or(defaults::VIGNETTE_SIZE, |s| s.clamp(0.0, 1.0)),
                })
            })
            .collect()
    }
}

fn media_of(props: &LayerProps) -> ResolvedMedia {
    ResolvedMedia {
        asset: props.asset.clone(),
        fit: props
            .fit
            .clone()
            .filter(MediaFit::is_known)
            .unwrap_or(MediaFit::Cover),
        focus: props.focus.clone().unwrap_or_default(),
        looped: props.looped.unwrap_or(true),
        muted: props.muted.unwrap_or(true),
    }
}

/// Paint in `rect`; `None` when it cannot be drawn (a colour that does not
/// parse, a gradient with no readable stops or of an unknown type).
#[must_use]
pub fn resolve_paint(paint: &Paint, rect: Rect) -> Option<ResolvedPaint> {
    match paint {
        Paint::Colour(text) => Colour::parse(text).map(ResolvedPaint::Solid),
        Paint::Gradient(gradient) => {
            let stops = gradient.colour_stops();
            match (stops.len(), &gradient.gradient_type) {
                (0, _) | (_, GradientType::Unknown(_)) => None,
                (1, _) => Some(ResolvedPaint::Solid(stops[0].1)),
                (_, GradientType::Linear) => {
                    let (start, end) = gradient.line(rect);
                    Some(ResolvedPaint::Linear { start, end, stops })
                }
                (_, GradientType::Radial) => {
                    let (centre, radius) = gradient.circle(rect);
                    Some(ResolvedPaint::Radial {
                        centre,
                        radius,
                        stops,
                    })
                }
            }
        }
    }
}

/// A frame's box in pixels, inside `area`, on a canvas of `canvas`.
fn frame_rect(frame: Option<&Frame>, area: &Container, canvas: Size) -> Rect {
    let frame = frame.cloned().unwrap_or_default();
    let within = match frame.area {
        Some(Area::Safe) => area.safe,
        _ => area.full,
    };
    let (x, width) = place_axis(frame.x.as_ref(), within.x, within.width, canvas);
    let (y, height) = place_axis(frame.y.as_ref(), within.y, within.height, canvas);
    let rect = Rect::new(x, y, width, height);
    match frame.aspect.filter(|a| a.is_finite() && *a > 0.0) {
        Some(aspect) => fit_aspect(rect, aspect, &frame),
        None => rect,
    }
}

/// Places a box on one axis of an area starting at `origin` and `length`
/// long. Returns its start and length.
#[must_use]
pub fn place_axis(axis: Option<&Axis>, origin: f64, length: f64, canvas: Size) -> (f64, f64) {
    let axis = axis.cloned().unwrap_or_default();
    let resolve = |l: Option<&Length>| l.map(|l| l.resolve(length, canvas));
    let start = resolve(axis.start.as_ref()).unwrap_or(0.0);
    let end = resolve(axis.end.as_ref()).unwrap_or(0.0);
    let from = origin + start;
    let available = (length - start - end).max(0.0);
    let anchor = axis.anchor.unwrap_or(Anchor::Centre);
    let mut size = match anchor {
        Anchor::Stretch => available,
        _ => resolve(axis.size.as_ref()).unwrap_or(available),
    };
    if let Some(max) = resolve(axis.max.as_ref()) {
        size = size.min(max);
    }
    if let Some(min) = resolve(axis.min.as_ref()) {
        size = size.max(min);
    }
    let size = size.max(0.0);
    let position = match anchor {
        Anchor::Start => from,
        Anchor::End => from + available - size,
        _ => from + (available - size) / 2.0,
    };
    (position, size)
}

/// The largest box of `aspect` inside `rect`, placed by the frame's
/// anchors.
fn fit_aspect(rect: Rect, aspect: f64, frame: &Frame) -> Rect {
    let (width, height) = if rect.height <= 0.0 || rect.width / rect.height > aspect {
        (rect.height * aspect, rect.height)
    } else {
        (rect.width, rect.width / aspect)
    };
    let offset = |axis: Option<&Axis>, spare: f64| match axis.and_then(|a| a.anchor.as_ref()) {
        Some(Anchor::Start) => 0.0,
        Some(Anchor::End) => spare,
        _ => spare / 2.0,
    };
    Rect::new(
        rect.x + offset(frame.x.as_ref(), rect.width - width),
        rect.y + offset(frame.y.as_ref(), rect.height - height),
        width,
        height,
    )
}

#[cfg(test)]
mod transition_tests {
    use super::*;

    fn read(json: &str) -> ResolvedTransition {
        let transition: Transition = serde_json::from_str(json).unwrap();
        ResolvedTransition::of(Some(&transition), Level::Theme)
    }

    #[test]
    fn zooms_go_in_or_out_and_others_across() {
        assert_eq!(read(r#"{"type": "zoom"}"#).direction, Direction::In);
        // A split parts from the middle unless it says to close.
        assert_eq!(read(r#"{"type": "split"}"#).direction, Direction::Out);
        assert_eq!(
            read(r#"{"type": "split", "direction": "in"}"#).direction,
            Direction::In
        );
        assert_eq!(
            read(r#"{"type": "cover", "direction": "up"}"#).direction,
            Direction::Up
        );
        assert_eq!(
            read(r#"{"type": "zoom", "direction": "out"}"#).direction,
            Direction::Out
        );
        // A direction that doesn't suit the kind is left out.
        assert_eq!(
            read(r#"{"type": "zoom", "direction": "up"}"#).direction,
            Direction::In
        );
        assert_eq!(
            read(r#"{"type": "wipe", "direction": "in"}"#).direction,
            Direction::Left
        );
        assert_eq!(
            read(r#"{"type": "wipe", "direction": "down"}"#).direction,
            Direction::Down
        );
        // Shapes open, slats lie flat and strips cross to the bottom
        // right unless they say otherwise.
        assert_eq!(read(r#"{"type": "circle"}"#).direction, Direction::Out);
        assert_eq!(
            read(r#"{"type": "blinds"}"#).direction,
            Direction::Horizontal
        );
        assert_eq!(
            read(r#"{"type": "blinds", "direction": "vertical"}"#).direction,
            Direction::Vertical
        );
        assert_eq!(
            read(r#"{"type": "strips", "direction": "left"}"#).direction,
            Direction::DownRight
        );
        assert_eq!(
            read(r#"{"type": "strips", "direction": "up-left"}"#).direction,
            Direction::UpLeft
        );
        assert_eq!(read(r#"{"type": "shred"}"#).direction, Direction::In);
        assert_eq!(
            read(r#"{"type": "through-black"}"#).transition_type,
            TransitionType::ThroughBlack
        );
    }

    #[test]
    fn the_footer_is_still_unless_the_theme_says() {
        assert!(!read(r#"{"type": "slide"}"#).animate_footer);
        assert!(read(r#"{"type": "slide", "animateFooter": true}"#).animate_footer);
        assert!(!ResolvedTransition::of(None, Level::Theme).animate_footer);
        // Written only when on.
        let off: Transition = serde_json::from_str(r#"{"type": "fade"}"#).unwrap();
        assert!(
            !serde_json::to_string(&off)
                .unwrap()
                .contains("animateFooter")
        );
        let on: Transition =
            serde_json::from_str(r#"{"type": "fade", "animateFooter": true}"#).unwrap();
        assert!(
            serde_json::to_string(&on)
                .unwrap()
                .contains(r#""animateFooter":true"#)
        );
    }
}
